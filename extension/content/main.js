// Runs on YouTube, YouTube Music and SoundCloud: keeps Murmur's buttons in
// place as the site changes pages, adds them to Share windows, and answers
// Alt+right-click and the right-click menu.

(() => {
  const { parse } = globalThis.MurmurLinks;
  const { button, say } = globalThis.MurmurUi;
  const { here, channelId } = globalThis.MurmurSites;

  class Trouble extends Error {
    constructor({ why, text }) {
      super(text);
      this.why = why;
    }
  }

  /** Asks the background, the only part that talks to Murmur. */
  async function ask(message) {
    let r;
    try {
      r = await chrome.runtime.sendMessage(message);
    } catch {
      throw new Trouble({ why: "failed", text: "Murmur's extension was updated. Reload this page." });
    }
    if (!r) throw new Trouble({ why: "failed", text: "Murmur's extension didn't answer." });
    if (r.error) throw new Trouble(r.error);
    return r.value;
  }

  // ----- Doing things -----------------------------------------------------

  const named = (t) => (t ? `“${t}”` : "");
  const DID = {
    library: (t) => `Added ${named(t) || "it"} to your library`,
    "already-library": (t) => `${named(t) || "It"} is already in your library`,
    playlist: (t, p) => `Added ${named(t) || "it"} to ${p}`,
    "already-playlist": (t, p) => `${named(t) || "It"} is already in ${p}`,
    later: (t) => `Saved ${named(t) || "it"} for later`,
    "already-later": (t) => `${named(t) || "It"} is already saved for later`,
    "already-downloaded": (t) => `${named(t) || "It"} is already downloaded`,
  };
  const START = { download: "Starting the download…", library: "Adding to your library…", playlist: "Adding to the playlist…", later: "Saving for later…" };

  // The latest thing asked for owns the note; older ones finish quietly.
  let turn = 0;

  async function act(how, link, { names, playlist } = {}) {
    const mine = ++turn;
    const tell = (...a) => mine === turn && say(...a);
    tell(START[how], { stay: true });
    try {
      if (link.kind === "artist" && !link.id) link = { ...link, id: await channelId(link).catch(() => null) };
      const r = await ask({ do: "add", how, link, names, playlist: playlist?.id });
      refreshState();
      if (r.did === "download") return await follow(r.job, r.title, tell);
      const text = DID[r.did](r.title, playlist?.name);
      if (r.job) {
        tell(text, { stay: true });
        return await follow(r.job, r.title, tell);
      }
      tell(text, r.offer ? { action: { label: "Download", run: () => void act("download", link) } } : {});
    } catch (e) {
      tell(e.why === "unconnected" ? "Connect this browser first: click Murmur's icon in the toolbar." : e.message, { bad: true });
    }
  }

  /** Shows a download until it ends. */
  async function follow(id, title, tell) {
    for (;;) {
      const j = await ask({ do: "job", id });
      title = j.title ?? title;
      if (j.status === "done") {
        refreshState();
        return tell(`Downloaded ${named(title) || "it"}`);
      }
      if (j.status === "failed") return tell(`Couldn't download ${named(title) || "it"}. ${firstLine(j.error)}`, { bad: true });
      tell(j.status === "queued" ? `Waiting to download ${named(title)}` : `Downloading ${named(title)}`, { stay: true, progress: j.progress ?? 0 });
      await new Promise((r) => setTimeout(r, 1000));
    }
  }
  const firstLine = (s) => (s ?? "").split("\n")[0].slice(0, 160);

  // ----- Buttons ----------------------------------------------------------

  /** What Murmur said: which modules are on, and which songs it has. */
  let modules = null;
  const has = new Map();
  let asking = false;

  async function look(urls) {
    const unknown = urls.filter((u) => !has.has(u));
    if (asking || (modules && unknown.length === 0)) return;
    asking = true;
    // Marked first, so a Murmur that's closed isn't asked again and again.
    for (const u of unknown) has.set(u, null);
    try {
      modules = (await ask({ do: "hello" })).modules;
      if (unknown.length) {
        const found = await ask({ do: "songs", urls: unknown });
        unknown.forEach((u, i) => has.set(u, found[i]));
      }
    } catch {
      // Not running or not connected: the buttons stay, and say so when pressed.
      modules ??= ["downloads", "later", "playlists"];
    } finally {
      asking = false;
    }
    schedule();
  }

  function refreshState() {
    has.clear();
    modules = null;
    schedule();
  }

  function stateOf(link) {
    const on = (m) => !modules || modules.includes(m);
    const later = on("later") ? ["later"] : [];
    if (link.kind !== "song") return later.length ? { link, main: "later", others: [] } : null;
    const got = has.get(link.url);
    const rest = [...(got ? [] : ["library"]), ...(on("playlists") ? ["playlist"] : []), ...later];
    if (got === "downloaded") return { link, main: "download", others: rest, done: "Downloaded" };
    if (on("downloads")) return { link, main: "download", others: rest };
    if (got) return { link, main: "library", others: rest, done: "In library" };
    return { link, main: "library", others: rest.filter((x) => x !== "library") };
  }

  const make = (names) =>
    button({
      onAct: (how, link, playlist) => void act(how, link, { names: names?.(link), playlist }),
      playlists: () => ask({ do: "playlists" }),
    });

  /** One place on the page that follows whatever is there now. */
  class Spot {
    #b = null;
    #homelessSince = 0;
    constructor(def, floats) {
      this.def = def;
      this.floats = floats;
    }
    link() {
      const page = parse(location.href);
      return this.def.link ? this.def.link(page) : page;
    }
    update() {
      const link = this.link();
      const state = link && stateOf(link);
      if (!state) {
        this.#b?.remove();
        this.#b = null;
        this.#homelessSince = 0;
        return null;
      }
      const at = this.def.place(link);
      if (at) {
        this.#homelessSince = 0;
        this.#b ??= make(this.def.names);
        if (this.#b.el.parentElement !== at.parent) at.parent.insertBefore(this.#b.el, at.before ?? null);
        this.#b.el.style.cssText = "display:inline-flex;align-items:center;flex:none;margin:0 8px";
        this.#b.height(at.height);
        this.#b.float(false);
      } else {
        // The page may still be loading: float only after a few seconds.
        this.#homelessSince ||= Date.now();
        if (!this.floats || Date.now() - this.#homelessSince < 4000) {
          this.#b?.remove();
          this.#b = null;
          if (this.floats) setTimeout(schedule, 4100);
          return link;
        }
        this.#b ??= make(this.def.names);
        if (this.#b.el.parentElement !== document.documentElement) document.documentElement.append(this.#b.el);
        this.#b.el.style.cssText = "";
        this.#b.float(true);
      }
      this.#b.show(state);
      return link;
    }
  }

  const spots = [here.page && new Spot(here.page, true), here.player && new Spot(here.player, false)].filter(Boolean);

  // Share windows: any window with a link to a song, artist or album in a box.
  const DIALOG = "[role=dialog], dialog, tp-yt-paper-dialog, ytmusic-unified-share-panel-renderer, .modal, .dialog";
  const shares = new Map();

  function shareWindows() {
    for (const [input, b] of shares) {
      if (!input.isConnected || !b.el.isConnected) {
        b.remove();
        shares.delete(input);
      }
    }
    const links = [];
    for (const input of document.querySelectorAll("input")) {
      if (!input.closest(DIALOG) || input.getClientRects().length === 0) continue;
      const link = parse(input.value);
      const state = link && stateOf(link);
      if (!state) continue;
      let b = shares.get(input);
      if (!b) {
        b = make();
        b.el.style.cssText = "display:block;margin:12px 0 0";
        // Under the row that holds the box and its Copy button.
        const row = input.closest("yt-copy-link-renderer, .shareContent__link, .shareLink") ?? input.parentElement;
        row.after(b.el);
        shares.set(input, b);
      }
      b.show(state);
      links.push(link);
    }
    return links;
  }

  function update() {
    const links = [...spots.map((s) => s.update()), ...shareWindows()].filter(Boolean);
    void look([...new Set(links.filter((l) => l.kind === "song").map((l) => l.url))]);
  }

  let waiting = false;
  function schedule() {
    if (waiting) return;
    waiting = true;
    setTimeout(() => {
      waiting = false;
      // After an update of the extension this copy is cut off: leave quietly.
      if (!chrome.runtime?.id) return observer.disconnect();
      update();
    }, 400);
  }
  const observer = new MutationObserver(schedule);
  observer.observe(document.documentElement, { childList: true, subtree: true });
  schedule();
  // Share windows often only become visible, which isn't a change to the page.
  document.addEventListener("click", () => [50, 700].forEach((ms) => setTimeout(schedule, ms)), true);
  // Back from Murmur, which may have been opened or changed meanwhile.
  document.addEventListener("visibilitychange", () => document.visibilityState === "visible" && refreshState());

  // ----- Right-click ------------------------------------------------------

  // Alt+right-click a link: a song downloads, an artist or album is saved.
  document.addEventListener(
    "contextmenu",
    (e) => {
      if (!e.altKey || !e.isTrusted) return;
      const link = parse(e.composedPath().find((n) => n instanceof HTMLAnchorElement)?.href ?? "");
      if (!link) return;
      e.preventDefault();
      e.stopPropagation();
      void act(link.kind === "song" ? "download" : "later", link);
    },
    true,
  );

  chrome.runtime.onMessage.addListener((m, sender, answer) => {
    if (sender.id !== chrome.runtime.id) return;
    if (m.do === "act") {
      if (m.link) void act(m.how, m.link);
      else say("That link isn't a song, artist or album.", { bad: true });
      answer(true);
    }
    // The popup: what's on this page, and what's playing.
    if (m.do === "page") {
      void (async () => {
        const things = [];
        for (const s of spots) {
          let link = s.link();
          if (!link || things.some((t) => t.link.url === link.url)) continue;
          if (link.kind === "artist" && !link.id) link = { ...link, id: await channelId(link).catch(() => null) };
          things.push({ link, names: s.def.names?.(link) });
        }
        answer(things);
      })();
      return true;
    }
  });
})();
