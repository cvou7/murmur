# Developing Murmur

How Murmur is put together and how to run it from source. For what the app does, see the [README](../README.md).

Stack: a Rust backend that runs as a local server (SQLite, mpv for playback, yt-dlp for downloads), and a Tauri 2 shell with a Svelte 5 + TypeScript UI.

## Layout

| Crate | What it is |
|---|---|
| `crates/core` (`murmur-core`) | Config file, SQLite and migrations, the shared `tracks` table, the module boundary, the localhost request guard, song-name cleanup and matching (`names`) and tag reading and writing (`tags`) |
| `crates/downloads` (`murmur-downloads`) | Downloads module: yt-dlp jobs, progress, archive (link rules live in the core, `murmur_core::source_url`) |
| `crates/playback` (`murmur-playback`) | Playback module: mpv engine, gapless queue that survives restarts, waveforms and loudness, streams |
| `crates/library` (`murmur-library`) | Library module: reads the music already in your folders into the library, read-only |
| The other folders in `crates/` | One module each, such as playlists, lyrics, search, stats or the tag editor; each description is in its `Cargo.toml` |
| `crates/server` (`murmur`) | The binary: loads config, turns modules on, serves HTTP on `127.0.0.1` |
| `crates/extension` (`murmur-extension`) | Browser extension module: connects a browser with a code and limits what it may ask for |
| `extension/` | The browser extension (Chrome, Edge and other Chromium browsers), plain JavaScript with no build step |
| `app/` | The desktop app: Svelte UI in `app/src`, Tauri shell in `app/src-tauri` (its own Cargo workspace). A client of the backend; it keeps only view state |

Modules depend only on `murmur-core`, never on each other. A module switched off in the config isn't loaded and has no routes.

## Running the backend

