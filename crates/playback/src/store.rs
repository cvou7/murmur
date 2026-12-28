//! Saving the queue and player settings, so they survive a restart.
//!
//! Two tables owned by this module: `playback_queue` (one row per item, in
//! order) and `playback_state` (small key/value settings: current item,
//! position, volume, shuffle order, repeat). Waveforms have their own table
//! (see `waveform.rs`).

use murmur_core::Migration;
use rusqlite::{params, Connection, OptionalExtension};

use crate::queue::{Item, Pages, Queue, Repeat, Source, Uid};

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "queue, player state and waveforms",
        sql: "
        CREATE TABLE playback_queue (
            position   INTEGER NOT NULL PRIMARY KEY,
            uid        INTEGER NOT NULL,
            kind       TEXT NOT NULL,
            track_id   INTEGER,
            url        TEXT,
            title      TEXT,
            artist     TEXT,
            duration   REAL,
            cover_url  TEXT
        );
        CREATE TABLE playback_state (
            key   TEXT NOT NULL PRIMARY KEY,
            value TEXT NOT NULL
        );
        CREATE TABLE playback_waveforms (
            track_id   INTEGER NOT NULL PRIMARY KEY,
            file_size  INTEGER NOT NULL,
            file_mtime INTEGER NOT NULL,
            duration   REAL NOT NULL,
            loudness   REAL,
            peaks      BLOB NOT NULL
        );
    ",
    },
    Migration {
        version: 2,
        name: "artist and release links on queued songs",
        sql: "ALTER TABLE playback_queue ADD COLUMN pages TEXT;",
    },
    Migration {
        version: 3,
        name: "waveforms measured by RMS instead of peaks",
        // Stored waveforms are only a cache; each is measured again the next
        // time its song plays.
        sql: "DELETE FROM playback_waveforms;",
    },
    Migration {
        version: 4,
        name: "waveforms for streams",
        // Keyed by the cleaned page link, never by the short-lived media URL
        // yt-dlp hands out. Only a cache, trimmed to the newest few thousand.
        sql: "
        CREATE TABLE playback_stream_waveforms (
            url         TEXT PRIMARY KEY,
            duration    REAL NOT NULL,
            loudness    REAL,
            peaks       BLOB NOT NULL,
            measured_at INTEGER NOT NULL
        );
    ",
    },
    Migration {
        version: 5,
        name: "play log",
        sql: crate::plays::MIGRATION_SQL,
    },
    Migration {
        version: 6,
        name: "play counts brought in from another player",
        sql: crate::plays::IMPORTED_SQL,
    },
    Migration {
        version: 7,
        name: "dated plays brought in from another service",
        sql: crate::plays::IMPORTED_PLAYS_SQL,
    },
    Migration {
        version: 8,
        name: "waveforms keep the bass too",
        // The low end, for the React feature. Only a cache: each waveform is
        // measured again, with its bass, the next time its song plays.
        sql: "
        ALTER TABLE playback_waveforms ADD COLUMN bass BLOB;
        ALTER TABLE playback_stream_waveforms ADD COLUMN bass BLOB;
        DELETE FROM playback_waveforms;
        DELETE FROM playback_stream_waveforms;
    ",
    },
    Migration {
        version: 9,
        name: "waveforms keep the highs too",
        // For the React feature's edge light. Only a cache, measured again on the next play.
        sql: "
        ALTER TABLE playback_waveforms ADD COLUMN treble BLOB;
        ALTER TABLE playback_stream_waveforms ADD COLUMN treble BLOB;
        DELETE FROM playback_waveforms;
        DELETE FROM playback_stream_waveforms;
    ",
    },
    Migration {
        version: 10,
        name: "history of everything that started playing",
        sql: crate::plays::HISTORY_SQL,
    },
    Migration {
        version: 11,
        name: "how long each play was really heard",
        sql: crate::plays::HEARD_SQL,
    },
    Migration {
        version: 12,
        name: "what was deleted from History",
        sql: crate::forget::FORGOTTEN_SQL,
    },
];

/// Autoplay's column is numbered on its own, apart from [`MIGRATIONS`]:
/// several changes to playback were in flight at once, and a number applied
/// out of order would have skipped the ones below it.
const AUTOPLAY_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "which queued songs Autoplay added",
        sql: "ALTER TABLE playback_queue ADD COLUMN autoplay INTEGER NOT NULL DEFAULT 0;",
    },
    Migration {
        version: 2,
        name: "which queued songs were mixed into a shuffled playlist",
        sql: "ALTER TABLE playback_queue ADD COLUMN suggested INTEGER NOT NULL DEFAULT 0;",
    },
];

/// Numbered on its own too, for the same reason.
const MID_MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "waveforms keep the mids too",
    // For moving without bass. Only a cache, measured again on the next play.
    sql: "
    ALTER TABLE playback_waveforms ADD COLUMN mid BLOB;
    ALTER TABLE playback_stream_waveforms ADD COLUMN mid BLOB;
    DELETE FROM playback_waveforms;
    DELETE FROM playback_stream_waveforms;
