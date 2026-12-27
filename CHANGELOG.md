# Changelog

## 1.0.1

- **Send feedback** in Settings > About and in the command palette opens GitHub's page for bug reports and feature requests, and copies your Murmur and Windows versions to paste in. **Copy details** only copies them.
- History can be deleted: single plays, the last hour, today, chosen days or everything, with Undo. A deleted play leaves play counts and Stats too.
- Pointing at a song in a numbered list shows a play button in place of its number.
- **Preserve pitch** and **Normalize volume** are now off by default. A choice you made with the Normalize switch is kept.
- yt-dlp stays at the same place when it updates itself, so a VPN rule for it keeps working. If you made one for 1.0, point it at `yt-dlp.exe` in `%LOCALAPPDATA%\Murmur Data\tools\yt-dlp` once.
- In Stats, large figures no longer overlap in the full screen pages.
- The installer is Murmur's own dark window.

## 1.0.0

Murmur's first release. Murmur is a desktop music player for your own files and for YouTube Music and SoundCloud.

### Find music
- Search and stream songs, videos, artists, albums, playlists and lyrics, or paste a link.
- Artist and album pages that bring your library and both sites together.
- Discover: new releases, mixes and artists you might like. Autoplay carries on when the queue ends.
- Listen later, for things to check out.

### Keep it
- Download into your own library, with names cleaned up and Undo.
- Playlists and folders, auto playlists built from rules, and import from YouTube, SoundCloud, Spotify and Apple Music links.
- Albums and artists in the library, with an expanded view.
- Import ratings, play counts and playlists from MusicBee.
- Daily backups.

### Play it
- Lyrics stay where you scroll them until you go back to the current line.
- Gapless playback of your files, a waveform seek bar, a queue, media keys and a sleep timer.
- Equalizer, playback speed, crossfade and loudness levelling.
- Synced lyrics, word by word where available, and your own lyrics with tap-along timing.
- Romaji and English translation under lyrics, and automatic lyric timing, worked out on your computer.
- Full screen with effects, a smaller full view, music videos and a bass visualizer.
- Song credits, and SoundCloud comments on the waveform.

### Look after it
- Ratings and play history, showing where each song came from, and battle mode for ranking songs.
- Stats for any period, as figures or as pages to scroll through while your top songs play, and a yearly Wrapped.
- Look up and fix song details, find duplicates, edit tags and organize files.
- Songs you remove stop showing in your stats and history, and get their plays back if you add them again.

### Around the app
- Copy a song's link from its menu.
- Murmur's own right-click menus, with Save image and Copy image.
- Errors are said in plain words, with the technical text under Details.
- The window still closes if the app stops responding.
- Your views along the top bar, and panel controls that appear when you point at them.
- Command palette (Ctrl+K) and keyboard control, with Alt+Left and Alt+Right to go back and forward.
- Back and forward show the last pages at once, scrolled where you left them.
- A new install starts in your own Music folder, with a short welcome and a tour of the app.
- Last.fm and ListenBrainz scrobbling, and Discord status.
- Only the Murmur app can use its background service; web pages and browser extensions are refused.
- Features can be turned off one by one.
- The installer gets WebView2 when a computer doesn't have it. Windows 10 should work but hasn't been tested.
- In-app updates: **Check for updates** under **About** in Settings.
