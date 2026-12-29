# Features

What Murmur does, and where to find it.

## Finding music

- **Search** covers YouTube Music and SoundCloud: songs, artists, albums and playlists, plus songs by a line of their lyrics. The **Library** button searches only your own songs and works offline.
- An **age-restricted** YouTube song plays and downloads from an exact copy of it when there is one, and says so when there isn't.
- **Artist pages** bring your songs, YouTube Music and SoundCloud together. The icons under the name switch between them.
- **Producer pages:** click a producer in a song's credits to see what they produced. **Look up every song** in Settings fills producers in across your library.
- **Discover** has artists you might like, mixes and new releases. A mix can start from any song or artist: right-click a song and choose **Start a mix from this**.
- **Listen later** holds songs, artists and albums you want to check out, and brings them back one at a time.
- **Autoplay** carries on with similar songs when yours run out. Nothing is added to your library. Turn it off under **Settings > Playback**.

## Keeping it

- A song you add can stay a stream or become a file of your own. **Download** is in its menu.
- Downloads keep the site's own audio, without converting it to another format.
- **Library folders** can hold MP3, FLAC, WAV, OGG, Opus and M4A files.

## Playing it

- **Waveform:** click or drag to seek. The full-width one can be turned off with its button in the player bar.
- **Lyrics** follow the song when timed ones exist. Under **Settings > Lyrics** you can add romaji (and the same for Russian, Korean and Chinese) and a translation into your own language, both worked out on your computer.
- **Your own lyrics:** choose **Edit lyrics…** in a song's menu to write them, then tap along to time them. For a downloaded song, Murmur can also try to time them for you. **Share** sends your own to LRCLIB, so others get them.
- **Better lyrics later:** **Find new lyrics**, in the menu of songs and playlists and under **Settings > Lyrics**, asks the sites again. Your own lyrics are left alone.
- **Full screen** shows the cover and large lyrics, with effects that move with the music. Songs with an official video can show that too. If Murmur doesn't find it, **Pick a video…** takes a YouTube link. Press Esc to leave.
- **Sound:** a 10-band equalizer, playback speed, volume normalizing and crossfade. Your files stay as they are. The **Sound** button on the player bar has the equalizer, speed and crossfade.
- **Highlights:** right-click the waveform and choose **Mark a highlight**, or Shift and drag on the seek bar. The highlights button can then play only those parts.
- **Sleep timer** and **Stop after this song** are in the player bar's ⋯ menu.

## Playlists

- Drag songs from any list onto a playlist, and playlists into folders. Folders can go inside folders.
- **Auto playlists** fill themselves from rules, like "rated 8 or more" or "in no playlist". Press **+** in the library panel.
- Each playlist's ⋯ menu can export it as M3U for other players, or as a Murmur playlist that also keeps links and pictures.

## Making it yours

- **Themes:** under **Settings > Appearance**, pick Dark, Light, Cocoa, Slate, colors matched to the cover, or your own.
- **Edit layout:** move, hide, dock or float parts of the window and switch between saved layouts. Press **Ctrl+K** and type "layout".

## Ratings, battles and stats

- Rate songs from 0.0 to 10.0. Albums and artists get a score from their songs.
- **Battle** shows two songs at a time and you pick one. It turns into a ranking and can suggest ratings. It's in the menu of songs, albums, playlists and folders.
- **Stats** covers a week, month, year or any dates, as figures or as pages you scroll through while your top songs play. Each year also has a **Wrapped**.
- **History** lists everything that started playing, newest first.

## Tidying up

- **Look up metadata…** in a song's menu checks its details against its own site and music catalogs. You choose what to take.
- **Edit tags…** changes the tags inside a file. The old file is kept for 30 days.
- **Resolve metadata** gathers songs with something missing or wrong, and duplicates.
- **Organize files…** under **Settings > Library folders** moves files into tidy folders. You see every move first, and each run can be undone.

## Connecting other services

All of these are off until you turn them on under **Settings > Sharing**.

- **ListenBrainz** is free. Paste the token from your ListenBrainz settings, and Murmur can send your plays and bring your history over.
- **Last.fm** needs an API key, which Last.fm now only gives to paying members.
- **Discord** can show what you're playing. Any song, playlist or folder can be left out.

## Turning features off

Most features are separate parts. To remove one completely, close Murmur, open `%APPDATA%\Murmur\config.toml` in Notepad, change it from `true` to `false` under `[modules]`, and open Murmur again.
