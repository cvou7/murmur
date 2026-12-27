//! The artists module against a stand-in for MusicBrainz.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{Request, StatusCode};
use axum::response::{IntoResponse, Response};
use murmur_core::tracks::{insert_or_get, NewTrack};
use murmur_core::{Database, Module};
use serde_json::{json, Value};
use tower::ServiceExt;

const ALYX: &str = "11111111-1111-1111-1111-111111111111";
const TRUSTT: &str = "22222222-2222-2222-2222-222222222222";
const SIDE: &str = "33333333-3333-3333-3333-333333333333";
const OTUKA1: &str = "44444444-4444-4444-4444-444444444444";
const OTUKA2: &str = "55555555-5555-5555-5555-555555555555";
const OWN: &str = "66666666-6666-6666-6666-666666666666";
const THIRD: &str = "77777777-7777-7777-7777-777777777777";
const TWICE: &str = "88888888-8888-8888-8888-888888888888";
const YT: &str = "UCaaaaaaaaaaaaaaaaaaaaaa";

#[derive(Clone, Default)]
struct Fake {
    calls: Arc<Mutex<Vec<String>>>,
    down: Arc<Mutex<bool>>,
    discogs_down: Arc<Mutex<bool>>,
    sites_down: Arc<Mutex<bool>>,
}

fn artist_json(id: &str) -> Option<Value> {
    Some(match id {
        ALYX => json!({
            "id": ALYX, "name": "alyx trick",
            "genres": [{"name": "digicore", "count": 3}, {"name": "rage", "count": 1}],
            "aliases": [{"name": "trustt", "type": "Artist name", "ended": true}],
            "relations": [
                {"type": "artist rename", "target-type": "artist", "direction": "backward", "artist": {"id": TRUSTT, "name": "trustt"}},
                {"type": "is person", "target-type": "artist", "direction": "forward", "artist": {"id": SIDE, "name": "side act"}},
                {"type": "soundcloud", "target-type": "url", "url": {"resource": "https://soundcloud.com/alyxtrick"}},
                {"type": "streaming", "target-type": "url", "url": {"resource": format!("https://music.youtube.com/channel/{YT}")}},
                {"type": "bandcamp", "target-type": "url", "url": {"resource": "https://alyx.bandcamp.com/"}}
            ]
        }),
        TRUSTT => json!({
            "id": TRUSTT, "name": "trustt",
            "relations": [{"type": "artist rename", "target-type": "artist", "direction": "forward", "artist": {"id": ALYX, "name": "alyx trick"}}]
        }),
        // Every address it had on a site, none marked as ended: a deleted
        // Tidal profile, and an old name's Apple Music one.
        TWICE => json!({
            "id": TWICE, "name": "Lucy",
            "aliases": [{"name": "rushi", "type": "Artist name", "ended": true}],
            "relations": ([
                "https://tidal.com/artist/46",
                "https://tidal.com/artist/47",
                "https://listen.tidal.com/artist/lucy/46",
                "https://music.apple.com/us/artist/15",
                "https://music.apple.com/us/artist/17",
                "https://www.deezer.com/artist/25",
                "https://www.instagram.com/a/",
                "https://www.instagram.com/b/"
            ].map(|u| json!({"type": "streaming", "target-type": "url", "ended": false, "url": {"resource": u}})))
        }),
        // The hub: its other names are names of alyx trick's person too.
        SIDE => json!({
            "id": SIDE, "name": "side act",
            "relations": [
                {"type": "is person", "target-type": "artist", "direction": "backward", "artist": {"id": ALYX, "name": "alyx trick"}},
                {"type": "is person", "target-type": "artist", "direction": "backward", "artist": {"id": THIRD, "name": "third act"}}
            ]
        }),
        OWN => {
            json!({"id": OWN, "name": "Otuka", "disambiguation": "shoegaze", "genres": [{"name": "shoegaze", "count": 2}], "relations": [
                {"type": "discogs", "target-type": "url", "url": {"resource": "https://www.discogs.com/artist/500"}},
                {"type": "social network", "target-type": "url", "ended": true, "url": {"resource": "https://twitter.com/oldotuka/"}}
            ]})
        }
        _ => return None,
    })
}

/// Discogs artists, by ID.
fn discogs_json(id: &str) -> Option<Value> {
    Some(match id {
        // MusicBrainz links this one for OWN.
        "500" => json!({
            "id": 500, "name": "Otuka (2)", "realname": "Jane Doe", "namevariations": ["O.T.K."],
            "urls": [
                "http://otuka.bandcamp.com/",
                "https://twitter.com/oldotuka",
                "https://www.instagram.com/member1", "https://www.instagram.com/member2",
                "https://soundcloud.com/otukaa",
                "https://some-blog.example/otuka"
            ],
            "aliases": [{"id": 501, "name": "Haze Act"}, {"id": 502, "name": "Ghost"}]
        }),
        "501" => {
            json!({"id": 501, "name": "Haze Act", "urls": ["https://hazeact.bandcamp.com"], "aliases": [{"id": 500, "name": "Otuka (2)"}]})
        }
        // One MusicBrainz has full data for.
        "600" => json!({
            "id": 600, "name": "Alyx Trick",
            "urls": ["https://other.bandcamp.com", "https://www.tiktok.com/@alyx", "https://soundcloud.com/someoneelse"],
            "aliases": [{"id": 601, "name": "Not From MusicBrainz"}]
        }),
        _ => return None,
    })
}

