//! Artists and what they put out, for Discovery (asked through the core; see
//! [`murmur_core::catalog`]). Everything comes from the same pages, caches
//! and refusal back-off as the artist pages.

use murmur_core::catalog::{Catalog, CatalogArtist, CatalogRelease};
use murmur_core::module::BoxFuture;
use murmur_core::names::compact;
use murmur_core::related::{PageRef, RelatedSong};
use murmur_core::source_url::{self, Site as LinkSite};

use crate::pages::{ArtistRef, ReleaseKind, Site};
use crate::related::{says_video, Kind};
use crate::{releases, scpages, Search, SearchError, SearchResult};

fn site_of(name: &str) -> anyhow::Result<Site> {
    match name {
        "youtube" => Ok(Site::Youtube),
        "soundcloud" => Ok(Site::Soundcloud),
        other => anyhow::bail!("unknown site `{other}`"),
    }
}

fn site_name(site: Site) -> &'static str {
    match site {
        Site::Youtube => "youtube",
        Site::Soundcloud => "soundcloud",
    }
}

fn kind_name(kind: ReleaseKind) -> &'static str {
    match kind {
        ReleaseKind::Album => "album",
        ReleaseKind::Ep => "ep",
        ReleaseKind::Single => "single",
    }
}

fn artist(a: ArtistRef) -> CatalogArtist {
    CatalogArtist {
        site: site_name(a.site).into(),
        id: a.id,
        name: a.name,
        image: a.image,
        audience: a.subtitle,
    }
}

fn song(r: SearchResult) -> RelatedSong {
    let page = |site: Site, id: String| PageRef {
        site: site_name(site).into(),
        id,
    };
    RelatedSong {
        url: r.url,
        title: r.title,
        artist: r.artist,
        duration: r.duration,
        cover_url: r.cover_url,
        artist_page: r.artist_page.map(|p| page(p.site, p.id)),
        release_page: r.release_page.map(|p| page(p.site, p.id)),
        credits: r
            .artists
            .into_iter()
            .map(|c| (c.text, c.page.map(|p| page(p.site, p.id))))
            .collect(),
    }
}

impl Search {
    fn check_refused(&self, site: Site) -> anyhow::Result<()> {
        if site == Site::Youtube && self.yt_refused() {
            anyhow::bail!("YouTube Music refused a request a moment ago");
        }
        Ok(())
    }

    fn noted<T>(&self, r: Result<T, SearchError>) -> anyhow::Result<T> {
        r.map_err(|e| {
            let e = anyhow::Error::new(e);
            self.note_refusal(&e);
            e
        })
    }

    /// The artist page a YouTube song itself links, when its names agree.
    async fn yt_artist_of_song(
        &self,
        name: &str,
        video: &str,
    ) -> anyhow::Result<Option<CatalogArtist>> {
        let v = self
            .inner
            .backend
            .ytmusic_next(crate::related::radio_body(video))
            .await
            .inspect_err(|e| self.note_refusal(e))?;
        let want = compact(name);
        let id = crate::related::parse_radio(&v)
            .into_iter()
            .filter(|(_, s)| s.url.ends_with(video))
            .flat_map(|(_, s)| s.credits)
            .find(|(text, _)| compact(text) == want)
            .and_then(|(_, page)| page)
            .map(|p| p.id);
        let Some(id) = id else {
            return Ok(None);
        };
        let a = self.noted(self.artist(Site::Youtube, &id).await)?;
        Ok(Some(CatalogArtist {
            site: "youtube".into(),
            id,
            name: a.name,
            image: a.image,
            audience: a.audience,
        }))
    }

    async fn find(
        &self,
        name: &str,
        site: Site,
        song_url: Option<&str>,
    ) -> anyhow::Result<Option<CatalogArtist>> {
        self.check_refused(site)?;
        let want = compact(name);
        if want.is_empty() {
            return Ok(None);
        }
        let link = song_url.and_then(|u| source_url::clean(u).ok());
        match (site, &link) {
            // A SoundCloud song's link starts with its uploader's page. That
            // page is the artist only if it goes by their name: reposts don't.
            (Site::Soundcloud, Some(c)) if c.site == LinkSite::Soundcloud => {
                let owner = c
                    .url
                    .trim_start_matches("https://soundcloud.com/")
                    .split('/')
                    .next()
                    .unwrap_or("");
                if !owner.is_empty() {
                    if let Ok(a) = self.artist(site, owner).await {
                        if compact(&a.name) == want || compact(owner) == want {
                            return Ok(Some(CatalogArtist {
                                site: "soundcloud".into(),
                                id: a.id,
                                name: a.name,
                                image: a.image,
                                audience: a.audience,
                            }));
                        }
                    }
                }
            }
            (Site::Youtube, Some(c)) if c.site != LinkSite::Soundcloud => {
                if let Some(video) = &c.source_id {
                    if let Some(a) = self.yt_artist_of_song(name, video).await? {
                        return Ok(Some(a));
                    }
                }
            }
            _ => {}
        }
        let found = self.noted(self.search_artists(site, name, 0).await)?;
        Ok(found
            .results
            .into_iter()
            .find(|a| compact(&a.name) == want)
            .map(artist))
    }

    /// A SoundCloud list page, or an error worth reporting.
    async fn sc_list(&self, path: String) -> anyhow::Result<Vec<scpages::Entry>> {
        let html = self
            .inner
            .backend
            .web_page(format!("https://soundcloud.com/{path}"))
            .await?;
        Ok(scpages::entries(&html))
    }

