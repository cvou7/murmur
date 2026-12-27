//! Who an artist is, across the library, YouTube Music and SoundCloud.
//!
//! Nothing here is guessed. A page is tied to a MusicBrainz artist only:
//! - through a link MusicBrainz itself lists on exactly one artist (the
//!   artist's SoundCloud profile or YouTube channel),
//! - for a library name, when MusicBrainz has exactly one artist by that name
//!   (or alias) whose recordings include one of the library's songs under it,
//! - or when the user added a MusicBrainz link by hand.
//!
//! A library name and a site page are also tied, without MusicBrainz, when
//! Murmur downloaded one of that name's songs from the artist's own account
//! (the uploader's name is the artist's), or when the user added the link.
//!
//! Discogs is a backup: only for the one Discogs artist the user
//! linked, else the one MusicBrainz links, and only for what nothing else gave.

use std::collections::{HashMap, HashSet};

use murmur_core::pages::{artist_id, Site};
use murmur_core::source_url;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

use crate::discogs::{self, DiscogsArtist};
use crate::index::{key, Index};
use crate::mb::{self, Client, LinkKind, MbArtist, Tie};
use crate::sites::{self, Seen, Site as OnSite, SitePage};
use crate::store::{self, OwnLink};

/// How long a found artist is remembered before it's checked again.
pub const FOUND_FOR: i64 = 30 * 24 * 3600;
/// How long "not found" is remembered.
pub const NONE_FOR: i64 = 7 * 24 * 3600;
/// Most candidates checked against the library for a name.
const MAX_CANDIDATES: usize = 3;

/// The page an identity is asked for.
#[derive(Debug, Clone, PartialEq)]
pub enum PageKey {
    Local(String),
    Youtube(String),
    Soundcloud(String),
    MusicBrainz(String),
    /// A Discogs artist: another name Discogs lists, opened as its own page.
    Discogs(u64),
}

impl PageKey {
    pub fn parse(site: &str, id: &str) -> Result<PageKey, String> {
        let id = id.trim();
        match site {
            "local" => {
                if key(id).is_empty() || id.chars().count() > 300 {
                    Err("that isn't an artist name".into())
                } else {
                    Ok(PageKey::Local(id.to_string()))
                }
            }
            "youtube" => artist_id(Site::Youtube, id)
                .map(PageKey::Youtube)
                .map_err(|e| e.to_string()),
            "soundcloud" => artist_id(Site::Soundcloud, id)
                .map(PageKey::Soundcloud)
                .map_err(|e| e.to_string()),
            "musicbrainz" if mb::is_mbid(id) => Ok(PageKey::MusicBrainz(id.to_ascii_lowercase())),
            "musicbrainz" => Err("that isn't a MusicBrainz ID".into()),
            "discogs" => match id.parse::<u32>() {
                Ok(n) if n > 0 => Ok(PageKey::Discogs(n.into())),
                _ => Err("that isn't a Discogs ID".into()),
            },
            _ => Err("site must be local, youtube, soundcloud, musicbrainz or discogs".into()),
        }
    }

    /// The key it's stored under.
    pub fn db_key(&self) -> String {
        match self {
            PageKey::Local(n) => local_key(n),
            PageKey::Youtube(id) => format!("youtube:{id}"),
            PageKey::Soundcloud(id) => format!("soundcloud:{id}"),
            PageKey::MusicBrainz(id) => format!("musicbrainz:{id}"),
            PageKey::Discogs(id) => discogs_key(*id),
        }
    }
}

fn discogs_key(id: u64) -> String {
    format!("discogs:{id}")
}

pub fn local_key(name: &str) -> String {
    format!("local:{}", key(name))
}

/// The page a link the user added names, as a key: a YouTube channel, a
/// SoundCloud profile, a MusicBrainz or a Discogs artist. Other links name no page.
pub fn link_key(url: &str) -> Option<String> {
    match mb::read_link("", url)? {
        LinkKind::Youtube { channel, .. } => Some(format!("youtube:{channel}")),
        LinkKind::Soundcloud(id) => Some(format!("soundcloud:{id}")),
        LinkKind::MusicBrainz(id) => Some(format!("musicbrainz:{id}")),
        LinkKind::Other(l) => discogs::artist_id(&l.url).map(discogs_key),
    }
}

/// Most pages joined into one by the user's links (a guard, not a rule).
const MAX_JOINED: usize = 50;

/// A library song Murmur downloaded from the artist's own account.
#[derive(Debug, Clone, PartialEq)]
pub struct Evidence {
    /// The library name's key.
    pub name: String,
    pub site: Site,
    pub id: String,
}

/// The uploader's name as an artist: without " - Topic" or a "VEVO" suffix.
fn uploader_name(u: &str) -> String {
    let u = u.trim();
    let u = u.strip_suffix(" - Topic").unwrap_or(u);
    let u = u
        .strip_suffix("VEVO")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(u);
    u.trim().to_string()
}

/// Reads one download's metadata: the account it came from and that
/// account's name.
pub fn download_account(raw: &Value) -> Option<(Site, String, String)> {
    let s = |k: &str| raw.get(k).and_then(Value::as_str).map(str::to_string);
    let extractor = s("extractor_key")
        .or_else(|| s("extractor"))
        .unwrap_or_default()
        .to_ascii_lowercase();
    if extractor.starts_with("soundcloud") {
        let url = s("uploader_url")?;
        let u = url::Url::parse(&url).ok()?;
        if u.host_str()?.trim_start_matches("www.") != "soundcloud.com" {
            return None;
        }
        let segs: Vec<&str> = u.path_segments()?.filter(|x| !x.is_empty()).collect();
        let [slug] = segs.as_slice() else { return None };
        let id = artist_id(Site::Soundcloud, slug).ok()?;
        Some((Site::Soundcloud, id, uploader_name(&s("uploader")?)))
    } else if extractor.starts_with("youtube") {
        let id = artist_id(Site::Youtube, &s("channel_id")?).ok()?;
        let name = s("channel").or_else(|| s("uploader"))?;
        Some((Site::Youtube, id, uploader_name(&name)))
    } else {
        None
    }
}

/// Songs asked about for one look at an artist.
const LINKS_ASKED: usize = 3;

/// A SoundCloud profile's ID from its address.
fn profile_of(address: &str) -> Option<String> {
    let u = url::Url::parse(address).ok()?;
    if u.host_str()?.trim_start_matches("www.") != "soundcloud.com" {
        return None;
    }
    let segs: Vec<&str> = u.path_segments()?.filter(|x| !x.is_empty()).collect();
    let [slug] = segs.as_slice() else { return None };
    artist_id(Site::Soundcloud, slug).ok()
}