async fn handler(
    State(f): State<Fake>,
    Path(path): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    f.calls.lock().unwrap().push(format!(
        "{path} {}",
        q.get("query")
            .or(q.get("resource"))
            .or(q.get("url"))
            .cloned()
            .unwrap_or_default()
    ));
    if *f.down.lock().unwrap() {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let rel = |id: &str| json!({"relations": [{"type": "x", "target-type": "artist", "artist": {"id": id, "name": "x"}}]});
    let v = match path.as_str() {
        "soundcloud/oembed" => {
            let who = |name: &str, slug: &str| json!({"author_name": name, "author_url": format!("https://soundcloud.com/{slug}")});
            match q["url"].as_str() {
                "https://soundcloud.com/catphonk/ohh" => who("depth", "catphonk"),
                "https://soundcloud.com/somelabel/tune" => who("Some Label", "somelabel"),
                _ => return StatusCode::NOT_FOUND.into_response(),
            }
        }
        "url" => match q["resource"].as_str() {
            "https://soundcloud.com/alyxtrick" => rel(ALYX),
            "https://www.discogs.com/artist/600" => rel(ALYX),
            "https://soundcloud.com/twoartists" => json!({"relations": [
                {"artist": {"id": ALYX, "name": "a"}}, {"artist": {"id": SIDE, "name": "b"}}
            ]}),
            _ => return StatusCode::NOT_FOUND.into_response(),
        },
        "artist" => {
            let query = &q["query"];
            let artists = if query.contains("\"trustt\"") {
                json!([{"id": TRUSTT, "name": "trustt"}, {"id": ALYX, "name": "alyx trick", "aliases": [{"name": "trustt"}]}])
            } else if query.contains("\"alyx trick\"") {
                json!([{"id": ALYX, "name": "alyx trick"}])
            } else if query.contains("+diego") {
                json!([{"id": OWN, "name": "diegointhedark", "disambiguation": "rapper", "type": "Person", "country": "US"}])
            } else if query.contains("\"Otuka\"") {
                json!([{"id": OTUKA1, "name": "Otuka"}, {"id": OTUKA2, "name": "OTUKA"}])
            } else {
                json!([])
            };
            json!({ "artists": artists })
        }
        "recording" => {
            // Each artist's recordings, by title.
            let query = &q["query"];
            let mut recs = Vec::new();
            for (id, title) in [(ALYX, "song one"), (ALYX, "old song")] {
                if query.contains(&format!("arid:{id}")) && query.contains(&format!("\"{title}\""))
                {
                    recs.push(json!({"title": title, "artist-credit": [{"name": "x", "artist": {"id": id}}]}));
                }
            }
            json!({ "recordings": recs })
        }
        p if p.starts_with("discogs/artists/") => {
            if *f.discogs_down.lock().unwrap() {
                return StatusCode::TOO_MANY_REQUESTS.into_response();
            }
            match discogs_json(&p["discogs/artists/".len()..]) {
                Some(v) => v,
                None => return StatusCode::NOT_FOUND.into_response(),
            }
        }
        p if ["tidal/", "deezer/", "apple/"]
            .iter()
            .any(|s| p.starts_with(s)) =>
        {
            if *f.sites_down.lock().unwrap() {
                return StatusCode::FORBIDDEN.into_response();
            }
            match (p, q.get("id").map(String::as_str)) {
                ("tidal/artist/46", _) => {
                    return r#"<meta property="og:title" content="Lucy"/>"#.into_response()
                }
                ("deezer/artist/25", _) => json!({"error": {"code": 800}}),
                ("apple/us/lookup", Some("15")) => {
                    json!({"resultCount": 1, "results": [{"artistName": "rushi"}]})
                }
                ("apple/us/lookup", Some("17")) => {
                    json!({"resultCount": 1, "results": [{"artistName": "Lucy"}]})
                }
                _ => return StatusCode::NOT_FOUND.into_response(),
            }
        }
        p => match p.strip_prefix("artist/").and_then(artist_json) {
            Some(v) => v,
            None => return StatusCode::NOT_FOUND.into_response(),
        },
    };
    axum::Json(v).into_response()
}

struct Setup {
    router: axum::Router,
    db: Arc<Database>,
    fake: Fake,
}

async fn setup() -> Setup {
    let fake = Fake::default();
    let app = axum::Router::new()
        .route("/{*path}", axum::routing::get(handler))
        .with_state(fake.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let db = Arc::new(Database::open_in_memory().unwrap());
    let m = murmur_artists::Artists::start_with(
        db.clone(),
        &format!("http://{addr}/"),
        &format!("http://{addr}/discogs/"),
    )
    .unwrap()
    .with_sites(&format!("http://{addr}/"));
    let router = axum::Router::new().nest("/api/artists", m.router());
    {
        let c = db.conn();
        let add = |title: &str, artist: &str, album: Option<&str>, raw: Option<Value>| {
            insert_or_get(
                &c,
                &NewTrack {
                    source: "file".into(),
                    source_id: Some(format!("{title}-{artist}")),
                    title: title.into(),
                    artist: Some(artist.into()),
                    album: album.map(str::to_string),
                    raw_metadata: raw.map(|r| r.to_string()),
                    ..Default::default()
                },
            )
            .unwrap();
        };
        add("song one", "alyx trick", Some("First Album"), None);
        add("song two", "alyx trick; Otuka", Some("First Album"), None);
        add("old song", "trustt", Some("old song"), None);
        add("Thing", "Otuka", None, None);
        add("song three", "alyx trick", Some("First Album"), None);
        add(
            "Haunt",
            "Ghost",
            None,
            Some(
                json!({"extractor_key": "Soundcloud", "uploader_url": "https://soundcloud.com/ghostprofile", "uploader": "Ghost"}),
            ),
        );
        add(
            "Repost",
            "Someone",
            None,
            Some(
                json!({"extractor_key": "Soundcloud", "uploader_url": "https://soundcloud.com/alabel", "uploader": "A Label"}),
            ),
        );
    }
    Setup { router, db, fake }
}

async fn call(
    r: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let b = Request::builder().method(method).uri(uri);
    let req = match body {
        Some(v) => b
            .header("content-type", "application/json")
            .body(Body::from(v.to_string())),
        None => b.body(Body::empty()),
    }
    .unwrap();
    let res = r.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn calls(f: &Fake) -> usize {
    f.calls.lock().unwrap().len()
}

#[tokio::test]
async fn a_library_name_confirmed_by_a_recording() {
    let s = setup().await;
    let (st, v) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=alyx%20trick",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["state"], "found");
    assert_eq!(v["mbid"], ALYX);
    assert_eq!(v["name"], "alyx trick");
    assert_eq!(v["genres"], json!(["digicore", "rage"]));
    assert_eq!(v["sources"]["local"], "alyx trick");
    assert_eq!(v["sources"]["soundcloud"], "alyxtrick");
    assert_eq!(v["sources"]["youtube"], YT);
    // The old name's songs fold in (confirmed by its own recording).
    assert_eq!(v["local_names"], json!(["alyx trick", "trustt"]));
    assert_eq!(v["formerly"], json!(["trustt"]));
    assert_eq!(v["credited_as"], json!([]));
    assert_eq!(
        v["aka"],
        json!([
            {"name": "side act", "site": "musicbrainz", "id": SIDE, "own": null, "library_names": []},
            {"name": "third act", "site": "musicbrainz", "id": THIRD, "own": null, "library_names": []}
        ])
    );
    let labels: Vec<&str> = v["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["Bandcamp", "MusicBrainz"]);

    // Remembered: no more requests the second time.
    let before = calls(&s.fake);
    let (_, again) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=Alyx%20Trick",
        None,
    )
    .await;
    assert_eq!(again, v);
    assert_eq!(calls(&s.fake), before);

    // Look up again asks once more.
    call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=alyx%20trick&refresh=1",
        None,
    )
    .await;
    assert!(calls(&s.fake) > before);
}

#[tokio::test]
async fn an_old_name_opens_the_current_artist() {
    let s = setup().await;
    let (_, v) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=trustt",
        None,
    )
    .await;
    assert_eq!(v["state"], "found");
    assert_eq!(v["name"], "alyx trick");
    assert_eq!(v["formerly"], json!(["trustt"]));
    assert_eq!(v["local_names"], json!(["trustt", "alyx trick"]));
}

#[tokio::test]
async fn a_name_shared_by_several_artists_stays_unknown() {
    let s = setup().await;
    let (_, v) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=Otuka",
        None,
    )
    .await;
    assert_eq!(v["state"], "none");
    assert_eq!(v["mbid"], Value::Null);
    assert_eq!(v["name"], "Otuka");
    assert_eq!(
        v["sources"],
        json!({"local": "Otuka", "youtube": null, "soundcloud": null})
    );
    assert_eq!(v["links"], json!([]));
    assert_eq!(v["genres"], json!([]));

    // The user says which one it is.
    let (st, l) = call(
        &s.router,
        "POST",
        "/api/artists/links",
        Some(json!({"site": "local", "id": "Otuka", "url": format!("https://musicbrainz.org/artist/{OWN}?tab=x")})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{l}");
    let (_, v) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=otuka",
        None,
    )
    .await;
    assert_eq!(v["state"], "found");
    assert_eq!(v["disambiguation"], "shoegaze");
    assert_eq!(v["genres"], json!(["shoegaze"]));
    let own: Vec<&Value> = v["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["own"].is_number())
        .collect();
    assert_eq!(own.len(), 1);
    assert_eq!(
        own[0]["url"],
        format!("https://musicbrainz.org/artist/{OWN}")
    );

    // Removing it goes back to unknown.
    let id = l["id"].as_i64().unwrap();
    let (st, _) = call(
        &s.router,
        "DELETE",
        &format!("/api/artists/links/{id}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let (_, v) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=Otuka",
        None,
    )
    .await;
    assert_eq!(v["mbid"], Value::Null);
}

#[tokio::test]
async fn own_downloads_tie_a_name_to_its_account() {
    let s = setup().await;
    let (_, v) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=Ghost",
        None,
    )
    .await;
    assert_eq!(v["state"], "none");
    assert_eq!(v["sources"]["soundcloud"], "ghostprofile");
    // And the other way round.
    let (_, v) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=soundcloud&id=ghostprofile&name=Ghost",
        None,
    )
    .await;
    assert_eq!(v["sources"]["local"], "Ghost");
    assert_eq!(v["name"], "Ghost");
    // A repost from a label's account ties nothing.
    let (_, v) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=soundcloud&id=alabel&name=A%20Label",
        None,
    )
    .await;
    assert_eq!(v["sources"]["local"], Value::Null);
}