    /// SoundCloud says when everything was published, so one look at an
    /// account's uploads and albums is enough. Small artists often only
    /// upload loose songs, which its albums never list.
    async fn sc_releases(&self, id: &str) -> anyhow::Result<Vec<CatalogRelease>> {
        let id = crate::pages::artist_id(Site::Soundcloud, id)?;
        let (tracks, albums) = tokio::join!(
            self.sc_list(format!("{id}/tracks")),
            self.sc_list(format!("{id}/albums")),
        );
        let (tracks, albums) = match (tracks, albums) {
            (Err(e), Err(_)) => return Err(e),
            (t, a) => (t.unwrap_or_default(), a.unwrap_or_default()),
        };
        let mut out = Vec::new();
        for e in albums {
            let Some(rid) = e.release_id() else { continue };
            // Only the artist's own: the page can list others' too.
            if !rid.starts_with(&format!("{id}/")) {
                continue;
            }
            out.push(CatalogRelease {
                site: "soundcloud".into(),
                id: rid,
                url: None,
                title: e.title,
                kind: "album".into(),
                year: e.year,
                date: e.date,
                cover_url: None,
            });
        }
        for e in tracks {
            let Some(t) = e.track() else { continue };
            if !t.url.starts_with(&format!("https://soundcloud.com/{id}/")) {
                continue;
            }
            out.push(CatalogRelease {
                site: "soundcloud".into(),
                id: String::new(),
                url: Some(t.url),
                title: t.title,
                kind: "track".into(),
                year: e.year,
                date: e.date,
                cover_url: None,
            });
        }
        out.sort_by(|a, b| b.date.cmp(&a.date));
        Ok(out)
    }

    async fn yt_releases(&self, id: &str) -> anyhow::Result<Vec<CatalogRelease>> {
        self.check_refused(Site::Youtube)?;
        let d = self.noted(self.discography(Site::Youtube, id).await)?;
        Ok(d.releases
            .into_iter()
            .map(|r| CatalogRelease {
                site: "youtube".into(),
                id: r.id,
                url: None,
                title: r.title,
                kind: kind_name(r.kind).into(),
                year: r.year,
                date: None,
                cover_url: r.cover_url,
            })
            .collect())
    }

    /// YouTube Music's album pages give only the year; the full day is in the
    /// description of the album's songs.
    async fn yt_release_date(&self, id: &str) -> anyhow::Result<Option<String>> {
        self.check_refused(Site::Youtube)?;
        let r = self.noted(self.release_quick(Site::Youtube, id).await)?;
        let Some(video) = r
            .tracks
            .first()
            .and_then(|t| source_url::clean(&t.url).ok())
            .and_then(|c| c.source_id)
        else {
            return Ok(None);
        };
        let page = self
            .inner
            .backend
            .web_page(format!("https://www.youtube.com/watch?v={video}"))
            .await
            .inspect_err(|e| self.note_refusal(e))?;
        Ok(releases::yt_released_on(&page))
    }
}

impl Catalog for Search {
    fn find_artist<'a>(
        &'a self,
        name: &'a str,
        site: &'a str,
        song_url: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<Option<CatalogArtist>>> {
        Box::pin(async move { self.find(name, site_of(site)?, song_url).await })
    }

    fn related_artists<'a>(
        &'a self,
        site: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Vec<CatalogArtist>>> {
        Box::pin(async move {
            let site = site_of(site)?;
            self.check_refused(site)?;
            let found = self.noted(self.related(site, id).await)?;
            Ok(found.into_iter().map(artist).collect())
        })
    }

    fn top_songs<'a>(
        &'a self,
        site: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Vec<RelatedSong>>> {
        Box::pin(async move {
            let site = site_of(site)?;
            self.check_refused(site)?;
            let a = self.noted(self.artist(site, id).await)?;
            let name = a.name;
            let mut songs: Vec<RelatedSong> = a
                .popular
                .into_iter()
                .filter(|r| !r.unavailable)
                .map(song)
                .collect();
            // A small account has no popular list: take its uploads.
            if songs.is_empty() && site == Site::Soundcloud {
                songs = self
                    .noted(self.artist_tracks(site, id).await)?
                    .into_iter()
                    .take(10)
                    .map(song)
                    .collect();
            }
            for s in &mut songs {
                s.artist.get_or_insert_with(|| name.clone());
            }
            // An artist's popular list can hold videos too.
            if site == Site::Youtube {
                let rows = songs
                    .into_iter()
                    .map(|s| {
                        let kind = if says_video(&s.title) {
                            Kind::Video
                        } else {
                            Kind::Song
                        };
                        (kind, s)
                    })
                    .collect();
                songs = self
                    .without_videos(rows)
                    .await
                    .into_iter()
                    .map(|r| r.1)
                    .collect();
            }
            Ok(songs)
        })
    }

    fn releases<'a>(
        &'a self,
        site: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Vec<CatalogRelease>>> {
        Box::pin(async move {
            match site_of(site)? {
                Site::Youtube => self.yt_releases(id).await,
                Site::Soundcloud => self.sc_releases(id).await,
            }
        })
    }

    fn release_date<'a>(
        &'a self,
        site: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Option<String>>> {
        Box::pin(async move {
            match site_of(site)? {
                Site::Youtube => self.yt_release_date(id).await,
                Site::Soundcloud => Ok(None),
            }
        })
    }
}
