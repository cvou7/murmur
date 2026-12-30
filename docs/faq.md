# Questions and problems

## About Murmur

### Is it free?

Yes. There's no paid version, no ads and no Murmur account. The code is open under the GNU General Public License.

### Does it run on Windows 10, Mac, Linux or phones?

It's made for 64-bit Windows 11. Windows 10 should work but hasn't been tested. There's no Mac, Linux or phone version.

### Will it change my music files?

Not by reading them. Murmur changes a file only if it downloaded it, or when you ask it to, by editing tags or organizing files. Both can be undone. If you delete a file from Murmur, with its song, with a merged duplicate or from the leftover files, it goes to the Recycle Bin.

### What does it send over the internet?

What you search for and play goes to YouTube Music and SoundCloud. Song and artist names go to services that have lyrics, pictures and song details. Your library, ratings and history stay on your computer unless you connect Last.fm, ListenBrainz or Discord. Translating and timing lyrics happen on your computer.

### Am I allowed to download songs?

That depends on the site's terms and the law where you live. Only download what you're allowed to.

## Installing

### Windows says it protected my PC

The installer isn't code-signed, which costs money every year, so Windows doesn't recognize it. If you got it from [the releases page](https://github.com/cvou7/murmur/releases/latest), choose **More info**, then **Run anyway**.

### How do I update?

Murmur tells you when there's a new version, and nothing installs until you press **Install**. You can also go to **Settings** and, under **About**, press **Check for updates**. Your library stays as it is.

## Playing and downloading

### Songs from YouTube won't play or download

YouTube sometimes turns a request away because it thinks it's a bot, and that happens much more on a VPN. Try these in order:

1. Wait a minute and try again.
2. Turn the VPN off, or switch to another server.
3. If your VPN can leave programs out, leave these out:
   - in `%LOCALAPPDATA%\Murmur`: `murmur-backend.exe`, and `mpv.exe`, `yt-dlp.exe`, `deno.exe` and `ffmpeg.exe` inside its `tools` folder
   - `yt-dlp.exe` in `%LOCALAPPDATA%\Murmur Data\tools\yt-dlp`. It stays there when yt-dlp updates.

### It says a song is protected

Some SoundCloud songs are locked by their label. Murmur can't play or download those. Search for the song on YouTube Music instead.

### Murmur skipped a song

If a stream won't start after a few tries, Murmur goes on to the next song. If it's a song you picked yourself, it stops and says why. After three songs in a row it stops, because the trouble is probably your connection, a VPN or the site.

### A song vanished from YouTube or SoundCloud

It stays in your library, and playlists show it dimmed. **Clean up** (**Settings > Library**) lists these songs under **Song details > No longer online**. If you downloaded it, your file still plays.

## Your library

### Where is everything kept?

| What | Where |
|---|---|
| Downloads | `Murmur` in your Music folder |
| Playlists, ratings, plays, lyrics | `%LOCALAPPDATA%\Murmur Data` |
| Backups | `%LOCALAPPDATA%\Murmur Data\backups\app` |
| Settings file | `%APPDATA%\Murmur\config.toml` |

### Can I change where downloads go?

Yes, in the settings file. Close Murmur, open the file in Notepad, and change `library_dir` under `[downloads]`. Songs you already downloaded stay where they are.

### My songs aren't showing up

Check that their folder is listed under **Settings > Library folders**, then press **Rescan**. Murmur reads MP3, FLAC, WAV, OGG, Opus and M4A files.

### I moved my music and songs say they're missing

Add the new folder under **Settings > Library folders**. Murmur finds the files again and keeps their ratings, plays and playlists.

### I removed a song by accident

Press **Ctrl+Z**. Later on, add the song again and its rating, plays and playlist places come back.

## Something else

Search the [open issues](https://github.com/cvou7/murmur/issues), or start a new one: **Send feedback** in **Settings**, under **About**, opens the choices and copies your Murmur and Windows versions, ready to paste into a bug report. Issues are public, so leave out file paths, account names and keys. Without a GitHub account, press **Copy details** and send them to whoever can pass it on.
