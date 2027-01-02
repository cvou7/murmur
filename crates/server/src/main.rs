//! Murmur backend server.
//!
//! Usage: `murmur [--config <path>] [--tools-dir <path>]`. Without `--config`, the file is read from
//! `MURMUR_CONFIG` or `%APPDATA%\Murmur\config.toml`, and created there with
//! commented defaults on first start.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use murmur::{build_router, App};
use murmur_core::{Config, CoreContext, Database, Module};

struct Args {
    config: PathBuf,
    /// Stop when standard input closes. The desktop app starts the backend
    /// this way, so the backend stops cleanly when the app quits or crashes.
    stop_with_stdin: bool,
    /// Extra origins for this run, on top of the config. The app passes its
    /// development server's origin here in debug builds.
    allow_origins: Vec<String>,
    /// The bundled tools (mpv, ffmpeg, yt-dlp, Deno). Release builds look in
    /// `tools` next to this program; development builds have none unless given.
    tools_dir: Option<PathBuf>,
}

fn parse_args() -> Result<Args> {
    let mut args = std::env::args().skip(1);
    let mut path = murmur_core::config::env_setting("CONFIG").map(PathBuf::from);
    let mut stop_with_stdin = false;
    let mut allow_origins = Vec::new();
    let mut tools_dir = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--config" | "-c" => path = Some(args.next().context("--config needs a path")?.into()),
            "--stop-with-stdin" => stop_with_stdin = true,
            "--allow-origin" => {
                allow_origins.push(args.next().context("--allow-origin needs an origin")?)
            }
            "--tools-dir" => {
                tools_dir = Some(args.next().context("--tools-dir needs a path")?.into())
            }
            "--help" | "-h" => {
                println!(
                    "murmur [--config <path>] [--stop-with-stdin] [--allow-origin <origin>]... [--tools-dir <path>]\n\nDefault config: {}",
                    Config::default_path().display()
                );
                std::process::exit(0);
            }
            other => bail!("unknown argument `{other}` (try --help)"),
        }
    }
    Ok(Args {
        config: path.unwrap_or_else(Config::default_path),
        stop_with_stdin,
        allow_origins,
        tools_dir,
    })
}

/// Resolves on Ctrl+C, or when standard input closes if asked to watch it.
async fn shutdown_signal(stop_with_stdin: bool) {
    let stdin_closed = async {
        if !stop_with_stdin {
            return std::future::pending().await;
        }
        use tokio::io::AsyncReadExt;
        let mut stdin = tokio::io::stdin();
        let mut buf = [0u8; 64];
        // Anything written is ignored; only the end of input matters.
        while matches!(stdin.read(&mut buf).await, Ok(n) if n > 0) {}
        tracing::info!("the app that started this backend has closed");
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminated() => {}
        _ = stdin_closed => {}
    }
}

/// Resolves when the system asks the backend to quit. Dying on the spot would
/// leave mpv running and playing with nothing left to control it.
#[cfg(unix)]
async fn terminated() {
    use tokio::signal::unix::{signal, SignalKind};
    match signal(SignalKind::terminate()) {
        Ok(mut s) => {
            s.recv().await;
        }
        Err(_) => std::future::pending().await,
    }
}

#[cfg(not(unix))]
async fn terminated() {
    std::future::pending().await
}