/// A file copied into the library has its song's link but not who put the
/// song up, which a download keeps. For this artist's songs like that, asks
/// SoundCloud, and ties the account only when its name is one of the song's
/// credited artists. A few songs at a time, each once a run; a SoundCloud that
/// doesn't answer is left for next time.
async fn tie_from_links(module: &crate::Artists, name_key: &str) -> rusqlite::Result<()> {
    let songs: Vec<(i64, String, Vec<String>)> = {
        let conn = module.db.conn();
        let lib = Library::load(&conn)?;
        let tied = lib.accounts_of(name_key);
        if tied.iter().any(|(site, _)| *site == Site::Soundcloud) {
            return Ok(());
        }
        let Some(artist) = lib.idx.by_key.get(name_key) else {
            return Ok(());
        };
        let mut stmt =
            conn.prepare("SELECT source_url FROM tracks WHERE id = ?1 AND raw_metadata IS NULL")?;
        let asked = module.asked.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::new();
        for &id in artist.tracks.iter().filter(|id| !asked.contains(id)) {
            let link: Option<String> = stmt.query_row([id], |r| r.get(0)).optional()?.flatten();
            let Some(link) = link.and_then(|l| source_url::clean(&l).ok()) else {
                continue;
            };
            if link.site.source() != "soundcloud" {
                continue;
            }
            let names = lib.idx.by_track.get(&id).cloned().unwrap_or_default();
            out.push((id, link.url, names));
            if out.len() == LINKS_ASKED {
                break;
            }
        }
        out
    };
    for (id, link, names) in songs {
        let answer = match module.sites.uploader(&link).await {
            Ok(a) => a,
            Err(e) => {
                tracing::info!(error = %e, "couldn't ask SoundCloud who put a song up");
                break;
            }
        };
        module
            .asked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id);
        let Some((uploader, address)) = answer else {
            continue;
        };
        let up = key(&uploader_name(&uploader));
        let credit = names.iter().find(|n| !up.is_empty() && key(n) == up);
        let (Some(name), Some(account)) = (credit, profile_of(&address)) else {
            continue;
        };
        let row = (name.clone(), "soundcloud".to_string(), account);
        store::save_site_credits(&module.db.conn(), id, &[row])?;
        if up == name_key {
            break;
        }
    }
    Ok(())
}

