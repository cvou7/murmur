<script lang="ts">
  // The playing song's lyrics in the Now Playing panel. Synced
  // lyrics light up the line being sung and follow the song; clicking a line
  // jumps there. Plain lyrics are shown as text. Nothing is shown that the
  // backend isn't sure belongs to the song: "No lyrics" is better than wrong.
  import Said from "./Said.svelte";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";
  import Skeleton from "./Skeleton.svelte";
  import type { Player } from "../lib/player.svelte";
  import type { QueueItem } from "../lib/types";
  import {
    currentLine,
    geniusSearch,
    itemKey,
    kindLabel,
    romanizeLabel,
    siteName,
    sourceLabel,
    type LyricsAnswer,
    type LyricsHelp,
    type LyricsStore,
    type Translated,
    type TranslationProgress,
    downloadOf,
    nothingToShow,
  } from "../lib/lyrics.svelte";
  import FoldHead from "./FoldHead.svelte";
  import BackToCurrent from "./BackToCurrent.svelte";
  import RowMenu, { divider, tidy, type MenuEntry } from "./RowMenu.svelte";
  import { formatTime } from "../lib/player.svelte";
  import { ApiError } from "../lib/api";
  import { urgent } from "../lib/asking";
  import { openLink } from "../lib/open";
  import { onDestroy, untrack } from "svelte";

  let {
    player,
    item,
    lyrics,
    big = false,
    folded = false,
    onFold,
    onEmpty,
    onHelps,
  }: {
    /** The song's clock: the player, or a video standing in for it. */
    player: Pick<Player, "positionNow" | "current" | "view" | "seek">;
    item: QueueItem;
    lyrics: LyricsStore;
    /** The full-screen view: large lines filling the space, no card around them. */
    big?: boolean;
    /** The panel's card is folded to its title: nothing is looked up or drawn. */
    folded?: boolean;
    onFold?: (folded: boolean) => void;
    /** Told once a song's lookup ends whether there is anything to show for it. */
    onEmpty?: (empty: boolean) => void;
    /** Full screen keeps the switch for what's under the lines with its own controls. */
    onHelps?: (helps: LyricsHelp[]) => void;
  } = $props();

  type State = { state: "loading" } | { state: "done"; answer: LyricsAnswer } | { state: "error"; message: string };
  let st = $state<State>({ state: "loading" });
  let asked = "";

  // Leaving a song drops its lookup, if nothing else wants it.
  let leave = urgent();
  onDestroy(() => leave.abort());

  async function ask(it: QueueItem, fresh = false) {
    const key = itemKey(it);
    asked = key;
    st = { state: "loading" };
    try {
      const before = leave;
      leave = urgent();
      const asking = lyrics.lyrics(it, fresh, leave.signal);
      before.abort();
      const answer = await asking;
      if (asked !== key) return;
      st = { state: "done", answer };
      // What's kept shows at once; a synced version takes its place if a
      // site has one by now.
      if (answer.recheck) {
        void lyrics.checkAgain(it, leave.signal).then(
          (newer) => asked === key && (st = { state: "done", answer: newer }),
          () => {},
        );
      }
    } catch (e) {
      if (asked === key) st = { state: "error", message: e instanceof ApiError ? e.message : String(e) };
    }
  }

  // Latin letters were switched on or off: the same lyrics, asked for again
  // without blinking.
  let seenHelps = untrack(() => lyrics.helps);
  $effect(() => {
    if (lyrics.helps === seenHelps) return;
    seenHelps = lyrics.helps;
    untrack(() => {
      const it = item;
      const key = itemKey(it);
      void lyrics.lyrics(it, false, leave.signal).then(
        (answer) => asked === key && (st = { state: "done", answer }),
        () => {},
      );
    });
  });

  // A new song asks again. A stream that hasn't loaded its names yet waits
  // for them: lyrics are looked up by name.
  $effect(() => {
    if (folded) return;
    const it = item;
    const ready = it.kind === "track" || it.title != null;
    if (!ready) {
      asked = "";
      st = { state: "loading" };
      return;
    }
    if (asked !== itemKey(it)) void ask(it);
  });

  // The user saved or removed lyrics of their own: show what's right now.
  let seenEdit = untrack(() => lyrics.edited);
  $effect(() => {
    if (lyrics.edited === seenEdit) return;
    seenEdit = lyrics.edited;
    void ask(untrack(() => item));
  });

  $effect(() => {
    if (st.state === "loading") return;
    const a = st.state === "done" ? st.answer : null;
    onEmpty?.(a != null && nothingToShow(a, big));
  });

  /** "Look again" on lyrics that show: they stay while the sites are asked. */
  let again = $state<{ key: string; busy: boolean; note: string } | null>(null);
  const looking = $derived(again?.key === itemKey(item) ? again : null);
  async function lookAgain() {
    const it = item;
    const key = itemKey(it);
    const had = st.state === "done" ? st.answer : null;
    again = { key, busy: true, note: "" };
    try {
      const answer = await lyrics.lyrics(it, true);
      if (asked !== key) return;
      // What shows didn't change: say what else there is, if anything.
      const same = JSON.stringify(answer.lyrics) === JSON.stringify(had?.lyrics);
      again = { key, busy: false, note: same ? whatElse(answer) : "" };
      st = { state: "done", answer };
    } catch (e) {
      if (asked === key) again = { key, busy: false, note: e instanceof ApiError ? e.message : String(e) };
    }
  }

  function whatElse(a: LyricsAnswer): string {
    const others = (a.sources ?? []).filter((s) => !s.current).map((s) => `${siteName(s.source, s.note)} (${kindLabel[s.kind]})`);
    if (!others.length) return "Nothing new on the lyrics sites.";
    const kept = a.lyrics?.source === "yours" ? "Yours still shows." : "This one still shows.";
    return `Also found: ${others.join(", ")}. ${kept} Switch from the source name above.`;
  }

  /** The user's pick among close matches: the one being fetched, and why it failed. */
  let choosing = $state<number | null>(null);
  let chooseError = $state<string | null>(null);

  async function choose(id: number | null) {
    const key = itemKey(item);
    choosing = id ?? -1;
    chooseError = null;
    try {
      const answer = await lyrics.choose(item, id);
      if (asked === key) st = { state: "done", answer };
    } catch (e) {
      chooseError = e instanceof ApiError ? e.message : String(e);
    } finally {
      choosing = null;
    }
  }

  const found = $derived(st.state === "done" ? st.answer.lyrics : null);
  /** Every site's version, to switch between (only when there's more than one). */
  const sources = $derived(st.state === "done" ? (st.answer.sources ?? []) : []);
  let sourceMenu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  function openSources(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    sourceMenu = {
      x: r.left,
      y: r.bottom + 4,
      items: tidy([...sources.map((x) => ({
        // YouTube Music's licensed lyrics name their source ("Source: Musixmatch").
        label: `${siteName(x.source, x.note)}${x.note && x.source !== "yours" ? ` (${x.note.replace(/^Source:\s*/i, "")})` : ""}, ${kindLabel[x.kind]}`,
        checked: x.current,
        run: () => void pickSource(x.source),
      })), divider, { label: "Look again", hint: "Ask the lyrics sites again", run: () => void lookAgain() },
      { label: "Look up lyrics…", hint: "Read what each site has and pick one", run: () => (lyrics.lookingUp = item) }]),
    };
  }
  async function pickSource(source: string) {
    const key = itemKey(item);
    try {
      const answer = await lyrics.chooseSource(item, source);
      if (asked === key) st = { state: "done", answer };
    } catch (e) {
      if (asked === key) st = { state: "error", message: e instanceof ApiError ? e.message : String(e) };
    }
  }
  const possible = $derived(st.state === "done" && !st.answer.lyrics ? (st.answer.possible ?? []) : []);
  const lines = $derived(found?.synced ?? null);
  /** Plain lyrics of a downloaded song on a PC that can time them. */
  const untimed = $derived(!big && item.kind === "track" && found != null && !found.instrumental && !found.synced);
  let timeable = $state(false);
  // By the song, not the item: the player hands over a new one with every
  // change, and asking again each time made the button (and the lines under
  // it) blink.
  const timeKey = $derived(untimed ? itemKey(item) : null);
  $effect(() => {
    const key = timeKey;
    timeable = false;
    if (!key) return;
    untrack(() => {
      void lyrics.autoStatus(item).then(
        (s) => key === timeKey && (timeable = s.files?.supported ?? false),
        () => {},
      );
    });
  });
  function timeIt() {
    lyrics.editingTimes = true;
    lyrics.editing = item;
  }
  const romanized = $derived(st.state === "done" && found ? (st.answer.romanized ?? null) : null);
  /** Latin letters, line by line; empty while off. */
  const under = $derived(romanized?.lines ?? []);
  const offer = $derived(st.state === "done" && found ? (st.answer.translation ?? null) : null);

  /** The machine translation of the shown lyrics, once asked for. */
  let machine = $state<{ lines: string[]; needs: Translated | null; error: string | null }>({
    lines: [],
    needs: null,
    error: null,
  });
  const wanted = $derived(
    !folded && offer?.on && offer.source === "machine" ? `${offer.into.code}|${itemKey(item)}|${found?.source}|${found?.synced != null}|${found?.plain}` : "",
  );
  let translating = 0;
  /** A translation is on its way: the first one also loads the model. */
  let busy = $state(false);
  /** How much of it is there, in percent; shown once there's some. */
  let translatedSoFar = $state(0);
  async function translate() {
    const run = ++translating;
    busy = true;
    translatedSoFar = 0;
    try {
      const t = await lyrics.translated(item);
      if (run !== translating) return;
      show(run, t);
      if (t.progress && t.state === "working") await watch(run, t.progress);
    } catch (e) {
      if (run === translating) machine = { lines: [], needs: null, error: e instanceof ApiError ? e.message : String(e) };
    } finally {
      if (run === translating) busy = false;
    }
  }
  /** Fills the lines in as they're done. Leaving the song ends the asking,
   *  and with it the work. */
  async function watch(run: number, p: TranslationProgress) {
    while (p.state === "working") {
      await new Promise((r) => setTimeout(r, 250));
      if (run !== translating) return;
      try {
        p = await lyrics.translating(p.id);
      } catch (e) {
        if (run !== translating) return;
        if (!(e instanceof ApiError) || e.status !== 404) throw e;
        // Let go meanwhile (the PC slept, say): on from where it was.
        const t = await lyrics.translated(item);
        if (run !== translating) return;
        if (!t.progress) return show(run, t);
        p = t.progress;
      }
      if (run !== translating) return;
      if (p.state === "failed") throw new ApiError(500, p.error ?? "Couldn't translate the lyrics.");
      machine = { lines: p.lines, needs: null, error: null };
      translatedSoFar = Math.floor((100 * p.done) / p.total);
    }
  }
  /** Shows a translation, or follows the download it still needs. */
  function show(run: number, t: Translated) {
    const needs = t.state === "needs_model" ? t : null;
    const download = downloadOf(t.needs);
    machine = { lines: t.lines, needs, error: download.error };
    if (needs && download.downloaded != null) void follow(run, needs);
  }
  /** Follows the models' download, then translates. */
  async function follow(run: number, t: Translated) {
    await new Promise((r) => setTimeout(r, 500));
    if (run !== translating) return;
    const all = await lyrics.models().catch(() => []);
    if (run !== translating) return;
    const needs = all.filter((m) => t.needs.some((n) => n.id === m.id));
    if (!needs.length) return void follow(run, t);
    if (downloadOf(needs).installed) return void translate();
    show(run, { ...t, needs });
  }
  // A download was started: follow it, and translate once it's here.
  let seenFetching = untrack(() => lyrics.fetching);
  $effect(() => {
    if (lyrics.fetching === seenFetching) return;
    seenFetching = lyrics.fetching;
    untrack(() => {
      if (wanted) void translate();
    });
  });
  function askFor(t: Translated) {
    lyrics.asking = { from: t.from, into: t.into, models: t.needs.map((m) => m.id) };
  }
  /** Switches translation on or off; on without the model asks for it. */
  async function setTranslate(on: boolean) {
    await lyrics.setTranslate(on);
    if (!on || offer?.source !== "machine") return;
    const t = await lyrics.translated(item).catch(() => null);
    if (t?.state === "needs_model" && downloadOf(t.needs).downloaded == null) askFor(t);
  }
  $effect(() => {
    const key = wanted;
    untrack(() => {
      translating++;
      busy = false;
      machine = { lines: [], needs: null, error: null };
      if (key) void translate();
    });
  });
  $effect(() => () => void translating++);

  /** The translation, line by line; empty while off or not ready. */
  const translated = $derived(!offer?.on ? [] : offer.source === "lyrics" ? offer.lines : machine.lines);
  const translatedTitle = $derived(offer?.source === "machine" ? "Machine translation" : "Translation");
  /** Lines that are the translation of the one above, shown under it instead. */
  const hidden = $derived(new Set(offer?.on ? offer.hide : []));
  const plainLines = $derived((under.length || translated.length) && found && !lines ? found.plain.split("\n") : null);

  const busyLabel = "Translating";
  let switching = $state(false);
  async function switchHelp(change: () => Promise<void>) {
    switching = true;
    try {
      await change();
    } catch (e) {
      st = { state: "error", message: e instanceof ApiError ? e.message : String(e) };
    } finally {
      switching = false;
    }
  }
  const helps = $derived.by((): LyricsHelp[] => {
    const out: LyricsHelp[] = [];
    if (romanized) {
      const on = under.length > 0;
      out.push({ label: romanizeLabel[romanized.kind], on, toggle: () => switchHelp(() => lyrics.setRomanize(!on)) });
    }
    if (offer) {
      const on = offer.on;
      // A machine's translation always says so.
      const label = offer.source === "machine" ? "Machine translation" : "Translation";
      const needs = on && offer.source === "machine" ? machine.needs : null;
      if (needs) {
        // On, but nothing to show yet: the way to it is always in sight.
        const { size, downloaded } = downloadOf(needs.needs);
        const label =
          downloaded != null
            ? `Downloading translation, ${Math.floor((100 * downloaded) / size)}%`
            : `Get ${needs.from.name} to ${needs.into.name} translation`;
        out.push({ label, on: false, needs: true, toggle: async () => askFor(needs) });
      } else if (on && busy && offer.source === "machine") out.push({ label: busyLabel, on, busy: true, percent: translatedSoFar, toggle: () => switchHelp(() => setTranslate(false)) });
      else out.push({ label, on, toggle: () => switchHelp(() => setTranslate(!on)) });
    }
    return out;
  });
  $effect(() => {
    onHelps?.(helps);
  });
  /** Only a short note to show (looking, not found, instrumental): full
   *  screen puts it in the middle, clear of the faded top and bottom. */
  const note = $derived(!lines && (!found || found.instrumental));

  /** Word-timed (karaoke-style) lyrics: the sung line fills in word by word. */
  // The karaoke switch lives in Settings; read it once.
  $effect(() => lyrics.loadSettings());
  const karaoke = $derived(lyrics.karaoke && (lines?.some((l) => l.words?.length) ?? false));

  // The position, moved on a few times a second while playing; more often
  // for word-timed lyrics, so each word lights up on time.
  let now = $state(0);
  $effect(() => {
    if (!lines || folded) return;
    const tick = () => (now = player.positionNow());
    tick();
    if (karaoke) {
      const t = setInterval(tick, 40);
      return () => clearInterval(t);
    }
    const t = setInterval(tick, 100);
    return () => clearInterval(t);
  });
  const isThisSong = $derived(player.current != null && itemKey(player.current) === itemKey(item));
  const at = $derived.by(() => {
    if (!lines || !isThisSong) return -1;
    let i = currentLine(lines, now);
    // A translated line shares its original's time: the original is the sung one.
    while (i > 0 && hidden.has(i)) i--;
    return i;
  });

  // Follows the sung line, unless the user scrolled the lyrics a moment ago.
  // The scroll glides with its own easing (slower and softer than the
  // browser's), so the lines drift up as the song goes.
  const GLIDE_MS = 700;
  let box = $state<HTMLDivElement | null>(null);
  let glide = 0;
  // A hand scroll parts the lyrics from the song: they stay where they were
  // left, in every view, until "Back to current", a click on a line, or a new
  // song (never back by themselves).
  let detached = $state(false);
  const userScrolled = () => {
    detached = true;
    cancelAnimationFrame(glide);
  };
  // By the song, not the item: the player hands over a new one with every
  // change, which is no reason to follow again.
  const songKey = $derived(itemKey(item));
  $effect(() => {
    songKey;
    detached = false;
  });
  const SCROLL_KEYS = ["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End"];
  /** Which way the sung line lies from the middle of the box. */
  let away = $state<"up" | "down" | null>(null);
  function checkAway() {
    // Before the first line is sung, the way back leads to the top.
    const el = box?.querySelector<HTMLElement>(`[data-line="${Math.max(0, at)}"]`);
    if (!box || !el || !isThisSong) {
      away = null;
      return;
    }
    const top = el.offsetTop - box.scrollTop;
    // Which way the sung line lies from the middle of the box, even when it is in view.
    away = top + el.offsetHeight / 2 < box.clientHeight / 2 ? "up" : "down";
  }
  $effect(() => {
    at;
    detached;
    requestAnimationFrame(checkAway);
  });
  function glideTo(el: HTMLElement, top: number) {
    cancelAnimationFrame(glide);
    const from = el.scrollTop;
    const by = top - from;
    if (Math.abs(by) < 1) return;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      el.scrollTop = top;
      return;
    }
    const start = performance.now();
    const step = (t: number) => {
      const k = Math.min(1, (t - start) / GLIDE_MS);
      // Ease in and out: starts and lands softly.
      const e = k < 0.5 ? 4 * k * k * k : 1 - Math.pow(-2 * k + 2, 3) / 2;
      el.scrollTop = from + by * e;
      if (k < 1) glide = requestAnimationFrame(step);
    };
    glide = requestAnimationFrame(step);
  }
  $effect(() => () => cancelAnimationFrame(glide));
  // Fade an edge only when more lyrics lie beyond it, so a short song isn't
  // blurred at its first and last lines.
  let moreAbove = $state(false);
  let moreBelow = $state(false);
  function edges() {
    if (!box) return;
    moreAbove = box.scrollTop > 1;
    moreBelow = box.scrollTop + box.clientHeight < box.scrollHeight - 1;
  }
  $effect(() => {
    lines;
    found;
    requestAnimationFrame(edges);
  });
  // A column that changes width (a video coming up behind it) wraps its lines
  // anew, and translated lines come in above it: the sung one is put back in
  // its place.
  let boxWidth = $state(0);
  $effect(() => {
    if (!box || typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(([entry]) => (boxWidth = entry?.contentRect.width ?? 0));
    watch.observe(box);
    return () => watch.disconnect();
  });
  $effect(() => {
    const i = at;
    boxWidth;
    translated;
    if (!box || !isThisSong || detached) return;
    const el =
      box.querySelector<HTMLElement>(`[data-line="${i}"]`) ?? box.querySelector<HTMLElement>(`[data-line="0"]`);
    if (!el) return;
    // The sung line sits a little above the middle.
    const top = el.offsetTop + el.offsetHeight / 2 - box.clientHeight * (big ? 0.4 : 0.33);
    glideTo(box, Math.max(0, top));
  });

  // A long pause with no words (an intro, or a break between verses): the
  // next line waits dimmed and brightens as its time comes, so the lyrics
  // never look stuck (no dots).
  const PAUSE_S = 4;
  const firstAt = $derived(lines?.find((l) => l.text)?.time ?? 0);
  const intro = $derived(lines != null && isThisSong && at < 0 && firstAt >= PAUSE_S && now < firstAt);
  /** The line a long pause leads into, and how far through the pause it is. */
  const coming = $derived.by((): { i: number; p: number } | null => {
    if (!lines || !isThisSong) return null;
    if (intro) return { i: lines.findIndex((l) => l.text), p: through(0, firstAt) };
    if (at < 0 || lines[at]?.text) return null;
    const to = nextTime(at);
    if (to - lines[at].time < PAUSE_S) return null;
    const i = lines.findIndex((l, j) => j > at && l.text);
    return i < 0 ? null : { i, p: through(lines[at].time, to) };
  });
  /** How far along a pause from `from` to `to` is, 0 to 1. */
  const through = (from: number, to: number) => Math.max(0, Math.min(1, (now - from) / Math.max(0.1, to - from)));
  /** The time the line after `i` starts, or the song's end. */
  function nextTime(i: number): number {
    if (!lines) return 0;
    for (let j = i + 1; j < lines.length; j++) if (lines[j].time > lines[i].time) return lines[j].time;
    return player.view?.duration ?? item.duration ?? lines[i].time + PAUSE_S;
  }

  /** A click seeks, unless it ended a text selection. */
  function clickLine(time: number) {
    const sel = window.getSelection();
    if (sel && !sel.isCollapsed && sel.toString().trim()) return;
    seek(time);
  }

  function seek(time: number) {
    // Telling the song where you are means following it again.
    detached = false;
    void player.seek(time);
  }
</script>

{#snippet edit(label: string)}
  {#if !big && item.title}
    <button class="link" onclick={() => (lyrics.editing = item)}>{label}</button>
  {/if}
{/snippet}

<!-- By hand: every site's version to read and pick, under names that can be typed. -->
{#snippet lookup()}
  {#if !big && item.title}
    <button class="link" onclick={() => (lyrics.lookingUp = item)}>Look up lyrics…</button>
  {/if}
{/snippet}

{#snippet genius()}
  {@const g = geniusSearch(item)}
  {#if g && !big}
    <button class="link genius" title="Opens Genius in your browser" onclick={() => void openLink(g).catch(() => {})}>Search on Genius</button>
  {/if}
{/snippet}

<section class="card" class:folded class:big class:synced={lines != null} class:note aria-label="Lyrics">
  <div class="head" class:open={sourceMenu != null}>
    <h3>{#if onFold}<FoldHead title="Lyrics" open={!folded} onToggle={(open) => onFold(!open)} />{:else}Lyrics{/if}</h3>
    {#if !folded}
    {#if found && !found.instrumental && sourceLabel(found) && !big}
      <button class="source pick" title={sources.length > 1 ? "Lyrics from another site" : "Look again or look up"} aria-haspopup="menu" onclick={openSources}>
        <span class="from">{sourceLabel(found)}</span><span class="caret"><Icon name="chevron" size="sm" /></span>
      </button>
    {:else if found && sourceLabel(found)}<span class="source">{sourceLabel(found)}</span>{/if}
    {#if found && !found.instrumental}<span class="edit">{@render edit("Edit")}</span>{/if}
    {/if}
  </div>
  {#if !folded}
  {#if helps.length && !big}
    <div class="helps-slot" class:open={helps.some((h) => h.needs || h.busy)}>
      <div class="helps-clip">
        <div class="helps">
          {#each helps as h (h.label)}
            <button class="help" class:on={h.on} class:needs={h.needs} class:busy={h.busy} aria-pressed={h.on} disabled={switching} onclick={() => void h.toggle()}>{h.label}{#if h.percent}, {h.percent}%{/if}{#if h.busy} <Loading label="Translating the lyrics" />{/if}</button>
          {/each}
        </div>
      </div>
    </div>
  {/if}
  {#if offer?.on && offer.source === "machine" && machine.error && !machine.needs}
    <div class="model" role="status">
      <p><Said text={machine.error} /></p>
      <button class="use" onclick={() => void translate()}>Try again</button>
    </div>
  {/if}
  {#if untimed && timeable}
    <button class="use time" onclick={timeIt}>Time it automatically</button>
  {/if}
  <!-- Their own words or timings: a site's, only saved, have nothing new. -->
  {#if !big && found?.source === "yours" && (found.note !== "edited" || found.synced)}
    <button class="use time" onclick={() => (lyrics.sharing = item)}>Share to LRCLIB</button>
  {/if}
  {#if looking && !big}
    <p class="quiet" role="status">{#if looking.busy}<Loading label="Looking again" />{:else}<Said text={looking.note} />{/if}</p>
  {/if}
  {#if sourceMenu}
    <RowMenu x={sourceMenu.x} y={sourceMenu.y} items={sourceMenu.items} onClose={() => (sourceMenu = null)} />
  {/if}
  {#if st.state === "loading"}
    <Skeleton kind="lines" label="Looking for lyrics" />
  {:else if st.state === "error"}
    <p class="quiet"><Said text={st.message} /></p>
    <span class="links">
      <button class="link" onclick={() => ask(item, true)}>Try again</button>
      {@render lookup()}
      {@render edit("Add your own")}
    </span>
  {:else if found?.instrumental}
    <p class="quiet">Instrumental</p>
    <span class="links">
      <button class="link" onclick={() => ask(item, true)}>Look again</button>
      {@render lookup()}
      {@render edit("Edit")}
    </span>
  {:else if lines}
    <div class="holder">
    <div class="fade edge-fade" class:above={moreAbove} class:below={moreBelow}>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="lines"
      bind:this={box}
      onscroll={() => {
        edges();
        checkAway();
      }}
      onwheel={userScrolled}
      ontouchmove={userScrolled}
      onkeydown={(e) => SCROLL_KEYS.includes(e.key) && userScrolled()}
      onpointerdown={(e) => e.target === box && userScrolled()}
    >
      <div class="pad" aria-hidden="true"></div>
      {#each lines as l, i (i)}
        {#if hidden.has(i)}
          <!-- Shown under the line it translates. -->
        {:else if l.text}
          <!-- Lines are text that can be selected and copied; a click (not a selection) jumps there. -->
          <div
            class="line"
            class:sung={i < at}
            class:now={i === at}
            class:coming={coming?.i === i}
            style:--p={coming?.i === i ? coming.p : undefined}
            class:far={big && at >= 0 && Math.abs(i - at) > 2}
            data-line={i}
            role="button"
            tabindex="0"
            aria-current={i === at ? "true" : undefined}
            aria-label={karaoke && l.words?.length ? l.text : undefined}
            onclick={() => l.untimed || clickLine(l.time)}
            onkeydown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), l.untimed || seek(l.time))}
          ><span class="bump">{#if karaoke && i === at && l.words?.length}{#each l.words as w, k (k)}<span class="word" class:lit={now >= w.time}>{w.text}</span>{/each}{:else}{l.text}{/if}{#if under[i]}<span class="under">{under[i]}</span>{/if}{#if translated[i]}<span class="under translated" dir="auto" title={translatedTitle}>{translated[i]}</span>{/if}</span></div>
        {:else}
          <span class="gap" data-line={i} aria-hidden="true"></span>
        {/if}
      {/each}
      <div class="pad" aria-hidden="true"></div>
    </div>
    </div>
    {#if detached && away}
      <BackToCurrent {big} direction={away} onclick={() => (detached = false)} />
    {/if}
    </div>
  {:else if plainLines}
    <div class="lines plain">{#if big}<div class="pad" aria-hidden="true"></div>{/if}{#each plainLines as line, i (i)}{#if !hidden.has(i)}<div class="pair">{line}{#if under[i]}<span class="under">{under[i]}</span>{/if}{#if translated[i]}<span class="under translated" dir="auto" title={translatedTitle}>{translated[i]}</span>{/if}</div>{/if}{/each}{#if big}<div class="pad" aria-hidden="true"></div>{/if}</div>
    {@render genius()}
  {:else if found}
    <div class="lines plain">{#if big}<div class="pad" aria-hidden="true"></div>{/if}{found.plain}{#if big}<div class="pad" aria-hidden="true"></div>{/if}</div>
    {@render genius()}
  {:else if possible.length && !big}
    <p class="quiet">No sure match. NetEase Cloud Music has {possible.length === 1 ? "a song" : "songs"} that might be this one:</p>
    <ul class="possible">
      {#each possible as p (p.id)}
        <li>
          <span class="what">
            <span class="name">{p.title}</span>
            <span class="meta">{[p.artist, p.album, p.duration != null ? formatTime(p.duration) : null].filter(Boolean).join(" · ")}</span>
          </span>
          <button class="use" disabled={choosing !== null} onclick={() => choose(p.id)}>
            {choosing === p.id ? "Getting…" : "Use these lyrics"}
          </button>
        </li>
      {/each}
    </ul>
    {#if chooseError}<p class="quiet">{chooseError}</p>{/if}
    <span class="links">
      <button class="link" disabled={choosing !== null} onclick={() => choose(null)}>None of these</button>
      {@render lookup()}
      {@render edit("Add your own")}
      {@render genius()}
    </span>
  {:else}
    <p class="quiet">No lyrics found for this song.</p>
    <span class="links">
      <button class="link" onclick={() => ask(item, true)}>Look again</button>
      {@render lookup()}
      {@render edit("Add your own")}
      {@render genius()}
    </span>
  {/if}
  {/if}
</section>

<style>
  .card {
    padding: var(--space-4) var(--space-4) var(--space-3);
    border-radius: var(--radius-md);
    background: var(--color-surface-raised);
    box-shadow: var(--card-ring);
    margin-bottom: var(--space-5);
  }
  .folded .head {
    padding-bottom: 0;
  }
  .card.folded {
    padding-bottom: var(--space-4);
  }
  .card.big {
    height: 100%;
    display: flex;
    flex-direction: column;
    padding: 0;
    margin: 0;
    background: none;
  }
  .big .head {
    display: none;
  }
  .card.big.note {
    justify-content: center;
    align-items: flex-start;
  }
  .card.big .fade {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    /* Full screen fades the lines on its own column (FullScreen.svelte): in
       a scroll this tall, the web view lets the lines slip past a mask here. */
    --glow-room: var(--lyric-glow-room-big);
    margin-inline: 0;
    -webkit-mask-image: none;
    mask-image: none;
  }
  .card.big .lines {
    flex: 1;
    max-height: none;
    min-height: 0;
    scrollbar-width: none;
  }
  .big .pad {
    display: block;
    height: 40%;
  }
  .big .pad:last-child {
    height: 60%;
  }
  .big .line,
  .big .plain {
    font-size: var(--font-size-lyrics-big);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
    padding: var(--space-4) 0;
  }
  .big .line {
    color: var(--color-lyric-rest-big);
    transform: scale(var(--lyric-rest-scale-big));
  }
  .big .line.now {
    color: var(--color-text);
    transform: none;
  }
  /* With the React module's lyrics effect on, the sung line swells with the bass (full screen).
     It sits on its own element with no transition: the bass moves it every frame, and a
     transition would smear that into almost nothing. */
  .line .bump {
    display: block;
    transform-origin: left center;
  }
  /* Room for the swell: a full-width line grown from its left edge would be cut off at the right. */
  .big .line.now .bump {
    max-width: calc(100% / 1.1);
    transform: scale(calc(1 + var(--react-lyric, 0) * 0.07));
    will-change: transform;
  }
  .big .line:hover {
    color: var(--color-text);
  }
  .big .plain {
    white-space: pre-line;
    color: var(--color-text);
  }
  .big .gap {
    height: var(--space-6);
  }
  .big .quiet,
  .big .link {
    font-size: var(--font-size-lg);
  }
  /* Title, source, Edit: the source sits in the middle of the card
      and shortens when there's no room. */
  .head {
    display: grid;
    grid-template-columns: minmax(max-content, 1fr) minmax(0, auto) minmax(max-content, 1fr);
    align-items: center;
    gap: var(--space-3);
    padding-bottom: var(--space-3);
  }
  /* The source and Edit stay out of the way of the words until the mouse is
     over the lyrics, the keyboard reaches them, or the source menu is open.
     They keep their place, so nothing moves. Always there without a mouse. */
  @media (hover: hover) {
    .head :is(.source, .edit) {
      opacity: 0;
      transition: opacity var(--duration-fast) var(--ease);
    }
    .card:hover .head :is(.source, .edit),
    .head.open :is(.source, .edit),
    .head:has(:focus-visible) :is(.source, .edit) {
      opacity: 1;
    }
  }
  h3 {
    margin: 0;
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-bold);
  }
  .helps {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    padding-bottom: var(--space-3);
  }
  .model {
    margin-bottom: var(--space-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .time {
    margin-bottom: var(--space-3);
  }
  .model p {
    margin: 0 0 var(--space-2);
  }
  .under.translated {
    font-style: italic;
  }
  .help {
    flex: none;
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    padding: 0 var(--space-2);
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
    cursor: pointer;
  }
  .help:hover,
  .help.needs {
    color: var(--color-text);
  }
  .help.needs {
    padding: var(--space-1) var(--space-3);
    font-size: var(--font-size-sm);
  }
  .help.busy {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }
  .help.busy :global(.dots) {
    padding: 0;
  }
  /* The switches take no room until the mouse is where they are (their row,
     or the "Lyrics" heading) or the keyboard reaches them; reading the words
     doesn't bring them up. Their row then opens smoothly, and the lyrics
     below keep their scroll position. Always there without a mouse, while a
     download is wanted and while translating. */
  @media (hover: hover) {
    .helps-slot {
      display: grid;
      grid-template-rows: 0fr;
      transition: grid-template-rows var(--duration-normal) var(--ease);
    }
    .helps-slot.open,
    .helps-slot:hover,
    .helps-slot:has(:focus-visible),
    .head:hover + .helps-slot,
    .head:has(:focus-visible) + .helps-slot {
      grid-template-rows: 1fr;
    }
    .helps-clip {
      min-height: 0;
      overflow: clip;
      /* Room for a switch's focus ring. */
      overflow-clip-margin: var(--space-1);
    }
    .help:not(.needs, .busy) {
      opacity: 0;
      transition: opacity var(--duration-fast) var(--ease);
    }
    .head:hover + .helps-slot .help,
    .helps-slot:hover .help,
    .helps-slot:has(:focus-visible) .help,
    .head:has(:focus-visible) + .helps-slot .help {
      opacity: 1;
    }
  }
  .help.on {
    border-color: transparent;
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  /* The line's Latin letters: smaller and quieter than the words above. */
  .under {
    display: block;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    line-height: var(--line-height-normal);
    opacity: 0.7;
    text-shadow: none;
  }
  .big .under {
    font-size: var(--font-size-lg);
  }
  .plain .pair {
    min-height: 1lh;
    padding-bottom: var(--space-1);
  }
  .edit {
    display: flex;
    grid-column: 3;
    justify-self: end;
  }
  .source.pick {
    display: flex;
    align-items: center;
    border: none;
    background: transparent;
    padding: 0;
    cursor: pointer;
  }
  .source.pick:hover {
    color: var(--color-text);
  }
  .caret {
    display: inline-flex;
    flex: none;
    margin-left: var(--space-1);
  }
  /* The same small text as the other cards' ("Open queue"). */
  .source {
    grid-column: 2;
    min-width: 0;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-secondary);
  }
  .source:not(.pick),
  .from {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .lines {
    max-height: var(--lyrics-height);
    overflow-y: auto;
    position: relative;
    padding-right: var(--space-2);
  }
  /* Synced lines fade out at the edges as they scroll by. The scroll box
     reaches out past the text on both sides, so the sung line's glow isn't
     cut off at its edges. */
  /* The mask sits on a holder that doesn't scroll: on the scrolling list
     itself, the web view lets the lines' effects slip past it. */
  .fade {
    --glow-room: var(--space-4);
    margin-inline: calc(-1 * var(--glow-room));
  }
  .holder {
    position: relative;
  }
  /* Full screen: the holder takes the card's height, as the fade did when
     it was the card's direct child. */
  /* The column reaches out past the text for the sung line's glow
     (FullScreen.svelte). Words outside the synced list keep that room too, or
     they start out over the cover. */
  .card.big .lines.plain,
  .card.big > :is(.quiet, .links, .genius) {
    padding-inline: var(--lyric-glow-room-big);
  }
  .card.big .holder {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .fade .lines {
    padding-inline: var(--glow-room);
  }
  .plain {
    user-select: text;
    white-space: pre-line;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    line-height: var(--line-height-normal);
    color: var(--color-text-secondary);
  }
  /* Synced lines: the sung line grows to full
     size and brightness while the rest sit back, and every change glides. */
  .line {
    display: block;
    width: 100%;
    margin: 0;
    padding: var(--space-2) 0;
    user-select: text;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    line-height: var(--line-height-normal);
    color: var(--color-text-tertiary);
    transform: scale(var(--lyric-rest-scale));
    transform-origin: left center;
    transition:
      color var(--duration-lyric) var(--ease),
      transform var(--duration-lyric) var(--ease),
      filter var(--duration-lyric) var(--ease),
      text-shadow var(--duration-lyric) var(--ease);
    cursor: pointer;
  }
  /* Karaoke: the sung line's words light up, whole, as each one starts
     (no sweep across the word). */
  .word {
    color: var(--color-lyric-word-rest);
    transition: color var(--duration-fast) linear;
  }
  .word.lit {
    color: var(--color-text);
  }
  .line.sung {
    color: var(--color-text-secondary);
  }
  .line.now {
    color: var(--color-text);
    transform: none;
    text-shadow: var(--lyric-glow);
  }
  .line:hover {
    color: var(--color-text);
  }
  .line.far {
    filter: blur(var(--lyric-far-blur));
  }
  .line.far:hover {
    filter: none;
  }
  .gap {
    display: block;
    height: var(--space-4);
  }
  /* The line after a long pause: dimmed, brightening a little as its time
     comes (--p goes 0 to 1), so the jump to the sung line's full look still
     pops when it starts. It goes at most
     --lyric-coming-reach of the way: slow at first, then ramping up. */
  .line.coming {
    /* Still until the last stretch of the pause, then a quick ramp (
       a narrower speed-up): --q goes 0 to 1 over the last --lyric-coming-window. */
    --q: clamp(0, calc((var(--p) - 1 + var(--lyric-coming-window)) / var(--lyric-coming-window)), 1);
    --reach: calc(var(--q) * var(--q) * var(--lyric-coming-reach));
    color: color-mix(in srgb, var(--color-text) calc(var(--reach) * 100%), var(--color-text-tertiary));
    transform: scale(calc(var(--lyric-rest-scale) + (1 - var(--lyric-rest-scale)) * var(--reach)));
    transition:
      color var(--duration-normal) linear,
      transform var(--duration-normal) linear;
  }
  .pad {
    display: none;
  }
  .quiet {
    margin: 0 0 var(--space-2);
    color: var(--color-text-tertiary);
  }
  .link {
    border: none;
    background: transparent;
    padding: 0;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-secondary);
  }
  .links {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
  }
  .possible {
    list-style: none;
    margin: 0 0 var(--space-3);
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .possible li {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .possible .what {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }
  .possible .name,
  .possible .meta {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .possible .meta {
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .use {
    flex-shrink: 0;
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    padding: var(--space-1) var(--space-3);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text);
  }
  .use:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .plain + .genius {
    margin-top: var(--space-3);
  }
  .link:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
</style>
