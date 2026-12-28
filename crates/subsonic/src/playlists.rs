//! Murmur's playlists for phone apps. Reading goes to the playlists table;
//! every change goes through the playlists module's own routes. Auto
//! playlists are shown too, but only their rules can change them.
//!
//! A phone may not see every song of a playlist (one with no file and no
//! link left). Those are never dropped: they keep their place.

use std::collections::{HashMap, HashSet};

use axum::http::StatusCode;
use serde_json::{json, Value};

use crate::catalog::Catalog;
use crate::reply::Fail;
use crate::{lock, shape, store, Marks, Subsonic};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Id {
    /// One the user made.
    Own(i64),
    /// One that follows rules.
    Auto(i64),
}

/// `pl-3`, `ap-2`, either with a version after `_` (cover IDs carry one, so
/// apps fetch the picture again when the playlist changed).
pub fn parse(id: &str) -> Option<Id> {
    let id = id.split('_').next().unwrap_or(id);
    if let Some(n) = id.strip_prefix("ap-") {
        return n.parse().ok().map(Id::Auto);
    }
    id.strip_prefix("pl-")?.parse().ok().map(Id::Own)
}

pub struct List {
    pub id: Id,
    pub name: String,
    comment: Option<String>,
    created: Value,
    changed: Value,
    /// Songs phones can see, in order.
    pub songs: Vec<i64>,
}

impl List {
    pub fn key(&self) -> String {
        match self.id {
            Id::Own(n) => format!("pl-{n}"),
            Id::Auto(n) => format!("ap-{n}"),
        }
    }

    pub fn view(&self, c: &Catalog, owner: &str) -> Value {
        let duration: f64 = self
            .songs
            .iter()
            .filter_map(|id| c.song(*id)?.duration)
            .sum();
        let version: String = self
            .changed
            .as_str()
            .unwrap_or("")
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        json!({
            "id": self.key(),
            "name": self.name,
            "comment": self.comment.as_deref().unwrap_or(""),
            "owner": owner,
            "public": false,
            "readonly": matches!(self.id, Id::Auto(_)),
            "songCount": self.songs.len(),
            "duration": duration.round() as i64,
            "created": self.created,
            "changed": self.changed,
            "coverArt": format!("{}_{version}", self.key()),
        })
    }

    pub fn with_songs(&self, c: &Catalog, m: &Marks, owner: &str) -> Value {
        let mut v = self.view(c, owner);
        v["entry"] = self
            .songs
            .iter()
            .filter_map(|id| Some(shape::song(c, m, c.song(*id)?)))
            .collect();
        v
    }
}

/// What another module answered, as the protocol says it.
pub fn said((status, message): (StatusCode, String)) -> Fail {
    match status {
        StatusCode::NOT_FOUND => Fail::new(70, message),
        _ => Fail::generic(message),
    }
}

/// The order a playlist gets when an app sends a whole new list: hidden
/// songs stay where they are, and the rest fill the other places in the
/// order given.
fn arrange(now: &[(i64, i64)], hidden: &HashSet<i64>, wanted: &[i64]) -> Vec<i64> {
    let entry: HashMap<i64, i64> = now.iter().map(|(e, t)| (*t, *e)).collect();
    let mut rest = wanted.iter().filter_map(|t| entry.get(t).copied());
    let mut out: Vec<i64> = now
        .iter()
        .filter_map(|(e, t)| {
            if hidden.contains(t) {
                Some(*e)
            } else {
                rest.next()
            }
        })
        .collect();
    out.extend(rest);
    out
}

impl Subsonic {
    /// Every playlist, by name, auto playlists last.
    pub(crate) async fn playlists(&self, c: &Catalog) -> Vec<List> {
        let mut out = Vec::new();
        if let Ok(v) = self.ask("GET", "/api/playlists", None).await {
            let mut entries =
                store::playlist_entries(&self.inner.ctx.db.conn()).unwrap_or_default();
            for p in v["playlists"].as_array().into_iter().flatten() {
                if let Some(id) = p["id"].as_i64() {
                    out.push(own(c, p, entries.remove(&id).unwrap_or_default()));
                }
            }
        }
        out.sort_by_cached_key(|l: &List| l.name.to_lowercase());
        let mut autos = Vec::new();
        if let Ok(v) = self.ask("GET", "/api/autoplaylists", None).await {
            for p in v["auto_playlists"].as_array().into_iter().flatten() {
                // One that can't be worked out now has nothing to play.
                if p["problem"].is_null() {
                    if let Some(id) = p["id"].as_i64() {
                        autos.extend(self.auto(c, id).await);
                    }
                }
            }
        }
        autos.sort_by_cached_key(|l: &List| l.name.to_lowercase());
        out.extend(autos);
        out
    }

    async fn auto(&self, c: &Catalog, id: i64) -> Result<List, Fail> {
        let v = self
            .ask("GET", &format!("/api/autoplaylists/{id}"), None)
            .await
            .map_err(said)?;
        Ok(List {
            id: Id::Auto(id),
            name: v["name"].as_str().unwrap_or("").to_string(),
            comment: Some("Fills itself by its rules in Murmur".into()),
            created: v["created_at"].clone(),
            changed: v["updated_at"].clone(),
            songs: v["tracks"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|t| t["id"].as_i64())
                .filter(|t| c.song(*t).is_some())
                .collect(),
        })
    }