/// Every tie between a library name and a site account that the user's own
/// downloads, or the site's own credits on songs saved from it, prove.
pub fn evidence(conn: &Connection, idx: &Index) -> rusqlite::Result<Vec<Evidence>> {
    let mut stmt =
        conn.prepare("SELECT id, raw_metadata FROM tracks WHERE raw_metadata IS NOT NULL")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    let mut out: Vec<Evidence> = Vec::new();
    for row in rows {
        let (id, raw) = row?;
        let Ok(v) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let Some((site, account, uploader)) = download_account(&v) else {
            continue;
        };
        let up = key(&uploader);
        let Some(names) = idx.by_track.get(&id) else {
            continue;
        };
        if up.is_empty() || !names.iter().any(|n| key(n) == up) {
            continue;
        }
        let e = Evidence {
            name: up,
            site,
            id: account,
        };
        if !out.contains(&e) {
            out.push(e);
        }
    }
    // The pages a site credited on songs saved from it: the name must be
    // one of the song's own library credits.
    for c in store::site_credits(conn)? {
        let site = match c.site.as_str() {
            "youtube" => Site::Youtube,
            "soundcloud" => Site::Soundcloud,
            _ => continue,
        };
        let k = key(&c.name);
        let Some(names) = idx.by_track.get(&c.track_id) else {
            continue;
        };
        if k.is_empty() || !names.iter().any(|n| key(n) == k) {
            continue;
        }
        let e = Evidence {
            name: k,
            site,
            id: c.site_id,
        };
        if !out.contains(&e) {
            out.push(e);
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ShownLink {
    pub label: String,
    pub url: String,
    /// The user's own link: its ID, so it can be removed.
    pub own: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Sources {
    /// The library name to open the Local page with.
    pub local: Option<String>,
    pub youtube: Option<String>,
    pub soundcloud: Option<String>,
}

/// Another act of the same person: its own page, linked "Also known as".
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AkaPage {
    pub name: String,
    /// Where its page is: `local`, `youtube`, `soundcloud`, `musicbrainz` or `discogs`.
    pub site: &'static str,
    pub id: String,
    /// The user's own tie: its ID, so it can be removed.
    pub own: Option<i64>,
    /// Its songs in the library, by name (for "include songs by their other names").
    pub library_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Identity {
    pub name: String,
    /// `found` (a MusicBrainz artist), `none`, or `unreachable` (MusicBrainz
    /// couldn't be asked; the rest is still right).
    pub state: &'static str,
    pub mbid: Option<String>,
    /// MusicBrainz entries for names it went by before: the same artist.
    pub old_mbids: Vec<String>,
    pub disambiguation: Option<String>,
    pub sources: Sources,
    /// Every library spelling whose songs belong on the Local page.
    pub local_names: Vec<String>,
    /// Names it went by before.
    pub formerly: Vec<String>,
    /// Other names its library songs are credited under.
    pub credited_as: Vec<String>,
    pub aka: Vec<AkaPage>,
    pub genres: Vec<String>,
    pub links: Vec<ShownLink>,
    /// Some of the links, sources or names are from Discogs.
    pub from_discogs: bool,
    /// Built only from what's already known (saved links, library ties and
    /// earlier MusicBrainz answers), without asking MusicBrainz: the page can
    /// show its sources at once and ask for the full answer after.
    pub partial: bool,
}

/// MusicBrainz couldn't be reached.
#[derive(Debug)]
pub struct Unreachable(pub String);

impl From<anyhow::Error> for Unreachable {
    fn from(e: anyhow::Error) -> Self {
        Unreachable(e.to_string())
    }
}

fn fresh(l: &store::Lookup) -> bool {
    let age = store::now() - l.checked_at;
    if l.mbid.is_some() {
        age < FOUND_FOR
    } else {
        age < NONE_FOR
    }
}

/// What a lookup needs from the library, read once.
pub struct Library {
    pub idx: Index,
    pub evidence: Vec<Evidence>,
    pub links: Vec<OwnLink>,
    pub aliases: Vec<store::Alias>,
}

impl Library {
    pub fn load(conn: &Connection) -> rusqlite::Result<Library> {
        let idx = Index::load(conn)?;
        let evidence = evidence(conn, &idx)?;
        let links = store::all_links(conn)?;
        let aliases = store::all_aliases(conn)?;
        Ok(Library {
            idx,
            evidence,
            links,
            aliases,
        })
    }

    fn own_on(&self, db_key: &str) -> impl Iterator<Item = (&OwnLink, Option<LinkKind>)> {
        let k = db_key.to_string();
        self.links
            .iter()
            .filter(move |l| l.key == k)
            .map(|l| (l, mb::read_link("", &l.url)))
    }

    /// A MusicBrainz link the user added on this page.
    fn own_mbid(&self, db_key: &str) -> Option<String> {
        self.own_on(db_key).find_map(|(_, k)| match k {
            Some(LinkKind::MusicBrainz(id)) => Some(id),
            _ => None,
        })
    }

    /// Site accounts tied to a library name (own downloads, own links).
    fn accounts_of(&self, name_key: &str) -> Vec<(Site, String)> {
        let mut out: Vec<(Site, String)> = Vec::new();
        for (_, k) in self.own_on(&format!("local:{name_key}")) {
            match k {
                Some(LinkKind::Youtube { channel, .. }) => out.push((Site::Youtube, channel)),
                Some(LinkKind::Soundcloud(id)) => out.push((Site::Soundcloud, id)),
                _ => {}
            }
        }
        for e in self.evidence.iter().filter(|e| e.name == name_key) {
            out.push((e.site, e.id.clone()));
        }
        out.dedup();
        out
    }

    /// Library names tied to a site account (own downloads, own links).
    fn names_of(&self, site: Site, id: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for l in &self.links {
            let Some(name) = l.key.strip_prefix("local:") else {
                continue;
            };
            let hit = match mb::read_link("", &l.url) {
                Some(LinkKind::Youtube { channel, .. }) => site == Site::Youtube && channel == id,
                Some(LinkKind::Soundcloud(s)) => site == Site::Soundcloud && s == id,
                _ => false,
            };
            if hit && !out.iter().any(|x| x == name) {
                out.push(name.to_string());
            }
        }
        for e in &self.evidence {
            if e.site == site && e.id == id && !out.contains(&e.name) {
                out.push(e.name.clone());
            }
        }
        out
    }

    /// Every page the user's links join to these: a link joins
    /// the page it was added on and the page it names, both ways, and pages
    /// joined to a joined page are joined too. A joined site page brings the
    /// library names tied to it. Starts with `start`, in the order found.
    pub fn joined(&self, start: &[String]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for k in start {
            if !out.contains(k) {
                out.push(k.clone());
            }
        }
        let ends: Vec<(&str, String)> = self
            .links
            .iter()
            .filter_map(|l| link_key(&l.url).map(|to| (l.key.as_str(), to)))
            .collect();
        let mut i = 0;
        while i < out.len() && out.len() < MAX_JOINED {
            let k = out[i].clone();
            let mut next: Vec<String> = Vec::new();
            for (from, to) in &ends {
                if *from == k {
                    next.push(to.clone());
                } else if *to == k {
                    next.push(from.to_string());
                }
            }
            let site = if let Some(id) = k.strip_prefix("youtube:") {
                Some((Site::Youtube, id))
            } else {
                k.strip_prefix("soundcloud:")
                    .map(|id| (Site::Soundcloud, id))
            };
            if let Some((s, id)) = site {
                next.extend(
                    self.names_of(s, id)
                        .into_iter()
                        .map(|n| format!("local:{n}")),
                );
            }
            // A library name's own downloads lead on only to accounts the
            // user joined to something: the chain is still the user's.
            if let Some(n) = k.strip_prefix("local:") {
                for e in self.evidence.iter().filter(|e| e.name == n) {
                    let to = match e.site {
                        Site::Youtube => format!("youtube:{}", e.id),
                        Site::Soundcloud => format!("soundcloud:{}", e.id),
                    };
                    if ends.iter().any(|(f, t)| *f == to || *t == to) {
                        next.push(to);
                    }
                }
            }
            for n in next {
                if !out.contains(&n) {
                    out.push(n);
                }
            }
            i += 1;
        }
        out
    }

    /// The MusicBrainz artist the user's links say joined pages are: only
    /// when they name exactly one.
    fn joined_mbid(&self, joined: &[String]) -> Option<String> {
        let mut found: Vec<String> = Vec::new();
        for k in joined {
            let id = k
                .strip_prefix("musicbrainz:")
                .map(str::to_string)
                .or_else(|| self.own_mbid(k));
            if let Some(id) = id {
                if !found.contains(&id) {
                    found.push(id);
                }
            }
        }
        (found.len() == 1).then(|| found.remove(0))
    }

    /// The Discogs artist the user's links say joined pages are: only when
    /// they name exactly one.
    fn joined_discogs(&self, joined: &[String]) -> Option<u64> {
        let mut ids = joined.iter().filter_map(|k| k.strip_prefix("discogs:"));
        let id = ids.next()?.parse().ok()?;
        ids.next().is_none().then_some(id)
    }

    /// Accounts on a site joined to these pages by the user's links, the
    /// newest link first.
    fn joined_on(&self, joined: &[String], site: Site) -> Vec<String> {
        let prefix = match site {
            Site::Youtube => "youtube:",
            Site::Soundcloud => "soundcloud:",
        };
        let mut links: Vec<&OwnLink> = self
            .links
            .iter()
            .filter(|l| {
                joined.contains(&l.key) || link_key(&l.url).is_some_and(|t| joined.contains(&t))
            })
            .collect();
        links.sort_by_key(|l| std::cmp::Reverse(l.id));
        let mut out: Vec<String> = Vec::new();
        for l in links {
            for end in [link_key(&l.url), Some(l.key.clone())]
                .into_iter()
                .flatten()
            {
                if let Some(id) = end.strip_prefix(prefix) {
                    if joined.contains(&end) && !out.iter().any(|x| x == id) {
                        out.push(id.to_string());
                    }
                }
            }
        }
        out
    }

    /// Titles of the library's songs under a name, for checking recordings.
    fn titles(&self, conn: &Connection, name_key: &str) -> rusqlite::Result<Vec<String>> {
        let Some(a) = self.idx.by_key.get(name_key) else {
            return Ok(Vec::new());
        };
        let mut stmt = conn.prepare("SELECT title FROM tracks WHERE id = ?1")?;
        let mut out: Vec<String> = Vec::new();
        for id in &a.tracks {
            let t: String = stmt.query_row([id], |r| r.get(0))?;
            if !out.contains(&t) {
                out.push(t);
            }
        }
        Ok(out)
    }
}

fn site_urls(site: Site, id: &str) -> Vec<String> {
    match site {
        Site::Youtube => vec![
            format!("https://www.youtube.com/channel/{id}"),
            format!("https://music.youtube.com/channel/{id}"),
        ],
        Site::Soundcloud => vec![format!("https://soundcloud.com/{id}")],
    }
}

pub struct Resolver<'a> {
    pub db: &'a murmur_core::Database,
    pub mb: &'a Client,
    pub discogs: &'a discogs::Client,
    pub sites: &'a sites::Client,
    pub lib: &'a Library,
    /// Answer only from what's stored; never ask MusicBrainz.
    pub cached_only: bool,
    /// Ask Discogs again whatever is stored ("Look up again").
    pub refresh: bool,
    /// Set when a lookup was skipped for `cached_only`.
    pub skipped: std::sync::atomic::AtomicBool,
}

impl Resolver<'_> {
    /// Listed links worth showing: each page once, however its address is
    /// written, and none its site says is gone. Two that still work on one
    /// site are told apart by the name on the page ("Apple Music (old name)").
    async fn working(&self, listed: &[mb::Link], artist: &str) -> rusqlite::Result<Vec<mb::Link>> {
        let mut out: Vec<(mb::Link, Option<SitePage>)> = Vec::new();
        for l in listed {
            let page = SitePage::read(&l.url);
            let same = |(o, p): &(mb::Link, Option<SitePage>)| match (p, &page) {
                (Some(a), Some(b)) => a.key() == b.key(),
                _ => o.url == l.url,
            };
            if !out.iter().any(same) {
                out.push((l.clone(), page));
            }
        }
        let twice = |out: &[(mb::Link, Option<SitePage>)], site: OnSite| {
            out.iter()
                .filter(|(_, p)| p.as_ref().is_some_and(|p| p.site == site))
                .count()
                > 1
        };
        // Apple never says a page is gone, so it's only asked to tell two apart.
        let ask_apple = twice(&out, OnSite::Apple);
        let asks: Vec<SitePage> = out
            .iter()
            .filter_map(|(_, p)| p.clone())
            .filter(|p| p.site != OnSite::Apple || ask_apple)
            .collect();
        let mut seen: HashMap<String, Seen> = HashMap::new();
        let mut running = tokio::task::JoinSet::new();
        for p in asks {
            let stored = store::site_page(&self.db.conn(), &p.key())?;
            if let Some((s, at)) = stored {
                let keep = if s == Seen::Gone { NONE_FOR } else { FOUND_FOR };
                let fresh = store::now() - at < keep && !self.refresh;
                // An old answer still beats none, should the site not answer now.
                seen.insert(p.key(), s);
                if fresh {
                    continue;
                }
            }
            if self.offline() {
                continue;
            }
            let client = self.sites.clone();
            running.spawn(async move { (p.key(), client.look(&p).await) });
        }
        while let Some(done) = running.join_next().await {
            match done {
                Ok((k, Ok(s))) => {
                    store::save_site_page(&self.db.conn(), &k, &s)?;
                    seen.insert(k, s);
                }
                Ok((k, Err(e))) => tracing::info!(page = %k, error = %e, "couldn't check a link"),
                Err(e) => tracing::warn!(error = %e, "link check failed"),
            }
        }
        out.retain(|(_, p)| {
            p.as_ref()
                .is_none_or(|p| seen.get(&p.key()) != Some(&Seen::Gone))
        });
        let named: Vec<bool> = out
            .iter()
            .map(|(_, p)| p.as_ref().is_some_and(|p| twice(&out, p.site)))
            .collect();
        Ok(out
            .into_iter()
            .zip(named)
            .map(|((mut l, p), named)| {
                if let Some(Seen::There(Some(n))) =
                    p.filter(|_| named).and_then(|p| seen.get(&p.key()))
                {
                    if key(n) != key(artist) {
                        l.label = format!("{} ({n})", l.label);
                    }
                }
                l
            })
            .collect())
    }

    /// True (and noted) when MusicBrainz would be asked but mustn't be.
    fn offline(&self) -> bool {
        if self.cached_only {
            self.skipped
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.cached_only
    }

    /// The single artist MusicBrainz ties to any of these accounts.
    async fn by_accounts(
        &self,
        accounts: &[(Site, String)],
    ) -> Result<Option<String>, Unreachable> {
        if self.offline() {
            return Ok(None);
        }
        let mut found: Vec<String> = Vec::new();
        for (site, id) in accounts {
            for u in site_urls(*site, id) {
                for a in self.mb.artists_for_url(&u).await? {
                    if !found.contains(&a) {
                        found.push(a);
                    }
                }
            }
        }
        Ok((found.len() == 1).then(|| found.remove(0)))
    }

    /// The MusicBrainz artist a library name is, when certain.
    pub async fn local_tie(&self, name_key: &str) -> Result<Option<String>, Unreachable> {
        let db_key = format!("local:{name_key}");
        if let Some(id) = self.lib.own_mbid(&db_key) {
            return Ok(Some(id));
        }
        let cached =
            store::lookup(&self.db.conn(), &db_key).map_err(|e| Unreachable(e.to_string()))?;
        if let Some(l) = cached {
            // An old answer does for a first look; the full one asks again.
            if fresh(&l) || self.offline() {
                return Ok(l.mbid);
            }
        }
        let Some(artist) = self.lib.idx.by_key.get(name_key) else {
            return Ok(None);
        };
        if self.offline() {
            return Ok(None);
        }
        let accounts = self.lib.accounts_of(name_key);
        if !accounts.is_empty() {
            if let Some(id) = self.by_accounts(&accounts).await? {
                let _ = store::save_lookup(&self.db.conn(), &db_key, Some(&id), "link");
                return Ok(Some(id));
            }
        }
        let titles = self
            .lib
            .titles(&self.db.conn(), name_key)
            .map_err(|e| Unreachable(e.to_string()))?;
        let candidates: Vec<mb::Candidate> = self
            .mb
            .search(&artist.name)
            .await?
            .into_iter()
            .filter(|c| c.names.iter().any(|n| key(n) == name_key))
            .take(MAX_CANDIDATES)
            .collect();
        let mut confirmed = Vec::new();
        for c in candidates {
            if self.mb.has_recording(&c.id, &titles).await? {
                confirmed.push(c.id);
            }
        }
        let found = (confirmed.len() == 1).then(|| confirmed.remove(0));
        let how = if found.is_some() { "recording" } else { "none" };
        let _ = store::save_lookup(&self.db.conn(), &db_key, found.as_deref(), how);
        Ok(found)
    }

    /// The MusicBrainz artist a site page is, when certain.
    pub async fn site_tie(&self, site: Site, id: &str) -> Result<Option<String>, Unreachable> {
        let db_key = match site {
            Site::Youtube => format!("youtube:{id}"),
            Site::Soundcloud => format!("soundcloud:{id}"),
        };
        if let Some(id) = self.lib.own_mbid(&db_key) {
            return Ok(Some(id));
        }
        let cached =
            store::lookup(&self.db.conn(), &db_key).map_err(|e| Unreachable(e.to_string()))?;
        if let Some(l) = cached {
            // An old answer does for a first look; the full one asks again.
            if fresh(&l) || self.offline() {
                return Ok(l.mbid);
            }
        }
        if self.offline() {
            return Ok(None);
        }
        let found = self.by_accounts(&[(site, id.to_string())]).await?;
        let how = if found.is_some() { "link" } else { "none" };
        let _ = store::save_lookup(&self.db.conn(), &db_key, found.as_deref(), how);
        Ok(found)
    }

    pub async fn artist(&self, mbid: &str) -> Result<Option<MbArtist>, Unreachable> {
        let cached =
            store::mb_artist(&self.db.conn(), mbid).map_err(|e| Unreachable(e.to_string()))?;
        if let Some((a, t)) = cached {
            if store::now() - t < FOUND_FOR {
                return Ok(Some(a));
            }
            // Older than it should be, but fine for a first look.
            if self.cached_only {
                return Ok(Some(a));
            }
        }
        if self.offline() {
            return Ok(None);
        }
        let a = self.mb.artist(mbid).await?;
        if let Some(a) = &a {
            let _ = store::save_mb_artist(&self.db.conn(), a);
        }
        Ok(a)
    }

    /// The MusicBrainz artist a Discogs artist is: the only one MusicBrainz
    /// lists that Discogs link on.
    async fn discogs_tie(&self, id: u64) -> Result<Option<String>, Unreachable> {
        let db_key = discogs_key(id);
        let cached =
            store::lookup(&self.db.conn(), &db_key).map_err(|e| Unreachable(e.to_string()))?;
        if let Some(l) = cached.filter(|l| fresh(l) && !self.refresh) {
            return Ok(l.mbid);
        }
        if self.offline() {
            return Ok(None);
        }
        let mut found = self.mb.artists_for_url(&discogs::page(id)).await?;
        let found = (found.len() == 1).then(|| found.remove(0));
        let how = if found.is_some() { "link" } else { "none" };
        let _ = store::save_lookup(&self.db.conn(), &db_key, found.as_deref(), how);
        Ok(found)
    }

    /// What Discogs says about an artist. Trouble there only leaves out what
    /// Discogs would have added.
    async fn discogs_artist(&self, id: u64) -> Option<DiscogsArtist> {
        if !self.refresh {
            if let Ok(Some(a)) = store::discogs_artist(&self.db.conn(), id) {
                return a;
            }
        }
        if self.offline() {
            return None;
        }
        match self.discogs.artist(id).await {
            Ok(a) => {
                let _ = store::save_discogs_artist(&self.db.conn(), id, a.as_ref());
                a
            }
            Err(e) => {
                tracing::info!(error = %e, "Discogs lookup failed");
                None
            }
        }
    }
}

/// One of the artist's accounts on a site: the page's own, then the user's,
/// then MusicBrainz's (only when one is clearly the artist's own), then the
/// user's downloads (only when there's one).
fn pick_account(
    page: Option<&str>,
    own: &[String],
    listed: &[(String, bool)],
    downloads: &[String],
    name: Option<&str>,
) -> Option<String> {
    if let Some(p) = page {
        return Some(p.to_string());
    }
    if let Some(o) = own.first() {
        return Some(o.clone());
    }
    let music: Vec<&(String, bool)> = listed.iter().filter(|(_, m)| *m).collect();
    if music.len() == 1 {
        return Some(music[0].0.clone());
    }
    if listed.len() == 1 {
        return Some(listed[0].0.clone());
    }
    // Several listed (an old account and a new one): the one named exactly
    // like the artist is theirs now.
    if let Some(n) = name.map(key).filter(|n| !n.is_empty()) {
        let named: Vec<&(String, bool)> = listed.iter().filter(|(a, _)| key(a) == n).collect();
        if named.len() == 1 {
            return Some(named[0].0.clone());
        }
    }
    if !listed.is_empty() {
        return None;
    }
    let mut d = downloads.to_vec();
    d.dedup();
    (d.len() == 1).then(|| d.remove(0))
}

/// The Discogs artist MusicBrainz links, when it links exactly one.
fn listed_discogs(a: &MbArtist) -> Option<u64> {
    let mut ids: Vec<u64> = a
        .links
        .iter()
        .filter_map(|l| discogs::artist_id(&l.url))
        .collect();
    ids.dedup();
    (ids.len() == 1).then(|| ids[0])
}

/// What Discogs' addresses for an artist are: pages Murmur plays from, and
/// links to show. Without any MusicBrainz says ended, and without sites it
/// gives several addresses for (a band's list often has each member's).
#[derive(Default)]
struct DiscogsLinks {
    youtube: Vec<(String, bool)>,
    soundcloud: Vec<(String, bool)>,
    links: Vec<mb::Link>,
}

fn discogs_links(d: &DiscogsArtist, ended: &[String]) -> DiscogsLinks {
    // The same address, however it's written.
    let plain = |u: &str| {
        let u = u.split("://").last().unwrap_or(u);
        u.trim_start_matches("www.")
            .trim_end_matches('/')
            .to_lowercase()
    };
    let gone: Vec<String> = ended.iter().map(|u| plain(u)).collect();
    let mut out = DiscogsLinks::default();
    let mut seen: Vec<String> = Vec::new();
    for u in &d.urls {
        if gone.contains(&plain(u)) || seen.contains(&plain(u)) {
            continue;
        }
        seen.push(plain(u));
        // The kind makes only sites with a name count, never any web page.
        match mb::read_link("discogs", u) {
            Some(LinkKind::Youtube { channel, music }) => out.youtube.push((channel, music)),
            Some(LinkKind::Soundcloud(id)) => out.soundcloud.push((id, false)),
            Some(LinkKind::Other(l)) => out.links.push(l),
            _ => {}
        }
    }
    let labels: Vec<String> = out.links.iter().map(|l| l.label.clone()).collect();
    out.links
        .retain(|l| labels.iter().filter(|x| **x == l.label).count() == 1);
    out
}

/// Builds the identity for a page. MusicBrainz trouble leaves out only what
/// needed it.
pub async fn identity(
    module: &crate::Artists,
    page: &PageKey,
    name_hint: Option<&str>,
    refresh: bool,
    cached_only: bool,
) -> rusqlite::Result<Identity> {
    let db = &*module.db;
    if let PageKey::Local(n) = page {
        if !cached_only || refresh {
            tie_from_links(module, &key(n)).await?;
        }
    }
    let lib = Library::load(&db.conn())?;
    let r = Resolver {
        db,
        mb: &module.mb,
        discogs: &module.discogs,
        sites: &module.sites,
        lib: &lib,
        cached_only: cached_only && !refresh,
        refresh,
        skipped: std::sync::atomic::AtomicBool::new(false),
    };
    let page_key = page.db_key();
    if refresh {
        let conn = db.conn();
        let mut keys = vec![page_key.clone()];
        if let PageKey::Local(n) = page {
            keys.push(local_key(n));
        }
        let mbid = store::lookup(&conn, &page_key)?.and_then(|l| l.mbid);
        store::forget(&conn, &keys, mbid.as_deref())?;
        if let PageKey::MusicBrainz(m) = page {
            store::forget(&conn, &[], Some(m))?;
        }
    }

    let mut unreachable = false;
    let mut ok = |res: Result<Option<String>, Unreachable>| match res {
        Ok(v) => v,
        Err(e) => {
            tracing::info!(error = %e.0, "MusicBrainz lookup failed");
            unreachable = true;
            None
        }
    };

    // Library names and accounts the page is tied to without MusicBrainz.
    let mut local_keys: Vec<String> = Vec::new();
    let (page_site, page_account) = match page {
        PageKey::Local(n) => {
            local_keys.push(key(n));
            (None, None)
        }
        PageKey::Youtube(id) => {
            local_keys.extend(lib.names_of(Site::Youtube, id));
            (Some(Site::Youtube), Some(id.clone()))
        }
        PageKey::Soundcloud(id) => {
            local_keys.extend(lib.names_of(Site::Soundcloud, id));
            (Some(Site::Soundcloud), Some(id.clone()))
        }
        PageKey::MusicBrainz(_) | PageKey::Discogs(_) => (None, None),
    };

    // Pages the user joined to this one by hand, and their
    // library names.
    let mut start = vec![page_key.clone()];
    start.extend(local_keys.iter().map(|k| format!("local:{k}")));
    let joined = lib.joined(&start);
    for k in &joined {
        if let Some(n) = k.strip_prefix("local:") {
            if !local_keys.iter().any(|x| x == n) {
                local_keys.push(n.to_string());
            }
        }
    }
    let hand_mbid = match page {
        PageKey::MusicBrainz(_) => None,
        _ => match (lib.joined_mbid(&joined), lib.joined_discogs(&joined)) {
            (Some(m), _) => Some(m),
            // The Discogs link the user added is on one MusicBrainz artist.
            (None, Some(d)) => ok(r.discogs_tie(d).await),
            (None, None) => None,
        },
    };

    let mbid = if hand_mbid.is_some() {
        hand_mbid
    } else {
        match page {
            PageKey::Local(n) => ok(r.local_tie(&key(n)).await),
            PageKey::Youtube(id) => match ok(r.site_tie(Site::Youtube, id).await) {
                Some(t) => Some(t),
                None => single_tie(&r, &local_keys, &mut unreachable).await,
            },
            PageKey::Soundcloud(id) => match ok(r.site_tie(Site::Soundcloud, id).await) {
                Some(t) => Some(t),
                None => single_tie(&r, &local_keys, &mut unreachable).await,
            },
            PageKey::MusicBrainz(id) => Some(id.clone()),
            PageKey::Discogs(_) => None,
        }
    };

    let mut first: Option<MbArtist> = None;
    let mut current: Option<MbArtist> = None;
    if let Some(m) = &mbid {
        match r.artist(m).await {
            Ok(Some(a)) => {
                // Renamed into another artist: that one is who this is now.
                if a.renamed_into.len() == 1 {
                    match r.artist(&a.renamed_into[0].id).await {
                        Ok(Some(next)) => current = Some(next),
                        Ok(None) => {}
                        Err(_) => unreachable = true,
                    }
                }
                if current.is_none() {
                    current = Some(a.clone());
                }
                first = Some(a);
            }
            Ok(None) => {}
            Err(_) => unreachable = true,
        }
    }

    // Library names that are this artist: tied to the same MusicBrainz artist
    // (its current entry, the one it was renamed from, or old-name entries).
    if let Some(c) = &current {
        let mut ids: HashSet<String> = HashSet::from([c.id.clone()]);
        let mut names: Vec<String> = vec![c.name.clone()];
        if let Some(f) = &first {
            ids.insert(f.id.clone());
            names.push(f.name.clone());
        }
        for t in &c.renamed_from {
            ids.insert(t.id.clone());
            names.push(t.name.clone());
        }
        names.extend(c.aliases.iter().cloned());
        names.extend(c.old_aliases.iter().cloned());
        for n in names {
            let k = key(&n);
            if k.is_empty() || local_keys.contains(&k) || !lib.idx.by_key.contains_key(&k) {
                continue;
            }
            match r.local_tie(&k).await {
                Ok(Some(t)) if ids.contains(&t) => local_keys.push(k),
                Ok(_) => {}
                Err(_) => unreachable = true,
            }
        }
    }
    local_keys.retain(|k| lib.idx.by_key.contains_key(k));
    let local_names: Vec<String> = local_keys
        .iter()
        .filter_map(|k| lib.idx.by_key.get(k).map(|a| a.name.clone()))
        .collect();

    // Every page key that is this artist, for the user's links.
    let mut keys: Vec<String> = joined.clone();
    for k in &local_keys {
        let k = format!("local:{k}");
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    let joined_all = lib.joined(&keys);
    // Discogs, for what MusicBrainz doesn't have: only the one artist the
    // user linked, else the one MusicBrainz links.
    let discogs_id = lib
        .joined_discogs(&joined_all)
        .or_else(|| current.as_ref().and_then(listed_discogs));
    let on_discogs = match discogs_id {
        Some(id) => r.discogs_artist(id).await,
        None => None,
    };
    let mut backup = on_discogs
        .as_ref()
        .map(|d| discogs_links(d, current.as_ref().map_or(&[], |c| &c.ended)))
        .unwrap_or_default();
    let mut from_discogs = false;
    let own = |site: Site| -> Vec<String> { lib.joined_on(&joined_all, site) };
    let downloads = |site: Site| -> Vec<String> {
        lib.evidence
            .iter()
            .filter(|e| e.site == site && local_keys.contains(&e.name))
            .map(|e| e.id.clone())
            .collect()
    };
    let listed_yt: Vec<(String, bool)> = current
        .as_ref()
        .map(|c| c.youtube.clone())
        .unwrap_or_default();
    let listed_sc: Vec<(String, bool)> = current
        .as_ref()
        .map(|c| c.soundcloud.iter().map(|s| (s.clone(), false)).collect())
        .unwrap_or_default();
    let page_on = |s: Site| {
        (page_site == Some(s))
            .then(|| page_account.clone())
            .flatten()
    };
    let mut sources = Sources {
        local: local_names.first().cloned(),
        youtube: pick_account(
            page_on(Site::Youtube).as_deref(),
            &own(Site::Youtube),
            &listed_yt,
            &downloads(Site::Youtube),
            current.as_ref().map(|c| c.name.as_str()),
        ),
        soundcloud: pick_account(
            page_on(Site::Soundcloud).as_deref(),
            &own(Site::Soundcloud),
            &listed_sc,
            &downloads(Site::Soundcloud),
            current.as_ref().map(|c| c.name.as_str()),
        ),
    };
    // A site nothing else names a page on.
    let artist_name = current
        .as_ref()
        .map(|c| c.name.as_str())
        .or(on_discogs.as_ref().map(|d| d.name.as_str()));
    if sources.youtube.is_none() && listed_yt.is_empty() && downloads(Site::Youtube).is_empty() {
        sources.youtube = pick_account(None, &[], &backup.youtube, &[], artist_name);
        from_discogs |= sources.youtube.is_some();
    }
    if sources.soundcloud.is_none()
        && listed_sc.is_empty()
        && downloads(Site::Soundcloud).is_empty()
    {
        sources.soundcloud = pick_account(None, &[], &backup.soundcloud, &[], artist_name);
        from_discogs |= sources.soundcloud.is_some();
    }
    let mut keys = joined_all.clone();
    for k in [
        sources.youtube.as_ref().map(|y| format!("youtube:{y}")),
        sources
            .soundcloud
            .as_ref()
            .map(|s| format!("soundcloud:{s}")),
    ]
    .into_iter()
    .flatten()
    {
        if !keys.contains(&k) {
            keys.push(k);
        }
    }

    let mut links: Vec<ShownLink> = Vec::new();
    if let Some(c) = &current {
        for l in r.working(&c.links, &c.name).await? {
            links.push(ShownLink {
                label: l.label,
                url: l.url,
                own: None,
            });
        }
        links.push(ShownLink {
            label: "MusicBrainz".into(),
            url: format!("https://musicbrainz.org/artist/{}", c.id),
            own: None,
        });
    }
    for k in &keys {
        for (l, kind) in lib.own_on(k) {
            // A link added on the other page that names this one: shown
            // from here, it's that other page.
            if link_key(&l.url).as_deref() == Some(page_key.as_str()) {
                let (label, url) = if let Some(id) = l.key.strip_prefix("youtube:") {
                    (
                        "YouTube Music",
                        format!("https://music.youtube.com/channel/{id}"),
                    )
                } else if let Some(id) = l.key.strip_prefix("soundcloud:") {
                    ("SoundCloud", format!("https://soundcloud.com/{id}"))
                } else {
                    continue;
                };
                links.retain(|x| x.url.trim_end_matches('/') != url);
                links.push(ShownLink {
                    label: label.into(),
                    url,
                    own: Some(l.id),
                });
                continue;
            }
            let label = match kind {
                Some(LinkKind::MusicBrainz(_)) => "MusicBrainz".to_string(),
                Some(LinkKind::Youtube { .. }) => "YouTube Music".to_string(),
                Some(LinkKind::Soundcloud(_)) => "SoundCloud".to_string(),
                Some(LinkKind::Other(o)) => o.label,
                None => continue,
            };
            // The user's own copy of a link MusicBrainz lists replaces it, so it can be removed.
            let same = SitePage::read(&l.url);
            links.retain(|x| {
                x.url.trim_end_matches('/') != l.url.trim_end_matches('/')
                    && (same.is_none()
                        || SitePage::read(&x.url).map(|p| p.key())
                            != same.as_ref().map(|p| p.key()))
            });
            links.push(ShownLink {
                label,
                url: l.url.clone(),
                own: Some(l.id),
            });
        }
    }

    // Not worth asking about: the site is there already.
    backup
        .links
        .retain(|l| !links.iter().any(|x| x.label == l.label));
    backup.links = r
        .working(&backup.links, artist_name.unwrap_or_default())
        .await?;
    for l in &backup.links {
        // A page Murmur already has on that site is the better link.
        let have = match l.label.as_str() {
            "YouTube" => sources.youtube.is_some() || !listed_yt.is_empty(),
            "SoundCloud" => sources.soundcloud.is_some() || !listed_sc.is_empty(),
            _ => false,
        };
        if !have && !links.iter().any(|x| x.label == l.label) {
            links.push(ShownLink {
                label: l.label.clone(),
                url: l.url.clone(),
                own: None,
            });
            from_discogs = true;
        }
    }
    if let (PageKey::Discogs(id), Some(_)) = (page, &on_discogs) {
        from_discogs = true;
        if !links.iter().any(|l| l.label == "Discogs") {
            links.push(ShownLink {
                label: "Discogs".into(),
                url: discogs::page(*id),
                own: None,
            });
        }
    }

    let mut formerly: Vec<String> = Vec::new();
    if let Some(c) = &current {
        if let Some(f) = first.as_ref().filter(|f| f.id != c.id) {
            formerly.push(f.name.clone());
        }
        formerly.extend(c.renamed_from.iter().map(|t| t.name.clone()));
        formerly.extend(c.old_aliases.iter().cloned());
    }
    let mut seen = HashSet::new();
    formerly.retain(|n| seen.insert(key(n)));

    let name = current
        .as_ref()
        .map(|c| c.name.clone())
        .or_else(|| match page {
            PageKey::Local(n) => Some(lib.idx.get(n).map(|a| a.name.clone()).unwrap_or(n.clone())),
            PageKey::Discogs(_) => on_discogs.as_ref().map(|d| d.name.clone()),
            _ => None,
        })
        .or(name_hint.map(str::to_string))
        .or_else(|| local_names.first().cloned())
        .unwrap_or_default();
    let credited_as: Vec<String> = local_names
        .iter()
        .filter(|n| key(n) != key(&name) && !formerly.iter().any(|f| key(f) == key(n)))
        .cloned()
        .collect();
    let mut aka: Vec<AkaPage> = Vec::new();
    if let Some(c) = &current {
        // MusicBrainz ties a person's names through one hub (the person, or
        // the act they perform as), so a name only lists its own ties. The
        // names tied to each of them are the same person too: one hop.
        let mut group: Vec<Tie> = c.aka.clone();
        for t in &c.aka {
            match r.artist(&t.id).await {
                Ok(Some(o)) => {
                    for more in o.aka {
                        if more.id != c.id && !group.iter().any(|g| g.id == more.id) {
                            group.push(more);
                        }
                    }
                }
                Ok(None) => {}
                Err(_) => unreachable = true,
            }
        }
        for Tie { id, name } in &group {
            let k = key(name);
            let mut library_names = Vec::new();
            if lib.idx.by_key.contains_key(&k) {
                match r.local_tie(&k).await {
                    Ok(Some(t)) if &t == id => library_names.push(lib.idx.by_key[&k].name.clone()),
                    Ok(_) => {}
                    Err(_) => unreachable = true,
                }
            }
            aka.push(AkaPage {
                name: name.clone(),
                site: "musicbrainz",
                id: id.clone(),
                own: None,
                library_names,
            });
        }
    }
    let mb_names_others = !aka.is_empty();
    let mut alias_keys = keys.clone();
    if let Some(c) = &current {
        alias_keys.push(format!("musicbrainz:{}", c.id));
    }
    for al in &lib.aliases {
        let (other, other_name) = if alias_keys.contains(&al.a) {
            (&al.b, &al.b_name)
        } else if alias_keys.contains(&al.b) {
            (&al.a, &al.a_name)
        } else {
            continue;
        };
        if alias_keys.contains(other) {
            continue;
        }
        let Some((site, rest)) = other.split_once(':') else {
            continue;
        };
        let (site, id, library_names): (&'static str, String, Vec<String>) = match site {
            "local" => {
                let n = lib
                    .idx
                    .by_key
                    .get(rest)
                    .map(|a| a.name.clone())
                    .unwrap_or(other_name.clone());
                (
                    "local",
                    n.clone(),
                    lib.idx
                        .by_key
                        .contains_key(rest)
                        .then_some(n)
                        .into_iter()
                        .collect(),
                )
            }
            "soundcloud" | "youtube" => {
                let s = if site == "soundcloud" {
                    Site::Soundcloud
                } else {
                    Site::Youtube
                };
                let names = lib
                    .names_of(s, rest)
                    .iter()
                    .filter_map(|k| lib.idx.by_key.get(k).map(|a| a.name.clone()))
                    .collect();
                (
                    if site == "soundcloud" {
                        "soundcloud"
                    } else {
                        "youtube"
                    },
                    rest.to_string(),
                    names,
                )
            }
            "musicbrainz" => ("musicbrainz", rest.to_string(), Vec::new()),
            _ => continue,
        };
        aka.push(AkaPage {
            name: other_name.clone(),
            site,
            id,
            own: Some(al.id),
            library_names,
        });
    }

    // Other names from Discogs, when MusicBrainz has none for this artist.
    if let Some(d) = on_discogs.as_ref().filter(|_| !mb_names_others) {
        let mut shown: HashSet<String> = HashSet::from([key(&name), key(&d.name)]);
        shown.extend(formerly.iter().map(|n| key(n)));
        shown.extend(local_names.iter().map(|n| key(n)));
        shown.extend(aka.iter().map(|k| key(&k.name)));
        if let Some(c) = &current {
            shown.extend(c.aliases.iter().map(|n| key(n)));
        }
        for al in &d.aliases {
            let k = key(&al.name);
            if k.is_empty() || !shown.insert(k.clone()) {
                continue;
            }
            // Its library songs, only when both are the same MusicBrainz artist.
            let mut library_names = Vec::new();
            if let Some(a) = lib.idx.by_key.get(&k) {
                match (r.local_tie(&k).await, r.discogs_tie(al.id).await) {
                    (Ok(Some(x)), Ok(Some(y))) if x == y => library_names.push(a.name.clone()),
                    (Ok(_), Ok(_)) => {}
                    _ => unreachable = true,
                }
            }
            aka.push(AkaPage {
                name: al.name.clone(),
                site: "discogs",
                id: al.id.to_string(),
                own: None,
                library_names,
            });
            from_discogs = true;
        }
    }

    let mut old_mbids: Vec<String> = Vec::new();
    if let Some(c) = &current {
        old_mbids.extend(first.iter().map(|f| f.id.clone()));
        old_mbids.extend(c.renamed_from.iter().map(|t| t.id.clone()));
        old_mbids.retain(|i| *i != c.id);
        old_mbids.sort();
        old_mbids.dedup();
    }

    let partial = r.skipped.load(std::sync::atomic::Ordering::Relaxed);
    Ok(Identity {
        partial,
        state: if current.is_some() {
            "found"
        } else if unreachable {
            "unreachable"
        } else {
            "none"
        },
        mbid: current.as_ref().map(|c| c.id.clone()),
        old_mbids,
        from_discogs,
        disambiguation: current.as_ref().and_then(|c| c.disambiguation.clone()),
        genres: current
            .as_ref()
            .map(|c| c.genres.clone())
            .unwrap_or_default(),
        name,
        sources,
        local_names,
        formerly,
        credited_as,
        aka,
        links,
    })
}

/// For a site page MusicBrainz doesn't list: the artist its tied library
/// name is, when there's exactly one such name.
async fn single_tie(
    r: &Resolver<'_>,
    local_keys: &[String],
    unreachable: &mut bool,
) -> Option<String> {
    if local_keys.len() != 1 {
        return None;
    }
    match r.local_tie(&local_keys[0]).await {
        Ok(t) => t,
        Err(_) => {
            *unreachable = true;
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_download_accounts() {
        let sc = json!({"extractor_key": "Soundcloud", "uploader_url": "https://soundcloud.com/Otuka", "uploader": "Otuka"});
        assert_eq!(
            download_account(&sc),
            Some((Site::Soundcloud, "otuka".into(), "Otuka".into()))
        );
        let yt = json!({"extractor_key": "Youtube", "channel_id": "UCaaaaaaaaaaaaaaaaaaaaaa", "channel": "Kenny Mason - Topic"});
        assert_eq!(
            download_account(&yt),
            Some((
                Site::Youtube,
                "UCaaaaaaaaaaaaaaaaaaaaaa".into(),
                "Kenny Mason".into()
            ))
        );
        assert_eq!(download_account(&json!({"extractor_key": "Generic"})), None);
        let track_link = json!({"extractor_key": "Soundcloud", "uploader_url": "https://soundcloud.com/a/b", "uploader": "a"});
        assert_eq!(download_account(&track_link), None);
    }

    #[test]
    fn picks_an_account_only_when_clear() {
        let l = |v: &[(&str, bool)]| {
            v.iter()
                .map(|(a, b)| (a.to_string(), *b))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            pick_account(Some("p"), &[], &l(&[("x", true)]), &[], None),
            Some("p".into())
        );
        assert_eq!(
            pick_account(None, &["o".into()], &l(&[("x", true)]), &[], None),
            Some("o".into())
        );
        assert_eq!(
            pick_account(None, &[], &l(&[("x", false), ("y", true)]), &[], None),
            Some("y".into())
        );
        assert_eq!(
            pick_account(
                None,
                &[],
                &l(&[("x", false), ("y", false)]),
                &["d".into()],
                None
            ),
            None
        );
        assert_eq!(
            pick_account(None, &[], &[], &["d".into(), "d".into()], None),
            Some("d".into())
        );
        assert_eq!(
            pick_account(None, &[], &[], &["d".into(), "e".into()], None),
            None
        );
        // Two accounts listed: the one named like the artist.
        assert_eq!(
            pick_account(
                None,
                &[],
                &l(&[("trustt", false), ("alyxtrick", false)]),
                &[],
                Some("Alyx Trick")
            ),
            Some("alyxtrick".into())
        );
    }

    #[test]
    fn page_keys() {
        assert_eq!(
            PageKey::parse("local", " Otuka ").unwrap().db_key(),
            "local:otuka"
        );
        assert!(PageKey::parse("local", "  ").is_err());
        assert!(PageKey::parse("youtube", "nope").is_err());
        assert_eq!(
            PageKey::parse("soundcloud", "Otuka").unwrap().db_key(),
            "soundcloud:otuka"
        );
        assert!(PageKey::parse("ftp", "x").is_err());
    }
}
