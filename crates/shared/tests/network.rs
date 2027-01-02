//! Copies of Murmur finding each other over real connections, with a relay
//! and an address server of their own on this PC.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use iroh::endpoint::presets::{self, Preset};
use iroh::endpoint::Builder;
use iroh::test_utils::{run_relay_server, DnsPkarrServer};
use iroh::tls::CaTlsConfig;
use iroh::{RelayMap, RelayMode};
use murmur_shared::net::{Net, Setup};
use murmur_shared::ops::{self, ListId, Role};
use murmur_shared::store::Status;

struct World {
    relay: RelayMap,
    dns: Arc<DnsPkarrServer>,
    _server: iroh_relay::server::Server,
}

impl World {
    async fn new() -> World {
        let (relay, _, server) = run_relay_server().await.unwrap();
        World {
            relay,
            dns: Arc::new(DnsPkarrServer::run().await.unwrap()),
            _server: server,
        }
    }

    /// `direct` off is a network (or VPN) that lets no direct connection
    /// through: only HTTPS to the relay is left.
    fn setup(&self, direct: bool) -> Setup {
        let (relay, dns) = (self.relay.clone(), self.dns.clone());
        Arc::new(move || {
            let b = Builder::new(presets::Minimal)
                .relay_mode(RelayMode::Custom(relay.clone()))
                .ca_tls_config(CaTlsConfig::insecure_skip_verify());
            let b = dns.preset().apply(b);
            if direct {
                b
            } else {
                b.clear_ip_transports()
            }
        })
    }
}

async fn until(what: &str, secs: u64, f: impl Fn() -> bool) -> Duration {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < Duration::from_secs(secs), "never: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    start.elapsed()
}

fn listing(pc: &Pc, id: &ListId) -> Vec<String> {
    match pc.lists.get(id).unwrap().and_then(|v| v.list.playlist) {
        Some(p) => pc.titles(p),
        None => vec![],
    }
}

