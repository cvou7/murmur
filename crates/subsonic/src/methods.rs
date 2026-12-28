//! The server phones talk to: `/rest/<method>`, Subsonic 1.16.1 with
//! OpenSubsonic's additions. It has no other routes.
//!
//! What it can change is short: playlists, song ratings, hearts, plays and
//! the saved queue. Nothing here can change, move or delete a music file.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{ConnectInfo, Path, RawQuery, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::Router;
use murmur_core::settings;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::catalog::{self, Album, Catalog, Song};
use crate::params::Params;
use crate::playlists::{self, Id};
use crate::reply::{respond, respond_status, Answer, Fail};
use crate::store::{self, Item};
use crate::{auth, lock, shape, unix_now, Marks, NowPlaying, Reach, Seen, Subsonic};
use crate::{HELLO, KEY_QUEUE};

/// Longest form an app may send (a playlist of thousands of songs fits).
const MAX_FORM: usize = 2 << 20;
/// Most albums and songs in one answer.
const MAX_PAGE: usize = 500;
/// Search answers can be longer: apps copy the whole library through it.
const MAX_SEARCH: usize = 10_000;
/// The one library, for apps that ask which there are.
const FOLDER: i64 = 1;

pub fn router(s: Subsonic) -> Router {
    Router::new()
        .route("/", get(hello))
        .route("/rest/{method}", any(handle))
        .with_state(s)
}

/// For someone who opens the address in a browser.
async fn hello() -> Response {
    ([(header::CACHE_CONTROL, "no-store")], HELLO).into_response()
}

/// `tr-12`. A bare number is taken too: some apps cut prefixes off.
pub fn song_id(id: &str) -> Option<i64> {
    id.strip_prefix("tr-").unwrap_or(id).parse().ok()
}

/// Whether someone else passed this request on, so its address isn't the
/// device's own.
fn passed_on(h: &HeaderMap) -> bool {
    ["x-forwarded-for", "forwarded", "x-real-ip"]
        .iter()
        .any(|n| h.contains_key(*n))
}

async fn handle(
    State(s): State<Subsonic>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(name): Path<String>,
    method: Method,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
    body: Body,
) -> Response {
    let mut p = Params::parse(query.as_deref(), None);
    let set = s.settings();
    let ip = peer.ip().to_canonical();
    if set.reach == Reach::Home && (!auth::is_local(ip) || passed_on(&headers)) {
        let f = Fail::not_allowed("Murmur only answers devices on its own network.");
        return respond_status(&p, StatusCode::FORBIDDEN, f);
    }
    let head = method == Method::HEAD;
    match method {
        Method::GET | Method::HEAD => {}
        Method::POST => {
            let form = headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|t| t.starts_with("application/x-www-form-urlencoded"));
            let Ok(bytes) = axum::body::to_bytes(body, MAX_FORM).await else {
                let f = Fail::generic("That request is too long.");
                return respond_status(&p, StatusCode::PAYLOAD_TOO_LARGE, f);
            };
            if form {
                p = Params::parse(query.as_deref(), Some(&bytes));
            }
        }
        _ => return StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
    let name = name.strip_suffix(".view").unwrap_or(&name).to_string();
    // The one thing an app may ask before signing in.
    if name == "getOpenSubsonicExtensions" {
        return respond(&p, Ok(Some(extensions())));
    }
    if s.inner.guesses.blocked(ip) {
        let f = Fail::new(40, "Too many wrong passwords. Wait a minute and try again.");
        return respond_status(&p, StatusCode::TOO_MANY_REQUESTS, f);
    }
    if let Err(f) = auth::check(&p, &set.username, &set.password) {
        if f.code == 40 {
            s.inner.guesses.wrong(ip);
            tracing::warn!(%ip, "phone apps: wrong username or password");
        }
        return respond(&p, Err(f));
    }
    s.inner.guesses.right(ip);
    let app: String = p
        .get("c")
        .unwrap_or("Unknown app")
        .chars()
        .filter(|c| !c.is_control())
        .take(40)
        .collect();
    *lock(&s.inner.seen) = Some(Seen {
        app: app.clone(),
        at: unix_now(),
    });
    let r = Req {
        s,
        p,
        owner: set.username,
        app,
        ip,
        headers,
        head,
    };
    match name.as_str() {
        "stream" | "download" => match r.sound(name == "download").await {
            Ok(v) => v,
            Err(f) if f.code == 10 => respond(&r.p, Err(f)),
            Err(f) => respond_status(&r.p, StatusCode::NOT_FOUND, f),
        },
        "getCoverArt" => r.cover().await,
        "getAvatar" => respond_status(&r.p, StatusCode::NOT_FOUND, Fail::not_found("A picture")),
        _ => {
            let answer = r.answer(&name).await;
            respond(&r.p, answer)
        }
    }
}