Needs [Rust](https://rustup.rs) 1.91 or newer (`rustup update`), and on PATH (or set in the config): [mpv](https://mpv.io) (playback; on Windows e.g. `winget install mpv` or `scoop install mpv`), [yt-dlp](https://github.com/yt-dlp/yt-dlp), ffmpeg with ffprobe, and Node or Deno (yt-dlp's JavaScript runtime for YouTube). The installer brings its own copies of all of these (see [Bundled tools](#bundled-tools)); a development build uses PATH.

```powershell
cargo run --release -p murmur
```

On first start it writes a commented config to `%APPDATA%\Murmur\config.toml` and keeps its database in `%LOCALAPPDATA%\Murmur Data\murmur.db` (older installs keep `%LOCALAPPDATA%\Murmur`). Use `--config <path>` (or `MURMUR_CONFIG`) for another file. The start-up log says which tools were found and which are missing; `/health` says the same.

**Development builds stay out of your library.** A debug build (`cargo run -p murmur`, `npm run tauri dev`) uses `.dev/config.toml` in the repository instead, with its database in `.dev/data`, downloads in `.dev/library` and port 8653, so it never touches the real library or a real backend on 8643. `.dev/` is gitignored. Only release builds (`--release`, `npm run tauri build`) use the real config.

Config keys: `[server] port` (default 8643; change it if something else uses it), `[downloads] library_dir` (default: `Murmur` in your Music folder), `yt_dlp`, `ffmpeg`, `node`, `cookies_file` (a throwaway account only; never logged), `max_concurrent`; `[playback] mpv`, `yt_dlp`, `ffmpeg`, `node`, `normalize` (loudness normalization, default off), `audio_output` (mpv's `--ao`); and `[modules] downloads = true/false`, `playback = true/false`.

The installer is Tauri's NSIS one with Murmur's own pages: `app/src-tauri/installer/pages.nsh` draws them, and `installer.nsi` beside it is Tauri's template changed to use them (merge it with Tauri's again when updating the Tauri CLI). The pictures in `installer/art` come from `app/scripts/installer-art.mjs`. `/S` (silent), `/P` (passive, used by in-app updates) and the uninstaller behave as Tauri's do.

## Running the desktop app

Needs, on top of the above, [Node](https://nodejs.org) 22 and the WebView2 runtime (already part of Windows 11 and up-to-date Windows 10; the installer installs it if missing). Releasing is described in [RELEASE.md](../RELEASE.md).

```powershell
cd app
npm install
npm run tauri dev      # development window, with the UI reloading on save
npm run tauri build    # installer in app/src-tauri/target/release/bundle/nsis
```

Both build the backend first and bundle it next to the app as `murmur-backend.exe`. `tauri build` also fetches the bundled tools (`npm run tools`, below) and puts them in the installer. On launch the app looks for a backend on the configured port (from the same config file). If one is running, the app uses it and leaves it running. If not, the app starts its bundled backend with no console window, and stops it when the app quits; unfinished downloads resume on the next start. The backend's log from that run is in `%LOCALAPPDATA%\app.murmur.desktop\logs\backend.log`.

The app only shows what the backend's modules provide: with `[modules] downloads = false` there's no Downloads screen at all.

UI work without the desktop shell: run the development backend with `cargo run -p murmur -- --allow-origin http://localhost:1420`, then `npm run dev` in `app/` with the backend's key in `VITE_MURMUR_KEY`, and open http://localhost:1420. `VITE_MURMUR_URL` points the UI at another backend address.

```powershell
$env:VITE_MURMUR_KEY = Get-Content ..\.dev\config.key; npm run dev
```

Only for that: the development server gives its pages, key included, to anything on this computer that asks. `npm run tauri dev` doesn't need it and doesn't put the key there.

App checks: `npm run lint` (design tokens: every color and size comes from `app/src/lib/tokens.css`), `npm run check` (types), `npm test`.

## Browser extension

`extension/` adds a Murmur button to YouTube, YouTube Music and SoundCloud: download, add to library, add to playlist, save for later. Installing and using it is in [Browser extension](browser-extension.md); each release has it as a zip. From the source:

1. Open `chrome://extensions` (`edge://extensions` in Edge), turn on Developer mode, press **Load unpacked** and pick the `extension` folder.
2. In Murmur, open Settings > Devices and press **Connect a browser…**.
3. Click Murmur's icon in the browser's toolbar and type the code.

The button is in the row under a song, in the player bar on YouTube Music and SoundCloud, and in Share windows; when a site's layout has changed it floats in the corner. The toolbar icon has the same choices, the right-click menu works on links on any site, and Alt+right-click on a link downloads a song (or saves an artist or album for later) at once.

How it's kept safe: only the extension's background script talks to Murmur. A code works once, for five minutes, and ends after five wrong tries. It's traded for a random key tied to that extension, and the backend lets the key use only the routes in `ALLOWED` (`crates/extension/src/lib.rs`): adding things, a download's progress, playlist names, and whether a given link is in the library. Websites are refused by their `Origin` whatever they send. It's never given the app's own key (see [API](#api)), and anything without either key is refused, so another extension gets nowhere even if it may rewrite request headers to pass for the app. Disconnecting in Settings ends the key at once.

Tests: `npm test` in `extension/`, and `crates/server/tests/extension.rs`.

## Bundled tools

The installer brings mpv, ffmpeg (with ffprobe), yt-dlp and Deno (yt-dlp's JavaScript runtime for YouTube), so an installed Murmur works on a PC with nothing else installed. They're Windows x64 builds from their official release pages, pinned with SHA-256 hashes in `app/scripts/tools.json`. `npm run tools` downloads them, checks every hash, and unpacks them into `app/src-tauri/binaries/tools/` (git-ignored), which the installer copies to `tools\` next to `murmur-backend.exe`. To update one, change its version, links and hashes in `tools.json`.

Each tool is found in this order, the same for downloads, search and playback (`murmur_core::tools`):

1. a path set in the config (`mpv`, `yt_dlp`, `ffmpeg`, `node`). The default values `'mpv'` and `'yt-dlp'` count as not set;
2. the bundled copy;
3. PATH.

yt-dlp breaks whenever YouTube or SoundCloud change, so on first run the bundled copy is copied to `<data_dir>\tools\yt-dlp\yt-dlp.exe` and that copy is the one used. Its path stays the same through updates, so a VPN rule made for it keeps working. Murmur updates it with yt-dlp's own `yt-dlp -U`, which only installs official releases: on start-up at most once a day, and after a download, search or stream fails in a way a newer yt-dlp might fix (at most once an hour). The update runs on a separate copy, so playback and search keep using the current one until the new one is ready and renamed into its place; if that fails, the current one stays. A yt-dlp set in the config is never updated. `/health` shows each tool's version, path and where it came from (`config`, `bundled` or `path`), and for Murmur's own yt-dlp when it was last checked.

Licenses: mpv is GPL-2.0-or-later, this ffmpeg build is GPL-3.0, yt-dlp is Unlicense (its Windows build bundles Python; see its `THIRD_PARTY_LICENSES.txt`), Deno is MIT. Murmur runs them as separate programs. Each one's license file is in its folder under `tools\` in the install, and `tools\README.txt` lists where each one's source code is.

Romaji for Japanese lyrics uses the NAIST-jdic dictionary (BSD-3-Clause), built into the backend; its notice is `crates/lyrics/NAIST-JDIC-COPYING.txt`, installed under `licenses\`. Pinyin comes from pinyin-data (MIT). Machine translation uses `fxtranslate` and Mozilla's Firefox Translations models (both MPL-2.0); the models aren't shipped, they download when asked for. A song's language is recognized with the help of `whatlang` (MIT). Timing lyrics automatically downloads, when asked: ONNX Runtime (MIT), the UVR-MDX-NET Voc FT voice model from Ultimate Vocal Remover (MIT, with credit to UVR and its developers) and Meta's Omnilingual ASR (Apache-2.0), the last two from the sherpa-onnx project's releases. Japanese and Russian lyrics add, from Hugging Face, a Japanese HuBERT phoneme model (air-air's, built on rinna's and prj-beatrice's HuBERT; Apache-2.0) or GigaAM v3 (MIT, sherpa-onnx's conversion).

## API

The main routes. All on `http://127.0.0.1:8643` (8653 for development builds). Requests sent from a web page (with an `Origin` header that isn't the desktop app's and isn't listed in `allowed_origins`) or addressed to another host name are refused.

**Every request needs the app's key** (only a connected browser extension has its own, for the few things it may do), or it's answered `401` with `"code": "app_key"`. The backend makes it on its first start and keeps it in `config.key`, beside its config file; the app reads it from there. It stays out of logs and backups. To get a new one, close Murmur and delete the file. Send it in an `X-Murmur-Key` header. Pictures, video and event streams can't send headers, so a `GET` may carry the first half of the key in its address instead (`?murmur_key=`), which can't change anything. How it works: `crates/core/src/app_key.rs` and `http.rs`.

Backend flags: `--config <path>`, `--stop-with-stdin` (stop when standard input closes; the app uses this), `--allow-origin <origin>` (allow one more origin for this run).

| | |
|---|---|
| `GET /health` | Server status, and per module whether it can work (tools found, versions, problems) |
| `POST /api/downloads` `{"url": "..."}` | Queue a song. `202 queued`, or `200` with `already_queued` (same link running) or `already_downloaded` (the existing track) |
| `GET /api/downloads/jobs` | Jobs, newest first: `status` (queued, downloading, done, failed), `stage`, `progress` (0–1), bytes, speed, ETA, `error` |
| `GET /api/downloads/jobs/{id}` | One job |
| `POST /api/downloads/jobs/{id}/names` `{"action": "undo"\|"apply"\|"dismiss"}` | Undo a download's name cleanup, or apply or dismiss its suggestion (app and file tags) |
| `GET /api/downloads/events` | Server-sent events: a `job` event with the whole job on every change |
| `GET /api/modules` | The modules that are on, for example `{"modules": ["downloads"]}` |
| `GET /api/tracks?limit=&offset=` | Tracks in the library database, newest first (up to 5,000 a page), with `total` |
| `GET /api/tracks/{id}` | One track |
| `GET /api/tracks/{id}/cover` | The cover art embedded in the track's file, or 404 |
| `GET /api/library` | Library folders, whether a scan is running, and the last scan (`found`, `added`, `unreadable`, `missing_folders`) |
| `POST /api/library/scan` | Scan the folders again; only files the library doesn't know are read |
| `POST /api/search/match` `{"url", "source_id", "track_id", "same"}` | Answer a search result's possible match: the same song (it counts as in the library from then on) or not (never suggested again) |

PowerShell:

```powershell
$key = @{ "X-Murmur-Key" = Get-Content $env:APPDATA\Murmur\config.key }
Invoke-RestMethod -Method Post -Headers $key -Uri http://127.0.0.1:8643/api/downloads -ContentType application/json -Body '{"url":"https://soundcloud.com/artist/track"}'
Invoke-RestMethod -Headers $key http://127.0.0.1:8643/api/downloads/jobs | ConvertTo-Json -Depth 4
curl.exe -N -H "X-Murmur-Key: $($key['X-Murmur-Key'])" http://127.0.0.1:8643/api/downloads/events
```

Playback (`/api/playback/...`, only when the module is on):

| | |
|---|---|
| `GET /state` | Current item, position, duration, playing, loading, starting (the song hasn't begun yet, so its position isn't known), volume, muted, shuffle, repeat, error, and the whole `queue` |
| `GET /events` | Server-sent events: `player` (state without the queue items), `queue` (items when they change), `position` (4 a second while playing), `waveform` (`{track_id}` ready) |
| `POST /play` | `{"items": [{"track_id": 1}, {"url": "https://..."}], "start": 0}` replaces the queue and plays; no body resumes |
| `POST /pause`, `/toggle`, `/next`, `/previous` | Previous restarts the song when more than 3 seconds in |
| `POST /seek` `{"position": s}`, `/volume` `{"volume": 0-100}`, `/mute` `{"muted": b}`, `/shuffle` `{"on": b}`, `/repeat` `{"mode": "off"\|"all"\|"one"}` | |
| `POST /queue/next`, `/queue/add` `{"items": [...]}` | Play next / add to queue |
| `POST /queue/remove` `{"uid"}`, `/queue/move` `{"uid", "to"}`, `/queue/jump` `{"uid"}`, `/queue/clear` | Clear keeps the playing song |
| `GET /waveform/{track_id}` | `200` peaks, duration and loudness; `202` while computing (a `waveform` event follows) |

Stream links follow the same rules as downloads (supported sites only, tracking parameters dropped). A link to a song already in the library plays the local file.

## How playback works

- The backend starts mpv on the first play and drives it over its JSON IPC (a named pipe on Windows). JSON IPC rather than libmpv: mpv stays an external tool like yt-dlp and ffmpeg, nothing is linked at build time, and a decoder crash can't take the backend down. Every mpv option is fixed in `crates/playback/src/mpv.rs`, with `--no-config` so your own mpv setup doesn't change anything.
- The queue in the database is the source of truth. mpv only holds the current song and the next one, which is what gapless playback needs; when mpv moves on by itself, the queue follows.
- Loudness: ReplayGain tags when a file has them; otherwise Murmur measures the track (ITU-R BS.1770, the measure behind ReplayGain 2) and passes the gain to mpv. Streams use mpv's `loudnorm` filter. The first time a song plays it may not be measured yet; from then on it is.
- Waveforms and loudness come from one ffmpeg pass per track, cached in the database until the file changes.
- Streams: mpv opens YouTube and SoundCloud pages through yt-dlp; a separate yt-dlp run reads the title, artist and cover. Only the cleaned page link is logged.
- The queue, the position in the current song, volume, shuffle and repeat survive a restart. Closing the app window stops playback.
- Media keys and the Windows media overlay are handled by the desktop shell (`app/src-tauri/src/media.rs`), which passes key presses to the UI, which sends them to the backend.

## How downloads work

1. The link is checked and rebuilt: only single songs on YouTube, YouTube Music and SoundCloud; every tracking parameter is dropped.
2. If the song is already in the library (by source ID for YouTube, by link for SoundCloud), the existing track is returned and nothing is queued.
3. A worker runs `yt-dlp --dump-single-json` to learn the song's source ID, and checks the archive again: a SoundCloud short link to a song you have ends as a `duplicate` job pointing at the existing track.
4. The download runs from that saved metadata: best audio stream kept in its own format (no FLAC conversion), metadata and cover embedded, file named `Artist - Title [id].ext`. Progress comes from JSON lines yt-dlp prints through `--progress-template`.
5. The names are cleaned (`murmur_core::names`): video words such as "(Official Video)" and "[HD]" go, "Artist - Title" is split when the artist is the uploader or the site says so, featured artists join the artists, repeated artists drop. Artists come from the site's own list and are never split on commas. The cleaned title and artist go into the database and the file's tags (several artists as `A; B`, which MusicBee reads as a list); nothing else in the file changes. A split Murmur isn't sure of (someone else's upload) is only a suggestion on the job. The names from before are kept on the job (`names`) for Undo.
6. The track is recorded with the raw yt-dlp metadata, so it can be reprocessed later.

yt-dlp runs with `--ignore-config`, so your own yt-dlp config doesn't change anything. Every argument is fixed in `crates/downloads/src/ytdlp.rs`; only the cleaned URL comes from the request, after `--`.

A job cut off by a restart is queued again on the next start and yt-dlp continues the partial file. After three interrupted tries it is marked failed.

## How the library is read

The library module reads the folders in `[library] folders` (default: your Music folder; `.dev/library` in development builds) when the backend starts and on `POST /api/library/scan`. Files are opened read-only. MP3, FLAC, WAV, OGG, Opus and M4A files become songs with their tags' title, artists, album and length; a file the library already has (by path, either slash, any case) is skipped, so Murmur's own downloads aren't added twice. A YouTube or SoundCloud link in the tags (yt-dlp writes one into `comment` and `purl`) ties the file to that song, so search shows it as in the library and downloading it again says it's already there.

The scan also keeps each file's size and modified time: a file changed in another program has its tags read again, a moved file takes its song along, and a gone file marks its song missing (never removed). `[library] exclude` skips folders, `min_size_kb` skips tiny files, and `watch` (default on) rescans a few seconds after the folders change. `GET /api/library/check` lists missing files, and `GET /api/library/leftovers` lists files that aren't in the library and why (`crates/library/src/leftovers.rs`).

**Files Murmur changes.** Only through `murmur_core::files`: Murmur changes a file only if it made it itself and nobody has changed it since (size and modified time as recorded). Changes go through a temporary file, and a backup goes into `backups/` next to the database first (kept 30 days). Downloads go into Murmur's work folder first, then land in the downloads folder under a name no other file has. `crates/core/tests/writers.rs` lists every place in the code that can write a file.

**MusicBee import** (`musicbee` module, `[musicbee] xml` and `playlists`). It reads MusicBee's iTunes-format library file and its M3U playlists folder, and only reads them. `POST /api/musicbee/preview` works out what would come over. The UI saves ratings, play counts (`POST /api/playback/plays/imported`) and playlists through their own modules, then records the import with `POST /api/musicbee/imports`, which also sets earlier dates added. `POST /api/musicbee/imports/{id}/undo` puts the dates back.

Search marks a result as in the library by its ID or link (including links you confirmed). Otherwise, a library song with the same title and artist (ignoring case, punctuation, video words and "feat."/"prod." credits, but not versions like "Remix") and a length within 3 seconds is a `possible` match, shown apart and never counted as in the library until you say it's the same song.

## Tests

```powershell
cargo test
```

The integration tests in `crates/downloads/tests` run the whole job flow against a small fake yt-dlp, so they need no network or real tools. The playback tests in `crates/playback/tests` play generated WAV files through a real mpv with a silent audio output when mpv is installed, and skip those cases when it isn't.

## Trying shared playlists on one PC

`cargo run -p murmur --example two_murmurs` starts two backends with made-up songs that find each other through a relay on this PC; `--no-direct` lets only the relay through, as a strict VPN would. Nothing is kept. Open each in a browser from `app/`:

```
VITE_MURMUR_URL=http://127.0.0.1:8661 VITE_MURMUR_KEY=<the key it prints> npx vite --port 1420
VITE_MURMUR_URL=http://127.0.0.1:8662 VITE_MURMUR_KEY=<the key it prints> npx vite --port 1421 --bypass-lock
```
