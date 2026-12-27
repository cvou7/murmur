# Releasing Murmur

## What the installer carries, and what is downloaded later

In the installer: the app, the backend (with the Japanese dictionary used for romaji, about 44 MB, and its license), mpv, ffmpeg, yt-dlp, Deno and WebView2's small installer.

Downloaded only when you ask for the feature, checked by SHA-256, kept in Murmur's data folder:

| What | Size | From |
|---|---|---|
| Automatic lyric timing: ONNX Runtime, a voice-separation model and a speech model for the song's language | up to about 376 MB at first | PyPI, sherpa-onnx releases on GitHub, Hugging Face |
| Lyrics translation, per language | 25 to 38 MB | Mozilla's translation model storage |

On Windows the program installs into `%LOCALAPPDATA%\Murmur` and a new install keeps its database in `%LOCALAPPDATA%\Murmur Data` (one that already has a database in the first folder keeps using it). Settings are in `%APPDATA%\Murmur`.

To try an installer on a computer that already runs Murmur, build a trial one with `npm run build:trial`: "Murmur Trial" has its own program, settings, database, port and music folder (`Music\Murmur Trial`).

## Updates (once)

1. In `app/`, run `npx tauri signer generate -w "$HOME\.tauri\murmur.key"` (PowerShell). Keep the private key and its password somewhere safe and out of the repository. If they're lost, installed copies can't be updated.
2. The installer build needs these in its environment:

| Variable | What |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | the private key file's path or contents |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | its password |
| `MURMUR_UPDATE_PUBKEY` | the contents of the `.pub` file |
| `MURMUR_UPDATE_URL` | optional: the https address of `latest.json`, if not this repository's latest release |

A build without `MURMUR_UPDATE_PUBKEY` never looks for updates. Trial builds never do.

Signing during a build also reads the public key from `app/src-tauri/tauri.updates.conf.json`. If you use your own key, put your public key there too.

## Each release

1. Set the version, and date its section in `CHANGELOG.md`.
2. In `app/`: `npm run tauri build -- --config src-tauri/tauri.updates.conf.json`. The installer and its `.sig` file are in `src-tauri/target/release/bundle/nsis/`.
3. Publish the installer together with a `latest.json`:

```json
{
  "version": "1.0.0",
  "notes": "What changed",
  "platforms": {
    "windows-x86_64": {
      "url": "https://.../Murmur_1.0.0_x64-setup.exe",
      "signature": "the contents of the .sig file"
    }
  }
}
```