fn extensions() -> (&'static str, Value) {
    let all = [
        "formPost",
        "transcodeOffset",
        "songLyrics",
        "topSongsByArtistId",
    ];
    let list = all.map(|n| json!({ "name": n, "versions": [1] }));
    ("openSubsonicExtensions", json!(list))
}

/// One signed-in request.
struct Req {
    s: Subsonic,
    p: Params,
    owner: String,
    app: String,
    ip: IpAddr,
    headers: HeaderMap,
    head: bool,
}

/// A place in a list: from `offset`, at most `size`.
fn page<T>(all: Vec<T>, offset: usize, size: usize) -> Vec<T> {
    all.into_iter().skip(offset).take(size).collect()
}

/// Shuffles in place. Doesn't need to be unpredictable, only different.
fn shuffle<T>(all: &mut [T]) {
    let mut b = [0u8; 8];
    let _ = getrandom::fill(&mut b);
    let mut x = u64::from_le_bytes(b) | 1;
    for i in (1..all.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        all.swap(i, (x % (i as u64 + 1)) as usize);
    }
}

#[derive(Serialize, Deserialize)]
struct SavedQueue {
    songs: Vec<i64>,
    current: Option<i64>,
    position: i64,
    changed: String,
    by: String,
}

fn done() -> Answer {
    Ok(None)
}

