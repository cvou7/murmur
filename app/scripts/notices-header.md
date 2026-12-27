# Third-party notices

Murmur uses the software, fonts and models below. Each stays under its own license. This file is written by `app/scripts/notices.mjs`; don't edit it by hand. Murmur itself is under the GNU General Public License, version 3 or later, and its source is at <https://github.com/cvou7/murmur>.

## Programs shipped with the installer

These run as separate programs that Murmur starts. The installer puts them, with their license files, in the `tools` folder.

| Program | License of the file shipped | Source |
|---|---|---|
| [mpv](https://mpv.io), Windows build by shinchiro | GPL-3.0-or-later (mpv is GPL-2.0-or-later; this build includes FFmpeg built with `--enable-version3`) | [mpv commit bcde6b93cc](https://github.com/mpv-player/mpv/tree/bcde6b93cca4d128d84e1a60d1a6db2cd81c889e), [build scripts](https://github.com/shinchiro/mpv-winbuild-cmake/tree/20261111) |
| [FFmpeg and FFprobe](https://ffmpeg.org) 9.1, essentials build by gyan.dev | GPL-3.0 | [FFmpeg commit 74e4393595](https://github.com/FFmpeg/FFmpeg/commit/74e4393595), [build page](https://www.gyan.dev/ffmpeg/builds/) |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) 2026.11.23, `yt-dlp.exe` | GPL-3.0-or-later (yt-dlp's own code is under the Unlicense; the Windows program bundles GPL code) | [source](https://github.com/yt-dlp/yt-dlp/tree/2026.11.23) |
| [Deno](https://deno.com) 2.9.8 | MIT | [source](https://github.com/denoland/deno/tree/v2.9.8) |

The installer also carries `d3dcompiler_43.dll` (Microsoft DirectX, from the mpv build) and Microsoft's WebView2 bootstrapper, both under Microsoft's redistribution terms. The programs include Microsoft's C runtime.

## Downloaded only when you ask

Murmur doesn't ship these. It downloads them to your computer when you turn the feature on, and checks each file's SHA-256.

| What | License | From |
|---|---|---|
| ONNX Runtime 1.24.2 (Microsoft) | MIT | PyPI |
| Omnilingual ASR 300M CTC (Meta), used to time lyrics | Apache-2.0 | sherpa-onnx releases |
| Japanese HuBERT phoneme model (air-air's ONNX build of prj-beatrice's, after rinna's), used to time Japanese lyrics | Apache-2.0 | Hugging Face |
| GigaAM v3 (SaluteDevices, ONNX build by csukuangfj), used to time Russian lyrics | MIT | Hugging Face |
| UVR-MDX-NET Voc FT, from [Ultimate Vocal Remover](https://github.com/Anjok07/ultimatevocalremovergui) by Anjok07 and aufr33, used to separate vocals | No license is published for this model. UVR's MIT license covers its code, not its models; it asks apps that use them to credit UVR and its developers. | sherpa-onnx releases |
| Firefox Translations models (Mozilla), used to translate lyrics | MPL-2.0 | Mozilla's model storage |

## Fonts and icons

- Manrope, under the SIL Open Font License 1.1 (listed with the npm packages below).
- The Discord mark and the marks beside artist links (Spotify, Tidal, Bandcamp and so on) are from [Simple Icons](https://simpleicons.org) (CC0). YouTube, YouTube Music, SoundCloud, Last.fm, Discord and other names and marks belong to their owners. Murmur isn't affiliated with or endorsed by them.
