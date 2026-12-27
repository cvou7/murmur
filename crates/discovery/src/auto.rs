//! Mixes Murmur makes and renews by itself from what the user listens to:
//! one of new songs, and one around each of their top artists. They are
//! ordinary mixes (pin, leave out, save as a playlist), except that their
//! picks are chosen here and renewed each week, from Monday.
//!
//! - `PUT /mixes/auto` `{on}`

use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use murmur_core::http::error;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;

use crate::cache::DAY;
use crate::routes::db_fail;
use crate::taste::{self, Liked};
use crate::{store, Discovery};

/// Kept while the user has these switched off.
const OFF: &str = "auto:off";
/// Picks in the weekly mix, taken in turn from this many top artists.
const WEEKLY_PICKS: usize = 5;
const WEEKLY_FROM: usize = 15;
/// Mixes around a single top artist, and how much of each is the library.
const ARTIST_MIXES: usize = 3;
const ARTIST_MIX_IN: u8 = 30;

/// Weeks since 1970, starting on Mondays.
pub(crate) fn week(at: i64) -> i64 {
    (at.div_euclid(DAY) + 3).div_euclid(7)
}

struct Wanted {
    auto: String,
    name: String,
    mix_in: u8,
    artists: Vec<String>,
}

/// The automatic mixes this week, from who the user listens to.
fn wanted(artists: &[Liked], week: i64) -> Vec<Wanted> {
    let mut out = Vec::new();
    let pool = &artists[..artists.len().min(WEEKLY_FROM)];
    if pool.len() >= 2 {
        // Other picks each week, going round the top artists.
        let from = (week.unsigned_abs() as usize * WEEKLY_PICKS) % pool.len();
        let picks = (0..WEEKLY_PICKS.min(pool.len()))
            .map(|i| pool[(from + i) % pool.len()].name.clone())
            .collect();
        out.push(Wanted {
            auto: "weekly".into(),
            name: "New this week".into(),
            mix_in: 0,
            artists: picks,
        });
    }
    for (i, a) in artists.iter().take(ARTIST_MIXES).enumerate() {
        out.push(Wanted {
            auto: format!("top{}", i + 1),
            name: format!("{} mix", a.name),
            mix_in: ARTIST_MIX_IN,
            artists: vec![a.name.clone()],
        });
    }
    out
}

pub(crate) fn on(d: &Discovery) -> bool {
    d.kept::<bool>(OFF).is_none_or(|(off, _)| !off)
}

/// Makes the automatic mixes that are missing and renews last week's.
pub(crate) fn tend(d: &Discovery) -> rusqlite::Result<()> {
    if !on(d) {
        return Ok(());
    }
    let this_week = week(store::now());
    let mut fill = Vec::new();
    {
        let conn = d.db.conn();
        let taste = taste::read(&conn)?;
        for w in wanted(&taste.artists, this_week) {
            let have: Option<(i64, Option<i64>)> = conn
                .query_row(
                    "SELECT id, made_at FROM discovery_mixes WHERE auto = ?1",
                    [&w.auto],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let id = match have {
                Some((_, Some(at))) if week(at) >= this_week => continue,
                Some((id, _)) => {
                    conn.execute(
                        "UPDATE discovery_mixes SET name = ?2 WHERE id = ?1",
                        params![id, w.name],
                    )?;
                    id
                }
                None => {
                    conn.execute(
                        "INSERT INTO discovery_mixes (name, mix_in, auto) VALUES (?1, ?2, ?3)",
                        params![w.name, w.mix_in, w.auto],
                    )?;
                    conn.last_insert_rowid()
                }
            };
            set_picks(&conn, id, &w.artists)?;
            fill.push(id);
        }
    }
    for id in fill {
        // One that just failed (offline) waits for a Refresh or a restart.
        if d.job(&format!("mix:{id}")).error.is_none() {
            d.start_fill(id);
        }
    }
    Ok(())
}

fn set_picks(conn: &Connection, mix: i64, artists: &[String]) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM discovery_seeds WHERE mix_id = ?1", [mix])?;
    for name in artists {
        conn.execute(
            "INSERT INTO discovery_seeds (mix_id, kind, name) VALUES (?1, 'artist', ?2)",
            params![mix, name],
        )?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Switch {
    on: bool,
}

pub(crate) async fn switch(
    State(d): State<Discovery>,
    body: Result<Json<Switch>, JsonRejection>,
) -> Response {
    let Ok(Json(b)) = body else {
        return error(StatusCode::BAD_REQUEST, "expected {on}");
    };
    d.keep(OFF, &!b.on);
    match tend(&d) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => db_fail(e),
    }
}
