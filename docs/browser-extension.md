# Browser extension

Adds a Murmur button to YouTube, YouTube Music and SoundCloud, so you can download or save what you find while you browse. It works in Chrome, Edge, Brave and other browsers built on Chromium, and needs Murmur 1.4 or newer. There's no Firefox version.

## Install it

It isn't in an extension store, so you add it by hand once.

1. Download `murmur-browser-extension.zip` from the [latest release](https://github.com/cvou7/murmur/releases/latest), under **Assets**.
2. Right-click the file, choose **Extract All…**, and put it in a folder you'll keep. The browser runs the extension from there, so don't delete it.
3. Open `chrome://extensions` in your browser (`edge://extensions` in Edge) and turn on **Developer mode**.
4. Press **Load unpacked** and choose the folder you extracted.

## Connect it to Murmur

1. In Murmur, go to **Settings > Devices** and press **Connect a browser…**. A code appears.
2. Click Murmur's icon in the browser's toolbar. If you don't see it, it's in the menu behind the puzzle piece.
3. Type the code.

You do this once for each browser. Tabs that were already open need a refresh.

## Use it

Murmur has to be open.

- **The button** is under a video on YouTube, in the player bar on YouTube Music, and on song pages and in the player bar on SoundCloud. It downloads the song. The small arrow beside it adds the song to your library or a playlist, or saves it for later.
- **Artist and album pages** have a button that saves them to **Listen later**.
- **Share windows** have the same button.
- **The toolbar icon** shows what's on the page, with the same choices.
- **Alt+right-click** a link to download a song straight away, or to save an artist or album for later. A normal right-click has a Murmur menu.

## Update it

Installing a new version of Murmur doesn't update the extension. If a button stops working, download the zip again, extract it over the old folder, and press the reload arrow on Murmur's card in `chrome://extensions`. You stay connected.

## What it can do

A connected browser can add songs, start downloads, see your playlists' names and check whether a song is already in your library. It can't list your library, change it or delete anything. Websites and other extensions can't reach Murmur.

To disconnect a browser, go to **Settings > Devices** and press **Disconnect**.