impl Req {
    fn need(&self, name: &str) -> Result<&str, Fail> {
        self.p
            .get(name)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| Fail::missing(name))
    }

    async fn catalog(&self) -> Result<std::sync::Arc<Catalog>, Fail> {
        self.s.catalog().await.map_err(|e| {
            tracing::warn!("phone apps: couldn't read the library: {e}");
            Fail::generic("Murmur couldn't read its library.")
        })
    }

    /// Which app on which device, for what it was last shown.
    fn device(&self) -> String {
        format!("{} {}", self.app, self.ip)
    }

    async fn sound(&self, original: bool) -> Result<Response, Fail> {
        let id = self.need("id")?;
        let c = self.catalog().await?;
        let song = song_id(id)
            .and_then(|id| c.song(id))
            .ok_or_else(|| Fail::not_found("This song"))?;
        self.s
            .send_song(song, &self.p, &self.headers, self.head, original)
            .await
    }

    async fn cover(&self) -> Response {
        let id = match self.need("id") {
            Ok(id) => id,
            Err(f) => return respond(&self.p, Err(f)),
        };
        let c = match self.catalog().await {
            Ok(c) => c,
            Err(f) => return respond(&self.p, Err(f)),
        };
        let size = self
            .p
            .num("size")
            .filter(|n| *n > 0)
            .map(|n| n.clamp(16, 2000) as u32);
        match self.s.cover(&c, id, size).await {
            Some((mime, data)) => (
                [
                    (header::CONTENT_TYPE, mime),
                    (header::CACHE_CONTROL, "private, max-age=3600".into()),
                    // From a tag or a site: only ever a picture.
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
                ],
                data,
            )
                .into_response(),
            None => respond_status(&self.p, StatusCode::NOT_FOUND, Fail::not_found("A cover")),
        }
    }

    async fn answer(&self, name: &str) -> Answer {
        match name {
            "ping" => done(),
            "getLicense" => Ok(Some(("license", json!({ "valid": true })))),
            "getMusicFolders" => Ok(Some((
                "musicFolders",
                json!({ "musicFolder": [{ "id": FOLDER, "name": "Murmur" }] }),
            ))),
            "getUser" => match self.need("username")? {
                u if u.eq_ignore_ascii_case(&self.owner) => Ok(Some(("user", self.user()))),
                _ => Err(Fail::not_found("This user")),
            },
            "getUsers" => Ok(Some(("users", json!({ "user": [self.user()] })))),

            "getIndexes" => {
                let (c, m) = self.both().await?;
                Ok(Some((
                    "indexes",
                    json!({
                        "ignoredArticles": shape::ARTICLES,
                        "lastModified": unix_now() * 1000,
                        "index": shape::index(&c, &m),
                    }),
                )))
            }
            "getArtists" => {
                let (c, m) = self.both().await?;
                Ok(Some((
                    "artists",
                    json!({ "ignoredArticles": shape::ARTICLES, "index": shape::index(&c, &m) }),
                )))
            }
            "getMusicDirectory" => self.directory().await,
            "getArtist" => self.artist().await,
            "getAlbum" => {
                let (c, m) = self.both().await?;
                let a = c
                    .album(self.need("id")?)
                    .ok_or_else(|| Fail::not_found("This album"))?;
                let mut v = shape::album(&c, &m, a);
                v["song"] = self.songs(&c, &m, a.songs.iter().map(|&i| &c.songs[i]));
                Ok(Some(("album", v)))
            }
            "getSong" => {
                let (c, m) = self.both().await?;
                let s = song_id(self.need("id")?)
                    .and_then(|id| c.song(id))
                    .ok_or_else(|| Fail::not_found("This song"))?;
                Ok(Some(("song", shape::song(&c, &m, s))))
            }
            "getGenres" => {
                let c = self.catalog().await?;
                let all: Vec<Value> = c
                    .genres
                    .iter()
                    .map(|(g, (songs, albums))| {
                        json!({ "value": g, "songCount": songs, "albumCount": albums })
                    })
                    .collect();
                Ok(Some(("genres", json!({ "genre": all }))))
            }

            "getAlbumList" => Ok(Some((
                "albumList",
                json!({ "album": self.album_list(shape::album_folder).await? }),
            ))),
            "getAlbumList2" => Ok(Some((
                "albumList2",
                json!({ "album": self.album_list(shape::album).await? }),
            ))),
            "getRandomSongs" => {
                let (c, m) = self.both().await?;
                let year = |s: &Song| s.year().map(i64::from);
                let (from, to) = (self.p.num("fromYear"), self.p.num("toYear"));
                let mut all: Vec<&Song> = c
                    .songs
                    .iter()
                    .filter(|s| self.in_genre(&s.fact.genres))
                    .filter(|s| from.is_none_or(|f| year(s).is_some_and(|y| y >= f)))
                    .filter(|s| to.is_none_or(|t| year(s).is_some_and(|y| y <= t)))
                    .collect();
                shuffle(&mut all);
                all.truncate(self.p.count("size", 10, MAX_PAGE));
                Ok(Some((
                    "randomSongs",
                    json!({ "song": self.songs(&c, &m, all.into_iter()) }),
                )))
            }
            "getSongsByGenre" => {
                self.need("genre")?;
                let (c, m) = self.both().await?;
                let all = c.songs.iter().filter(|s| self.in_genre(&s.fact.genres));
                let some = page(
                    all.collect(),
                    self.p.count("offset", 0, usize::MAX),
                    self.p.count("count", 10, MAX_PAGE),
                );
                Ok(Some((
                    "songsByGenre",
                    json!({ "song": self.songs(&c, &m, some.into_iter()) }),
                )))
            }
            "getTopSongs" => {
                let (c, m) = self.both().await?;
                let id = match self.p.get("id").or(self.p.get("artistId")) {
                    Some(id) => id.to_string(),
                    None => catalog::artist_id(self.need("artist")?),
                };
                let mut all: Vec<&Song> = c
                    .artist(&id)
                    .map(|a| a.songs.iter().map(|&i| &c.songs[i]).collect())
                    .unwrap_or_default();
                all.retain(|s| m.plays.contains_key(&s.id));
                all.sort_by_key(|s| Reverse(m.plays.get(&s.id)));
                all.truncate(self.p.count("count", 50, MAX_PAGE));
                Ok(Some((
                    "topSongs",
                    json!({ "song": self.songs(&c, &m, all.into_iter()) }),
                )))
            }
            "getSimilarSongs" => Ok(Some(("similarSongs", self.similar().await?))),
            "getSimilarSongs2" => Ok(Some(("similarSongs2", self.similar().await?))),
            "getStarred" | "getStarred2" => self.starred(name == "getStarred").await,
            "getNowPlaying" => self.now_playing().await,

            "search" => self.search_old().await,
            "search2" => self.search(true).await,
            "search3" => self.search(false).await,

            "getPlaylists" => {
                let c = self.catalog().await?;
                let all: Vec<Value> = self
                    .s
                    .playlists(&c)
                    .await
                    .iter()
                    .map(|l| l.view(&c, &self.owner))
                    .collect();
                Ok(Some(("playlists", json!({ "playlist": all }))))
            }
            "getPlaylist" => {
                let id = self.playlist_id("id")?;
                self.show_playlist(id).await
            }
            "createPlaylist" => self.create_playlist().await,
            "updatePlaylist" => self.update_playlist().await,
            "deletePlaylist" => {
                let n = self.own_playlist("id")?;
                self.s
                    .ask("DELETE", &format!("/api/playlists/{n}"), None)
                    .await
                    .map_err(playlists::said)?;
                done()
            }

            "star" => self.star(true).await,
            "unstar" => self.star(false).await,
            "setRating" => self.rate().await,
            "scrobble" => self.scrobble().await,

            "getPlayQueue" => self.queue().await,
            "savePlayQueue" => self.save_queue().await,

            "getLyrics" => self.lyrics_by_name().await,
            "getLyricsBySongId" => self.lyrics().await,

            "getScanStatus" => self.scan().await,
            "startScan" => {
                // Without the library module there are no folders to look in,
                // and what's here is all there is.
                let _ = self.s.ask("POST", "/api/library/scan", None).await;
                self.scan().await
            }

            // Things Murmur doesn't have. Apps ask for them on their own, and
            // an empty answer keeps them from showing an error.
            "getArtistInfo" => Ok(Some(("artistInfo", json!({})))),
            "getArtistInfo2" => Ok(Some(("artistInfo2", json!({})))),
            "getAlbumInfo" | "getAlbumInfo2" => Ok(Some(("albumInfo", json!({})))),
            "getVideos" => Ok(Some(("videos", json!({ "video": [] })))),
            "getShares" => Ok(Some(("shares", json!({ "share": [] })))),
            "getBookmarks" => Ok(Some(("bookmarks", json!({ "bookmark": [] })))),
            "getPodcasts" => Ok(Some(("podcasts", json!({ "channel": [] })))),
            "getNewestPodcasts" => Ok(Some(("newestPodcasts", json!({ "episode": [] })))),
            "getInternetRadioStations" => Ok(Some((
                "internetRadioStations",
                json!({ "internetRadioStation": [] }),
            ))),
            _ => Err(Fail::generic(format!("Murmur doesn't do {name}"))),
        }
    }

    async fn both(&self) -> Result<(std::sync::Arc<Catalog>, std::sync::Arc<Marks>), Fail> {
        Ok((self.catalog().await?, self.s.marks().await))
    }

    fn songs<'a>(&self, c: &Catalog, m: &Marks, all: impl Iterator<Item = &'a Song>) -> Value {
        all.map(|s| shape::song(c, m, s)).collect()
    }

    fn user(&self) -> Value {
        json!({
            "username": self.owner,
            "scrobblingEnabled": true,
            "adminRole": false,
            "settingsRole": false,
            "downloadRole": true,
            "uploadRole": false,
            "playlistRole": true,
            "coverArtRole": false,
            "commentRole": true,
            "podcastRole": false,
            "streamRole": true,
            "jukeboxRole": false,
            "shareRole": false,
            "videoConversionRole": false,
            "folder": [FOLDER],
        })
    }

    /// The mix an app starts from a song, an album or an artist.
    async fn similar(&self) -> Result<Value, Fail> {
        let (c, m) = self.both().await?;
        let id = self.need("id")?;
        let from = if let Some(a) = c.album(id) {
            a.songs.clone()
        } else if let Some(a) = c.artist(id) {
            a.songs.clone()
        } else {
            song_id(id)
                .and_then(|id| c.song_at.get(&id))
                .map(|&i| vec![i])
                .ok_or_else(|| Fail::not_found("This song"))?
        };
        let count = self.p.count("count", 50, MAX_PAGE);
        let all = self.s.similar(&c, &m, &from, count).await;
        Ok(json!({ "song": self.songs(&c, &m, all.into_iter()) }))
    }

    /// Whether these match the `genre` asked for, if any.
    fn in_genre(&self, genres: &[String]) -> bool {
        self.p
            .get("genre")
            .filter(|g| !g.is_empty())
            .is_none_or(|g| genres.iter().any(|x| x.eq_ignore_ascii_case(g)))
    }

    // ---- Browsing ----

    async fn artist(&self) -> Answer {
        let (c, m) = self.both().await?;
        let a = c
            .artist(self.need("id")?)
            .ok_or_else(|| Fail::not_found("This artist"))?;
        let mut v = shape::artist(&m, a);
        v["album"] = a
            .albums
            .iter()
            .map(|&i| shape::album(&c, &m, &c.albums[i]))
            .collect();
        Ok(Some(("artist", v)))
    }

    /// The older way to browse: the library, artists and albums as folders.
    async fn directory(&self) -> Answer {
        let (c, m) = self.both().await?;
        let id = self.need("id")?;
        let v = if let Some(a) = c.album(id) {
            json!({
                "id": a.id,
                "parent": a.artist.id,
                "name": a.name,
                "playCount": shape::plays(&c, &m, &a.songs),
                "child": self.songs(&c, &m, a.songs.iter().map(|&i| &c.songs[i])),
            })
        } else if let Some(a) = c.artist(id) {
            let albums = a.albums.iter().map(|&i| &c.albums[i]);
            json!({
                "id": a.id,
                "parent": FOLDER.to_string(),
                "name": a.name,
                "child": albums.map(|x| shape::album_folder(&c, &m, x)).collect::<Vec<_>>(),
            })
        } else if id == FOLDER.to_string() {
            let artists = c.artists.iter().filter(|a| a.own > 0);
            json!({
                "id": id,
                "name": "Murmur",
                "child": artists
                    .map(|a| {
                        json!({
                            "id": a.id,
                            "parent": id,
                            "isDir": true,
                            "title": a.name,
                            "artist": a.name,
                            "coverArt": a.id,
                        })
                    })
                    .collect::<Vec<_>>(),
            })
        } else {
            return Err(Fail::not_found("This folder"));
        };
        Ok(Some(("directory", v)))
    }

    async fn album_list(
        &self,
        view: fn(&Catalog, &Marks, &Album) -> Value,
    ) -> Result<Vec<Value>, Fail> {
        let (c, m) = self.both().await?;
        let mut all: Vec<&Album> = c.albums.iter().collect();
        let year = |a: &Album| -> i64 {
            a.released
                .as_deref()
                .and_then(|r| r.get(..4)?.parse().ok())
                .unwrap_or(0)
        };
        match self.need("type")? {
            "random" => shuffle(&mut all),
            "newest" => all.sort_by(|a, b| b.added.cmp(&a.added)),
            "highest" => {
                // The mean of the album's rated songs, weighted by length, as
                // Murmur scores albums.
                let score = |a: &Album| {
                    let (mut sum, mut time) = (0.0, 0.0);
                    for s in a.songs.iter().map(|&i| &c.songs[i]) {
                        if let Some(r) = m.ratings.get(&s.id) {
                            let d = s.duration.filter(|d| *d > 0.0).unwrap_or(180.0);
                            sum += r * d;
                            time += d;
                        }
                    }
                    if time > 0.0 {
                        sum / time
                    } else {
                        0.0
                    }
                };
                all.retain(|a| score(a) > 0.0);
                all.sort_by(|a, b| score(b).total_cmp(&score(a)));
            }
            "frequent" => {
                all.retain(|a| shape::plays(&c, &m, &a.songs) > 0);
                all.sort_by_key(|a| Reverse(shape::plays(&c, &m, &a.songs)));
            }
            "recent" => {
                all.retain(|a| shape::last_played(&c, &m, &a.songs).is_some());
                all.sort_by_key(|a| Reverse(shape::last_played(&c, &m, &a.songs)));
            }
            "starred" => {
                all.retain(|a| m.stars.others.contains_key(&a.id));
                all.sort_by_key(|a| Reverse(m.stars.others.get(&a.id)));
            }
            "alphabeticalByName" => {}
            "alphabeticalByArtist" => {
                all.sort_by_cached_key(|a| (catalog::sort_name(&a.artist.name), year(a)))
            }
            "byYear" => {
                let num = |n| self.p.num(n).ok_or_else(|| Fail::missing(n));
                let (from, to) = (num("fromYear")?, num("toYear")?);
                let (low, high) = (from.min(to), from.max(to));
                all.retain(|a| a.released.is_some() && (low..=high).contains(&year(a)));
                all.sort_by(|a, b| a.released.cmp(&b.released));
                if from > to {
                    all.reverse();
                }
            }
            "byGenre" => {
                self.need("genre")?;
                all.retain(|a| self.in_genre(&a.genres));
            }
            other => return Err(Fail::generic(format!("Murmur has no \"{other}\" list"))),
        }
        let some = page(
            all,
            self.p.count("offset", 0, usize::MAX),
            self.p.count("size", 10, MAX_PAGE),
        );
        Ok(some.into_iter().map(|a| view(&c, &m, a)).collect())
    }

    async fn starred(&self, folders: bool) -> Answer {
        let (c, m) = self.both().await?;
        // Newest hearts first.
        let mut others: Vec<(&String, &String)> = m.stars.others.iter().collect();
        others.sort_by(|a, b| b.1.cmp(a.1));
        let mut songs: Vec<(&i64, &String)> = m.stars.songs.iter().collect();
        songs.sort_by(|a, b| b.1.cmp(a.1));
        let artists = others.iter().filter_map(|(id, _)| c.artist(id));
        let albums = others.iter().filter_map(|(id, _)| c.album(id));
        let view = if folders {
            shape::album_folder
        } else {
            shape::album
        };
        let v = json!({
            "artist": artists.map(|a| shape::artist(&m, a)).collect::<Vec<_>>(),
            "album": albums.map(|a| view(&c, &m, a)).collect::<Vec<_>>(),
            "song": self.songs(&c, &m, songs.iter().filter_map(|(id, _)| c.song(**id))),
        });
        Ok(Some((if folders { "starred" } else { "starred2" }, v)))
    }

    // ---- Search ----

    /// Songs, albums and artists that answer `query`, best first.
    fn found<'a>(
        &self,
        c: &'a Catalog,
        query: &str,
    ) -> (Vec<&'a catalog::Artist>, Vec<&'a Album>, Vec<&'a Song>) {
        let words = catalog::words(query);
        fn best<T>(all: impl Iterator<Item = (Option<u8>, T)>) -> Vec<T> {
            let mut v: Vec<(u8, T)> = all.filter_map(|(r, t)| Some((r?, t))).collect();
            v.sort_by_key(|(r, _)| *r);
            v.into_iter().map(|(_, t)| t).collect()
        }
        (
            // Without words this is the whole library, for apps that keep a
            // copy: guests are in it too, so every song's artist is known.
            best(
                c.artists
                    .iter()
                    .map(|a| (catalog::matches(&words, &a.name, ""), a)),
            ),
            best(c.albums.iter().map(|a| {
                let found = (words.is_empty() || shape::is_album(a))
                    .then(|| catalog::matches(&words, &a.name, &a.artist.name));
                (found.flatten(), a)
            })),
            best(c.songs.iter().map(|s| {
                let around = format!("{} {}", s.artist, s.album);
                (catalog::matches(&words, &s.title, &around), s)
            })),
        )
    }

    async fn search(&self, folders: bool) -> Answer {
        let (c, m) = self.both().await?;
        // Apps that copy the library ask for "" with the quotes.
        let query = self.p.get("query").unwrap_or("").trim_matches('"');
        let (artists, albums, songs) = self.found(&c, query);
        let cut = |kind: &str| {
            (
                self.p.count(&format!("{kind}Offset"), 0, usize::MAX),
                self.p.count(&format!("{kind}Count"), 20, MAX_SEARCH),
            )
        };
        let (a, al, so) = (cut("artist"), cut("album"), cut("song"));
        let view = if folders {
            shape::album_folder
        } else {
            shape::album
        };
        let v = json!({
            "artist": page(artists, a.0, a.1)
                .into_iter()
                .map(|x| shape::artist(&m, x))
                .collect::<Vec<_>>(),
            "album": page(albums, al.0, al.1)
                .into_iter()
                .map(|x| view(&c, &m, x))
                .collect::<Vec<_>>(),
            "song": self.songs(&c, &m, page(songs, so.0, so.1).into_iter()),
        });
        let name = if folders {
            "searchResult2"
        } else {
            "searchResult3"
        };
        Ok(Some((name, v)))
    }

    /// The first version's search: songs only.
    async fn search_old(&self) -> Answer {
        let (c, m) = self.both().await?;
        let words: Vec<&str> = ["any", "artist", "album", "title"]
            .iter()
            .filter_map(|n| self.p.get(n))
            .collect();
        let (_, _, songs) = self.found(&c, &words.join(" "));
        let total = songs.len();
        let offset = self.p.count("offset", 0, usize::MAX);
        let some = page(songs, offset, self.p.count("count", 20, MAX_PAGE));
        Ok(Some((
            "searchResult",
            json!({
                "offset": offset,
                "totalHits": total,
                "match": self.songs(&c, &m, some.into_iter()),
            }),
        )))
    }

    // ---- Playlists ----

    fn playlist_id(&self, param: &str) -> Result<Id, Fail> {
        playlists::parse(self.need(param)?).ok_or_else(|| Fail::not_found("This playlist"))
    }

    /// One that can be changed.
    fn own_playlist(&self, param: &str) -> Result<i64, Fail> {
        match self.playlist_id(param)? {
            Id::Own(n) => Ok(n),
            Id::Auto(_) => Err(Fail::not_allowed(
                "This playlist fills itself. Change its rules in Murmur.",
            )),
        }
    }

    async fn show_playlist(&self, id: Id) -> Answer {
        let (c, m) = self.both().await?;
        let l = self.s.playlist(&c, id).await?;
        if let Id::Own(n) = id {
            self.s.remember(&self.device(), n, l.songs.clone());
        }
        Ok(Some(("playlist", l.with_songs(&c, &m, &self.owner))))
    }

    /// The library songs these parameters name, each once.
    fn named_songs(&self, c: &Catalog, param: &str) -> Result<Vec<i64>, Fail> {
        let mut out: Vec<i64> = Vec::new();
        for id in self.p.all(param) {
            let n = song_id(id)
                .filter(|n| c.song(*n).is_some())
                .ok_or_else(|| Fail::not_found("One of these songs"))?;
            if !out.contains(&n) {
                out.push(n);
            }
        }
        Ok(out)
    }

    /// Makes a playlist, or with `playlistId` gives one a whole new list.
    async fn create_playlist(&self) -> Answer {
        let c = self.catalog().await?;
        let songs = self.named_songs(&c, "songId")?;
        let n = if self.p.get("playlistId").is_some_and(|v| !v.is_empty()) {
            let n = self.own_playlist("playlistId")?;
            // It has to be there before anything is changed.
            self.s.playlist(&c, Id::Own(n)).await?;
            if let Some(name) = self.p.get("name") {
                self.s.edit_playlist(n, Some(name), None).await?;
            }
            self.s.replace_songs(&c, n, &songs).await?;
            n
        } else {
            let n = self.s.new_playlist(self.need("name")?).await?;
            self.s.add_songs(n, &songs).await?;
            n
        };
        self.show_playlist(Id::Own(n)).await
    }

    async fn update_playlist(&self) -> Answer {
        let n = self.own_playlist("playlistId")?;
        let c = self.catalog().await?;
        let mut now = self.s.playlist(&c, Id::Own(n)).await?.songs;
        let add = self.named_songs(&c, "songIdToAdd")?;
        // Places are in the list the app has, which may be older than ours.
        let shown = self
            .s
            .remembered(&self.device(), n)
            .unwrap_or_else(|| now.clone());
        let mut out: HashSet<i64> = HashSet::new();
        for i in self.p.all("songIndexToRemove") {
            let song = i.trim().parse::<usize>().ok().and_then(|i| shown.get(i));
            out.insert(*song.ok_or_else(|| Fail::generic("There's no song at that place."))?);
        }
        let (name, comment) = (self.p.get("name"), self.p.get("comment"));
        if name.is_some() || comment.is_some() {
            self.s.edit_playlist(n, name, comment).await?;
        }
        self.s.take_out(n, &out).await?;
        self.s.add_songs(n, &add).await?;
        now = shown;
        now.retain(|t| !out.contains(t));
        now.extend(add.iter().filter(|t| !now.contains(t)).collect::<Vec<_>>());
        self.s.remember(&self.device(), n, now);
        done()
    }

    // ---- Hearts, ratings and plays ----

    async fn star(&self, on: bool) -> Answer {
        let c = self.catalog().await?;
        let mut items: Vec<Item> = Vec::new();
        for id in ["id", "albumId", "artistId"]
            .iter()
            .flat_map(|n| self.p.all(n))
        {
            // `id` can be a folder, which here is an album or artist.
            if c.album(id).is_some() || c.artist(id).is_some() {
                items.push(Item::Other(id.to_string()));
            } else if let Some(n) = song_id(id).filter(|n| c.song(*n).is_some()) {
                items.push(Item::Song(n));
            } else if on {
                return Err(Fail::not_found("This item"));
            } else {
                // Taking a heart off something that's gone.
                items.push(song_id(id).map_or_else(|| Item::Other(id.into()), Item::Song));
            }
        }
        if items.is_empty() {
            return Err(Fail::missing("id"));
        }
        let conn = self.s.inner.ctx.db.conn();
        for i in &items {
            store::star(&conn, i, on).map_err(|e| Fail::generic(e.to_string()))?;
        }
        done()
    }

    async fn rate(&self) -> Answer {
        let id = self.need("id")?;
        let stars = self
            .p
            .num("rating")
            .filter(|r| (0..=5).contains(r))
            .ok_or_else(|| Fail::missing("rating, from 0 to 5"))?;
        let (c, m) = self.both().await?;
        if c.album(id).is_some() || c.artist(id).is_some() {
            return Err(Fail::generic(
                "Murmur rates songs. An album's score comes from its songs.",
            ));
        }
        let n = song_id(id)
            .filter(|n| c.song(*n).is_some())
            .ok_or_else(|| Fail::not_found("This song"))?;
        // Murmur's ratings are finer: a 7.4 already shows as four stars, and
        // sending four back must not turn it into an 8.
        if m.ratings.get(&n).map(|r| shape::stars_of(*r)) == Some(stars) {
            return done();
        }
        let rating = (stars > 0).then_some(stars * 2);
        let b = json!({ "track_ids": [n], "rating": rating });
        self.s
            .ask("POST", "/api/ratings", Some(b))
            .await
            .map_err(playlists::said)?;
        done()
    }

    /// `submission=true` counts a play in Murmur's own log, which also passes
    /// it on to Last.fm and ListenBrainz when those are connected.
    async fn scrobble(&self) -> Answer {
        self.need("id")?;
        let c = self.catalog().await?;
        let songs: Vec<i64> = self
            .p
            .all("id")
            .into_iter()
            .map(|id| song_id(id).filter(|n| c.song(*n).is_some()))
            .collect::<Option<_>>()
            .ok_or_else(|| Fail::not_found("This song"))?;
        if self.p.flag("submission") == Some(false) {
            let mut playing = lock(&self.s.inner.playing);
            let device = self.device();
            playing.retain(|p| p.device != device);
            playing.push(NowPlaying {
                device,
                app: self.app.clone(),
                track_id: songs[0],
                since: Instant::now(),
            });
            return done();
        }
        let times = self.p.all("time");
        for (i, id) in songs.iter().enumerate() {
            // Milliseconds. An app that was offline sends old ones later.
            let now = unix_now();
            let started = times
                .get(i)
                .and_then(|t| t.trim().parse::<i64>().ok())
                .map(|ms| ms / 1000)
                .filter(|t| *t > 0 && *t <= now)
                .unwrap_or(now);
            let b = json!({ "track_id": id, "started": started });
            self.s
                .ask("POST", "/api/playback/plays/elsewhere", Some(b))
                .await
                .map_err(playlists::said)?;
        }
        done()
    }

    async fn now_playing(&self) -> Answer {
        let (c, m) = self.both().await?;
        let mut playing = lock(&self.s.inner.playing);
        // Apps say when a song starts, never when it stops.
        playing.retain(|p| {
            let length = c.song(p.track_id).and_then(|s| s.duration).unwrap_or(300.0);
            p.since.elapsed() < Duration::from_secs_f64(length.clamp(0.0, 36_000.0) + 60.0)
        });
        let entries: Vec<Value> = playing
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let mut v = shape::song(&c, &m, c.song(p.track_id)?);
                v["username"] = json!(self.owner);
                v["minutesAgo"] = json!(p.since.elapsed().as_secs() / 60);
                v["playerId"] = json!(i + 1);
                v["playerName"] = json!(p.app);
                Some(v)
            })
            .collect();
        Ok(Some(("nowPlaying", json!({ "entry": entries }))))
    }

    // ---- The queue an app saves, to go on from another device ----

    async fn queue(&self) -> Answer {
        let saved: Option<SavedQueue> = settings::get(&self.s.inner.ctx.db.conn(), KEY_QUEUE)
            .ok()
            .flatten();
        let Some(q) = saved else { return done() };
        let (c, m) = self.both().await?;
        let current = q.current.filter(|n| c.song(*n).is_some());
        let mut v = json!({
            "username": self.owner,
            "changed": q.changed,
            "changedBy": q.by,
            "position": if current.is_some() { q.position } else { 0 },
            "entry": self.songs(&c, &m, q.songs.iter().filter_map(|n| c.song(*n))),
        });
        if let Some(n) = current {
            v["current"] = json!(format!("tr-{n}"));
        }
        Ok(Some(("playQueue", v)))
    }

    async fn save_queue(&self) -> Answer {
        let songs: Vec<i64> = self.p.all("id").into_iter().filter_map(song_id).collect();
        let conn = self.s.inner.ctx.db.conn();
        if songs.is_empty() {
            settings::set(&conn, KEY_QUEUE, &Value::Null)
                .map_err(|e| Fail::generic(e.to_string()))?;
            return done();
        }
        let q = SavedQueue {
            current: self.p.get("current").and_then(song_id),
            position: self.p.num("position").unwrap_or(0).max(0),
            changed: murmur_core::matching::iso(unix_now()),
            by: self.app.clone(),
            songs,
        };
        settings::set(&conn, KEY_QUEUE, &q).map_err(|e| Fail::generic(e.to_string()))?;
        done()
    }

    // ---- Lyrics ----

    async fn words_of(&self, id: i64) -> Value {
        // None is an answer too: the lyrics module may be off or find none.
        self.s
            .ask("GET", &format!("/api/lyrics/song?track_id={id}"), None)
            .await
            .map(|mut v| v["lyrics"].take())
            .unwrap_or_default()
    }

    async fn lyrics(&self) -> Answer {
        let c = self.catalog().await?;
        let s = song_id(self.need("id")?)
            .and_then(|n| c.song(n))
            .ok_or_else(|| Fail::not_found("This song"))?;
        let l = self.words_of(s.id).await;
        let mut out: Vec<Value> = Vec::new();
        let timed = l["synced"].as_array().filter(|a| !a.is_empty());
        if let Some(lines) = timed {
            let lines: Vec<Value> = lines
                .iter()
                .map(|x| {
                    let ms = (x["time"].as_f64().unwrap_or(0.0) * 1000.0).round() as i64;
                    json!({ "start": ms, "value": x["text"].as_str().unwrap_or("") })
                })
                .collect();
            out.push(json!({ "synced": true, "offset": 0, "line": lines }));
        }
        let plain = l["plain"].as_str().filter(|t| !t.trim().is_empty());
        if let Some(text) = plain {
            let lines: Vec<Value> = text.lines().map(|x| json!({ "value": x })).collect();
            out.push(json!({ "synced": false, "line": lines }));
        }
        for v in &mut out {
            v["lang"] = json!("und");
            v["displayArtist"] = json!(s.artist);
            v["displayTitle"] = json!(s.title);
        }
        Ok(Some(("lyricsList", json!({ "structuredLyrics": out }))))
    }

    /// The older way to ask, by name.
    async fn lyrics_by_name(&self) -> Answer {
        let c = self.catalog().await?;
        let title = self.p.get("title").unwrap_or("");
        let artist = self.p.get("artist").unwrap_or("");
        let found = c.songs.iter().find(|s| {
            catalog::matches(&catalog::words(title), &s.title, "") == Some(0)
                && (artist.is_empty()
                    || catalog::matches(&catalog::words(artist), &s.artist, "").is_some())
        });
        let Some(s) = found.filter(|_| !title.is_empty()) else {
            return Ok(Some(("lyrics", json!({ "value": "" }))));
        };
        let l = self.words_of(s.id).await;
        let text = match (l["plain"].as_str(), l["synced"].as_array()) {
            (Some(p), _) if !p.trim().is_empty() => p.to_string(),
            (_, Some(lines)) => lines
                .iter()
                .filter_map(|x| x["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        };
        Ok(Some((
            "lyrics",
            json!({ "artist": s.artist, "title": s.title, "value": text }),
        )))
    }

    async fn scan(&self) -> Answer {
        let c = self.catalog().await?;
        let scanning = self
            .s
            .ask("GET", "/api/library", None)
            .await
            .is_ok_and(|v| v["scanning"].as_bool() == Some(true));
        Ok(Some((
            "scanStatus",
            json!({
                "scanning": scanning || self.s.inner.reading.load(Ordering::SeqCst),
                "count": c.songs.len(),
            }),
        )))
    }
}
