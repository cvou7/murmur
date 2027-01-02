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

GitHub builds and signs it (`.github/workflows/release.yml`).

1. Set the version (`app/src-tauri/tauri.conf.json`, `app/package.json`, the Cargo files), add its section to `CHANGELOG.md` (it becomes the release notes and the app's What's new screen; group it under `### New`, `### Better` and `### Fixed`, each line a short **bold name:** and then a few words), and get both into main.
   When the browser extension changed, raise its own version in `extension/manifest.json` too. The release gets it as `murmur-browser-extension.zip`.
2. On GitHub: Actions, Release, "Run workflow" on main. Approve the signing step when it asks.
3. Releases: open the draft, look it over and press "Publish release". Installed copies are offered it from then on.

Set up once:

1. Turn on two-factor sign-in for the GitHub account.
2. Settings, Environments, "New environment", named `release`. Tick "Required reviewers" and add yourself (leave "Prevent self-review" unticked). Under "Deployment branches and tags" choose "Selected branches and tags" and add `main`.
3. In that environment (not the repository's own secrets), add two secrets: `TAURI_SIGNING_PRIVATE_KEY`, the contents of the private key file, and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
4. Settings, Actions, General: require approval for all outside contributors' workflows, and keep the default token read-only.

The public key is written into the workflow. If the signing key ever changes, change it there too, but copies already installed only accept the old one.

## Building a release by hand

With the three variables above set, in `app/`: `npm run tauri build -- --config src-tauri/tauri.updates.conf.json`. The installer and its `.sig` file are in `src-tauri/target/release/bundle/nsis/`. Publish the installer together with a `latest.json`:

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
