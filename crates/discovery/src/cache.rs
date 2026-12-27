//! Answers from the sites, kept in the database so a page opens at once and
//! works offline, and a site isn't asked the same thing twice in a row.

use std::future::Future;

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::{store, Discovery};

pub const DAY: i64 = 86_400;

/// Failures in a row after which a run stops asking: probably offline.
const GIVE_UP: u32 = 3;

/// One background pass over the sites.
#[derive(Default)]
pub struct Run {
    failed_in_row: u32,
    /// Requests that failed and had nothing kept to fall back on.
    pub missed: u32,
}

impl Run {
    /// A run that only reads what's kept: others found the sites unreachable.
    pub fn given_up() -> Run {
        Run {
            failed_in_row: GIVE_UP,
            missed: 0,
        }
    }

    /// Whether the last request it made failed.
    pub fn failed(&self) -> bool {
        self.failed_in_row > 0
    }

    pub fn gave_up(&self) -> bool {
        self.failed_in_row >= GIVE_UP
    }

    /// What to say after a pass, if it couldn't get everything.
    pub fn outcome(&self) -> anyhow::Result<()> {
        if self.gave_up() {
            anyhow::bail!("Couldn't reach the sites.");
        }
        Ok(())
    }
}

impl Discovery {
    /// What's kept under `key`, however old.
    pub(crate) fn kept<T: DeserializeOwned>(&self, key: &str) -> Option<(T, i64)> {
        let (value, at) = store::cached(&self.db.conn(), key).ok().flatten()?;
        Some((serde_json::from_str(&value).ok()?, at))
    }

    pub(crate) fn keep<T: Serialize>(&self, key: &str, value: &T) {
        let Ok(json) = serde_json::to_string(value) else {
            return;
        };
        if let Err(e) = store::cache(&self.db.conn(), key, &json, store::now()) {
            tracing::warn!("discovery couldn't keep an answer: {e}");
        }
    }

    /// What's kept under `key` when younger than `max_age` seconds, else what
    /// `ask` answers. A failed ask falls back on anything kept.
    pub(crate) async fn cached<T, Fut>(
        &self,
        run: &mut Run,
        key: &str,
        max_age: i64,
        ask: impl FnOnce() -> Fut,
    ) -> Option<T>
    where
        T: Serialize + DeserializeOwned,
        Fut: Future<Output = anyhow::Result<T>>,
    {
        let kept = self.kept::<T>(key);
        if let Some((_, at)) = &kept {
            if store::now() - at < max_age {
                return kept.map(|(v, _)| v);
            }
        }
        if run.gave_up() {
            return kept.map(|(v, _)| v);
        }
        let answer = ask().await;
        tokio::time::sleep(self.gap).await;
        match answer {
            Ok(v) => {
                run.failed_in_row = 0;
                self.keep(key, &v);
                Some(v)
            }
            Err(e) => {
                tracing::debug!("discovery: {key}: {e:#}");
                run.failed_in_row += 1;
                if kept.is_none() {
                    run.missed += 1;
                }
                kept.map(|(v, _)| v)
            }
        }
    }
}
