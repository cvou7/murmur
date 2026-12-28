// The only part of the extension that talks to Murmur. Pages can't: their
// requests carry the site's own address, which Murmur refuses. The key stays
// here (chrome.storage.local, which pages can't read).

import "./shared/links.js";
import { Murmur, Trouble } from "./shared/murmur.js";

const { parse } = globalThis.MurmurLinks;
const murmur = new Murmur({ fetch: (...a) => fetch(...a), storage: chrome.storage.local });

// Page scripts get answers through messages, never the stored key itself.
chrome.storage.local.setAccessLevel?.({ accessLevel: "TRUSTED_CONTEXTS" });

const REQUESTS = {
  hello: () => murmur.hello(),
  connect: (m) => murmur.connect(m.code, browserName(), m.port),
  songs: (m) => murmur.songs(m.urls),
  playlists: () => murmur.playlists(),
  job: (m) => murmur.job(m.id),
  add: (m) => {
    const link = parse(m.link?.url ?? "");
    // A channel opened by its @name is the one case the address has no ID.
    return murmur.add(m.how, link && { ...link, id: link.id ?? m.link.id }, m.names, m.playlist);
  },
};

chrome.runtime.onMessage.addListener((m, sender, answer) => {
  if (sender.id !== chrome.runtime.id || !Object.hasOwn(REQUESTS, m?.do)) return;
  // Connecting is only for the popup.
  if (m.do === "connect" && !sender.url?.startsWith(chrome.runtime.getURL(""))) return;
  Promise.resolve().then(() => REQUESTS[m.do](m)).then(
    (value) => answer({ value }),
    (e) => answer({ error: { why: e instanceof Trouble ? e.why : "failed", text: e.message } }),
  );
  return true;
});

function browserName() {
  const brands = navigator.userAgentData?.brands?.map((b) => b.brand) ?? [];
  const known = ["Microsoft Edge", "Opera", "Brave", "Vivaldi", "Google Chrome"].find((n) => brands.includes(n));
  const os = navigator.userAgentData?.platform;
  return `${known === "Google Chrome" ? "Chrome" : (known ?? "Browser")}${os ? ` on ${os}` : ""}`;
}

// ----- Right-click menu -------------------------------------------------

const YT = ["https://www.youtube.com/", "https://m.youtube.com/", "https://youtube.com/"];
const SONGS = [
  ...YT.flatMap((h) => [`${h}watch?*`, `${h}shorts/*`, `${h}live/*`]),
  "https://music.youtube.com/watch?*",
  "https://youtu.be/*",
  "https://soundcloud.com/*",
  "https://m.soundcloud.com/*",
  "https://on.soundcloud.com/*",
];
const ALL = [
  ...SONGS,
  ...YT.flatMap((h) => [`${h}channel/*`, `${h}@*`]),
  "https://music.youtube.com/channel/*",
  "https://music.youtube.com/browse/*",
];

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.removeAll(() => {
    const item = (id, title, targetUrlPatterns) =>
      chrome.contextMenus.create({ id, title, contexts: ["link"], targetUrlPatterns });
    item("download", "Download with Murmur", SONGS);
    item("library", "Add to Murmur library", SONGS);
    item("later", "Save for later in Murmur", ALL);
  });
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  const link = parse(info.linkUrl ?? "");
  // On a music site the page's own script does it, so it can show how it goes.
  if (tab?.id != null) {
    const shown = await chrome.tabs
      .sendMessage(tab.id, { do: "act", how: info.menuItemId, link }, { frameId: 0 })
      .catch(() => null);
    if (shown) return;
  }
  // Anywhere else, a mark on the toolbar icon is all there is room for.
  mark("…");
  try {
    if (!link) throw new Trouble("failed", "not a song, artist or album");
    await murmur.add(info.menuItemId, link);
    mark("✓");
  } catch {
    mark("!");
  }
});

function mark(text) {
  void chrome.action.setBadgeBackgroundColor({ color: text === "!" ? "#e0a63b" : "#e8e6e3" });
  void chrome.action.setBadgeTextColor({ color: "#0b0b0c" });
  void chrome.action.setBadgeText({ text });
  if (text !== "…") setTimeout(() => void chrome.action.setBadgeText({ text: "" }), 5000);
}
