//! Two Murmurs on one PC, to try shared playlists without a second PC or the
//! internet: they find each other through a relay started here. Nothing is
//! kept; everything is in memory. `--no-direct` allows no direct connection,
//! as a strict VPN would.
//!
//! cargo run -p murmur --example two_murmurs
//! VITE_MURMUR_URL=http://127.0.0.1:8661 VITE_MURMUR_KEY=<printed key> npm run dev

use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Arc;

use iroh::endpoint::presets::{self, Preset};
use iroh::endpoint::Builder;
use iroh::test_utils::{run_relay_server, DnsPkarrServer};
use iroh::tls::CaTlsConfig;
use iroh::RelayMode;
use murmur::{build_router, App};
use murmur_core::tracks::{self, NewTrack};
use murmur_core::{AppKey, Config, CoreContext, Database, Module};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let direct = !std::env::args().any(|a| a == "--no-direct");
    let (relay, _, _server) = run_relay_server().await?;
    let dns = Arc::new(DnsPkarrServer::run().await?);
    let key = "0123456789abcdef".repeat(4);
    let mut running = Vec::new();
    for (port, songs) in [
        (8661, ["Alpha", "Bravo", "Charlie"]),
        (8662, ["Delta", "Echo", "Foxtrot"]),
    ] {
        let text = format!("[server]\nport = {port}\nallowed_origins = ['http://localhost:1420', 'http://127.0.0.1:1420', 'http://127.0.0.1:1421', 'http://localhost:1421']\n");
        let ctx = CoreContext {
            parts: Default::default(),
            sound: Default::default(),
            config: Arc::new(Config::parse(Path::new("two.toml"), &text)?),
            db: Arc::new(Database::open_in_memory()?),
            tools: murmur_core::Tools::path_only(),
            listens: Default::default(),
            related: Default::default(),
            catalog: Default::default(),
            artist_order: Default::default(),
            shared_lists: Default::default(),
        };
        for title in songs {
            tracks::insert_or_get(
                &ctx.db.conn(),
                &NewTrack {
                    source: "youtube".into(),
                    source_id: Some(format!("{title:0>11}")),
                    source_url: Some(format!("https://www.youtube.com/watch?v={title:0>11}")),
                    title: title.into(),
                    artist: Some("Example".into()),
                    ..Default::default()
                },
            )?;
        }
        let playlists = murmur_playlists::Playlists::start(&ctx)?;
        let (relay, dns) = (relay.clone(), dns.clone());
        let shared = murmur_shared::Shared::start_with(
            &ctx,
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
            }),
        )?;
        let modules: Vec<Arc<dyn Module>> = vec![Arc::new(playlists), Arc::new(shared)];
        let router = build_router(App {
            ctx,
            modules: Arc::new(modules),
            bin: Arc::new(murmur_core::files::SystemBin),
            key: AppKey::parse(&key).expect("a key"),
        });
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
        println!("http://127.0.0.1:{port} key {key}");
        running.push(tokio::spawn(
            async move { axum::serve(listener, router).await },
        ));
    }
    for r in running {
        r.await??;
    }
    Ok(())
}