#[tokio::test]
async fn a_site_page_found_by_its_link() {
    let s = setup().await;
    let (_, v) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=soundcloud&id=alyxtrick&name=alyx",
        None,
    )
    .await;
    assert_eq!(v["state"], "found");
    assert_eq!(v["name"], "alyx trick");
    assert_eq!(v["sources"]["local"], "alyx trick");
    assert_eq!(v["sources"]["soundcloud"], "alyxtrick");
    assert_eq!(v["sources"]["youtube"], YT);
    // A link MusicBrainz ties to two artists says nothing.
    let (_, v) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=soundcloud&id=twoartists",
        None,
    )
    .await;
    assert_eq!(v["state"], "none");
    // So does a page MusicBrainz doesn't know.
    let (_, v) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=youtube&id=UCbbbbbbbbbbbbbbbbbbbbbb&name=Nobody",
        None,
    )
    .await;
    assert_eq!(v["state"], "none");
    assert_eq!(v["name"], "Nobody");
    assert_eq!(
        v["sources"],
        json!({"local": null, "youtube": "UCbbbbbbbbbbbbbbbbbbbbbb", "soundcloud": null})
    );
}

#[tokio::test]
async fn an_also_known_as_page() {
    let s = setup().await;
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/artists/identity?site=musicbrainz&id={TRUSTT}"),
        None,
    )
    .await;
    // Renamed: shows the current artist.
    assert_eq!(v["name"], "alyx trick");
    assert_eq!(v["sources"]["local"], "alyx trick");
}