    pub(crate) async fn playlist(&self, c: &Catalog, id: Id) -> Result<List, Fail> {
        match id {
            Id::Auto(n) => self.auto(c, n).await,
            Id::Own(n) => {
                let v = self
                    .ask("GET", &format!("/api/playlists/{n}"), None)
                    .await
                    .map_err(said)?;
                let entries = v["entries"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|e| Some((e["entry_id"].as_i64()?, e["track"]["id"].as_i64()?)))
                    .collect();
                Ok(own(c, &v, entries))
            }
        }
    }

    fn entries(&self, id: i64) -> Vec<(i64, i64)> {
        store::playlist_entries(&self.inner.ctx.db.conn())
            .unwrap_or_default()
            .remove(&id)
            .unwrap_or_default()
    }

    pub(crate) async fn new_playlist(&self, name: &str) -> Result<i64, Fail> {
        let v = self
            .ask("POST", "/api/playlists", Some(json!({ "name": name })))
            .await
            .map_err(said)?;
        v["id"]
            .as_i64()
            .ok_or_else(|| Fail::generic("the playlist wasn't made"))
    }

    pub(crate) async fn edit_playlist(
        &self,
        id: i64,
        name: Option<&str>,
        comment: Option<&str>,
    ) -> Result<(), Fail> {
        let mut b = json!({});
        if let Some(n) = name.filter(|n| !n.trim().is_empty()) {
            b["name"] = json!(n);
        }
        if let Some(d) = comment {
            b["description"] = json!(d);
        }
        self.ask("PATCH", &format!("/api/playlists/{id}"), Some(b))
            .await
            .map_err(said)?;
        Ok(())
    }

    pub(crate) async fn add_songs(&self, id: i64, songs: &[i64]) -> Result<(), Fail> {
        if songs.is_empty() {
            return Ok(());
        }
        let b = json!({ "track_ids": songs });
        self.ask("POST", &format!("/api/playlists/{id}/tracks"), Some(b))
            .await
            .map_err(said)?;
        Ok(())
    }

    pub(crate) async fn take_out(&self, id: i64, songs: &HashSet<i64>) -> Result<(), Fail> {
        let entries: Vec<i64> = self
            .entries(id)
            .into_iter()
            .filter(|(_, t)| songs.contains(t))
            .map(|(e, _)| e)
            .collect();
        if entries.is_empty() {
            return Ok(());
        }
        let b = json!({ "entry_ids": entries });
        self.ask(
            "POST",
            &format!("/api/playlists/{id}/entries/remove"),
            Some(b),
        )
        .await
        .map_err(said)?;
        Ok(())
    }

    /// Makes the playlist these songs in this order (hidden songs stay).
    pub(crate) async fn replace_songs(
        &self,
        c: &Catalog,
        id: i64,
        wanted: &[i64],
    ) -> Result<(), Fail> {
        let before = self.entries(id);
        let gone: HashSet<i64> = before
            .iter()
            .map(|(_, t)| *t)
            .filter(|t| c.song(*t).is_some() && !wanted.contains(t))
            .collect();
        // Added first, so nothing is lost if the rest fails.
        self.add_songs(id, wanted).await?;
        self.take_out(id, &gone).await?;
        let now = self.entries(id);
        let hidden: HashSet<i64> = now
            .iter()
            .map(|(_, t)| *t)
            .filter(|t| c.song(*t).is_none())
            .collect();
        let order = arrange(&now, &hidden, wanted);
        if order.iter().ne(now.iter().map(|(e, _)| e)) {
            let b = json!({ "entry_ids": order });
            self.ask(
                "POST",
                &format!("/api/playlists/{id}/entries/order"),
                Some(b),
            )
            .await
            .map_err(said)?;
        }
        Ok(())
    }

    /// Remembers the songs as this app now has them.
    pub(crate) fn remember(&self, app: &str, id: i64, songs: Vec<i64>) {
        let mut all = lock(&self.inner.lists);
        // Only to undo a mix-up between two devices: no need to keep many.
        if all.len() > 500 {
            all.clear();
        }
        all.insert((app.to_string(), id), songs);
    }

    pub(crate) fn remembered(&self, app: &str, id: i64) -> Option<Vec<i64>> {
        lock(&self.inner.lists).get(&(app.to_string(), id)).cloned()
    }
}

fn own(c: &Catalog, p: &Value, entries: Vec<(i64, i64)>) -> List {
    List {
        id: Id::Own(p["id"].as_i64().unwrap_or(0)),
        name: p["name"].as_str().unwrap_or("").to_string(),
        comment: p["description"].as_str().map(str::to_string),
        created: p["created_at"].clone(),
        changed: p["updated_at"].clone(),
        songs: entries
            .into_iter()
            .map(|(_, t)| t)
            .filter(|t| c.song(*t).is_some())
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert_eq!(parse("pl-3"), Some(Id::Own(3)));
        assert_eq!(parse("ap-3_20261224"), Some(Id::Auto(3)));
        assert_eq!(parse("tr-3"), None);
        assert_eq!(parse("3"), None);
    }

    #[test]
    fn hidden_songs_keep_their_place() {
        // Entries 11..14 hold songs 1..4; phones can't see song 2.
        let now = [(11, 1), (12, 2), (13, 3), (14, 4)];
        let hidden = HashSet::from([2]);
        assert_eq!(arrange(&now, &hidden, &[4, 3, 1]), [14, 12, 13, 11]);
        // With fewer shown songs left, it still stays in the list.
        let now = [(12, 2), (13, 3)];
        assert_eq!(arrange(&now, &hidden, &[3]), [12, 13]);
    }
}
