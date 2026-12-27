//! "Artists you might like": who the sites put beside the artists the user
//! listens to most, leaving out everyone they already have. An artist put
//! beside several of them comes first.

use std::collections::HashMap;

use murmur_core::catalog::CatalogArtist;
use murmur_core::names::compact;
use serde::{Deserialize, Serialize};

use crate::cache::{Run, DAY};
use crate::taste::{self, Liked};
use crate::{store, Discovery};

/// The user's artists asked about.
const SEEDS: usize = 12;
/// Artists shown.
const SHOWN: usize = 24;
pub(crate) const RESULT: &str = "result:artists";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Suggestion {
    #[serde(flatten)]
    pub artist: CatalogArtist,
    /// The user's artists they were found beside.
    pub because: Vec<String>,
    #[serde(default)]
    pub weight: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Suggestions {
    pub items: Vec<Suggestion>,
    /// How many of the user's artists had a page to look beside.
    pub based_on: usize,
}

impl Discovery {
    /// An artist's page on the site their songs are mostly from, else on the
    /// other one.
    pub(crate) async fn page_of(
        &self,
        run: &mut Run,
        name: &str,
        site: &str,
        url: Option<&str>,
    ) -> Option<CatalogArtist> {
        let catalog = self.catalog().ok()?;
        let other = if site == "soundcloud" {
            "youtube"
        } else {
            "soundcloud"
        };
        for (site, url) in [(site, url), (other, None)] {
            let key = format!("artist:{site}:{}", compact(name));
            // "No page" is kept too, but asked again sooner.
            if let Some((found, at)) = self.kept::<Option<CatalogArtist>>(&key) {
                let max_age = if found.is_some() { 30 } else { 7 } * DAY;
                if store::now() - at < max_age {
                    match found {
                        Some(a) => return Some(a),
                        None => continue,
                    }
                }
            }
            let found = self
                .cached(run, &key, 0, || catalog.find_artist(name, site, url))
                .await
                .flatten();
            if found.is_some() {
                return found;
            }
        }
        None
    }

    pub(crate) async fn related_to(
        &self,
        run: &mut Run,
        page: &CatalogArtist,
    ) -> Vec<CatalogArtist> {
        let Ok(catalog) = self.catalog() else {
            return Vec::new();
        };
        let key = format!("related:{}:{}", page.site, page.id);
        self.cached(run, &key, 7 * DAY, || {
            catalog.related_artists(&page.site, &page.id)
        })
        .await
        .unwrap_or_default()
    }

    pub(crate) async fn find_artists(&self) -> anyhow::Result<()> {
        let taste = taste::read(&self.db.conn())?;
        let seeds: Vec<Liked> = taste.artists.iter().take(SEEDS).cloned().collect();
        let mut run = Run::default();
        let mut found: HashMap<String, Suggestion> = HashMap::new();
        let mut based_on = 0;
        for seed in &seeds {
            let Some(page) = self
                .page_of(&mut run, &seed.name, seed.site, seed.url.as_deref())
                .await
            else {
                continue;
            };
            let beside = self.related_to(&mut run, &page).await;
            if beside.is_empty() {
                continue;
            }
            based_on += 1;
            for (place, a) in beside.into_iter().enumerate() {
                let key = compact(&a.name);
                if key.is_empty() || taste.known.contains(&key) {
                    continue;
                }
                let s = found.entry(key).or_insert_with(|| Suggestion {
                    artist: a.clone(),
                    because: Vec::new(),
                    weight: 0.0,
                });
                if s.artist.image.is_none() {
                    s.artist.image = a.image;
                }
                if !s.because.contains(&seed.name) {
                    s.because.push(seed.name.clone());
                    s.weight += seed.score.max(1.0).sqrt() / (1.0 + place as f64 / 10.0);
                }
            }
        }
        let mut items: Vec<Suggestion> = found.into_values().collect();
        items.sort_by(|a, b| {
            b.because
                .len()
                .cmp(&a.because.len())
                .then(b.weight.total_cmp(&a.weight))
                .then_with(|| a.artist.name.cmp(&b.artist.name))
        });
        // Room for ones taken out with "Not interested".
        items.truncate(SHOWN * 2);
        // Offline with less than before: what's there stays.
        let before = self.kept::<Suggestions>(RESULT).map(|(s, _)| s.items.len());
        if !(run.gave_up() && before.unwrap_or(0) > items.len()) {
            self.keep(RESULT, &Suggestions { items, based_on });
        }
        run.outcome()
    }

    /// What's kept, without anyone the user has since got or turned down.
    pub(crate) fn suggestions(&self) -> anyhow::Result<(Suggestions, Option<i64>)> {
        let kept = self.kept::<Suggestions>(RESULT);
        let at = kept.as_ref().map(|k| k.1);
        let mut s = kept.map(|k| k.0).unwrap_or_default();
        let conn = self.db.conn();
        let taste = taste::read(&conn)?;
        let no = store::dismissed(&conn)?;
        s.items.retain(|i| {
            let key = compact(&i.artist.name);
            !taste.known.contains(&key) && !no.contains(&key)
        });
        s.items.truncate(SHOWN);
        Ok((s, at))
    }
}
