//! The battle tables: a battle, its items (JSON as the UI sent them, in
//! order) and its picks. The ranking and the next pair are worked out from
//! the picks each time (see `rank`), so they never go stale.

use murmur_core::Migration;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

use crate::rank::{self, Standing, Vote};

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "battles",
    sql: "
    CREATE TABLE battles (
        id          INTEGER PRIMARY KEY,
        kind        TEXT NOT NULL CHECK (kind IN ('songs', 'albums')),
        title       TEXT NOT NULL,
        -- Where it was started from, as the UI names it (\"playlist:12\"),
        -- so starting again there can pick it back up.
        source      TEXT NOT NULL,
        created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        finished_at TEXT
    );
    CREATE INDEX battles_source ON battles (source, finished_at);
    CREATE TABLE battle_items (
        battle_id INTEGER NOT NULL REFERENCES battles (id) ON DELETE CASCADE,
        idx       INTEGER NOT NULL,
        item      TEXT NOT NULL,
        PRIMARY KEY (battle_id, idx)
    );
    CREATE TABLE battle_votes (
        id        INTEGER PRIMARY KEY,
        battle_id INTEGER NOT NULL REFERENCES battles (id) ON DELETE CASCADE,
        a         INTEGER NOT NULL,
        b         INTEGER NOT NULL,
        -- a or b; NULL when the pair was skipped.
        winner    INTEGER,
        at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    CREATE INDEX battle_votes_battle ON battle_votes (battle_id, id);
",
}];

/// Most items in one battle. Past this, a ranking takes too many picks to
/// be fun anyway.
pub const MAX_ITEMS: usize = 500;
/// Largest item, as JSON.
pub const MAX_ITEM_BYTES: usize = 16 * 1024;
const MAX_TEXT: usize = 300;

#[derive(Debug)]
pub enum Error {
    NotFound(String),
    Invalid(String),
    Db(String),
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Db(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Songs,
    Albums,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Songs => "songs",
            Kind::Albums => "albums",
        }
    }

    fn parse(s: &str) -> Kind {
        if s == "albums" {
            Kind::Albums
        } else {
            Kind::Songs
        }
    }
}

/// A battle as the API shows it.
#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub id: i64,
    pub kind: Kind,
    pub title: String,
    pub source: String,
    pub items: Vec<Value>,
    /// Pairs decided (skips not counted).
    pub picks: usize,
    /// Pairs skipped.
    pub skips: usize,
    /// Picks after which the ranking counts as settled.
    pub target: usize,
    /// The pair to show now, by place in `items`; null once every pair has
    /// been met.
    pub pair: Option<[usize; 2]>,
    /// Strongest first.
    pub ranking: Vec<Standing>,
    pub finished: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// A battle in a list: no items or ranking.
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub id: i64,
    pub kind: Kind,
    pub title: String,
    pub source: String,
    pub items: usize,
    pub picks: usize,
    pub target: usize,
    pub finished: bool,
    pub updated_at: String,
}

fn clip(s: &str) -> String {
    s.trim().chars().take(MAX_TEXT).collect()
}

/// Starts a battle. Items must be JSON objects, at least two.
pub fn create(
    conn: &mut Connection,
    kind: Kind,
    title: &str,
    source: &str,
    items: &[Value],
) -> Result<View> {
    if items.len() < 2 {
        return Err(Error::Invalid("a battle needs at least two items".into()));
    }
    if items.len() > MAX_ITEMS {
        return Err(Error::Invalid(format!(
            "a battle can have at most {MAX_ITEMS} items"
        )));
    }
    let mut texts = Vec::with_capacity(items.len());
    for it in items {
        if !it.is_object() {
            return Err(Error::Invalid("each item is a JSON object".into()));
        }
        let t = it.to_string();
        if t.len() > MAX_ITEM_BYTES {
            return Err(Error::Invalid("an item is too large".into()));
        }
        texts.push(t);
    }
    let title = clip(title);
    let source = clip(source);
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO battles (kind, title, source) VALUES (?1, ?2, ?3)",
        params![kind.as_str(), title, source],
    )?;
    let id = tx.last_insert_rowid();
    {
        let mut ins =
            tx.prepare("INSERT INTO battle_items (battle_id, idx, item) VALUES (?1, ?2, ?3)")?;
        for (i, t) in texts.iter().enumerate() {
            ins.execute(params![id, i as i64, t])?;
        }
    }
    tx.commit()?;
    get(conn, id)
}

