//! Finding friends' Murmurs and swapping changes with them.
//!
//! Connections are iroh's: made to a person's ID, encrypted end to end, and
//! direct where the two networks allow it; otherwise through a public relay,
//! which can't read them. Nothing runs, and no port is open, until a playlist
//! is shared or joined.
//!
//! A swap is short: the dialer says which playlist and a fingerprint of its
//! copy. If they differ, both say which changes they have and send what the
//! other lacks. Whoever answers says nothing about a playlist to somebody who
//! isn't in it, not even whether it exists.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use iroh::endpoint::{Builder, Connection, RecvStream, SendStream};
use iroh::{Endpoint, PublicKey, SecretKey, Watcher};
use serde::{Deserialize, Serialize};
use tokio::sync::{watch, Notify, Semaphore};

use crate::lists::{Lists, Target};
use crate::ops::{self, ListId, Op};
use crate::store::Status;

const ALPN: &[u8] = b"murmur/shared-playlist/1";
/// Largest first message, which may come from a stranger.
const MAX_HELLO: usize = 32 * 1024;
const MAX_FRAME: usize = 2 * 1024 * 1024;
/// Most bytes one side takes in per swap.
const MAX_SWAP: usize = 48 * 1024 * 1024;
const CHUNK: usize = 256 * 1024;
const CONNECT: Duration = Duration::from_secs(20);
const HELLO: Duration = Duration::from_secs(10);
const SWAP: Duration = Duration::from_secs(90);
/// Connections answered at once.
const MAX_CONNECTIONS: usize = 100;
/// How often a connected friend is asked even when nothing changed here.
const RECHECK: Duration = Duration::from_secs(120);

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "m", rename_all = "snake_case")]
enum Msg {
    Hello {
        list: String,
        root: String,
        /// Somebody joining sends their request along.
        #[serde(default)]
        join: Vec<Op>,
    },
    /// Both copies are the same.
    Same,
    /// `code`: the code doesn't work. `out`: the asker isn't in the
    /// playlist, or it ended, with the owner's word for it if there is any.
    No {
        why: Why,
        proof: Option<Op>,
    },
    Have {
        hashes: Vec<String>,
    },
    Ops {
        ops: Vec<Op>,
    },
    /// All sent; these are still missing here.
    End {
        want: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Why {
    Code,
    Out,
}

/// How connections are made, so tests can run without the internet.
pub type Setup = Arc<dyn Fn() -> Builder + Send + Sync>;

/// iroh's own public relays and address lookup.
pub fn public() -> Setup {
    Arc::new(|| Endpoint::builder(iroh::endpoint::presets::N0))
}

#[derive(Default)]
struct Friends {
    open: HashMap<PublicKey, Connection>,
    /// When to try somebody again who couldn't be reached, and how often
    /// that has happened in a row.
    later: HashMap<PublicKey, (Instant, u32)>,
    /// The fingerprint both had after the last swap, and when that was.
    same: HashMap<(ListId, PublicKey), (String, Instant)>,
    busy: HashSet<(ListId, PublicKey)>,
}

struct Inner {
    lists: Lists,
    setup: Setup,
    endpoint: tokio::sync::Mutex<Option<Endpoint>>,
    friends: Mutex<Friends>,
    kick: Notify,
    /// Counts up whenever something the UI shows may have changed.
    news: watch::Sender<u64>,
    stop: watch::Sender<bool>,
    slots: Arc<Semaphore>,
}

#[derive(Clone)]
pub struct Net(Arc<Inner>);

impl Net {
    /// Starts looking after the shared playlists. Until there is one, this
    /// waits and does nothing.
    pub fn start(lists: Lists, setup: Setup) -> Net {
        let net = Net(Arc::new(Inner {
            lists,
            setup,
            endpoint: Default::default(),
            friends: Default::default(),
            kick: Notify::new(),
            news: watch::Sender::new(0),
            stop: watch::Sender::new(false),
            slots: Arc::new(Semaphore::new(MAX_CONNECTIONS)),
        }));
        let n = net.clone();
        net.spawn(async move { n.run().await });
        net
    }

    /// Runs until it's done or Murmur stops.
    fn spawn(&self, f: impl Future<Output = ()> + Send + 'static) {
        let mut stop = self.0.stop.subscribe();
        tokio::spawn(async move {
            tokio::select! {
                _ = f => {}
                _ = stop.wait_for(|s| *s) => {}
            }
        });
    }

    fn friends(&self) -> MutexGuard<'_, Friends> {
        self.0.friends.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Something changed here: tell the others now, trying again anybody who
    /// was away.
    pub fn poke(&self) {
        self.friends().later.clear();
        self.0.kick.notify_one();
        self.told();
    }

    fn told(&self) {
        self.0.news.send_modify(|n| *n += 1);
    }

    pub fn news(&self) -> watch::Receiver<u64> {
        self.0.news.subscribe()
    }

    pub fn online(&self, who: &PublicKey) -> bool {
        self.friends()
            .open
            .get(who)
            .is_some_and(|c| c.close_reason().is_none())
    }

    /// Whether a relay answers, which is how friends are found. None while
    /// nothing is shared and nothing connects.
    pub fn relay(&self) -> Option<bool> {
        let slot = self.0.endpoint.try_lock().ok()?;
        let mut relays = slot.as_ref()?.home_relay_status();
        Some(relays.get().iter().any(|r| r.is_connected()))
    }

    /// How a friend is connected: directly, or (false) through a relay.
    pub fn direct(&self, who: &PublicKey) -> Option<bool> {
        let c = self.friends().open.get(who)?.clone();
        if c.close_reason().is_some() {
            return None;
        }
        let paths = c.paths();
        let direct = paths.iter().any(|p| p.is_selected() && p.is_ip());
        Some(direct)
    }

    /// The database work runs where waiting is fine.
    async fn with<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Lists) -> crate::lists::Result<T> + Send + 'static,
    ) -> Result<T> {
        let lists = self.0.lists.clone();
        Ok(tokio::task::spawn_blocking(move || f(&lists)).await??)
    }

