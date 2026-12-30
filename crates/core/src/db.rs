//! SQLite access and per-module migrations.
//!
//! The database is the source of truth for the whole app. Every schema change
//! is a numbered migration owned by one module (or the core), applied once and
//! recorded in `schema_migrations`.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use anyhow::{bail, Context, Result};
use rusqlite::Connection;

pub struct Migration {
    pub version: u32,
    pub name: &'static str,
    pub sql: &'static str,
}

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Database> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("opening database {}", path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Database> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Database> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                module     TEXT NOT NULL,
                version    INTEGER NOT NULL,
                name       TEXT NOT NULL,
                applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
                PRIMARY KEY (module, version)
            );",
        )?;
        let db = Database {
            conn: Mutex::new(conn),
        };
        db.migrate("core", crate::tracks::MIGRATIONS)?;
        db.migrate("core.settings", crate::settings::MIGRATIONS)?;
        db.migrate("core.files", crate::files::MIGRATIONS)?;
        db.migrate("core.left_out", crate::files::LEFT_OUT_MIGRATIONS)?;
        db.migrate("core.privacy", crate::privacy::MIGRATIONS)?;
        db.migrate("core.trash", crate::trash::MIGRATIONS)?;
        db.migrate("core.merge", crate::merge::MIGRATIONS)?;
        db.migrate("core.archive", crate::archive::MIGRATIONS)?;
        db.migrate("core.other_copy", crate::other_copy::MIGRATIONS)?;
        Ok(db)
    }

    /// Locks the connection. Queries here are small, so the lock is held briefly.
    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Applies the module's migrations that haven't run yet, in order, each in a transaction.
    pub fn migrate(&self, module: &str, migrations: &[Migration]) -> Result<()> {
        let mut conn = self.conn();
        let current: u32 = conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations WHERE module = ?1",
            [module],
            |r| r.get(0),
        )?;
        let mut last = 0;
        for m in migrations {
            if m.version <= last {
                bail!("{module} migrations must have increasing versions");
            }
            last = m.version;
            if m.version <= current {
                continue;
            }
            let tx = conn.transaction()?;
            tx.execute_batch(m.sql)
                .with_context(|| format!("{module} migration {} ({})", m.version, m.name))?;
            tx.execute(
                "INSERT INTO schema_migrations (module, version, name) VALUES (?1, ?2, ?3)",
                rusqlite::params![module, m.version, m.name],
            )?;
            tx.commit()?;
            tracing::info!(
                module,
                version = m.version,
                name = m.name,
                "applied migration"
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: &[Migration] = &[
        Migration {
            version: 1,
            name: "a",
            sql: "CREATE TABLE a (x INTEGER);",
        },
        Migration {
            version: 2,
            name: "b",
            sql: "ALTER TABLE a ADD COLUMN y INTEGER;",
        },
    ];

    #[test]
    fn migrations_apply_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        {
            let db = Database::open(&path).unwrap();
            db.migrate("m", M).unwrap();
        }
        let db = Database::open(&path).unwrap();
        db.migrate("m", M).unwrap(); // would fail if v2 ran twice
        let n: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM schema_migrations WHERE module='m'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 2);
    }
}