",
}];

/// And this one. Nothing is deleted: a waveform from before is shown until its
/// song plays and is measured again.
const SHAPE_MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "which way each waveform was measured",
    sql: "
    ALTER TABLE playback_waveforms ADD COLUMN shape INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE playback_stream_waveforms ADD COLUMN shape INTEGER NOT NULL DEFAULT 0;
",
}];

/// And again. Nothing is deleted: a song measured before is measured again only
/// when it plays with one of these picked.
const MEASURE_MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "waveforms measured other ways too",
    sql: "
    ALTER TABLE playback_waveforms ADD COLUMN tops BLOB;
    ALTER TABLE playback_waveforms ADD COLUMN heard BLOB;
    ALTER TABLE playback_stream_waveforms ADD COLUMN tops BLOB;
    ALTER TABLE playback_stream_waveforms ADD COLUMN heard BLOB;
",
}];

/// Brings playback's tables up to date.
pub fn migrate(db: &murmur_core::Database) -> anyhow::Result<()> {
    db.migrate(crate::NAME, MIGRATIONS)?;
    db.migrate("playback.autoplay", AUTOPLAY_MIGRATIONS)?;
    db.migrate("playback.mids", MID_MIGRATIONS)?;
    db.migrate("playback.shape", SHAPE_MIGRATIONS)?;
    db.migrate("playback.measures", MEASURE_MIGRATIONS)
}

/// Player settings saved next to the queue.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub queue: Queue,
    pub position: f64,
    pub volume: f64,
    pub muted: bool,
    /// Where the queue was played from (the UI's own description).
    pub from: Option<serde_json::Value>,
}

impl Default for Saved {
    fn default() -> Self {
        Saved {
            queue: Queue::new(),
            position: 0.0,
            volume: 80.0,
            muted: false,
            from: None,
        }
    }
}

pub fn save_queue(conn: &mut Connection, queue: &Queue) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM playback_queue", [])?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO playback_queue
                (position, uid, kind, track_id, url, title, artist, duration, cover_url, pages,
                 autoplay, suggested)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )?;
        for (pos, item) in queue.items().iter().enumerate() {
            let (kind, track_id, url) = match &item.source {
                Source::Track { track_id } => ("track", Some(*track_id), None),
                Source::Stream { url } => ("stream", None, Some(url.as_str())),
            };
            stmt.execute(params![
                pos as i64,
                item.uid as i64,
                kind,
                track_id,
                url,
                item.title,
                item.artist,
                item.duration,
                item.cover_url,
                item.pages
                    .as_ref()
                    .and_then(|p| serde_json::to_string(p).ok()),
                item.autoplay,
                item.suggested,
            ])?;
        }
    }
    set(
        &tx,
        "current_uid",
        &queue
            .current()
            .map(|i| i.uid.to_string())
            .unwrap_or_default(),
    )?;
    set(&tx, "repeat", repeat_name(queue.repeat))?;
    let order = queue.unshuffled().map(|o| {
        o.iter()
            .map(|u| u.to_string())
            .collect::<Vec<_>>()
            .join(",")
    });
    match order {
        Some(o) => set(&tx, "unshuffled", &o)?,
        None => {
            tx.execute("DELETE FROM playback_state WHERE key = 'unshuffled'", [])?;
        }
    }
    tx.commit()
}

pub fn save_position(conn: &Connection, position: f64) -> rusqlite::Result<()> {
    set(conn, "position", &format!("{position:.3}"))
}

pub fn save_volume(conn: &Connection, volume: f64, muted: bool) -> rusqlite::Result<()> {
    set(conn, "volume", &format!("{volume:.1}"))?;
    set(conn, "muted", if muted { "1" } else { "0" })
}

pub fn save_from(conn: &Connection, from: Option<&serde_json::Value>) -> rusqlite::Result<()> {
    match from {
        Some(v) => set(conn, "from", &v.to_string()),
        None => conn
            .execute("DELETE FROM playback_state WHERE key = 'from'", [])
            .map(|_| ()),
    }
}