    async fn run(&self) {
        loop {
            if let Err(e) = self.round().await {
                tracing::warn!("shared playlists: {e:#}");
            }
            tokio::select! {
                _ = self.0.kick.notified() => {}
                _ = self.0.lists.slot().wait() => {
                    // Several changes in a row go out together.
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
                _ = tokio::time::sleep(Duration::from_secs(10)) => {}
            }
        }
    }

    async fn round(&self) -> Result<()> {
        // One playlist that can't be read must not hold up the others.
        if self.with(|l| l.catch_up()).await.unwrap_or_else(|e| {
            tracing::warn!("couldn't pick up changes to a shared playlist: {e:#}");
            false
        }) {
            self.told();
        }
        let targets = self.with(|l| l.targets()).await?;
        if targets.is_empty() {
            return Ok(());
        }
        let endpoint = self.endpoint().await?;
        let mut gone = false;
        self.friends().open.retain(|_, c| {
            let open = c.close_reason().is_none();
            gone |= !open;
            open
        });
        if gone {
            self.told();
        }
        for t in targets {
            for who in t.people.clone() {
                if self.claim(&t, who) {
                    let (net, t, endpoint) = (self.clone(), t.clone(), endpoint.clone());
                    self.spawn(async move { net.visit(&endpoint, t, who).await });
                }
            }
        }
        Ok(())
    }

    /// Whether it's time to swap with somebody, marking it as under way.
    fn claim(&self, t: &Target, who: PublicKey) -> bool {
        let mut f = self.friends();
        let key = (t.list, who);
        let open = f.open.contains_key(&who);
        // An ended playlist isn't worth looking for anybody over.
        if f.busy.contains(&key) || (t.status == Status::Closed && !open) {
            return false;
        }
        let due = if open {
            f.same
                .get(&key)
                .is_none_or(|(root, at)| *root != t.root || at.elapsed() > RECHECK)
        } else {
            f.later
                .get(&who)
                .is_none_or(|(at, _)| *at <= Instant::now())
        };
        due && f.busy.insert(key)
    }

    async fn visit(&self, endpoint: &Endpoint, t: Target, who: PublicKey) {
        let result = self.swap(endpoint, &t, who).await;
        {
            let mut f = self.friends();
            f.busy.remove(&(t.list, who));
            match &result {
                Ok(root) => {
                    f.later.remove(&who);
                    f.same.insert((t.list, who), (root.clone(), Instant::now()));
                }
                Err(_) => {
                    let n = f.later.get(&who).map_or(0, |(_, n)| *n);
                    // 15 s, 30 s, 1 min, 2 min, then every 5 minutes. They
                    // look for this Murmur too when they come online.
                    let wait = (15 << n.min(5)).min(300);
                    f.later
                        .insert(who, (Instant::now() + Duration::from_secs(wait), n + 1));
                    // Connected, but not over this playlist: ask again later.
                    f.same
                        .insert((t.list, who), (t.root.clone(), Instant::now()));
                }
            }
        }
        match result {
            // It may have changed again meanwhile, or have news for others.
            Ok(root) if root != t.root => self.0.kick.notify_one(),
            Ok(_) => {}
            Err(e) => {
                tracing::debug!(friend = %who.fmt_short(), "couldn't swap a shared playlist: {e:#}")
            }
        }
    }

    async fn endpoint(&self) -> Result<Endpoint> {
        let mut slot = self.0.endpoint.lock().await;
        if let Some(e) = slot.as_ref() {
            return Ok(e.clone());
        }
        let key: SecretKey = self.with(|l| l.me()).await?.context("no identity yet")?.0;
        let e = (self.0.setup)()
            .secret_key(key)
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await
            .context("couldn't start connecting to friends")?;
        tracing::info!("shared playlists: looking for friends");
        *slot = Some(e.clone());
        let (net, accept) = (self.clone(), e.clone());
        let watcher = (self.clone(), e.clone());
        self.spawn(async move {
            let (net, e) = watcher;
            let mut relays = e.home_relay_status();
            while relays.updated().await.is_ok() {
                net.told();
            }
        });
        self.spawn(async move {
            while let Some(incoming) = accept.accept().await {
                let Ok(permit) = net.0.slots.clone().try_acquire_owned() else {
                    incoming.refuse();
                    continue;
                };
                let n = net.clone();
                net.spawn(async move {
                    let _permit = permit;
                    if let Ok(Ok(c)) = tokio::time::timeout(CONNECT, incoming).await {
                        n.answer_all(c, false).await;
                    }
                });
            }
        });
        Ok(e)
    }

    async fn connection(&self, endpoint: &Endpoint, who: PublicKey) -> Result<Connection> {
        if let Some(c) = self.friends().open.get(&who) {
            if c.close_reason().is_none() {
                return Ok(c.clone());
            }
        }
        Ok(tokio::time::timeout(CONNECT, endpoint.connect(who, ALPN))
            .await
            .context("nobody answered")??)
    }

    /// Remembers a connection to somebody who shares a playlist with the user.
    fn keep(&self, who: PublicKey, c: &Connection) -> bool {
        let new = {
            let mut f = self.friends();
            let known = f.open.get(&who).is_some_and(|o| o.close_reason().is_none());
            if !known {
                f.open.insert(who, c.clone());
                f.later.remove(&who);
            }
            !known
        };
        if new {
            self.told();
            // They're here: other playlists shared with them can go too.
            self.0.kick.notify_one();
        }
        new
    }

    /// Swaps one playlist with somebody and gives its fingerprint after.
    async fn swap(&self, endpoint: &Endpoint, t: &Target, who: PublicKey) -> Result<String> {
        let c = self.connection(endpoint, who).await?;
        let root = tokio::time::timeout(SWAP, self.ask(&c, t, who))
            .await
            .context("the swap took too long")??;
        if self.keep(who, &c) {
            // They may use this connection too.
            let (n, c) = (self.clone(), c.clone());
            self.spawn(async move { n.answer_all(c, true).await });
        }
        Ok(root)
    }

    async fn ask(&self, c: &Connection, t: &Target, who: PublicKey) -> Result<String> {
        let id = t.list;
        let view = self.with(move |l| l.get(&id)).await?.context("it's gone")?;
        let (mut tx, mut rx) = c.open_bi().await?;
        let join = view.list.request.map(|r| r.ops).unwrap_or_default();
        let joining = !join.is_empty();
        let hello = Msg::Hello {
            list: id.to_string(),
            root: view.state.root(),
            join,
        };
        send(&mut tx, &hello).await?;
        let first = read(&mut rx, MAX_FRAME).await?.0;
        let root = match first {
            Msg::Same => view.state.root(),
            Msg::No { why, proof } => {
                // Only the owner can turn a code down for good.
                if joining && why == Why::Code && who == view.list.owner {
                    self.with(move |l| l.turned_down(&id)).await?;
                    self.told();
                }
                if let Some(op) = proof {
                    self.take(id, vec![op]).await?;
                }
                bail!("they don't share this playlist with this Murmur")
            }
            Msg::Have { hashes } => {
                let theirs: HashSet<String> = hashes.into_iter().collect();
                let mine: HashSet<String> = view.state.hashes().into_iter().collect();
                send_ops(&mut tx, view.state.missing_from(&theirs)).await?;
                let want = theirs.difference(&mine).cloned().collect();
                send(&mut tx, &Msg::End { want }).await?;
                let (got, _) = read_ops(&mut rx).await?;
                self.take(id, got).await?
            }
            _ => bail!("an answer out of turn"),
        };
        let _ = tx.finish();
        if view.list.status == Status::Left {
            // Somebody knows now, and passes it on.
            self.with(move |l| l.forget(&id)).await?;
        }
        Ok(root)
    }

    /// Takes in changes and gives the fingerprint after.
    async fn take(&self, id: ListId, ops: Vec<Op>) -> Result<String> {
        let v = self.with(move |l| l.receive(&id, ops)).await?;
        if v.changed {
            self.told();
        }
        Ok(v.state.root())
    }

    /// Answers what somebody asks over a connection, for as long as it's open.
    async fn answer_all(&self, c: Connection, known: bool) {
        let who = c.remote_id();
        let turns = Arc::new(Semaphore::new(4));
        let mut known = known;
        loop {
            let next = if known {
                c.accept_bi().await.ok()
            } else {
                // A stranger has to say something useful soon.
                match tokio::time::timeout(HELLO, c.accept_bi()).await {
                    Ok(s) => s.ok(),
                    Err(_) => None,
                }
            };
            let Some((tx, rx)) = next else { break };
            if !known {
                match tokio::time::timeout(SWAP, self.answer(who, tx, rx)).await {
                    Ok(Ok(true)) => {
                        known = true;
                        self.keep(who, &c);
                    }
                    Ok(Ok(false)) => {
                        // Let the answer arrive before hanging up.
                        let _ = tokio::time::timeout(HELLO, c.closed()).await;
                        break;
                    }
                    _ => break,
                }
                continue;
            }
            let Ok(turn) = turns.clone().acquire_owned().await else {
                break;
            };
            let n = self.clone();
            self.spawn(async move {
                let _turn = turn;
                if let Ok(Err(e)) = tokio::time::timeout(SWAP, n.answer(who, tx, rx)).await {
                    tracing::debug!(friend = %who.fmt_short(), "couldn't answer a friend: {e:#}");
                }
            });
        }
        c.close(0u32.into(), b"");
        {
            let mut f = self.friends();
            if f.open
                .get(&who)
                .is_some_and(|o| o.stable_id() == c.stable_id())
            {
                f.open.remove(&who);
            }
        }
        self.told();
    }

    /// Answers one swap. True when the asker is in the playlist.
    async fn answer(&self, who: PublicKey, mut tx: SendStream, mut rx: RecvStream) -> Result<bool> {
        let hello = tokio::time::timeout(HELLO, read(&mut rx, MAX_HELLO))
            .await
            .context("no question came")??
            .0;
        let Msg::Hello { list, root, join } = hello else {
            bail!("a question out of turn")
        };
        let no = |why, proof| Msg::No { why, proof };
        let id = ListId::parse(&list);
        let view = match id {
            Some(id) => self.with(move |l| l.get(&id)).await?,
            None => None,
        }
        // A copy this user left, or never got, isn't theirs to hand out.
        .filter(|v| {
            !matches!(
                v.list.status,
                Status::Waiting | Status::Left | Status::Removed
            )
        });
        let (Some(id), Some(mut view)) = (id, view) else {
            finish(&mut tx, &no(Why::Out, None)).await?;
            return Ok(false);
        };
        let joining = !join.is_empty();
        if joining && !view.state.closed() {
            // Only for themselves, and only while the code works.
            let own = ops::id_text(&who);
            let ok = join.len() <= 2
                && join.iter().all(|o| o.by == own)
                && view.state.welcomes(&id, &join, crate::lists::now());
            if ok {
                view = self.with(move |l| l.receive(&id, join)).await?;
                self.told();
                self.0.kick.notify_one();
            }
        }
        if view.state.closed() || !view.state.is_in(&who) {
            // The owner's word goes only to somebody who was in it.
            let was_in = view.state.knows(&who);
            let why = if joining { Why::Code } else { Why::Out };
            let proof = view.state.proof(&who).filter(|_| was_in && !joining);
            finish(&mut tx, &no(why, proof)).await?;
            return Ok(false);
        }
        if view.state.root() == root {
            finish(&mut tx, &Msg::Same).await?;
            return Ok(true);
        }
        let hashes = view.state.hashes();
        send(&mut tx, &Msg::Have { hashes }).await?;
        let (got, want) = read_ops(&mut rx).await?;
        self.take(id, got).await?;
        // They may have been removed by what just came in.
        let now = self.with(move |l| l.get(&id)).await?.context("it's gone")?;
        if !now.state.is_in(&who) {
            finish(&mut tx, &Msg::End { want: vec![] }).await?;
            return Ok(false);
        }
        send_ops(&mut tx, view.state.pick(&want)).await?;
        finish(&mut tx, &Msg::End { want: vec![] }).await?;
        // Pass on what came in.
        if now.state.root() != view.state.root() {
            self.0.kick.notify_one();
        }
        Ok(true)
    }

    /// Says goodbye, so friends see at once that this Murmur closed.
    pub async fn stop(&self) {
        let _ = self.0.stop.send(true);
        if let Some(e) = self.0.endpoint.lock().await.take() {
            let _ = tokio::time::timeout(Duration::from_secs(2), e.close()).await;
        }
    }
}

async fn send(tx: &mut SendStream, m: &Msg) -> Result<()> {
    let b = serde_json::to_vec(m)?;
    tx.write_all(&(b.len() as u32).to_be_bytes()).await?;
    tx.write_all(&b).await?;
    Ok(())
}

/// Sends the last message and waits until it has arrived.
async fn finish(tx: &mut SendStream, m: &Msg) -> Result<()> {
    send(tx, m).await?;
    tx.finish()?;
    let _ = tx.stopped().await;
    Ok(())
}

async fn send_ops(tx: &mut SendStream, ops: Vec<Op>) -> Result<()> {
    let (mut part, mut size) = (Vec::new(), 0);
    for o in ops {
        size += o.body.len() + 300;
        part.push(o);
        if size >= CHUNK {
            let ops = std::mem::take(&mut part);
            send(tx, &Msg::Ops { ops }).await?;
            size = 0;
        }
    }
    if !part.is_empty() {
        send(tx, &Msg::Ops { ops: part }).await?;
    }
    Ok(())
}

/// Reads a message no longer than `max`, and says how long it was.
async fn read(rx: &mut RecvStream, max: usize) -> Result<(Msg, usize)> {
    let mut len = [0; 4];
    rx.read_exact(&mut len).await?;
    let len = u32::from_be_bytes(len) as usize;
    if len > max {
        bail!("a message was too long");
    }
    let mut b = Vec::new();
    // Grows as it comes, so a claimed length alone takes no memory.
    while b.len() < len {
        let Some(c) = rx.read_chunk(len - b.len()).await? else {
            bail!("a message was cut short");
        };
        b.extend_from_slice(&c);
    }
    Ok((serde_json::from_slice(&b)?, len))
}

async fn read_ops(rx: &mut RecvStream) -> Result<(Vec<Op>, HashSet<String>)> {
    let (mut out, mut size) = (Vec::new(), 0);
    loop {
        let (m, n) = read(rx, MAX_FRAME).await?;
        size += n;
        if size > MAX_SWAP {
            bail!("too much at once");
        }
        match m {
            Msg::Ops { ops } => out.extend(ops),
            Msg::End { want } => return Ok((out, want.into_iter().collect())),
            _ => bail!("a message out of turn"),
        }
    }
}
