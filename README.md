<p align="center">
  <img src="app/src-tauri/icons/128x128.png" alt="" width="96">
</p>

<h1 align="center">Murmur</h1>

<p align="center">
  <b>Your music files, YouTube Music and SoundCloud in one player.</b><br>
  Free and open source, for Windows.
</p>

<p align="center">
  <a href="https://github.com/cvou7/murmur/releases/latest"><b>Download for Windows</b></a>
  &nbsp;·&nbsp;
  <a href="docs/getting-started.md">Getting started</a>
  &nbsp;·&nbsp;
  <a href="docs/faq.md">Questions and problems</a>
  &nbsp;·&nbsp;
  <a href="CHANGELOG.md">What's in it</a>
  &nbsp;·&nbsp;
  <a href="docs/DEVELOPMENT.md">Build it yourself</a>
</p>

![Murmur playing a song, with playlists on the left, the song list in the middle and the queue on the right](docs/screenshots/library.jpg)

<p align="center"><sub>These are real albums, shown under Creative Commons licenses. <a href="docs/screenshots/CREDITS.md">Credits</a></sub></p>

Play the library you already have, search and stream what you don't, and keep the songs you like as files of your own. No Murmur account, no subscription.

## Find it, keep it

- Search songs, artists, albums, playlists and lyrics on YouTube Music and SoundCloud, or paste a link.
- Stream right away, or download into your own library with tidied names.
- Follow an artist through their releases, and find new ones with Discover and mixes.
- Bring in playlists from YouTube, SoundCloud, Spotify and Apple Music links.
- Coming from MusicBee? Import your ratings, play counts and playlists.

## Play it

- A waveform you can click to seek, gapless playback, a queue and media keys.
- Synced lyrics, with romaji or an English translation for some languages. Add and time your own where there are none.
- Equalizer, playback speed, crossfade and a sleep timer.
- Full screen with effects that move with the song, and music videos.

![The full screen view, with the cover and large synced lyrics](docs/screenshots/full-screen.jpg)

## Look after your library

- Albums, artists, playlists, folders, ratings, and auto playlists built from your own rules.
- Fix song details, edit tags, find duplicates and organize files, with a preview or Undo.
- Rank songs head to head in battle mode.
- Daily backups.

## Look back

Stats for any week, month or year, as figures or as pages you scroll through while your top songs play, plus a yearly Wrapped. You can also import your history from Last.fm or ListenBrainz, and scrobble to them.

![The first page of the Stats story, over a wall of album covers](docs/screenshots/stats.jpg)

## Getting started

You need a 64-bit Windows 11 computer. Windows 10 should work but hasn't been tested. There's no Linux or phone version.

1. Download the installer from the [latest release](https://github.com/cvou7/murmur/releases/latest) and run it. It brings everything Murmur needs.
2. The installer isn't code-signed, so Windows SmartScreen may warn you. If you downloaded it from this page, choose **More info**, then **Run anyway**.
3. Open Murmur. It starts with your Music folder, and you can add others in **Settings**, under **Library folders**.
4. Double-click a song to play it. Press **Ctrl+K** to jump to any song, page or action.

To update, open **Settings** and choose **Check for updates** under **About**.

More help: [getting started](docs/getting-started.md), [features](docs/features.md), [backing up and moving your library](docs/moving-and-backup.md), and [questions and problems](docs/faq.md).

## Your files and your privacy

- Reading your folders never changes them. Murmur changes a file only if it downloaded it, or when you ask, for example by editing tags or organizing files.
- Your library, ratings, playlists and history are stored on your computer.
- Murmur goes online to search and play, and to look up things like lyrics, pictures and song details. Last.fm, ListenBrainz and Discord stay off until you turn them on.
- Translation and automatic lyric timing run on your computer. They download their models the first time you use them.

Downloading from YouTube or SoundCloud is subject to those sites' terms and to copyright where you live. Only download what you're allowed to. Murmur isn't affiliated with any of the services named here.

## Feedback and problems

[Report a bug or ask for a feature](https://github.com/cvou7/murmur/issues/new/choose). [What Murmur is and isn't](docs/scope.md) says what fits, and [SECURITY.md](SECURITY.md) how to report a security problem privately.

## For developers

Murmur is a Rust backend with a Tauri and Svelte desktop app. [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) covers running it from source, how it works and its local API. Parts you don't want can be switched off in its config file, and then they disappear from the app.

## How it's made

Murmur is designed, directed and tested by [cvou7](https://github.com/cvou7), and built with Claude, Anthropic's AI.

## License

Murmur is free software under the [GNU General Public License](LICENSE), version 3 or later. The software and models it uses are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
