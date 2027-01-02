//! A stand-in for the sites, and an app with only Discovery on.
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use murmur_core::catalog::{Catalog, CatalogArtist, CatalogRelease, CatalogSlot};
use murmur_core::module::BoxFuture;
use murmur_core::related::{PageRef, Related, RelatedSlot, RelatedSong, Seed};
use murmur_core::{Config, CoreContext, Database, Module};
use serde_json::Value;
use tower::ServiceExt;

/// Every artist `X` has the page `id-X` and the songs "X one" to "X six".
#[derive(Default)]
pub struct Sites {
    pub offline: AtomicBool,
    pub asked: AtomicUsize,
    /// Who's beside whom, by artist name.
    pub beside: Mutex<Vec<(String, Vec<String>)>>,
    pub releases: Mutex<Vec<(String, CatalogRelease)>>,
}

impl Sites {
    fn ask(&self) -> anyhow::Result<()> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.offline.load(Ordering::SeqCst) {
            anyhow::bail!("offline");
        }
        Ok(())
    }
}

pub fn page(site: &str, name: &str) -> CatalogArtist {
    CatalogArtist {
        site: site.into(),
        id: format!("id-{}", name.replace(' ', "_")),
        name: name.into(),
        image: None,
        audience: Some("1K".into()),
    }
}

fn name_of(id: &str) -> String {
    id.trim_start_matches("id-").replace('_', " ")
}

pub fn song(artist: &str, title: &str) -> RelatedSong {
    let slug: String = format!("{artist}-{title}")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    RelatedSong {
        url: format!("https://soundcloud.com/x/{slug}"),
        title: title.into(),
        artist: Some(artist.into()),
        duration: Some(180.0),
        artist_page: Some(PageRef {
            site: "soundcloud".into(),
            id: slug.split('-').next().unwrap_or_default().to_lowercase(),
        }),
        ..Default::default()
    }
}

pub struct Fake(pub Arc<Sites>);

impl Catalog for Fake {
    fn find_artist<'a>(
        &'a self,
        name: &'a str,
        site: &'a str,
        _url: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<Option<CatalogArtist>>> {
        Box::pin(async move {
            self.0.ask()?;
            Ok((!name.starts_with("Nobody")).then(|| page(site, name)))
        })
    }

    fn related_artists<'a>(
        &'a self,
        site: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Vec<CatalogArtist>>> {
        Box::pin(async move {
            self.0.ask()?;
            let name = name_of(id);
            let beside = self.0.beside.lock().unwrap();
            Ok(beside
                .iter()
                .filter(|(a, _)| *a == name)
                .flat_map(|(_, b)| b.iter().map(|b| page(site, b)))
                .collect())
        })
    }

    fn top_songs<'a>(
        &'a self,
        _site: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Vec<RelatedSong>>> {
        Box::pin(async move {
            self.0.ask()?;
            let name = name_of(id);
            Ok(["one", "two", "three", "four", "five", "six"]
                .iter()
                .map(|n| song(&name, &format!("{name} {n}")))
                .collect())
        })
    }

    fn releases<'a>(
        &'a self,
        _site: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Vec<CatalogRelease>>> {
        Box::pin(async move {
            self.0.ask()?;
            let name = name_of(id);
            let all = self.0.releases.lock().unwrap();
            Ok(all
                .iter()
                .filter(|(a, _)| *a == name)
                .map(|(_, r)| r.clone())
                .collect())
        })
    }

    fn release_date<'a>(
        &'a self,
        _site: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Option<String>>> {
        Box::pin(async move {
            self.0.ask()?;
            // A release with "dated-2026-01-02" in its ID came out then.
            Ok(id.split_once("dated-").map(|(_, d)| d.to_string()))
        })
    }
}

/// The songs "like" any song: by "Near A", "Near B" and so on.
impl Related for Fake {
    fn related<'a>(&'a self, seed: &'a Seed) -> BoxFuture<'a, anyhow::Result<Vec<RelatedSong>>> {
        Box::pin(async move {
            self.0.ask()?;
            let from = seed.title.clone().unwrap_or_default();
            Ok((0..40)
                .map(|i| song(&format!("Near {}", i % 20), &format!("{from} like {i}")))
                .collect())
        })
    }
}

pub struct App {
    pub router: axum::Router,
    pub db: Arc<Database>,
    pub sites: Arc<Sites>,
}

pub fn app() -> App {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let sites = Arc::new(Sites::default());
    let catalog = CatalogSlot::default();
    catalog.provide(Arc::new(Fake(sites.clone())));
    let related = RelatedSlot::default();
    related.provide(Arc::new(Fake(sites.clone())));
    let ctx = CoreContext {
        parts: Default::default(),
        config: Arc::new(Config::parse(std::path::Path::new("x.toml"), "").unwrap()),
        db: db.clone(),
        tools: murmur_core::Tools::path_only(),
        listens: Default::default(),
        related,
        catalog,
        artist_order: Default::default(),
        shared_lists: Default::default(),
        sound: Default::default(),
    };
    let d = murmur_discovery::Discovery::start(&ctx)
        .unwrap()
        .without_pauses();
    App {
        router: axum::Router::new().nest("/api/discovery", d.router()),
        db,
        sites,
    }
}

impl App {
    pub async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/discovery{path}"));
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    /// Asks `path` until it has stopped looking.
    pub async fn settled(&self, path: &str) -> Value {
        for _ in 0..500 {
            let (status, v) = self.call("GET", path, None).await;
            assert!(status.is_success(), "{path}: {status} {v}");
            if v["refreshing"] != true {
                return v;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("{path} never settled");
    }

    pub fn track(&self, title: &str, artist: &str, url: Option<&str>) -> i64 {
        let conn = self.db.conn();
        conn.execute(
            "INSERT INTO tracks (source, source_url, title, artist) VALUES ('local', ?1, ?2, ?3)",
            rusqlite::params![url, title, artist],
        )
        .unwrap();
        conn.last_insert_rowid()
    }
}