pub fn load(conn: &Connection) -> rusqlite::Result<Saved> {
    let mut stmt = conn.prepare(
        "SELECT uid, kind, track_id, url, title, artist, duration, cover_url, pages, autoplay,
                suggested
         FROM playback_queue ORDER BY position",
    )?;
    let rows = stmt.query_map([], |r| {
        let kind: String = r.get(1)?;
        let source = if kind == "stream" {
            Source::Stream {
                url: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
            }
        } else {
            Source::Track {
                track_id: r.get::<_, Option<i64>>(2)?.unwrap_or_default(),
            }
        };
        Ok(Item {
            uid: r.get::<_, i64>(0)? as Uid,
            source,
            title: r.get(4)?,
            artist: r.get(5)?,
            duration: r.get(6)?,
            cover_url: r.get(7)?,
            pages: r
                .get::<_, Option<String>>(8)?
                .and_then(|s| serde_json::from_str::<Pages>(&s).ok())
                .and_then(Pages::checked)
                .map(Box::new),
            autoplay: r.get(9)?,
            suggested: r.get(10)?,
        })
    })?;
    let items: Vec<Item> = rows.collect::<rusqlite::Result<_>>()?;
    let current = get(conn, "current_uid")?.and_then(|s| s.parse().ok());
    let repeat = match get(conn, "repeat")?.as_deref() {
        Some("all") => Repeat::All,
        Some("one") => Repeat::One,
        _ => Repeat::Off,
    };
    let unshuffled = get(conn, "unshuffled")?.map(|s| {
        s.split(',')
            .filter_map(|u| u.parse().ok())
            .collect::<Vec<Uid>>()
    });
    let d = Saved::default();
    Ok(Saved {
        queue: Queue::restore(items, current, unshuffled, repeat),
        position: get(conn, "position")?
            .and_then(|s| s.parse().ok())
            .filter(|p: &f64| p.is_finite() && *p >= 0.0)
            .unwrap_or(0.0),
        volume: get(conn, "volume")?
            .and_then(|s| s.parse().ok())
            .filter(|v: &f64| (0.0..=100.0).contains(v))
            .unwrap_or(d.volume),
        muted: get(conn, "muted")?.as_deref() == Some("1"),
        from: get(conn, "from")?
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .filter(serde_json::Value::is_object),
    })
}

fn repeat_name(r: Repeat) -> &'static str {
    match r {
        Repeat::Off => "off",
        Repeat::All => "all",
        Repeat::One => "one",
    }
}

fn set(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO playback_state (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )
    .map(|_| ())
}

fn get(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT value FROM playback_state WHERE key = ?1",
        [key],
        |r| r.get(0),
    )
    .optional()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::Rng;
    use murmur_core::Database;

    #[test]
    fn queue_and_settings_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let mut q = Queue::new();
        let mut stream = Item::new(Source::Stream {
            url: "https://soundcloud.com/a/b".into(),
        });
        stream.title = Some("Stream".into());
        stream.cover_url = Some("https://i1.sndcdn.com/x.jpg".into());
        stream.pages = Pages {
            artist: Some(link("soundcloud", "a")),
            release: Some(link("soundcloud", "a/sets/b")),
            artists: vec![],
        }
        .checked()
        .map(Box::new);
        q.replace(
            vec![
                Item::new(Source::Track { track_id: 1 }),
                stream,
                Item::new(Source::Track { track_id: 3 }),
            ],
            1,
            &mut Rng::seeded(1),
        );
        q.add_autoplay(vec![Item::new(Source::Track { track_id: 4 })]);
        q.repeat = Repeat::One;
        q.set_shuffle(true, &mut Rng::seeded(5));
        {
            let db = Database::open(&path).unwrap();
            migrate(&db).unwrap();
            save_queue(&mut db.conn(), &q).unwrap();
            save_position(&db.conn(), 42.5).unwrap();
            save_volume(&db.conn(), 55.0, true).unwrap();
            save_from(&db.conn(), Some(&serde_json::json!({"screen": "playlist"}))).unwrap();
        }
        let db = Database::open(&path).unwrap();
        migrate(&db).unwrap();
        let s = load(&db.conn()).unwrap();
        assert_eq!(s.queue, q);
        assert_eq!(s.queue.current().unwrap().title.as_deref(), Some("Stream"));
        assert_eq!(s.position, 42.5);
        assert_eq!(s.volume, 55.0);
        assert!(s.muted);
        assert_eq!(s.from, Some(serde_json::json!({"screen": "playlist"})));
        save_from(&db.conn(), None).unwrap();
        assert_eq!(load(&db.conn()).unwrap().from, None);
    }

    fn link(site: &str, id: &str) -> crate::queue::PageLink {
        crate::queue::PageLink {
            site: site.into(),
            id: id.into(),
        }
    }

    #[test]
    fn only_well_formed_page_links_are_kept() {
        let p = Pages {
            artist: Some(link("youtube", "UCWHyQ2-tYWMrWCZH_fpRjDA")),
            release: Some(link("example", "x")),
            artists: vec![
                crate::queue::Credit {
                    text: "JID".into(),
                    page: Some(link("youtube", "--a b")),
                },
                crate::queue::Credit {
                    text: " & ".into(),
                    page: None,
                },
            ],
        }
        .checked()
        .unwrap();
        assert!(p.release.is_none());
        // No credit kept a link, so the line falls back to the artist.
        assert!(p.artists.is_empty());
        assert!(Pages::default().checked().is_none());
    }

    #[test]
    fn nothing_saved_gives_defaults() {
        let db = Database::open_in_memory().unwrap();
        migrate(&db).unwrap();
        let s = load(&db.conn()).unwrap();
        assert_eq!(s, Saved::default());
    }
}