async fn together(direct: bool) {
    let w = World::new().await;
    let (ana, ben, cam) = (Pc::new("Ana"), Pc::new("Ben"), Pc::new("Cam"));
    let start = |pc: &Pc| Net::start(pc.lists.clone(), w.setup(direct));
    let (na, nb) = (start(&ana), start(&ben));

    let p = ana.playlist("Mix", &["a", "b"]);
    let id = ana.lists.share(p).unwrap();
    na.poke();
    w.dns
        .on_endpoint(&ana.person(), Duration::from_secs(10))
        .await
        .unwrap();
    let code = ana.lists.invite(&id, Role::Edit).unwrap();
    na.poke();
    ben.lists.join(&code).unwrap();
    nb.poke();
    let t = until("Ben joins", 30, || ben.wait_on(&id)).await;
    eprintln!("direct {direct}: joined in {t:?}");
    assert_eq!(listing(&ben, &id), ["a", "b"]);

    // Both ways, without anybody asking.
    let q = ben.copy(&id);
    ben.add(q, "c");
    ben.lists.slot().changed();
    let t = until("Ana gets c", 20, || ana.titles(p) == ["a", "b", "c"]).await;
    eprintln!("direct {direct}: a change arrived in {t:?}");
    ana.move_song(p, 2, 0);
    ana.lists.slot().changed();
    until("Ben sees the move", 20, || {
        listing(&ben, &id) == ["c", "a", "b"]
    })
    .await;
    assert!(na.online(&ben.person()) && nb.online(&ana.person()));
    if direct {
        until("a direct connection", 20, || {
            nb.direct(&ana.person()) == Some(true)
        })
        .await;
    } else {
        assert_eq!(nb.direct(&ana.person()), Some(false));
    }

    // Ana goes offline. A third person joins through Ben, with a code of
    // Ana's that names him.
    let code = ana.lists.invite(&id, Role::Edit).unwrap();
    na.poke();
    let has = |pc: &Pc| pc.view(&id).state.invites().count() == 2;
    until("Ben knows the code", 20, || has(&ben)).await;
    na.stop().await;
    until("Ana shows as away", 20, || !nb.online(&ana.person())).await;
    let nc = start(&cam);
    cam.lists.join(&code).unwrap();
    nc.poke();
    until("Cam joins through Ben", 60, || cam.wait_on(&id)).await;
    cam.add(cam.copy(&id), "d");
    cam.lists.slot().changed();
    until("Ben gets d", 20, || listing(&ben, &id).len() == 4).await;

    // Meanwhile Ana changed something too. Back online, all three agree.
    ana.take_out(p, 1);
    ana.add(p, "e");
    let na = start(&ana);
    until("everybody agrees", 60, || {
        let l = listing(&ana, &id);
        l == ["c", "b", "d", "e"] || l == ["c", "b", "e", "d"]
    })
    .await;
    until("the others agree", 40, || {
        let l = listing(&ana, &id);
        listing(&ben, &id) == l && listing(&cam, &id) == l
    })
    .await;

    // Ben is removed: he's told, and nothing more reaches him.
    ana.lists
        .set_role(&id, &ben.person(), Role::Removed)
        .unwrap();
    na.poke();
    nb.poke();
    ben.add(q, "z");
    ben.lists.slot().changed();
    until("Ben is told", 30, || ben.status(&id) == Status::Removed).await;
    ana.add(p, "f");
    ana.lists.slot().changed();
    until("Cam gets f", 30, || {
        listing(&cam, &id).contains(&"f".into())
    })
    .await;
    assert!(!ben.titles(q).contains(&"f".into()));
    for pc in [&ana, &cam] {
        assert!(!listing(pc, &id).contains(&"z".into()));
    }
    for n in [na, nb, nc] {
        n.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn friends_stay_in_step_directly() {
    together(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn friends_stay_in_step_when_only_the_relay_gets_through() {
    together(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn strangers_learn_nothing_and_an_ended_code_is_turned_down() {
    let w = World::new().await;
    let (ana, eve) = (Pc::new("Ana"), Pc::new("Eve"));
    let (na, ne) = (
        Net::start(ana.lists.clone(), w.setup(true)),
        Net::start(eve.lists.clone(), w.setup(true)),
    );
    let p = ana.playlist("Mix", &["a", "b"]);
    let id = ana.lists.share(p).unwrap();
    let code = ana.lists.invite(&id, Role::Edit).unwrap();
    ana.lists.end_codes(&id).unwrap();
    na.poke();
    w.dns
        .on_endpoint(&ana.person(), Duration::from_secs(10))
        .await
        .unwrap();
    eve.lists.join(&code).unwrap();
    ne.poke();
    until("Eve is turned down", 30, || {
        eve.status(&id) == Status::Removed
    })
    .await;
    assert_eq!(eve.view(&id).state.ops().count(), 0);

    // By hand: a stranger asking about a real playlist, one that doesn't
    // exist, and things that aren't questions at all.
    let key = iroh::SecretKey::generate();
    let ep = (w.setup(true))()
        .secret_key(key.clone())
        .bind()
        .await
        .unwrap();
    let ask = |body: Vec<u8>| {
        let (ep, who) = (ep.clone(), ana.person());
        async move {
            let c = ep.connect(who, b"murmur/shared-playlist/1").await.unwrap();
            let (mut tx, mut rx) = c.open_bi().await.unwrap();
            tx.write_all(&(body.len() as u32).to_be_bytes())
                .await
                .unwrap();
            tx.write_all(&body).await.ok();
            tx.finish().ok();
            let r = rx.read_to_end(1 << 20).await.unwrap_or_default();
            c.close(0u32.into(), b"");
            String::from_utf8_lossy(r.get(4..).unwrap_or(&[])).into_owned()
        }
    };
    let hello = |list: String| {
        serde_json::json!({ "m": "hello", "list": list, "root": "" })
            .to_string()
            .into_bytes()
    };
    let real = ask(hello(id.to_string())).await;
    let made_up = ask(hello(ops::hex(&[9; 32]))).await;
    assert_eq!(real, r#"{"m":"no","why":"out","proof":null}"#);
    assert_eq!(real, made_up);
    for junk in [
        vec![],
        b"[".repeat(30_000),
        vec![b'x'; 40_000],
        b"{\"m\":\"same\"}".to_vec(),
    ] {
        assert_eq!(ask(junk).await, "");
    }
    // Still there for friends.
    let good = ana.lists.invite(&id, Role::Listen).unwrap();
    let ben = Pc::new("Ben");
    let nb = Net::start(ben.lists.clone(), w.setup(true));
    ben.lists.join(&good).unwrap();
    nb.poke();
    until("Ben joins", 30, || ben.wait_on(&id)).await;
    assert_eq!(listing(&ben, &id), ["a", "b"]);

    // Once sharing stops, the same code is turned down too, also for
    // somebody who was in it.
    ana.lists.leave(&id).unwrap();
    na.poke();
    until("Ben hears it ended", 30, || {
        ben.status(&id) == Status::Closed
    })
    .await;
    ben.lists.forget(&id).unwrap();
    ben.lists.join(&good).unwrap();
    nb.poke();
    until("Ben is turned down", 30, || {
        ben.status(&id) == Status::Removed
    })
    .await;
}