#[tokio::test]
async fn musicbrainz_down_leaves_the_rest() {
    let s = setup().await;
    *s.fake.down.lock().unwrap() = true;
    let (st, v) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=Ghost",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["state"], "unreachable");
    assert_eq!(v["sources"]["soundcloud"], "ghostprofile");
    // Not remembered: asked again once it's back.
    *s.fake.down.lock().unwrap() = false;
    let (_, v) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=Ghost",
        None,
    )
    .await;
    assert_eq!(v["state"], "none");
}

#[tokio::test]
async fn a_guest_didnt_release_the_song() {
    let s = setup().await;
    let add = |n: &str, title: &str, artist: &str, album: Option<&str>| {
        insert_or_get(
            &s.db.conn(),
            &NewTrack {
                source: "youtube".into(),
                source_id: Some(n.into()),
                title: title.into(),
                artist: Some(artist.into()),
                album: album.map(str::to_string),
                ..Default::default()
            },
        )
        .unwrap();
    };
    let feat = "baby u chosen (feat lucy bedroque)";
    // A single whose album is itself: its only song has the guest on it.
    add(
        "g1",
        feat,
        "one2nine3, Lucy Bedroque",
        Some("baby u chosen"),
    );
    // The same with no album, and with nothing but the order to go by.
    add(
        "g2",
        "loose one (ft. Lucy Bedroque)",
        "one2nine3, Lucy Bedroque",
        None,
    );
    add(
        "g3",
        "novacaine",
        "9lives, Lucy Bedroque",
        Some("novacaine"),
    );
    // A guest on every library song of someone's album.
    add("g4", "a", "9lives feat. Lucy Bedroque", Some("Guests"));
    add("g5", "b (feat. Lucy Bedroque)", "9lives", Some("Guests"));
    add(
        "g6",
        "c (feat. Lucy Bedroque)",
        "9lives, Lucy Bedroque",
        Some("Guests"),
    );
    // Theirs: alone, together with someone, and a joint album.
    add("o1", "own song", "Lucy Bedroque", Some("own song"));
    add("o2", "both", "9lives & Lucy Bedroque", Some("both"));
    add("o3", "both loose", "9lives x Lucy Bedroque", None);
    add("o4", "j1", "9lives, Lucy Bedroque", Some("Joint"));
    add("o5", "j2", "9lives, Lucy Bedroque", Some("Joint"));

    let page = |name: &'static str| {
        let r = s.router.clone();
        async move {
            let (st, v) = call(
                &r,
                "POST",
                "/api/artists/local",
                Some(json!({"names": [name]})),
            )
            .await;
            assert_eq!(st, StatusCode::OK, "{v}");
            let titles = |k: &str| -> Vec<String> {
                v[k].as_array()
                    .unwrap()
                    .iter()
                    .map(|a| a["title"].as_str().unwrap().to_string())
                    .collect()
            };
            (titles("albums"), titles("appears_on"))
        }
    };
    let (own, on) = page("Lucy Bedroque").await;
    assert_eq!(own, ["both", "both loose", "Joint", "own song"]);
    assert_eq!(
        on,
        [
            "baby u chosen",
            "Guests",
            "loose one (ft. Lucy Bedroque)",
            "novacaine"
        ]
    );
    let (own, on) = page("one2nine3").await;
    assert_eq!(own, ["baby u chosen", "loose one (ft. Lucy Bedroque)"]);
    assert!(on.is_empty());
}

