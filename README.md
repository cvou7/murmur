<p align="center">
  <img src="app/src-tauri/icons/128x128@2x.png" alt="" width="128">
</p>

<h1 align="center">Murmur</h1>

<p align="center">
  <b>Your music files, YouTube Music and SoundCloud in one player.</b>
</p>

<p align="center">
  <a href="https://github.com/cvou7/murmur/releases/latest"><img src="https://img.shields.io/github/v/release/cvou7/murmur?label=release&color=ec4f8a" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/Windows-11-0078d4" alt="Windows 11">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-3da639" alt="License: GPL 3.0 or later"></a>
  <img src="https://img.shields.io/badge/account-not%20needed-555" alt="No account needed">
</p>

<p align="center">
  <a href="https://github.com/cvou7/murmur/releases/latest"><b>Download for Windows</b></a>
  &nbsp;·&nbsp;
  <a href="https://cvou7.github.io/murmur/"><b>Website</b></a>
  &nbsp;·&nbsp;
  <a href="#highlights">Highlights</a>
  &nbsp;·&nbsp;
  <a href="#quick-start">Quick start</a>
  &nbsp;·&nbsp;
  <a href="#documentation">Documentation</a>
</p>

Murmur is a desktop music player for the library you already have and for everything you haven't saved yet. Search YouTube Music and SoundCloud, stream what you find, and keep the songs you like as files of your own. It's free and open source.

![Murmur playing a song, with playlists on the left, the song list in the middle and the queue on the right](docs/screenshots/library.jpg)

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/full-screen.jpg" alt="Full screen with the cover and large synced lyrics"><p align="center"><sub>Full screen with synced lyrics</sub></p></td>
    <td width="50%"><img src="docs/screenshots/albums.jpg" alt="An album page with ratings, beside the Now playing panel"><p align="center"><sub>Albums, with your own ratings</sub></p></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/import.jpg" alt="A playlist from a link, matched song by song before importing"><p align="center"><sub>A playlist brought in from a link</sub></p></td>
    <td width="50%"><img src="docs/screenshots/battle.jpg" alt="Two songs side by side in a battle"><p align="center"><sub>Battle: pick the one you like more</sub></p></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/palette.jpg" alt="The Ctrl+K box listing artists, albums and songs"><p align="center"><sub>Ctrl+K finds anything</sub></p></td>
    <td width="50%"><img src="docs/screenshots/stats.jpg" alt="The first page of Stats over a wall of album covers"><p align="center"><sub>Stats you can scroll through</sub></p></td>
  </tr>
</table>

<p align="center"><sub>These are real albums, shown under Creative Commons licenses. <a href="docs/screenshots/CREDITS.md">Credits</a></sub></p>

## Highlights

### Find and keep

- **One search** for songs, artists, albums and playlists on YouTube Music and SoundCloud, and for songs by a line of their lyrics. Or paste a link.
- **Stream or download.** Play right away, or save into your own library with tidied names.
- **From your browser.** An [extension](docs/browser-extension.md) adds a Murmur button to YouTube, YouTube Music and SoundCloud.
- **Playlists from anywhere.** Bring them in from YouTube, SoundCloud, Spotify and Apple Music links, and check the matches before anything is saved.
- **Something new.** Artist pages, mixes, new releases and Autoplay when your queue ends.
- **Coming from MusicBee?** Import your ratings, play counts and playlists.

### Play

- **Waveform seek bar**, gapless playback, a queue, media keys and a sleep timer.
- **Lyrics that follow the song**, with romaji for some and a translation into your own language. Write and time your own where there are none.
- **Sound to taste**: 10-band equalizer, playback speed, crossfade and volume normalizing.
- **Full screen** with effects that move with the music, and music videos.
- **Highlights:** mark the best parts of a song and play just those.
- **Make it yours** with themes, and move the parts of the window where you want them.

<p align="center">
  <img src="docs/screenshots/full-screen-effects.webp" alt="The full screen view with its colors and waveform moving to the music" width="720">
</p>

### Organize

- **A real library**: albums, artists, playlists in folders, and auto playlists built from your own rules.
- **Ratings and battles.** Rate from 0.0 to 10.0, or pick between two songs at a time until you have a ranking.
- **Tidy up safely.** Fix song details, edit tags, find duplicates and organize files, with a preview or Undo.
- **Stats and Wrapped** from your own listening, with history import from Last.fm and ListenBrainz.
- **Daily backups.**

The full list, and where to find each thing, is in [Features](docs/features.md).

## Quick start

You need a 64-bit Windows 11 computer. Windows 10 should work but hasn't been tested. There's no Mac, Linux or phone version.

1. Download the installer from the [latest release](https://github.com/cvou7/murmur/releases/latest) and run it. It brings everything Murmur needs.
2. The installer isn't code-signed, so Windows SmartScreen may warn you. If you downloaded it from this page, choose **More info**, then **Run anyway**.
3. Open Murmur, say where your music is, and double-click a song. Press **Ctrl+K** to jump to any song, page or action.

Murmur tells you when there's an update. You can also open **Settings** and choose **Check for updates** under **About**.

## Documentation

| Guide | What's in it |
|---|---|
| [Getting started](docs/getting-started.md) | Installing, the first run, importing from MusicBee, handy keys |
| [Features](docs/features.md) | What Murmur does and where to find it |
| [Browser extension](docs/browser-extension.md) | A Murmur button on YouTube, YouTube Music and SoundCloud |
| [Backing up and moving](docs/moving-and-backup.md) | Keeping your library safe, or moving it to another computer |
| [Questions and problems](docs/faq.md) | Common questions and fixes |
| [What Murmur is and isn't](docs/scope.md) | What fits, worth a read before asking for a feature |
| [Changelog](CHANGELOG.md) | What changed in each version |
| [Developing](docs/DEVELOPMENT.md) | Running from source, how it works, the local API |

## Your files and your privacy

- **Your folders are only read.** Murmur changes a file only if it downloaded it, or when you ask, for example by editing tags or organizing.
- **Your library stays on your computer**, with its ratings, playlists and history.
- **Online** is used to search and play, and to look up lyrics, pictures and song details. Lyrics are uploaded only when you press **Share**. Last.fm, ListenBrainz and Discord stay off until you turn them on.
- **Shared playlists** connect to nothing until you share or join one. Friends get song names and links, never files. Your Murmurs connect straight to each other when they can, so friends could see your internet address; otherwise a public relay passes the data on, encrypted.
- **Translation and lyric timing** run on your computer, after downloading their models the first time.

Downloading from YouTube or SoundCloud is subject to those sites' terms and to copyright where you live. Only download what you're allowed to. Murmur isn't affiliated with any of the services named here.

## Under the hood

A Rust backend runs as a local server and owns your library and playback, using SQLite, mpv, yt-dlp and ffmpeg. The desktop app is Tauri with a Svelte interface. Most features are separate modules that you can [turn off](docs/features.md#turning-features-off). To run it from source, see [Developing](docs/DEVELOPMENT.md).

## Feedback

[Report a bug or ask for a feature](https://github.com/cvou7/murmur/issues/new/choose). To report a security problem privately, see [SECURITY.md](SECURITY.md).

## How it's made

Murmur is designed, directed and tested by [cvou7](https://github.com/cvou7), and built with Claude, Anthropic's AI.

## License

Murmur is free software under the [GNU General Public License](LICENSE), version 3 or later. The software and models it uses are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
