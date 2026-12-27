//! Settings the user changes in the app, as opposed to the config file.
//!
//! The core only stores them: one JSON value per key. Each module owns its
//! own keys (prefixed with its name, like `downloads.on_add`), decides what
//! values are valid, and serves them through its own routes.

use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::db::Migration;

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "create settings",
    sql: "
        CREATE TABLE settings (
            key        TEXT PRIMARY KEY,
            value      TEXT NOT NULL,
            updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
        );
    ",
}];

/// The stored value, or `None` when it was never set or no longer parses
/// (for example after a module changed its values).
pub fn get<T: DeserializeOwned>(conn: &Connection, key: &str) -> rusqlite::Result<Option<T>> {
    let raw: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
}

pub fn set<T: Serialize>(conn: &Connection, key: &str, value: &T) -> rusqlite::Result<()> {
    let json = serde_json::to_string(value).expect("settings values serialize");
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value,
             updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
        params![key, json],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[test]
    fn values_round_trip_and_overwrite() {
        let db = Database::open_in_memory().unwrap();
        let c = db.conn();
        assert_eq!(get::<String>(&c, "m.k").unwrap(), None);
        set(&c, "m.k", &"ask").unwrap();
        set(&c, "m.k", &"always").unwrap();
        assert_eq!(get::<String>(&c, "m.k").unwrap().as_deref(), Some("always"));
        // A value of the wrong shape reads as unset rather than failing.
        assert_eq!(get::<u32>(&c, "m.k").unwrap(), None);
    }
}
