//! ListenBrainz's numbers for an artist's page: the user's plays
//! and how many people listen. Kept in memory only, and asked for only by
//! MusicBrainz ID and only while an account is connected.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::api::{self, ArtistPlays};
use crate::Listenbrainz;

/// ListenBrainz counts the user's plays about once a day.
const PLAYS_FOR: Duration = Duration::from_secs(3 * 3600);
const LISTENERS_FOR: Duration = Duration::from_secs(24 * 3600);

/// The user's plays, with the account they're for.
pub(crate) type MyPlays = Option<(String, Instant, ArtistPlays)>;
/// Listener counts by MusicBrainz ID.
pub(crate) type Listeners = HashMap<String, (Instant, Option<u64>)>;

#[derive(Debug, Default, Serialize)]
pub struct ArtistNumbers {
    pub connected: bool,
    pub plays: Option<u64>,
    /// Unix seconds: when ListenBrainz counted the plays.
    pub plays_as_of: Option<i64>,
    pub listeners: Option<u64>,
}

impl Listenbrainz {
    /// `mbid` is the artist; `old` are entries for names it had before, whose
    /// plays are its plays too. (Listeners can't be added up: the same people
    /// may be in both.)
    pub(crate) async fn artist_numbers(
        &self,
        mbid: &str,
        old: &[String],
        refresh: bool,
    ) -> ArtistNumbers {
        let Some(account) = self.account() else {
            return ArtistNumbers::default();
        };
        let (mine, listeners) = tokio::join!(
            self.my_plays(&account.user, refresh),
            self.listeners(mbid, refresh)
        );
        let plays = mine.as_ref().and_then(|m| {
            let n: u64 = std::iter::once(mbid)
                .chain(old.iter().map(String::as_str))
                .filter_map(|id| m.plays.get(id))
                .sum();
            // Not in the list isn't "never played": the list has an end.
            (n > 0).then_some(n)
        });
        ArtistNumbers {
            connected: true,
            plays,
            plays_as_of: plays.and(mine.and_then(|m| m.as_of)),
            listeners,
        }
    }

    async fn my_plays(&self, user: &str, refresh: bool) -> Option<ArtistPlays> {
        // Held while asking, so pages opened together ask once.
        let mut kept = self.inner.my_plays.lock().await;
        if let Some((u, at, p)) = &*kept {
            if u == user && at.elapsed() < PLAYS_FOR && !refresh {
                return Some(p.clone());
            }
        }
        match self.client().top_artists(user).await {
            Ok(body) => {
                let p = api::read_top_artists(&body);
                *kept = Some((user.to_string(), Instant::now(), p.clone()));
                Some(p)
            }
            Err(e) => {
                tracing::info!("no play counts from ListenBrainz: {e}");
                None
            }
        }
    }

    async fn listeners(&self, mbid: &str, refresh: bool) -> Option<u64> {
        let kept = self.inner.listeners.lock().await.get(mbid).copied();
        if let Some((at, l)) = kept {
            if at.elapsed() < LISTENERS_FOR && !refresh {
                return l;
            }
        }
        match self.client().popularity(mbid).await {
            Ok(body) => {
                let l = api::read_listeners(&body, mbid);
                self.inner
                    .listeners
                    .lock()
                    .await
                    .insert(mbid.to_string(), (Instant::now(), l));
                l
            }
            Err(e) => {
                tracing::info!("no listener count from ListenBrainz: {e}");
                None
            }
        }
    }
}
