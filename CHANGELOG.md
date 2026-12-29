# Changelog

## 1.1.1

### Fixed
- **Library panel:** it no longer comes up empty when two of the first four playlists in a folder start with the same song. Your playlists were never touched.

## 1.1.0

- Themes (Dark, Light, Cocoa, Slate, Match the cover, or your own colors) and surfaces for the panels, with previews in Settings.
- Arrange the window your way: move, hide, dock or float its parts, and switch between saved layouts.
- Any part of Now Playing, such as the lyrics or the queue, can have a panel of its own, beside, above or below the others. Lists and the player bar come in three sizes, and there are four ready-made layouts to start from.
- Settings shows one section at a time, with search.
- Translate lyrics into your own language.
- Highlights: play songs from the parts you like.
- A **Sound** button on the player bar opens the equalizer, speed and crossfade.
- Settings opens between your library and Now Playing, so a playlist is one click away.
- Sorting by artist keeps each album's songs together.
- SoundCloud track and album lists load on a VPN that stops the site's name from being looked up, and a list that still fails says so plainly.
- In **Add to playlist**, a playlist that already has the song says so.
- Every slider now looks and behaves like the volume slider.
- Removed songs can be given another copy by hand and are dimmed everywhere.
- Faster library lyric search that plays from the line, and lighter long playlists.
- Every view has its own top bar icon, new cover changes and three ways to measure the waveform.
- React to music now works with a music video in the cover's place, following the video's own sound. The picture stays still, and the whole screen stays clean.
- Behind the lyrics, the video keeps in step at other playback speeds.
- With a 4:3 or upright video in the cover's place, the title and artist line up with the picture's edges.

## 1.0.2

- Murmur shows how far an update's download is.
- It looks for updates again every few hours, and soon after a check that failed.
- When you import a playlist, the counts above the list (to pick, not found) show just those songs. Importing with some missing asks first.
- An imported playlist keeps a note of the songs that weren't found, so you can find them later. A song found then goes into its old place.
- With a music video behind the lyrics, the video now stays sharp and in its own colors, and blurs only toward the lyrics.
- Murmur opens sooner.
- An age-restricted YouTube song plays and downloads from an exact copy of it when there is one, and says so when there isn't.
- YouTube songs start sooner, and music videos get on screen sooner.
- The column bar in song lists lights up with the rest of the page when React to music is on.
- Waveforms show each stretch's average level, and a song recorded off-center no longer looks louder than it is.
- More songs find their music video: the artist's official YouTube channel is checked too, shorter radio-edit videos count, and Japanese and Russian titles are matched better. Uploads from festivals and tours are no longer offered as the video.
- Where there's no video but the artist made a visualizer, that's offered and named as one.
- **Pick a video…** also lists uploads of the song's video from unofficial channels, to choose yourself.
- **Pick a video…** takes a YouTube link for a song, and **Look again** asks once more. Both are in the Video button's menu, or in the song menu in full view when no video was found.
- A music video carries on when YouTube refuses its address partway.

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
