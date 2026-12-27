# Backing up and moving your library

Murmur keeps two separate things:

- **Your music files**, wherever they already are. Downloads are in the `Murmur` folder inside your Music folder.
- **Everything it knows about them**: playlists, ratings, plays, lyrics, links and settings. This is what a backup holds.

**A backup doesn't include your music files.** Copy those yourself.

## Backups

Murmur backs up every day by default and keeps the last 10. Under **Settings > Backup** you can:

- change how often, and how many to keep
- choose a second folder that gets a copy of each one, such as another drive
- press **Back up now**
- restore any backup from its ⋯ menu

Restoring replaces what's in Murmur now. That's backed up first, so you can go back.

If you connected Last.fm or ListenBrainz, those sign-ins are in the backup too, so keep the files private.

## Move to another computer

1. On the old computer, go to **Settings > Backup** and press **Back up now**.
2. In the new backup's ⋯ menu, choose **Save a copy…** and put it on a USB drive or in the cloud. Copy your music folders over as well.
3. On the new computer, install Murmur and go to **Settings > Backup > Restore from file…**. Pick the copy.
4. Go to **Settings > Library folders** and make sure the folders are where your music is now. Add the new place if it isn't listed.

Murmur recognizes files that moved, so they keep their ratings, plays and playlists.

A few choices about how the window looks, such as panel sizes, stay with each computer.

## Move between two copies on one computer

This also works if you built Murmur yourself and now want the installed one.

1. In the first copy, press **Back up now**. If you built Murmur from source, its backups are in `.dev\data\backups\app` inside the source folder.
2. In the other, press **Restore from file…** and pick that backup.

Songs keep playing from where their files are now, so don't delete the first copy's music folder.

## Move it by hand

A backup is safer, but you can copy the files:

1. Close Murmur on both sides.
2. In `%LOCALAPPDATA%\Murmur Data`, copy every file that starts with `murmur.db`, and `removed-songs.db` if it's there.
3. Put them in the same folder on the other side. Keep a copy of what was there.

Paste the folder's address into File Explorer to open it.

## One playlist at a time

Choose **Export as Murmur playlist…** in a playlist's or folder's ⋯ menu. On the other computer, go to **Settings > Import > Import…** and choose **Murmur playlist**. Songs with a link can stream there. Songs that were only files on your computer need their files there too.
