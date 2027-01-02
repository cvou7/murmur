# Changelog

## 1.4.0

### New
- **Shared playlists:** choose **Share with friends…** in a playlist's menu and send the invite code. Friends join from the library's **+** button, everybody keeps a copy, and you choose who can edit. Only song names and links are shared, never files.
- **Browser extension:** a Murmur button on YouTube, YouTube Music and SoundCloud downloads a song, adds it to your library or a playlist, or saves a song, artist or album for later. Connect your browser once with a code from **Settings > Devices**. It can only add things, and websites can't reach Murmur. For Chrome, Edge, Brave and other Chromium browsers; **Settings > Devices** also shows how to get it.

### Better
- **Downloads:** pick several songs with Ctrl or Shift, then right-click or press **Delete** to remove them from your library, with or without their files. A removed song leaves the list, and **Undo** brings it back.

### Fixed
- **Playing from a search inside a list:** searching in a playlist, folder, auto playlist or Songs and playing a result now queues what the search shows, in that order, not the whole list. Play and Shuffle follow the search too.

## 1.3.0

### New
- **Open at sign-in:** Settings > Startup can open Murmur when you sign in to Windows, minimized if you like. It doesn't start playing.
- **Play from a cover:** point at a playlist or folder in your library and press the play button on its cover. It starts in the playlist's current sort, without opening it.
- **Look up lyrics…:** in a song's menu or the lyrics in Now Playing, read what each lyrics site has and pick the one you want. Change the title or artist to search again, and **Undo** takes it back.
- **Find songs by producer:** type a producer's name in search, or in the search box of a playlist, folder or Songs, to find what they produced. It shows "prod. …" when that's why a song is there.
- **Organize files automatically:** the switch for new downloads now covers songs you edit too. Change a song's artist, album or title and its file moves to the matching folder, which is made if it doesn't exist. Undo the edit and the file goes back. It's off unless you turn it on; if you had it on for downloads, it stays on and covers edits as well.
- **Delete the other file when merging duplicates:** a switch under **Duplicates** in **Clean up**, off by default, sends it to the Recycle Bin. Undo brings it back.
- **Leftover files:** see music files on your computer that aren't in your library, and why. Delete them, add them back or leave them. It's under **Missing & leftover** in **Clean up**.

### Better
- **Add to playlist is a checklist:** every playlist has a box, ticked if the song is already in it. Click to add or take out; the menu stays open, so you can do several. Tick again, or press **Undo**, and the song goes back to its old spot. With several songs picked, a dash means only some are in that playlist, and clicking it adds the rest.
- **Your library's top stays put:** the pages, the Playlists, Albums and Artists buttons, search and sort no longer scroll away with a long list. Only the list scrolls, in the side panel and in the expanded library.
- **A simpler Library page:** everything that needs fixing is in one place, **Clean up**, with **Song details**, **Duplicates** and **Missing & leftover**. It takes over from Resolve metadata, Find duplicates and Library check. Organizing files is now done right in **Settings > Library**, and **Import…** is in your library's **+** menu.
- **Lyrics for messy titles:** a song called "2010 justin bieber prod m8i" is now also looked up as "2010 Justin Bieber". Murmur leaves out producers, "free dl" and the like, reads reposts titled "Artist - Song", and tries the name a song was released under. Timed lyrics are used even if the upload is longer or shorter than the release; shift them in **Time it** if they're off. Your titles stay as they are, and remixes, slowed and sped up versions are left alone.
- **Romaji and translation switches:** they take no room in the lyrics until you point at the **Lyrics** heading.
- **One menu for the song playing:** right-click it in Now Playing, the queue or the player bar and you get the same menu, with everything a song has in a list plus **Locate playing song**, **Stop after this song** and **Sleep timer**. On the player bar it now opens from anywhere that isn't a button.
- **Simpler song menu:** **Stop using file lyrics** is now only under **Settings > Lyrics**. **Use them again** and **Undo** are there too.
- **Organize files:** the artist folder follows the artist you see in Murmur, even when you changed it with **Look up metadata**. Albums by several artists still stay together.
- **Releases with several songs:** they get their own folder even when the release is named after one of its songs, so they no longer go to Singles. Album songs also get their track number from the album's own song list when the file has none. **Organize now** shows the changes first.
- **Recommended songs** under a playlist stay the same, after a restart or changes to the playlist too, until you press **Refresh**. It shows 10 songs, with **Show more** for up to 20, and a song you add or turn down is replaced where it was.

