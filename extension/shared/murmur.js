// Talks to the Murmur backend on this computer.

/** The installed app's port, then a development build's. */
export const PORTS = [8643, 8653];

/** Something that went wrong. `why` is "offline" (Murmur isn't running),
 * "unconnected" (this browser has no working key) or "failed". */
export class Trouble extends Error {
  constructor(why, text) {
    super(text);
    this.why = why;
  }
}

const OFFLINE = "Murmur isn't running.";
// What a Murmur without the extension module says to any extension.
const NO_MODULE = "browser extensions are not allowed";
const TOO_OLD = "This Murmur can't use the extension. Update Murmur, then try again.";
const UNCONNECTED = "Connect this browser to Murmur first.";

export class Murmur {
  constructor({ fetch, storage }) {
    this.fetch = fetch;
    this.storage = storage;
  }

  /** The keys, by port: the installed app and a development build each have their own. */
  async #keys() {
    return (await this.storage.get("keys")).keys ?? {};
  }

  async #send(port, method, path, key, body) {
    let res;
    try {
      res = await this.fetch(`http://127.0.0.1:${port}${path}`, {
        method,
        headers: {
          ...(key ? { "x-murmur-extension": key } : {}),
          ...(body ? { "content-type": "application/json" } : {}),
        },
        body: body ? JSON.stringify(body) : undefined,
        credentials: "omit",
        cache: "no-store",
        // Another program on this port must not send the key elsewhere.
        redirect: "error",
      });
    } catch {
      throw new Trouble("offline", OFFLINE);
    }
    const json = await res.json().catch(() => null);
    return { ok: res.ok, status: res.status, json };
  }

  /** Asks the Murmur that is running, with the key it gave. */
  async ask(method, path, body) {
    const keys = await this.#keys();
    const ports = Object.keys(keys);
    if (ports.length === 0) throw new Trouble("unconnected", UNCONNECTED);
    let trouble = new Trouble("offline", OFFLINE);
    for (const port of ports) {
      let r;
      try {
        r = await this.#send(port, method, path, keys[port], body);
      } catch (e) {
        trouble = e;
        continue;
      }
      if (r.ok) return r.json;
      if (r.status === 403) {
        // Disconnected in Murmur's Settings, unless the key still says hello.
        const hello = await this.#send(port, "GET", "/api/extension/hello", keys[port]);
        if (hello.status === 403) {
          const { [port]: _, ...rest } = await this.#keys();
          await this.storage.set({ keys: rest });
          trouble = new Trouble("unconnected", UNCONNECTED);
          continue;
        }
      }
      throw new Trouble("failed", r.json?.error ?? `Murmur answered with an error (${r.status}).`);
    }
    throw trouble;
  }

  /** Trades the code Murmur shows for a key. `port` is only for a changed port. */
  async connect(code, browser, port) {
    let trouble = new Trouble("offline", OFFLINE);
    for (const p of port ? [port] : PORTS) {
      let r;
      try {
        r = await this.#send(p, "POST", "/api/extension/connect", null, { code, browser });
      } catch {
        continue;
      }
      if (r.ok && r.json?.key) {
        await this.storage.set({ keys: { ...(await this.#keys()), [p]: r.json.key } });
        return true;
      }
      const why = r.json?.error ?? "That didn't work.";
      trouble = new Trouble("failed", why === NO_MODULE ? TOO_OLD : why);
    }
    throw trouble;
  }

  async hello() {
    return this.ask("GET", "/api/extension/hello");
  }

  async songs(urls) {
    return (await this.ask("POST", "/api/extension/songs", { urls })).songs;
  }

  async job(id) {
    const j = await this.ask("GET", `/api/downloads/jobs/${Number(id)}`);
    return { status: j.status, progress: j.progress, title: j.title, error: j.error };
  }

  async playlists() {
    const { playlists } = await this.ask("GET", "/api/playlists");
    return playlists.map((p) => ({ id: p.id, name: p.name }));
  }

  /** What the link is called, from its own site through Murmur; what the page
   * said when the site doesn't answer. */
  async #details(link, shown, modules) {
    try {
      if (link.kind === "song" && modules.includes("playlist_import")) {
        const s = await this.ask("POST", "/api/playlist_import/song", { url: link.url });
        const { url, title, artist, duration, cover_url } = s;
        return { url, title, artist, duration, cover_url, source_id: s.source_id || undefined };
      }
      if (link.kind !== "song" && modules.includes("search")) {
        const q = `site=${link.site}&id=${encodeURIComponent(link.id)}`;
        if (link.kind === "artist") {
          const a = await this.ask("GET", `/api/search/artist?${q}`);
          return { title: a.name, cover_url: a.image };
        }
        const r = await this.ask("GET", `/api/search/release?${q}&quick=true`);
        return { title: r.title, artist: r.artist, cover_url: r.cover_url, release_kind: r.kind, year: r.year, artist_page: r.artist_page };
      }
    } catch (e) {
      if (e.why !== "failed" || !shown?.title) throw e;
    }
    if (!shown?.title) throw new Trouble("failed", "Murmur couldn't find out what this is.");
    return { ...(link.kind === "song" ? { url: link.url } : {}), title: shown.title, artist: shown.artist };
  }

  /**
   * Does one of the buttons: `how` is "download", "library", "playlist" or
   * "later". Answers with what happened:
   * `{did, title?, job?, offer?}`; `offer` means the song only streams and
   * Murmur's setting is to ask about downloading.
   */
  async add(how, link, shown, playlist) {
    if (!link?.kind) throw new Trouble("failed", "That isn't a song, artist or album.");
    if (link.kind !== "song" && !link.id) throw new Trouble("failed", "Open the artist's page first, then save it there.");
    if (how === "download") return this.#download(link.url);
    const { modules } = await this.hello();
    const d = await this.#details(link, shown, modules);
    if (how === "later") {
      const what = link.kind === "song" ? { kind: "song", ...d } : { kind: link.kind, site: link.site, id: link.id, ...d };
      const { added } = await this.ask("POST", "/api/later", drop(what));
      return { did: added ? "later" : "already-later", title: d.title };
    }
    if (link.kind !== "song") throw new Trouble("failed", "Only songs can be added to the library.");
    const { track, added } = await this.ask("POST", "/api/tracks", drop(d));
    let did = added ? "library" : "already-library";
    if (how === "playlist") {
      const r = await this.ask("POST", `/api/playlists/${Number(playlist)}/tracks`, { track_ids: [track.id] });
      did = r.added === 0 ? "already-playlist" : "playlist";
    }
    const out = { did, title: track.title };
    if (track.file_path && !track.file_missing) return out;
    if (!modules.includes("downloads")) return out;
    const { on_add } = await this.ask("GET", "/api/downloads/settings");
    if (on_add === "always") return { ...out, ...(await this.#download(link.url)), did };
    return on_add === "ask" ? { ...out, offer: true } : out;
  }

  async #download(url) {
    const r = await this.ask("POST", "/api/downloads", { url });
    if (r.result === "already_downloaded") return { did: "already-downloaded", title: r.track?.title };
    return { did: "download", job: r.job.id, title: r.job.title };
  }
}

/** Leaves out what isn't known. */
function drop(o) {
  return Object.fromEntries(Object.entries(o).filter(([, v]) => v != null));
}
