//! Turns for web services that limit how often they're asked.
//!
//! Several modules ask MusicBrainz and Discogs. The limit is per computer,
//! not per module, so they all wait on the same gate here.

use std::time::{Duration, Instant};

use tokio::sync::Mutex;

pub struct Gate {
    gap: Duration,
    /// When the last request went out.
    last: Mutex<Option<Instant>>,
}

/// MusicBrainz allows one request a second.
pub static MUSICBRAINZ: Gate = Gate::new(Duration::from_millis(1100));
/// Discogs allows 25 requests a minute without an account.
pub static DISCOGS: Gate = Gate::new(Duration::from_millis(2500));

impl Gate {
    pub const fn new(gap: Duration) -> Gate {
        Gate {
            gap,
            last: Mutex::const_new(None),
        }
    }

    /// Waits until a request may go out, and counts this one.
    pub async fn wait(&self) {
        let mut last = self.last.lock().await;
        if let Some(t) = *last {
            let wait = self.gap.saturating_sub(t.elapsed());
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
        }
        *last = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn turns_are_spaced() {
        let g = Gate::new(Duration::from_millis(30));
        let start = Instant::now();
        g.wait().await;
        g.wait().await;
        assert!(start.elapsed() >= Duration::from_millis(30));
    }
}
