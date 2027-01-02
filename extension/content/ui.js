// The button, its menu and the note at the bottom of the page. Everything is
// in closed shadow roots, so the site's styles and scripts stay out, and only
// real clicks count: a page can't press these for you.

(() => {
  const CSS = `
    :host { all: initial; }
    * { box-sizing: border-box; font: 600 13px/1.3 system-ui, "Segoe UI", sans-serif; }
    .split { display: inline-flex; align-items: center; height: var(--h, 36px); border-radius: 999px; overflow: hidden;
      background: #141416; color: #e8e6e3; box-shadow: inset 0 0 0 1px #2e2e33; vertical-align: middle; }
    button { display: inline-flex; align-items: center; gap: 7px; height: 100%; margin: 0; border: 0; background: none;
      color: inherit; cursor: pointer; white-space: nowrap; }
    button:hover, button:focus-visible { background: #232327; }
    button:focus-visible { outline: 2px solid #e8e6e3; outline-offset: -2px; }
    button:disabled { cursor: default; background: none; }
    .main { padding: 0 8px 0 11px; }
    .more { padding: 0 9px 0 5px; color: #a3a19e; }
    svg { flex: none; width: 16px; height: 16px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
    .more svg { width: 13px; height: 13px; }
    .mark { width: 15px; height: 15px; stroke: none; }
    .floating { position: fixed; right: 20px; bottom: 96px; z-index: 2147483000; box-shadow: 0 6px 24px rgba(0,0,0,.45); border-radius: 999px; }
    .menu { position: fixed; inset: auto; margin: 0; border: 0; min-width: 200px; max-width: 280px; max-height: 320px; overflow: auto; padding: 5px;
      border-radius: 10px; background: #141416; color: #e8e6e3; box-shadow: 0 0 0 1px #2e2e33, 0 10px 32px rgba(0,0,0,.5); }
    .menu button { width: 100%; height: 34px; padding: 0 10px; border-radius: 6px; font-weight: 500; }
    .menu button span { overflow: hidden; text-overflow: ellipsis; }
    .menu p { margin: 0; padding: 8px 10px; color: #a3a19e; font-weight: 500; }
    .note { position: fixed; z-index: 2147483002; left: 50%; bottom: 96px; transform: translateX(-50%); display: flex; align-items: center;
      gap: 10px; max-width: min(520px, 90vw); min-height: 44px; padding: 8px 10px 8px 14px; border-radius: 12px; background: #141416; color: #e8e6e3;
      box-shadow: 0 0 0 1px #2e2e33, 0 10px 32px rgba(0,0,0,.5); }
    .note .text { overflow: hidden; text-overflow: ellipsis; display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; font-weight: 500; }
    .note.bad .text { color: #e0a63b; }
    .note button { height: 28px; padding: 0 12px; border-radius: 999px; background: #e8e6e3; color: #0b0b0c; }
    .note button:hover { background: #fff; }
    .note .bar { position: absolute; left: 14px; right: 14px; bottom: 4px; height: 2px; border-radius: 2px; background: #26262a; overflow: hidden; }
    .note .bar i { display: block; height: 100%; background: #e8e6e3; transition: width .3s; }
    @media (prefers-reduced-motion: reduce) { .note .bar i { transition: none; } }
  `;
  // Murmur's own icons (app/src/components/Icon.svelte).
  const PATHS = {
    download: "M12 3v12m0 0-5-5m5 5 5-5M4 19h16",
    library: "M12 5v14M5 12h14",
    playlist: "M3 6h12M3 11h12M3 16h6M18 13v7M14.5 16.5h7",
    later: "M6 3.5h12V21l-6-4.5L6 21z",
    done: "m5 12.5 4.5 4.5L19 7.5",
    more: "m6 9 6 6 6-6",
  };

  function el(tag, props = {}, ...children) {
    const e = document.createElement(tag);
    for (const [k, v] of Object.entries(props)) {
      if (k === "onclick") e.addEventListener("click", (ev) => ev.isTrusted && v(ev));
      else e.setAttribute(k, v);
    }
    e.append(...children);
    return e;
  }

  function icon(name) {
    const ns = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(ns, "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    const path = document.createElementNS(ns, "path");
    path.setAttribute("d", PATHS[name]);
    svg.append(path);
    return svg;
  }

  /** The app's icon (app/src-tauri/icons/source/icon-small.svg), drawn here
   * because pictures an extension opens to pages would let any page tell
   * it's installed. */
  function mark() {
    const svg = icon("done");
    svg.setAttribute("class", "mark");
    svg.setAttribute("viewBox", "200 200 624 624");
    svg.replaceChildren(
      ...[
        ["#ece5d3", "M497.6 686.5 586.3 311.8 515.5 455.4 376.5 225.4H223.5v544h150v-284Z"],
        ["#e8507f", "M800.5 798.6v-544H649.2L555 652.4l69.5-137.8v284Z"],
      ].map(([fill, d]) => {
        const p = document.createElementNS(svg.namespaceURI, "path");
        p.setAttribute("d", d);
        p.setAttribute("fill", fill);
        return p;
      }),
    );
    return svg;
  }

  function host() {
    const h = document.createElement("murmur-ui");
    // The site's own shortcuts and link handling never see clicks and keys in here.
    for (const t of ["click", "mousedown", "pointerdown", "dblclick", "keydown", "keyup", "keypress"])
      h.addEventListener(t, (e) => e.stopPropagation());
    const root = h.attachShadow({ mode: "closed" });
    root.append(el("style", {}, CSS));
    return { h, root };
  }

  const WORDS = { download: "Download", library: "Add to library", playlist: "Add to playlist…", later: "Save for later" };

  /** The split button: the main action, and a menu with the rest. */
  function button({ onAct, playlists }) {
    const { h, root } = host();
    const words = el("span");
    const main = el("button", { class: "main", type: "button", onclick: () => state && onAct(state.main, state.link) });
    const more = el("button", { class: "more", type: "button", "aria-label": "More from Murmur", "aria-haspopup": "menu", onclick: () => toggle() }, icon("more"));
    const box = el("div", { class: "split" }, main, more);
    root.append(box);
    let state = null;
    let menu = null;

    function close() {
      menu?.remove();
      menu = null;
      document.removeEventListener("pointerdown", away, true);
      document.removeEventListener("keydown", key, true);
      window.removeEventListener("scroll", place, true);
      window.removeEventListener("resize", place);
    }
    const away = (e) => e.target !== h && close();
    const key = (e) => e.key === "Escape" && close();

    /** Keeps the menu by its button. Something on the page may always be
     * scrolling (a queue, a song's name), so that alone doesn't close it. */
    function place() {
      const b = box.getBoundingClientRect();
      const m = menu.getBoundingClientRect();
      menu.style.left = `${Math.max(8, Math.min(b.left, innerWidth - m.width - 8))}px`;
      const below = b.bottom + 6 + m.height <= innerHeight - 8;
      menu.style.top = `${Math.max(8, below ? b.bottom + 6 : b.top - m.height - 6)}px`;
    }

    function open(rows) {
      close();
      // A popover is drawn over the whole window. Anywhere else, a player bar
      // that is moved or clipped with CSS takes the menu along or cuts it off.
      menu = el("div", { class: "menu", role: "menu", popover: "manual" }, ...rows);
      root.append(menu);
      menu.showPopover();
      place();
      menu.querySelector("button")?.focus({ preventScroll: true });
      document.addEventListener("pointerdown", away, true);
      document.addEventListener("keydown", key, true);
      window.addEventListener("scroll", place, true);
      window.addEventListener("resize", place);
    }

    const row = (how, text, run) =>
      el("button", { type: "button", role: "menuitem", onclick: run }, icon(how), el("span", {}, text));

    function toggle() {
      if (menu) return close();
      const link = state.link;
      open(
        state.others.map((how) =>
          row(how, WORDS[how], () => {
            if (how === "playlist") return void pick(link);
            close();
            onAct(how, link);
          }),
        ),
      );
    }

    async function pick(link) {
      open([el("p", {}, "Loading playlists…")]);
      const opened = menu;
      let rows;
      try {
        const list = await playlists();
        rows = list.length
          ? list.map((p) =>
              row("playlist", p.name, () => {
                close();
                onAct("playlist", link, p);
              }),
            )
          : [el("p", {}, "No playlists yet. Make one in Murmur first.")];
      } catch (e) {
        rows = [el("p", {}, e.message)];
      }
      if (menu === opened) open(rows);
    }

    return {
      el: h,
      /** `s`: {link, main, others, done?: words when there's nothing left to do}. */
      show(s) {
        const same = state && JSON.stringify(s) === JSON.stringify(state);
        if (same) return;
        if (menu && s.link.url !== state?.link.url) close();
        state = s;
        words.textContent = s.done ?? WORDS[s.main];
        main.replaceChildren(s.done ? icon("done") : mark(), words);
        main.disabled = Boolean(s.done);
        main.setAttribute("aria-label", s.done ? `${s.done} in Murmur` : `${WORDS[s.main]} with Murmur`);
        more.hidden = s.others.length === 0;
        more.style.display = more.hidden ? "none" : "";
      },
      float(on) {
        box.classList.toggle("floating", on);
      },
      height(px) {
        box.style.setProperty("--h", `${px}px`);
      },
      remove() {
        close();
        h.remove();
      },
    };
  }

  // One note at a time, at the bottom of the page.
  let note = null;
  let timer;
  /** `action`: {label, run}. `progress`: 0 to 1, or null for none. `stay`: until replaced. */
  function say(text, { bad = false, action, progress = null, stay = false } = {}) {
    clearTimeout(timer);
    if (!note?.h.isConnected) {
      note = host();
      document.documentElement.append(note.h);
    }
    note.box?.remove();
    note.box = el("div", { class: bad ? "note bad" : "note", role: "status" }, el("span", { class: "text" }, text));
    if (action) note.box.append(el("button", { type: "button", onclick: action.run }, action.label));
    if (progress != null) {
      const fill = el("i");
      fill.style.width = `${Math.round(progress * 100)}%`;
      note.box.append(el("span", { class: "bar" }, fill));
    }
    note.root.append(note.box);
    if (!stay) {
      timer = setTimeout(() => {
        note?.h.remove();
        note = null;
      }, action || bad ? 8000 : 4000);
    }
  }

  globalThis.MurmurUi = { button, say };
})();