/// Phone apps are built but held back from this release: they haven't been
/// tried with a real phone. `true` brings them back (with their lines in the
/// default config and the changelog).
const PHONES: bool = false;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let args = parse_args()?;
    let mut config = Config::load_or_create(&args.config)?;
    config
        .allowed_origins
        .extend(args.allow_origins.iter().cloned());
    let config = Arc::new(config);
    tracing::info!(config = %config.path.display(), data = %config.data_dir.display(), "starting Murmur");
    // A restore chosen in Settings happens here, before the
    // database is opened, so nothing is using it.
    if config.module_enabled(murmur_backup::NAME) {
        murmur_backup::apply_pending_restore(&config.database_path(), &config.path);
    }
    let db = Arc::new(Database::open(&config.database_path())?);
    if config.first_run {
        murmur::welcome::offer(&db);
    }
    let tools_dir = args
        .tools_dir
        .clone()
        .or_else(murmur_core::Tools::default_bundled_dir);
    match &tools_dir {
        Some(d) => tracing::info!(dir = %d.display(), "bundled tools"),
        None => tracing::info!("no bundled tools; using the config and PATH"),
    }
    let tools = murmur_core::Tools::start(tools_dir, &config.data_dir).await;
    if let Some(m) = tools.managed_yt_dlp() {
        m.update_on_start();
    }
    let ctx = CoreContext {
        parts: Default::default(),
        sound: Default::default(),
        config: config.clone(),
        db,
        tools,
        listens: Default::default(),
        related: Default::default(),
        catalog: Default::default(),
        artist_order: Default::default(),
        shared_lists: Default::default(),
    };

    let mut modules: Vec<Arc<dyn Module>> = Vec::new();
    if config.module_enabled(murmur_downloads::NAME) {
        modules.push(Arc::new(murmur_downloads::Downloads::start(&ctx).await?));
    }
    if config.module_enabled(murmur_playback::NAME) {
        modules.push(Arc::new(murmur_playback::Playback::start(&ctx).await?));
    }
    if config.module_enabled(murmur_search::NAME) {
        modules.push(Arc::new(murmur_search::Search::start(&ctx)?));
    }
    if config.module_enabled(murmur_playlists::NAME) {
        modules.push(Arc::new(murmur_playlists::Playlists::start(&ctx)?));
        // Shares the playlists module's lists, so it comes after it.
        if config.module_enabled(murmur_shared::NAME) {
            modules.push(Arc::new(murmur_shared::Shared::start(&ctx)?));
        }
    }
    if config.module_enabled(murmur_library::NAME) {
        let library = murmur_library::Library::start(&ctx)?;
        // Auto-organize moves the library's files: it needs the
        // library module, and has its own switch.
        if config.module_enabled(murmur_library::organize::NAME) {
            let organizer = library.organizer()?;
            // New downloads move into the layout on their own, once turned on.
            organizer.start_auto();
            modules.push(Arc::new(organizer));
        }
        modules.push(Arc::new(library));
    }
    if config.module_enabled(murmur_later::NAME) {
        modules.push(Arc::new(murmur_later::Later::start(&ctx)?));
    }
    if config.module_enabled(murmur_ratings::NAME) {
        modules.push(Arc::new(murmur_ratings::Ratings::start(&ctx)?));
    }
    if config.module_enabled(murmur_battle::NAME) {
        modules.push(Arc::new(murmur_battle::Battle::start(&ctx)?));
    }
    if config.module_enabled(murmur_credits::NAME) {
        modules.push(Arc::new(murmur_credits::Credits::start(&ctx)?));
    }
    if config.module_enabled(murmur_metadata::NAME) {
        modules.push(Arc::new(murmur_metadata::Metadata::start(&ctx)?));
    }
    if config.module_enabled(murmur_tag_editor::NAME) {
        modules.push(Arc::new(murmur_tag_editor::TagEditor::start(&ctx)?));
    }
    if config.module_enabled(murmur_duplicates::NAME) {
        modules.push(Arc::new(murmur_duplicates::Duplicates::start(&ctx)?));
    }
    if config.module_enabled(murmur_musicbee::NAME) {
        modules.push(Arc::new(murmur_musicbee::MusicBee::start(&ctx)?));
    }
    if config.module_enabled(murmur_playlist_import::NAME) {
        modules.push(Arc::new(murmur_playlist_import::PlaylistImport::start(
            &ctx,
        )?));
    }
    if config.module_enabled(murmur_lastfm::NAME) {
        modules.push(Arc::new(murmur_lastfm::Lastfm::start(&ctx)?));
    }
    if config.module_enabled(murmur_listenbrainz::NAME) {
        modules.push(Arc::new(murmur_listenbrainz::Listenbrainz::start(&ctx)?));
    }
    if config.module_enabled(murmur_artists::NAME) {
        modules.push(Arc::new(murmur_artists::Artists::start(&ctx)?));
    }
    if config.module_enabled(murmur_lyrics::NAME) {
        modules.push(Arc::new(murmur_lyrics::Lyrics::start(&ctx)?));
    }
    if config.module_enabled(murmur_discord::NAME) {
        modules.push(Arc::new(murmur_discord::Discord::start(&ctx)?));
    }
    if config.module_enabled(murmur_extension::NAME) {
        modules.push(Arc::new(murmur_extension::Extension::start(&ctx)?));
    }
    if config.module_enabled(murmur_backup::NAME) {
        modules.push(Arc::new(murmur_backup::Backup::start(&ctx)?));
    }
    // Before playback, so the first song already starts at its highlight.
    if config.module_enabled(murmur_highlights::NAME) {
        modules.push(Arc::new(murmur_highlights::Parts::start(&ctx)?));
    }
    // Before playback, so the first song already sounds as chosen.
    if config.module_enabled(murmur_sound::NAME) {
        modules.push(Arc::new(murmur_sound::Sound::start(&ctx)));
    }
    if config.module_enabled(murmur_react::NAME) {
        modules.push(Arc::new(murmur_react::React::start(&ctx)?));
    }
    if config.module_enabled(murmur_autoplaylists::NAME) {
        modules.push(Arc::new(murmur_autoplaylists::AutoPlaylists::start(&ctx)?));
    }
    if config.module_enabled(murmur_videos::NAME) {
        modules.push(Arc::new(murmur_videos::Videos::start(&ctx)?));
    }
    if config.module_enabled(murmur_palette::NAME) {
        modules.push(Arc::new(murmur_palette::Palette));
    }
    if config.module_enabled(murmur_layout::NAME) {
        modules.push(Arc::new(murmur_layout::Layout::start(&ctx)));
    }
    if config.module_enabled(murmur_stats::NAME) {
        modules.push(Arc::new(murmur_stats::Stats::start(&ctx)));
    }
    if config.module_enabled(murmur_song_credits::NAME) {
        modules.push(Arc::new(murmur_song_credits::SongCredits::start(&ctx)?));
    }
    // Discovery asks the sites through search.
    if config.module_enabled(murmur_discovery::NAME) && config.module_enabled(murmur_search::NAME) {
        let discovery = murmur_discovery::Discovery::start(&ctx)?;
        discovery.keep_fresh();
        modules.push(Arc::new(discovery));
    }
    let mut phones = None;
    if PHONES && config.module_enabled(murmur_subsonic::NAME) {
        let m = murmur_subsonic::Subsonic::start(&ctx)?;
        phones = Some(m.clone());
        modules.push(Arc::new(m));
    }
    for m in &modules {
        tracing::info!(module = m.name(), "module on");
    }

    // The modules' tables are there now. Nothing is lost if this fails: it's
    // tried again at the next start.
    if let Err(e) = murmur_core::archive::settle(&ctx.db.conn()) {
        tracing::warn!("couldn't tidy up the data of removed songs: {e}");
    }

    let modules = Arc::new(modules);
    // Loopback only, by design: never reachable from the network.
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, config.port));
    let listener = tokio::net::TcpListener::bind(addr).await.with_context(|| {
        format!(
            "could not listen on {addr}; is another Murmur (or something else) using port {}?",
            config.port
        )
    })?;
    // Only now that the port is this backend's: another one with the same
    // config would have stopped above.
    let key = murmur_core::AppKey::load_or_create(&murmur_core::AppKey::path_for(&config.path))?;
    let app = App {
        ctx,
        modules: modules.clone(),
        bin: Arc::new(murmur_core::files::SystemBin),
        key: key.clone(),
    };
    let router = build_router(app);
    tracing::info!("listening on http://{addr}");
    // Phone apps get a listener of their own, only while the user has that
    // on in Settings. This one stays on loopback.
    if let Some(m) = phones {
        m.open(router.clone(), key).await;
    }
    let (stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
    let server = axum::serve(listener, router).with_graceful_shutdown(async move {
        let _ = stop_rx.changed().await;
    });
    let stop = async move {
        shutdown_signal(args.stop_with_stdin).await;
        tracing::info!("shutting down; unfinished downloads resume on next start");
        let _ = stop_tx.send(true);
        // Open event streams never end on their own; don't wait on them forever.
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    };
    tokio::select! {
        r = server => r?,
        _ = stop => {}
    }
    // Lets modules save what they hold in memory (playback: the position
    // in the current song) and stop their tools (mpv).
    for m in modules.iter() {
        m.shutdown().await;
    }
    // Returning drops the download workers, which stops their yt-dlp runs.
    Ok(())
}
