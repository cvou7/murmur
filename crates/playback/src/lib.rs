//! Playback module.
//!
//! Plays library tracks and YouTube, YouTube Music and SoundCloud streams
//! through mpv, which the backend starts and controls; the UI only sends
//! commands and shows state. The queue, the position in the current song,
//! volume, shuffle and repeat are saved in the database and survive a
//! restart. Depends only on `murmur-core`.
//!
//! - `queue`: the play queue and its rules (pure, no I/O).
//! - `engine`: the queue mirrored into mpv, gapless, with change events.
//! - `mpv`: the mpv process and its JSON IPC connection.
//! - `effects`: the equalizer and loudness choices as mpv filters.
//! - `waveform`: peaks and loudness per library track, through ffmpeg, cached.
//! - `addresses`: where a stream's audio is, through yt-dlp, looked up once.
//! - `stream`: a stream's title, artist and cover, through yt-dlp.
//! - `plays`: the play log (plays and skips).
//! - `forget`: deleting from History, with Undo.
//! - `store`: saving and loading.

pub mod addresses;
mod autoplay;
pub mod config;
pub mod effects;
pub mod engine;
pub mod forget;
pub mod mpv;
pub mod plays;
pub mod queue;
mod routes;
mod similar;
pub mod store;
pub mod stream;
#[doc(hidden)]
pub mod testing;
pub mod waveform;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use murmur_core::module::{BoxFuture, ModuleHealth};
use murmur_core::tools::{Tool, Tools};
use murmur_core::{CoreContext, Database, Module};

pub use config::PlaybackConfig;
pub use engine::Engine;

pub const NAME: &str = "playback";

#[derive(Clone)]
pub struct Playback {
    engine: Engine,
    db: Arc<Database>,
    cfg: Arc<PlaybackConfig>,
    tools: Arc<Tools>,
    /// History deletions that can still be undone, by their numbers.
    forgotten: Arc<Mutex<Deletions>>,
}

/// The last number given out, and what each deletion took.
type Deletions = (u64, VecDeque<(u64, forget::Forgotten)>);

impl Playback {
    pub async fn start(ctx: &CoreContext) -> anyhow::Result<Playback> {
        let cfg: PlaybackConfig = ctx.config.module_section(NAME)?;
        ctx.sound.set_config_normalize(cfg.normalize);
        // With search off there's nothing to play on with: a saved queue
        // drops what Autoplay had waiting.
        let search_on = ctx.config.module_enabled("search");
        let p = Self::start_in(
            ctx.db.clone(),
            cfg,
            ctx.tools.clone(),
            ctx.listens.clone(),
            ctx.related.clone(),
        )
        .await?;
        if !search_on {
            p.engine.drop_autoplay().await;
        }
        p.engine.follow_sound(&ctx.sound).await;
        p.engine.follow_parts(&ctx.parts).await;
        Ok(p)
    }

    /// Tools from the config and PATH only, as tests use them.
    pub async fn start_with(db: Arc<Database>, cfg: PlaybackConfig) -> anyhow::Result<Playback> {
        Self::start_with_tools(db, cfg, Tools::path_only()).await
    }

    pub async fn start_with_tools(
        db: Arc<Database>,
        cfg: PlaybackConfig,
        tools: Arc<Tools>,
    ) -> anyhow::Result<Playback> {
        Self::start_with_bus(db, cfg, tools, Default::default()).await
    }

    /// `listens` is where plays and now-playing are announced (Last.fm listens there).
    pub async fn start_with_bus(
        db: Arc<Database>,
        cfg: PlaybackConfig,
        tools: Arc<Tools>,
        listens: murmur_core::listens::ListenBus,
    ) -> anyhow::Result<Playback> {
        Self::start_in(db, cfg, tools, listens, Default::default()).await
    }

    /// `related` is where Autoplay's songs come from (search provides them).
    pub async fn start_in(
        db: Arc<Database>,
        cfg: PlaybackConfig,
        tools: Arc<Tools>,
        listens: murmur_core::listens::ListenBus,
        related: murmur_core::related::RelatedSlot,
    ) -> anyhow::Result<Playback> {
        let addresses = addresses::Addresses::new(cfg.clone(), tools.clone());
        addresses.use_copies(murmur_core::other_copy::OtherCopies::new(db.clone()));
        let waveforms = waveform::Waveforms::with_streams(
            db.clone(),
            engine::analyzer(&cfg, &tools),
            Some(engine::stream_analyzer(
                &cfg,
                tools.clone(),
                addresses.clone(),
            )),
        );
        let engine = Engine::start(
            db.clone(),
            cfg.clone(),
            tools.clone(),
            waveforms,
            addresses,
            listens,
            related,
        )?;
        let p = Playback {
            engine,
            db,
            cfg: Arc::new(cfg),
            tools,
            forgotten: Default::default(),
        };
        // Running each tool for its version takes seconds; don't hold up start-up.
        let q = p.clone();
        tokio::spawn(async move {
            for line in q.tool_report().await.1 {
                tracing::warn!("{line}");
            }
        });
        Ok(p)
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// Tool statuses and plain-language problems. Only mpv is required.
    async fn tool_report(&self) -> (Vec<murmur_core::tools::ToolStatus>, Vec<String>, bool) {
        let (cfg, tools) = (&self.cfg, &self.tools);
        let (mpv, yt, ff) = tokio::join!(
            tools.status(
                "mpv",
                tools.find(Tool::Mpv, Some(&cfg.mpv)),
                true,
                "all playback"
            ),
            tools.status(
                "yt-dlp",
                tools.find(Tool::YtDlp, Some(&cfg.yt_dlp)),
                false,
                "playing YouTube and SoundCloud links without downloading"
            ),
            tools.status(
                "ffmpeg",
                tools.find(Tool::Ffmpeg, cfg.ffmpeg.as_deref()),
                false,
                "waveforms and loudness measurement"
            ),
        );
        let ok = mpv.found;
        let problems = [&mpv, &yt, &ff]
            .iter()
            .filter_map(|t| {
                t.problem
                    .as_ref()
                    .map(|p| format!("{p} It's needed for {}.", t.needed_for))
            })
            .collect();
        (vec![mpv, yt, ff], problems, ok)
    }
}

impl Module for Playback {
    fn name(&self) -> &'static str {
        NAME
    }

    fn router(&self) -> axum::Router {
        routes::router(self.clone())
    }

    fn health(&self) -> BoxFuture<'_, ModuleHealth> {
        Box::pin(async move {
            let (tools, problems, ok) = self.tool_report().await;
            ModuleHealth {
                ok,
                details: serde_json::json!({
                    "tools": tools,
                    "problems": problems,
                    "normalize": self.cfg.normalize,
                }),
            }
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.engine.shutdown())
    }
}
