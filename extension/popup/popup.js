// The toolbar popup: connects this browser, then shows what's on the current
// page with everything Murmur can do with it.

const { parse } = globalThis.MurmurLinks;
const main = document.getElementById("main");

async function ask(message) {
  const r = await chrome.runtime.sendMessage(message);
  if (r?.error) throw Object.assign(new Error(r.error.text), { why: r.error.why });
  return r?.value;
}

function el(tag, props = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) k in e ? (e[k] = v) : e.setAttribute(k, v);
  e.append(...children);
  return e;
}

const head = () => el("h1", {}, "Murmur");

// ----- Connecting -------------------------------------------------------

function connectScreen() {
  const code = el("input", { id: "code", autocomplete: "off", inputMode: "numeric", maxLength: 7, placeholder: "000 000", ariaLabel: "Code" });
  const port = el("input", { inputMode: "numeric", maxLength: 5, placeholder: "8643", ariaLabel: "Port" });
  const go = el("button", { className: "primary", type: "submit" }, "Connect");
  const note = el("p", { role: "status" });
  const form = el(
    "form",
    {
      onsubmit: async (e) => {
        e.preventDefault();
        go.disabled = true;
        note.className = "";
        note.textContent = "Connecting…";
        try {
          await ask({ do: "connect", code: code.value.replace(/\D/g, ""), port: Number(port.value) || undefined });
          await start();
        } catch (x) {
          note.className = "bad";
          note.textContent = x.message;
          go.disabled = false;
          code.select();
        }
      },
    },
    el("p", {}, "In Murmur, open Settings, find Browser extension and press Connect a browser. Then type the code here."),
    el("div", { className: "line" }, code, go),
    note,
    el("details", {}, el("summary", {}, "Murmur uses another port"), port),
  );
  main.replaceChildren(head(), form);
  code.focus();
}

// ----- The page's songs, artists and albums -----------------------------

const DID = {
  library: "Added to your library.",
  "already-library": "Already in your library.",
  later: "Saved for later.",
  "already-later": "Already saved for later.",
  "already-downloaded": "Already downloaded.",
};
const KINDS = { song: "Song", artist: "Artist", release: "Album" };

function thing({ link, names }, modules, has) {
  const note = el("p", { role: "status" });
  const rows = el("div", { className: "rows" });
  const say = (text, bad = false) => {
    note.className = bad ? "bad" : "";
    note.textContent = text;
  };
  if (has === "downloaded") say("Downloaded.");
  else if (has) say("In your library, streaming.");

  async function act(how, playlist) {
    for (const b of rows.querySelectorAll("button")) b.disabled = true;
    say(how === "download" ? "Starting…" : "Adding…");
    try {
      const r = await ask({ do: "add", how, link, names, playlist: playlist?.id });
      const done =
        r.did === "playlist" ? `Added to ${playlist.name}.` : r.did === "already-playlist" ? `Already in ${playlist.name}.` : DID[r.did];
      if (done) say(done);
      if (r.job) await follow(r.job, done);
    } catch (e) {
      say(e.message, true);
    }
    list();
  }

  async function follow(id, before = "") {
    for (;;) {
      const j = await ask({ do: "job", id });
      if (j.status === "done") {
        has = "downloaded";
        return say("Downloaded.");
      }
      if (j.status === "failed") return say(`Couldn't download it. ${(j.error ?? "").split("\n")[0].slice(0, 160)}`, true);
      const part = j.progress ? ` ${Math.round(j.progress * 100)}%` : "…";
      say(`${before} ${j.status === "queued" ? "Waiting to download…" : `Downloading${part}`}`.trim());
      await new Promise((r) => setTimeout(r, 700));
    }
  }

  const row = (text, run) => el("button", { type: "button", onclick: run }, text);

  function list() {
    const on = (m) => modules.includes(m);
    const song = link.kind === "song";
    rows.className = "rows";
    rows.replaceChildren(
      ...[
        song && on("downloads") && has !== "downloaded" && row("Download", () => void act("download")),
        song && !has && row("Add to library", () => void act("library")),
        song && on("playlists") && row("Add to playlist…", () => void pick()),
        on("later") && row("Save for later", () => void act("later")),
      ].filter(Boolean),
    );
  }

  async function pick() {
    try {
      const all = await ask({ do: "playlists" });
      if (all.length === 0) return say("No playlists yet. Make one in Murmur first.");
      rows.className = "rows list";
      rows.replaceChildren(row("← Back", list), ...all.map((p) => row(p.name, () => void act("playlist", p))));
    } catch (e) {
      say(e.message, true);
    }
  }

  list();
  const title = names?.title ?? link.id ?? link.url.replace(/^https:\/\/(www\.)?/, "");
  return el(
    "section",
    { className: "thing" },
    el("div", {}, el("div", { className: "title", title }, title), el("p", {}, [KINDS[link.kind], names?.artist].filter(Boolean).join(" · "))),
    note,
    rows,
  );
}

async function pageThings() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  const told = tab?.id != null ? await chrome.tabs.sendMessage(tab.id, { do: "page" }, { frameId: 0 }).catch(() => null) : null;
  if (told?.length) return told;
  // The page was open before the extension was: its address still says enough.
  const link = parse(tab?.url ?? "");
  return link ? [{ link }] : [];
}

async function start() {
  let hello;
  try {
    hello = await ask({ do: "hello" });
  } catch (e) {
    if (e.why === "unconnected") return connectScreen();
    const text = e.why === "offline" ? "Murmur isn't running. Open it and try again." : e.message;
    return main.replaceChildren(head(), el("p", { className: "bad" }, text));
  }
  const things = await pageThings();
  if (things.length === 0) {
    main.replaceChildren(
      head(),
      el("p", {}, "Connected. Open a song, artist or album on YouTube, YouTube Music or SoundCloud."),
      el("p", {}, "Alt+right-click a song link to download it."),
    );
    return;
  }
  const songs = things.filter((t) => t.link.kind === "song").map((t) => t.link.url);
  const has = songs.length ? await ask({ do: "songs", urls: songs }).catch(() => []) : [];
  main.replaceChildren(...things.map((t) => thing(t, hello.modules, has[songs.indexOf(t.link.url)] ?? null)));
}

void start();