#[tokio::test]
async fn local_pages_and_credits() {
    let s = setup().await;
    let (st, v) = call(
        &s.router,
        "POST",
        "/api/artists/local",
        Some(json!({"names": ["alyx trick", "trustt"]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["name"], "alyx trick");
    let titles: Vec<&str> = v["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["old song", "song one", "song three", "song two"]);
    // "old song" is on a release of its own name: it's listed too, and
    // nothing says what type either release is until a site does.
    let albums = v["albums"].as_array().unwrap();
    assert_eq!(albums.len(), 2);
    assert_eq!(albums[0]["title"], "First Album");
    assert_eq!(albums[0]["tracks"].as_array().unwrap().len(), 3);
    assert_eq!(albums[0]["kind"], Value::Null);
    assert_eq!(albums[1]["title"], "old song");
    assert_eq!(albums[1]["kind"], Value::Null);

    // The site says "old song" is a single.
    {
        let c = s.db.conn();
        let id: i64 = c
            .query_row("SELECT id FROM tracks WHERE title = 'old song'", [], |r| {
                r.get(0)
            })
            .unwrap();
        murmur_core::tracks::set_release(
            &c,
            id,
            Some(&murmur_core::tracks::FoundRelease {
                site: "youtube".into(),
                release_id: "MPREb_abcdefghijk".into(),
                title: "old song".into(),
                kind: Some("single".into()),
            }),
        )
        .unwrap();
    }
    let (_, v) = call(
        &s.router,
        "POST",
        "/api/artists/local",
        Some(json!({"names": ["alyx trick", "trustt"]})),
    )
    .await;
    assert_eq!(v["albums"][1]["kind"], "single");
    assert_eq!(v["albums"][0]["kind"], Value::Null);

    // A SoundCloud upload on no album stands on its own as a single, while
    // the song itself keeps no album.
    insert_or_get(
        &s.db.conn(),
        &NewTrack {
            source: "soundcloud".into(),
            source_id: Some("123".into()),
            source_url: Some("https://soundcloud.com/alyxtrick/closer".into()),
            title: "Closer Closer".into(),
            artist: Some("alyx trick".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let (_, v) = call(
        &s.router,
        "POST",
        "/api/artists/local",
        Some(json!({"names": ["alyx trick", "trustt"]})),
    )
    .await;
    let loose: Vec<&Value> = v["albums"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["loose"] == true)
        .collect();
    assert_eq!(loose.len(), 1, "{v}");
    assert_eq!(loose[0]["title"], "Closer Closer");
    assert_eq!(loose[0]["kind"], "single");
    let t = v["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["title"] == "Closer Closer")
        .unwrap();
    assert_eq!(t["album"], Value::Null);

    let (_, c) = call(&s.router, "GET", "/api/artists/credits", None).await;
    let two = c["credits"]
        .as_object()
        .unwrap()
        .values()
        .find(|v| v.as_array().unwrap().len() == 2)
        .unwrap()
        .clone();
    assert_eq!(two, json!(["alyx trick", "Otuka"]));

    let (st, _) = call(
        &s.router,
        "POST",
        "/api/artists/local",
        Some(json!({"names": []})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = call(
        &s.router,
        "POST",
        "/api/artists/links",
        Some(json!({"site": "local", "id": "x", "url": "javascript:alert(1)"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    // Otuka is on one song of alyx trick's album: it "appears on" it.
    let (_, o) = call(
        &s.router,
        "POST",
        "/api/artists/local",
        Some(json!({"names": ["Otuka"]})),
    )
    .await;
    assert_eq!(o["albums"], json!([]));
    assert_eq!(o["appears_on"][0]["title"], "First Album");
    let _ = &s.db;
}

#[tokio::test]
async fn hand_added_other_names_link_both_ways() {
    let s = setup().await;
    let (st, v) = call(
        &s.router,
        "POST",
        "/api/artists/aliases",
        Some(json!({"site": "local", "id": "Otuka", "name": "Otuka", "other": "ghost"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    assert_eq!(v["name"], "Ghost");
    let id = v["id"].as_i64().unwrap();

    let (_, o) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=Otuka",
        None,
    )
    .await;
    assert_eq!(
        o["aka"],
        json!([{"name": "Ghost", "site": "local", "id": "Ghost", "own": id, "library_names": ["Ghost"]}])
    );
    let (_, g) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=Ghost",
        None,
    )
    .await;
    assert_eq!(g["aka"][0]["name"], "Otuka");
    assert_eq!(g["aka"][0]["site"], "local");

    // A SoundCloud account, named by its address unless a name is given.
    let (st, v) = call(
        &s.router,
        "POST",
        "/api/artists/aliases",
        Some(json!({"site": "local", "id": "Otuka", "name": "Otuka", "other": "https://soundcloud.com/syxxru/"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    assert_eq!(v["name"], "syxxru");
    let (_, o) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=Otuka",
        None,
    )
    .await;
    assert_eq!(o["aka"][1]["site"], "soundcloud");
    assert_eq!(o["aka"][1]["id"], "syxxru");
    let (_, sc) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=soundcloud&id=syxxru&name=syxxru",
        None,
    )
    .await;
    assert_eq!(sc["aka"][0]["name"], "Otuka");

    for bad in ["nobody here", "https://example.com/x", "Otuka"] {
        let (st, _) = call(
            &s.router,
            "POST",
            "/api/artists/aliases",
            Some(json!({"site": "local", "id": "Otuka", "name": "Otuka", "other": bad})),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{bad}");
    }

    let (st, _) = call(
        &s.router,
        "DELETE",
        &format!("/api/artists/aliases/{id}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let (_, g) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=Ghost",
        None,
    )
    .await;
    assert_eq!(g["aka"], json!([]));
    let (st, _) = call(
        &s.router,
        "DELETE",
        &format!("/api/artists/aliases/{id}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_site_credit_on_a_saved_song_ties_the_name() {
    let s = setup().await;
    let id = |title: &str| -> i64 {
        s.db.conn()
            .query_row("SELECT id FROM tracks WHERE title = ?1", [title], |r| {
                r.get(0)
            })
            .unwrap()
    };
    const CH: &str = "UCbbbbbbbbbbbbbbbbbbbbbb";
    let (st, v) = call(
        &s.router,
        "POST",
        "/api/artists/site-credits",
        Some(json!({"track_id": id("Thing"), "credits": [{"name": "Otuka", "site": "youtube", "id": CH}]})),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT, "{v}");
    // A credit for a name the song isn't credited to in the library proves nothing.
    let (st, _) = call(
        &s.router,
        "POST",
        "/api/artists/site-credits",
        Some(json!({"track_id": id("Repost"), "credits": [{"name": "Ghost", "site": "soundcloud", "id": "notghost"}]})),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    let (_, o) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=Otuka",
        None,
    )
    .await;
    assert_eq!(o["sources"]["youtube"], CH);
    let (_, g) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=Ghost",
        None,
    )
    .await;
    assert_eq!(g["sources"]["soundcloud"], "ghostprofile");

    for bad in [
        json!({"track_id": 99999, "credits": []}),
        json!({"track_id": id("Thing"), "credits": [{"name": "x", "site": "local", "id": "x"}]}),
    ] {
        let (st, _) = call(&s.router, "POST", "/api/artists/site-credits", Some(bad)).await;
        assert!(st.is_client_error());
    }
}

#[tokio::test]
async fn a_quick_look_asks_no_site_and_says_it_is_partial() {
    let s = setup().await;
    let before = calls(&s.fake);
    let (st, quick) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=alyx%20trick&quick=1",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{quick}");
    assert_eq!(calls(&s.fake), before, "quick mode must not ask any site");
    assert_eq!(quick["partial"], true);
    assert_eq!(quick["sources"]["local"], "alyx trick");

    let (_, full) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=alyx%20trick",
        None,
    )
    .await;
    assert_eq!(full["partial"], false);
    assert_eq!(full["sources"]["soundcloud"], "alyxtrick");

    // Once known, a quick look gives the whole answer without asking again.
    let after = calls(&s.fake);
    let (_, again) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=local&id=alyx%20trick&quick=1",
        None,
    )
    .await;
    assert_eq!(calls(&s.fake), after);
    assert_eq!(again["partial"], false);
    assert_eq!(again["sources"]["soundcloud"], "alyxtrick");
}

const YT_B: &str = "UCbbbbbbbbbbbbbbbbbbbbbb";
const YT_C: &str = "UCcccccccccccccccccccccc";

async fn identity(r: &axum::Router, site: &str, id: &str) -> Value {
    call(
        r,
        "GET",
        &format!("/api/artists/identity?site={site}&id={id}&name=x"),
        None,
    )
    .await
    .1
}

#[tokio::test]
async fn same_artist_links_join_pages_both_ways() {
    let s = setup().await;
    // Not on MusicBrainz: a YouTube Music page and a SoundCloud page.
    let v = identity(&s.router, "soundcloud", "diegointhedark").await;
    assert_eq!(v["sources"]["youtube"], Value::Null);
    let (st, link) = call(
        &s.router,
        "POST",
        "/api/artists/links",
        Some(
            json!({"site": "youtube", "id": YT_B, "url": "https://soundcloud.com/diegointhedark"}),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let v = identity(&s.router, "youtube", YT_B).await;
    assert_eq!(v["sources"]["soundcloud"], "diegointhedark");
    // And from the other page, with the link shown as the page it joins.
    let v = identity(&s.router, "soundcloud", "diegointhedark").await;
    assert_eq!(v["sources"]["youtube"], YT_B);
    assert_eq!(v["sources"]["soundcloud"], "diegointhedark");
    let own: Vec<&Value> = v["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["own"] == link["id"])
        .collect();
    assert_eq!(own.len(), 1);
    assert_eq!(own[0]["label"], "YouTube Music");
    assert_eq!(
        own[0]["url"],
        format!("https://music.youtube.com/channel/{YT_B}")
    );

    // A page can't be the same artist as itself.
    let (st, _) = call(
        &s.router,
        "POST",
        "/api/artists/links",
        Some(json!({"site": "soundcloud", "id": "diegointhedark", "url": "https://soundcloud.com/diegointhedark"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Removing the link takes both sides apart.
    let (st, _) = call(
        &s.router,
        "DELETE",
        &format!("/api/artists/links/{}", link["id"]),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let v = identity(&s.router, "soundcloud", "diegointhedark").await;
    assert_eq!(v["sources"]["youtube"], Value::Null);
}

#[tokio::test]
async fn joined_pages_chain_and_bring_their_library_names() {
    let s = setup().await;
    // YouTube page C joined to the SoundCloud profile Ghost was downloaded from.
    call(
        &s.router,
        "POST",
        "/api/artists/links",
        Some(json!({"site": "soundcloud", "id": "ghostprofile", "url": format!("https://www.youtube.com/channel/{YT_C}")})),
    )
    .await;
    let v = identity(&s.router, "youtube", YT_C).await;
    assert_eq!(v["sources"]["local"], "Ghost");
    assert_eq!(v["sources"]["soundcloud"], "ghostprofile");
    // The library page sees the YouTube page through the SoundCloud one.
    let v = identity(&s.router, "local", "Ghost").await;
    assert_eq!(v["sources"]["youtube"], YT_C);

    // A second SoundCloud account linked later wins on its site.
    call(
        &s.router,
        "POST",
        "/api/artists/links",
        Some(json!({"site": "youtube", "id": YT_C, "url": "https://soundcloud.com/ghostnew"})),
    )
    .await;
    let v = identity(&s.router, "youtube", YT_C).await;
    assert_eq!(v["sources"]["soundcloud"], "ghostnew");
    // Still the same library name, reached through the older account.
    assert_eq!(v["sources"]["local"], "Ghost");

    // A MusicBrainz artist linked on any joined page decides who they all are.
    call(
        &s.router,
        "POST",
        "/api/artists/links",
        Some(json!({"site": "soundcloud", "id": "ghostnew", "url": format!("https://musicbrainz.org/artist/{OWN}")})),
    )
    .await;
    let v = identity(&s.router, "youtube", YT_C).await;
    assert_eq!(v["state"], "found");
    assert_eq!(v["mbid"], OWN);
    let v = identity(&s.router, "local", "Ghost").await;
    assert_eq!(v["mbid"], OWN);
}

#[tokio::test]
async fn the_picker_finds_musicbrainz_artists() {
    let s = setup().await;
    let (st, v) = call(
        &s.router,
        "GET",
        "/api/artists/musicbrainz?q=diego%20inthedark",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        v["artists"],
        json!([{"id": OWN, "name": "diegointhedark", "disambiguation": "rapper", "kind": "Person", "country": "US"}])
    );
    // A pasted MusicBrainz link gives that artist.
    let (_, v) = call(
        &s.router,
        "GET",
        &format!("/api/artists/musicbrainz?q=https%3A%2F%2Fmusicbrainz.org%2Fartist%2F{OWN}"),
        None,
    )
    .await;
    assert_eq!(v["artists"][0]["name"], "Otuka");
    assert_eq!(v["artists"][0]["disambiguation"], "shoegaze");
    // Another site's link isn't a MusicBrainz artist.
    let (_, v) = call(
        &s.router,
        "GET",
        "/api/artists/musicbrainz?q=https%3A%2F%2Fsoundcloud.com%2Fx",
        None,
    )
    .await;
    assert_eq!(v["artists"], json!([]));
    let (st, _) = call(&s.router, "GET", "/api/artists/musicbrainz?q=%20", None).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    // MusicBrainz down: said plainly.
    *s.fake.down.lock().unwrap() = true;
    let (st, _) = call(&s.router, "GET", "/api/artists/musicbrainz?q=zzz", None).await;
    assert_eq!(st, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn library_lists_group_a_compilation_by_its_songs() {
    let s = setup().await;
    let (st, v) = call(&s.router, "GET", "/api/artists/library", None).await;
    assert_eq!(st, StatusCode::OK, "{v}");

    let first = v["albums"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["title"] == "First Album")
        .unwrap();
    assert_eq!(first["artist"], "alyx trick");
    assert_eq!(first["compilation"], false);
    assert_eq!(first["tracks"].as_array().unwrap().len(), 3);

    let otuka = v["artists"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "Otuka")
        .unwrap();
    assert_eq!(otuka["main"], true);

    // Opening the album from any of its songs gives all of them.
    let id = first["tracks"][0].as_i64().unwrap();
    let (st, one) = call(
        &s.router,
        "GET",
        &format!("/api/artists/library/album/{id}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{one}");
    assert_eq!(one["songs"].as_array().unwrap().len(), 3);

    let (st, none) = call(&s.router, "GET", "/api/artists/library/album/999999", None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(none, Value::Null);
}

async fn who(s: &Setup, q: &str) -> Value {
    let (st, v) = call(
        &s.router,
        "GET",
        &format!("/api/artists/identity?{q}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    v
}

async fn add_link(s: &Setup, id: &str, url: &str) {
    let (st, v) = call(
        &s.router,
        "POST",
        "/api/artists/links",
        Some(json!({"site": "local", "id": id, "url": url})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
}

fn labels(v: &Value) -> Vec<String> {
    v["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["label"].as_str().unwrap().to_string())
        .collect()
}

fn discogs_calls(f: &Fake) -> usize {
    f.calls
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.starts_with("discogs/"))
        .count()
}

#[tokio::test]
async fn discogs_fills_in_what_musicbrainz_lacks() {
    let s = setup().await;
    add_link(
        &s,
        "Otuka",
        &format!("https://musicbrainz.org/artist/{OWN}"),
    )
    .await;
    let v = who(&s, "site=local&id=Otuka").await;
    // Not the ended X link, not two Instagrams, not an unknown site.
    assert_eq!(labels(&v), ["Discogs", "MusicBrainz", "Bandcamp"]);
    assert_eq!(v["links"][2]["url"], "https://otuka.bandcamp.com/");
    assert_eq!(v["sources"]["soundcloud"], "otukaa");
    assert_eq!(v["from_discogs"], true);
    // Never the real name or spelling variants. "Ghost" is a library name,
    // but nothing says it's the same artist, so none of its songs count.
    assert_eq!(
        v["aka"],
        json!([
            {"name": "Haze Act", "site": "discogs", "id": "501", "own": null, "library_names": []},
            {"name": "Ghost", "site": "discogs", "id": "502", "own": null, "library_names": []}
        ])
    );

    // Remembered for a few hours; "Look up again" asks again.
    who(&s, "site=local&id=Otuka").await;
    assert_eq!(discogs_calls(&s.fake), 1);
    who(&s, "site=local&id=Otuka&refresh=1").await;
    assert_eq!(discogs_calls(&s.fake), 2);
    s.db.conn()
        .execute(
            "UPDATE artist_discogs SET fetched_at = fetched_at - 6 * 3600 - 1",
            [],
        )
        .unwrap();
    who(&s, "site=local&id=Otuka").await;
    assert_eq!(discogs_calls(&s.fake), 3, "nothing older than 6 hours");
}

#[tokio::test]
async fn discogs_never_overrides_musicbrainz_or_the_owner() {
    let s = setup().await;
    add_link(&s, "alyx trick", "https://www.discogs.com/artist/600-Alyx").await;
    let v = who(&s, "site=local&id=alyx%20trick").await;
    assert_eq!(v["mbid"], ALYX);
    assert_eq!(v["old_mbids"], json!([TRUSTT]));
    assert_eq!(v["sources"]["soundcloud"], "alyxtrick");
    assert_eq!(labels(&v), ["Bandcamp", "MusicBrainz", "Discogs", "TikTok"]);
    assert_eq!(v["links"][0]["url"], "https://alyx.bandcamp.com/");
    // MusicBrainz has other names for this artist: Discogs' aren't added.
    let names: Vec<&str> = v["aka"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["side act", "third act"]);
}

#[tokio::test]
async fn a_hand_added_discogs_link_says_who_the_artist_is() {
    let s = setup().await;
    // On its own the name is unknown to MusicBrainz.
    assert_eq!(who(&s, "site=local&id=Ghost").await["state"], "none");
    add_link(&s, "Ghost", "https://www.discogs.com/artist/600").await;
    let v = who(&s, "site=local&id=Ghost").await;
    assert_eq!(v["mbid"], ALYX);

    // One MusicBrainz doesn't list still gives what Discogs knows.
    add_link(&s, "Someone", "https://www.discogs.com/artist/501").await;
    let v = who(&s, "site=local&id=Someone").await;
    assert_eq!(v["mbid"], Value::Null);
    assert_eq!(v["name"], "Someone");
    assert_eq!(labels(&v), ["Discogs", "Bandcamp"]);

    // Two different Discogs artists on one page: neither is used.
    add_link(&s, "Someone", "https://www.discogs.com/artist/500").await;
    let v = who(&s, "site=local&id=Someone").await;
    assert_eq!(v["from_discogs"], false);
    assert_eq!(v["aka"], json!([]));
}

#[tokio::test]
async fn a_name_from_discogs_opens_its_own_page() {
    let s = setup().await;
    let v = who(&s, "site=discogs&id=501").await;
    assert_eq!(v["name"], "Haze Act");
    assert_eq!(v["state"], "none");
    assert_eq!(labels(&v), ["Bandcamp", "Discogs"]);
    assert_eq!(v["aka"][0]["name"], "Otuka");
    // MusicBrainz knows this one: its page is the full one.
    let v = who(&s, "site=discogs&id=600").await;
    assert_eq!(v["mbid"], ALYX);
    assert_eq!(v["sources"]["local"], "alyx trick");
    let (st, _) = call(
        &s.router,
        "GET",
        "/api/artists/identity?site=discogs&id=x",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn discogs_trouble_leaves_the_rest_of_the_page() {
    let s = setup().await;
    add_link(
        &s,
        "Otuka",
        &format!("https://musicbrainz.org/artist/{OWN}"),
    )
    .await;
    // The quick first look asks nobody.
    let v = who(&s, "site=local&id=Otuka&quick=1").await;
    assert_eq!((v["partial"].clone(), calls(&s.fake)), (json!(true), 0));
    *s.fake.discogs_down.lock().unwrap() = true;
    let v = who(&s, "site=local&id=Otuka").await;
    assert_eq!(v["state"], "found");
    assert_eq!(labels(&v), ["Discogs", "MusicBrainz"]);
    assert_eq!(v["from_discogs"], false);
    // Not remembered as "nothing there".
    *s.fake.discogs_down.lock().unwrap() = false;
    let v = who(&s, "site=local&id=Otuka").await;
    assert_eq!(v["from_discogs"], true);
}

fn site_calls(f: &Fake) -> usize {
    f.calls
        .lock()
        .unwrap()
        .iter()
        .filter(|c| {
            ["tidal/", "deezer/", "apple/"]
                .iter()
                .any(|s| c.starts_with(s))
        })
        .count()
}

#[tokio::test]
async fn a_listed_page_that_is_gone_isnt_shown_and_two_on_a_site_are_told_apart() {
    let s = setup().await;
    let q = format!("site=musicbrainz&id={TWICE}");
    let shown = [
        "Tidal",
        "Apple Music (rushi)",
        "Apple Music",
        "Instagram",
        "Instagram",
        "MusicBrainz",
    ];
    let v = who(&s, &q).await;
    assert_eq!(labels(&v), shown);
    assert_eq!(v["links"][0]["url"], "https://tidal.com/artist/46");
    // Each page is asked about once, and remembered.
    assert_eq!(site_calls(&s.fake), 5);
    assert_eq!(labels(&who(&s, &q).await), shown);
    assert_eq!(site_calls(&s.fake), 5);
    // A site that doesn't answer later takes nothing back.
    *s.fake.sites_down.lock().unwrap() = true;
    let v = who(&s, &format!("{q}&refresh=1")).await;
    assert_eq!(labels(&v), shown);
}

#[tokio::test]
async fn a_site_that_doesnt_answer_leaves_its_links() {
    let s = setup().await;
    *s.fake.sites_down.lock().unwrap() = true;
    let v = who(&s, &format!("site=musicbrainz&id={TWICE}")).await;
    // The same page written two ways is still one link.
    assert_eq!(
        labels(&v),
        [
            "Tidal",
            "Tidal",
            "Apple Music",
            "Apple Music",
            "Deezer",
            "Instagram",
            "Instagram",
            "MusicBrainz"
        ]
    );
}

#[tokio::test]
async fn the_owners_link_replaces_the_same_page_written_another_way() {
    let s = setup().await;
    add_link(
        &s,
        "Lucy",
        &format!("https://musicbrainz.org/artist/{TWICE}"),
    )
    .await;
    add_link(&s, "Lucy", "https://tidal.com/artist/lucy/46").await;
    let v = who(&s, "site=local&id=Lucy").await;
    let tidal: Vec<&Value> = v["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["label"] == "Tidal")
        .collect();
    assert_eq!(tidal.len(), 1);
    assert_eq!(tidal[0]["url"], "https://tidal.com/artist/lucy/46");
    assert!(tidal[0]["own"].is_i64());
}

#[tokio::test]
async fn a_new_link_takes_nothing_off_the_page_while_its_looked_up_again() {
    let s = setup().await;
    let before = labels(&who(&s, "site=local&id=alyx%20trick").await);
    assert!(before.contains(&"Bandcamp".to_string()), "{before:?}");
    add_link(&s, "alyx trick", "https://soundcloud.com/alyxsecond").await;
    // The first look answers from what's saved: the new link and the old ones.
    let v = who(&s, "site=local&id=alyx%20trick&quick=1").await;
    assert_eq!(v["partial"], true, "the full look is still to come");
    let now = labels(&v);
    for l in before.iter().chain([&"SoundCloud".to_string()]) {
        assert!(now.contains(l), "{l} is missing from {now:?}");
    }
    // The full one does ask MusicBrainz again.
    let asked = calls(&s.fake);
    who(&s, "site=local&id=alyx%20trick").await;
    assert!(calls(&s.fake) > asked);
}

#[tokio::test]
async fn a_copied_files_link_ties_the_artist_only_by_name() {
    let s = setup().await;
    {
        let c = s.db.conn();
        for (artist, link) in [
            ("depth", "https://soundcloud.com/catphonk/ohh"),
            ("Signed Act", "https://soundcloud.com/somelabel/tune"),
        ] {
            insert_or_get(
                &c,
                &NewTrack {
                    source: "soundcloud".into(),
                    source_url: Some(link.into()),
                    title: "ohh?".into(),
                    artist: Some(artist.into()),
                    ..Default::default()
                },
            )
            .unwrap();
        }
    }
    let asked = || {
        let calls = s.fake.calls.lock().unwrap();
        calls.iter().filter(|c| c.contains("oembed")).count()
    };

    // A quick look asks no site.
    identity(&s.router, "local", "depth&quick=1").await;
    assert_eq!(asked(), 0);
    // The uploader goes by the song's artist: that's their account.
    let got = identity(&s.router, "local", "depth").await;
    assert_eq!(got["sources"]["soundcloud"], "catphonk");
    // A label put it up: nothing is tied.
    let got = identity(&s.router, "local", "Signed%20Act").await;
    assert_eq!(got["sources"]["soundcloud"], Value::Null);
    // Each song is asked about once.
    identity(&s.router, "local", "depth").await;
    identity(&s.router, "local", "Signed%20Act").await;
    assert_eq!(asked(), 2);
}