fn votes(conn: &Connection, id: i64) -> Result<Vec<Vote>> {
    let mut stmt =
        conn.prepare("SELECT a, b, winner FROM battle_votes WHERE battle_id = ?1 ORDER BY id")?;
    let rows = stmt.query_map([id], |r| {
        Ok(Vote {
            a: r.get::<_, i64>(0)? as usize,
            b: r.get::<_, i64>(1)? as usize,
            winner: r.get::<_, Option<i64>>(2)?.map(|w| w as usize),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

struct Head {
    kind: Kind,
    title: String,
    source: String,
    finished: bool,
    created_at: String,
    updated_at: String,
}

fn head(conn: &Connection, id: i64) -> Result<Head> {
    conn.query_row(
        "SELECT kind, title, source, finished_at IS NOT NULL, created_at, updated_at
         FROM battles WHERE id = ?1",
        [id],
        |r| {
            Ok(Head {
                kind: Kind::parse(&r.get::<_, String>(0)?),
                title: r.get(1)?,
                source: r.get(2)?,
                finished: r.get(3)?,
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(format!("no battle {id}")))
}

fn count_items(conn: &Connection, id: i64) -> Result<usize> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM battle_items WHERE battle_id = ?1",
        [id],
        |r| r.get::<_, i64>(0),
    )? as usize)
}

/// The seed for a battle's next pair: the same battle with the same picks
/// always shows the same pair.
fn seed(id: i64, votes: usize) -> u64 {
    (id as u64).wrapping_mul(0x2545_F491_4F6C_DD1D) ^ votes as u64
}

pub fn get(conn: &Connection, id: i64) -> Result<View> {
    let h = head(conn, id)?;
    let mut stmt =
        conn.prepare("SELECT item FROM battle_items WHERE battle_id = ?1 ORDER BY idx")?;
    let items: Vec<Value> = stmt
        .query_map([id], |r| r.get::<_, String>(0))?
        .map(|t| t.map(|t| serde_json::from_str(&t).unwrap_or(Value::Null)))
        .collect::<rusqlite::Result<_>>()?;
    let votes = votes(conn, id)?;
    let n = items.len();
    let picks = votes.iter().filter(|v| v.winner.is_some()).count();
    Ok(View {
        id,
        kind: h.kind,
        title: h.title,
        source: h.source,
        picks,
        skips: votes.len() - picks,
        target: rank::target(n),
        pair: rank::next_pair(n, &votes, seed(id, votes.len())).map(|(a, b)| [a, b]),
        ranking: rank::ranking(n, &votes),
        finished: h.finished,
        created_at: h.created_at,
        updated_at: h.updated_at,
        items,
    })
}

/// The newest battle started from `source` that isn't finished, to pick up.
pub fn open_for(conn: &Connection, source: &str) -> Result<Option<Summary>> {
    let id: Option<i64> = conn
        .query_row(
            "SELECT id FROM battles WHERE source = ?1 AND finished_at IS NULL
             ORDER BY updated_at DESC, id DESC LIMIT 1",
            [source],
            |r| r.get(0),
        )
        .optional()?;
    id.map(|id| summary(conn, id)).transpose()
}

pub fn summary(conn: &Connection, id: i64) -> Result<Summary> {
    let h = head(conn, id)?;
    let n = count_items(conn, id)?;
    let picks: i64 = conn.query_row(
        "SELECT COUNT(*) FROM battle_votes WHERE battle_id = ?1 AND winner IS NOT NULL",
        [id],
        |r| r.get(0),
    )?;
    Ok(Summary {
        id,
        kind: h.kind,
        title: h.title,
        source: h.source,
        items: n,
        picks: picks as usize,
        target: rank::target(n),
        finished: h.finished,
        updated_at: h.updated_at,
    })
}

/// Every battle, newest first.
pub fn list(conn: &Connection) -> Result<Vec<Summary>> {
    let mut stmt = conn.prepare("SELECT id FROM battles ORDER BY updated_at DESC, id DESC")?;
    let ids: Vec<i64> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    ids.into_iter().map(|id| summary(conn, id)).collect()
}

fn touch(conn: &Connection, id: i64) -> Result<()> {
    conn.execute(
        "UPDATE battles SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

/// Records a pick between `a` and `b`: `winner` is one of them, or `None`
/// to skip the pair. Picking again in a finished battle opens it again.
pub fn pick(
    conn: &mut Connection,
    id: i64,
    a: usize,
    b: usize,
    winner: Option<usize>,
) -> Result<View> {
    let n = {
        head(conn, id)?;
        count_items(conn, id)?
    };
    if a >= n || b >= n || a == b {
        return Err(Error::Invalid("not a pair in this battle".into()));
    }
    if let Some(w) = winner {
        if w != a && w != b {
            return Err(Error::Invalid("the winner is one of the pair".into()));
        }
    }
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO battle_votes (battle_id, a, b, winner) VALUES (?1, ?2, ?3, ?4)",
        params![id, a as i64, b as i64, winner.map(|w| w as i64)],
    )?;
    tx.execute("UPDATE battles SET finished_at = NULL WHERE id = ?1", [id])?;
    touch(&tx, id)?;
    tx.commit()?;
    get(conn, id)
}

/// Takes back the last pick (or skip). Nothing to take back is fine.
pub fn undo(conn: &mut Connection, id: i64) -> Result<View> {
    head(conn, id)?;
    conn.execute(
        "DELETE FROM battle_votes WHERE id =
           (SELECT MAX(id) FROM battle_votes WHERE battle_id = ?1)",
        [id],
    )?;
    touch(conn, id)?;
    get(conn, id)
}

/// Marks a battle finished: starting from its source again starts a new one.
pub fn finish(conn: &Connection, id: i64) -> Result<View> {
    head(conn, id)?;
    conn.execute(
        "UPDATE battles SET finished_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
        [id],
    )?;
    get(conn, id)
}

pub fn delete(conn: &Connection, id: i64) -> Result<()> {
    let n = conn.execute("DELETE FROM battles WHERE id = ?1", [id])?;
    if n == 0 {
        return Err(Error::NotFound(format!("no battle {id}")));
    }
    Ok(())
}

/// Suggested ratings for every item, in item order, from the ranking and
/// the ratings the user already gave (`anchors`: item place, rating).
pub fn suggest(conn: &Connection, id: i64, anchors: &[(usize, f64)]) -> Result<Vec<f64>> {
    head(conn, id)?;
    let n = count_items(conn, id)?;
    let s = rank::strengths(n, &votes(conn, id)?);
    Ok(rank::suggest(&s, anchors))
}

#[cfg(test)]
mod tests {
    use super::*;
    use murmur_core::Database;
    use serde_json::json;

    fn db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.migrate(crate::NAME, MIGRATIONS).unwrap();
        db
    }

    fn items(n: usize) -> Vec<Value> {
        (0..n)
            .map(|i| json!({ "title": format!("song {i}") }))
            .collect()
    }

    #[test]
    fn create_needs_two_objects() {
        let db = db();
        let mut c = db.conn();
        assert!(matches!(
            create(&mut c, Kind::Songs, "x", "s", &items(1)),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            create(&mut c, Kind::Songs, "x", "s", &[json!(1), json!(2)]),
            Err(Error::Invalid(_))
        ));
        let v = create(&mut c, Kind::Songs, "Mix", "playlist:1", &items(3)).unwrap();
        assert_eq!(v.items.len(), 3);
        assert_eq!(v.items[1]["title"], "song 1");
        assert_eq!(v.target, 3);
        assert!(v.pair.is_some());
        assert_eq!(v.picks, 0);
    }

    #[test]
    fn picks_skips_and_undo() {
        let db = db();
        let mut c = db.conn();
        let v = create(&mut c, Kind::Songs, "Mix", "s", &items(4)).unwrap();
        let [a, b] = v.pair.unwrap();
        let v = pick(&mut c, v.id, a, b, Some(b)).unwrap();
        assert_eq!(v.picks, 1);
        assert_eq!(v.ranking[0].index, b);
        let [a2, b2] = v.pair.unwrap();
        assert_ne!((a2.min(b2), a2.max(b2)), (a.min(b), a.max(b)));
        let v = pick(&mut c, v.id, a2, b2, None).unwrap();
        assert_eq!((v.picks, v.skips), (1, 1));
        let v = undo(&mut c, v.id).unwrap();
        assert_eq!((v.picks, v.skips), (1, 0));
        assert_eq!(v.pair, Some([a2, b2]), "the same pair comes back");
        assert!(matches!(
            pick(&mut c, v.id, 0, 9, Some(0)),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            pick(&mut c, v.id, 0, 1, Some(2)),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn open_battles_are_found_by_source_until_finished() {
        let db = db();
        let mut c = db.conn();
        assert!(open_for(&c, "playlist:1").unwrap().is_none());
        let v = create(&mut c, Kind::Songs, "Mix", "playlist:1", &items(3)).unwrap();
        assert_eq!(open_for(&c, "playlist:1").unwrap().unwrap().id, v.id);
        finish(&c, v.id).unwrap();
        assert!(open_for(&c, "playlist:1").unwrap().is_none());
        assert_eq!(list(&c).unwrap().len(), 1);
        delete(&c, v.id).unwrap();
        assert!(list(&c).unwrap().is_empty());
        assert!(matches!(get(&c, v.id), Err(Error::NotFound(_))));
    }

    #[test]
    fn suggestions_follow_the_ranking() {
        let db = db();
        let mut c = db.conn();
        let v = create(&mut c, Kind::Songs, "Mix", "s", &items(3)).unwrap();
        pick(&mut c, v.id, 0, 1, Some(0)).unwrap();
        pick(&mut c, v.id, 1, 2, Some(1)).unwrap();
        let s = suggest(&c, v.id, &[]).unwrap();
        assert!(s[0] > s[1] && s[1] > s[2], "{s:?}");
        assert_eq!(s[0], 9.0);
        assert_eq!(s[2], 4.0);
    }
}