### Fixed
- **Album pages in a narrow window:** the buttons move to a new line whole instead of being squeezed.
- **Lyrics search results:** "now have no lyrics" no longer counts songs that never had any.
- **Playing a sorted playlist:** double-clicking a playlist or folder in the library panel, or playing it from the command palette, now follows its sort, like the Play button.
- **Recommendations:** for some songs YouTube Music answers with a few random ones. They're no longer offered as songs like it in Recommended songs, mixes or Autoplay.
- **Songs downloaded again:** when a song's file was lost and you download it again, it's organized automatically like any new download.
- **Dragging over folders:** the highlight in the library no longer flashes as you drag a playlist or folder past a folder's edge or arrow.

## 1.2.0

### New
- **Producer pages:** click a producer in a song's credits to see what they produced. You can add producers by hand, search for them, and turn on **Look up every song** in Settings to fill them in across your library.
- **What's new:** after an update, Murmur shows what changed. Open it again from Settings > About.
- **Share lyrics:** send lyrics you timed or added to LRCLIB, so others get them. Nothing is uploaded unless you press **Share**.
- **Find new lyrics:** for picked songs, a playlist or your whole library, with Undo. Songs whose files carry unsynced lyrics can now get synced ones.
- **Stop using file lyrics:** for picked songs or your whole library, to search online instead. Your files aren't changed.

### Better
- **Retiming lyrics:** click any line in **Time it** to time it again. Checking them is optional, and the sung line is easier to see.
- **Synced lyrics show up later:** songs without them are checked again now and then, and **Look again** is there for any song.
- **Folder pages:** take songs out of the folder's playlists, and jump to a song in any playlist inside, including ones in folders inside.
- **Add to playlist:** the playlist you're in is listed too, with its check mark.

### Fixed
- **Lyrics for songs by several artists:** found more often, and **Look again** now says what it found.

## 1.1.1

### Fixed
- **Library panel:** it no longer comes up empty when two of the first four playlists in a folder start with the same song. Your playlists were never touched.

## 1.1.0

### New
- **Themes and surfaces:** Dark, Light, Cocoa, Slate, Match the cover or your own colors, with previews in Settings.
- **Edit layout:** move, hide, dock or float parts of the window, save layouts, or start from one of four ready-made ones.
- **Panels of their own:** any part of Now Playing, such as the lyrics or the queue, can sit beside, above or below the others.
- **Sizes:** lists and the player bar come in three.
- **Highlights:** play songs from the parts you like.
- **Sound button:** equalizer, speed and crossfade from the player bar.
- **Lyrics in your language:** translate them into your own.
- **Cover changes and waveforms:** new ways for covers to change, and three ways to measure the waveform.

### Better
- **Settings:** one section at a time, with search, and it opens between your library and Now Playing.
- **Top bar:** an icon for every view.
- **Add to playlist:** a playlist that already has the song says so.
- **Removed songs:** dimmed everywhere, and you can give one another copy by hand.
- **Lyric search in your library:** faster, and it plays from the line.
- **Long playlists:** lighter.
- **Sliders:** they all look and behave like the volume slider.
- **React to music:** works with a music video in the cover's place, following the video's own sound. The picture stays still, and the whole screen stays clean.

### Fixed
- **Skipping quickly:** it no longer holds up loading.
- **SoundCloud on a VPN:** track and album lists load when the VPN stops the site's name from being looked up, and a list that still fails says so plainly.
- **Sorting by artist:** each album's songs stay together.
- **Video behind the lyrics:** it keeps in step at other playback speeds.
- **4:3 and upright videos:** the title and artist line up with the picture's edges.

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
