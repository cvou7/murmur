<script lang="ts">
  // Edit lyrics…: the user's own lyrics for any song. "Write"
  // is a text box starting from the lyrics that show; "Time it" plays the
  // song and gives each line its time as Space is pressed. Saved in Murmur
  // only: the song's file isn't changed.
  import Said from "./Said.svelte";
  import { onMount, tick, untrack } from "svelte";
  import { ApiError } from "../lib/api";
  import { currentLine, itemKey, type LyricsSong, type LyricsStore } from "../lib/lyrics.svelte";
  import {
    count,
    heardAgain,
    linesOf,
    nextLine,
    nudge,
    pauseAt,
    retext,
    shift,
    stamp,
    stampText,
    textOf,
    wordsOf,
    applyTimes,
    type OwnLine,
  } from "../lib/lyricsedit";
  import { formatTime, linkKey, type Player } from "../lib/player.svelte";
  import { speedLabel, useSound } from "../lib/sound.svelte";
  import AutoTime from "./AutoTime.svelte";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";

  let {
    lyrics,
    player,
    song: asked,
  }: {
    lyrics: LyricsStore;
    /** Null while playback is off: lyrics can be written then, not timed. */
    player: Player | null;
    song: LyricsSong;
  } = $props();

  // svelte-ignore state_referenced_locally
  const song = untrack(() => asked);
  /** How far before a line playing starts again, to catch it. */
  const LEAD_S = 2;
  const STEP_S = 0.1;
  const BIG_STEP_S = 1;
  const JUMP_S = 5;
  const HEAR_S = 1.5;
  const READY_S = 1;
  /** People press a moment after they hear a line start, and a line that
   * lights up late looks worse than one that's a touch early. */
  const REACTION_S = 0.15;

  let loading = $state(true);
  let mode = $state<"write" | "time">("write");
  let lines = $state.raw<OwnLine[]>([]);
  let text = $state("");
  let saved = $state("[]");
  let hasOwn = $state(false);
  let leaving = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  /** Times found automatically are among these lines, not saved yet. */
  let auto = $state(false);
  let list: HTMLElement | undefined = $state();
  let dialog: HTMLElement | undefined = $state();

  const fail = (e: unknown) => (error = e instanceof ApiError ? e.message : String(e));
  const total = $derived({ ...count(lines), stamped: lines.filter((l) => l.time != null).length });
  const dirty = $derived(JSON.stringify(lines) !== saved);

  onMount(() => {
    dialog?.focus();
    void (async () => {
      try {
        const own = await lyrics.own(song);
        hasOwn = own != null;
        lines = own ?? (await lyrics.lyrics(song).then((a) => linesOf(a.lyrics), () => []));
      } catch (e) {
        fail(e);
      }
      text = textOf(lines);
      saved = JSON.stringify(lines);
      loading = false;
      if (lyrics.editingTimes && player && lines.some((l) => l.text)) show("time");
      lyrics.editingTimes = false;
    })();
    return () => {
      // The queue goes on after the song again.
      if (stopping && player?.view?.stop_after) void player.setStopAfter(false);
    };
  });

  function typed() {
    lines = retext(lines, text);
  }

  function show(m: "write" | "time") {
    if (m === mode) return;
    // Pasted times aren't text any more: the box shows the words.
    text = textOf(lines);
    mode = m;
    if (m === "time") target = nextLine(lines, 0, true);
  }

  // ----- Timing -----

  /** Slower playback to tap along to, while timing only. */
  const sound = useSound();
  const RATES = [1, 0.75, 0.5];
  let rate = $state(1);
  $effect(() => {
    if (mode !== "time" || !sound) return;
    // Nothing to ask for when it already plays at normal speed.
    if (rate === 1 && untrack(() => sound.speed === 1 && !sound.crossfade)) return;
    void sound.practice(rate);
    return () => void sound.practice(null);
  });

  const here = $derived.by(() => {
    const c = player?.current;
    if (!c) return false;
    if (itemKey(c) === itemKey(song)) return true;
    return c.kind === "stream" && song.kind === "stream" && linkKey(c.url) === linkKey(song.url);
  });
  const playing = $derived(here && (player?.playing ?? false));
  /** Playing this song through for the user: it stops at its end. */
  let stopping = false;
  /** The line the next tap times; -1 when there's none left. */
  let target = $state(-1);
  /** Timing has begun here: until then the steps show, whatever is playing. */
  let started = $state(false);
  /** Where to go once this song has replaced the one that played. */
  let jump = $state<number | null>(null);
  $effect(() => {
    if (jump == null || !here || !player?.playing || player.view?.loading) return;
    const to = jump;
    jump = null;
    if (to > 0) void player.seek(to);
  });
  const waiting = $derived(started && (!here || (player?.view?.loading ?? false)));

  let now = $state(0);
  $effect(() => {
    if (mode !== "time" || !here || !player) return;
    const move = () => (now = player.positionNow());
    move();
    const t = setInterval(move, 100);
    return () => clearInterval(t);
  });
  const sung = $derived.by(() => {
    if (!here) return -1;
    const timed = lines.flatMap((l, i) => (l.time != null ? [{ time: l.time, text: l.text, i }] : []));
    return timed[currentLine(timed, now)]?.i ?? -1;
  });
  /** The line to keep in view: the next to tap, or the one being sung. */
  const following = $derived(target >= 0 ? target : sung);
  $effect(() => {
    const i = following;
    if (mode !== "time" || i < 0) return;
    void tick().then(() => list?.querySelector(`[data-i="${i}"]`)?.scrollIntoView?.({ block: "center", behavior: "smooth" }));
  });

  async function playFrom(at: number) {
    if (!player) return;
    const start = Math.max(0, at);
    if (here) {
      await player.seek(start);
      if (!player.playing) await player.toggle();
    } else {
      const spec =
        song.kind === "track"
          ? { track_id: song.track_id }
          : { url: song.url, title: song.title, artist: song.artist, duration: song.duration };
      // The queue stays: this song goes in next and plays now.
      if (player.current) {
        jump = start;
        await player.playNext([spec]);
        await player.next();
      } else await player.playItemAt(spec, start);
    }
    stopping = true;
    await player.setStopAfter(true);
  }

  /** Starts timing: from the top, or a moment before where it was left. */
  function begin() {
    started = true;
    const from = target < 0 ? 0 : target;
    const last = lines.slice(0, from).reverse().find((l) => l.time != null)?.time;
    void playFrom(last != null ? last - LEAD_S : 0);
  }
  /** The lines as they were before Start over, until the first new tap. */
  let cleared = $state.raw<OwnLine[] | null>(null);
  function startOver() {
    started = true;
    if (total.timed) cleared = lines;
    lines = lines.filter((l) => l.text || l.time == null).map((l) => ({ ...l, time: null }));
    target = nextLine(lines, 0);
    void playFrom(0);
  }
  function putBack() {
    if (!cleared) return;
    lines = cleared;
    cleared = null;
    target = nextLine(lines, 0, true);
  }
  function playBack() {
    picked = -1;
    started = true;
    void playFrom((lines.find((l) => l.text)?.time ?? 0) - LEAD_S);
  }

  /** Space always does the button it's shown on. */
  function space() {
    if (waiting) return;
    if (target < 0) {
      if (!started) playBack();
      else void player?.toggle();
    } else if (!started) begin();
    else if (!playing) void player?.toggle();
    else tap();
  }

  function tap() {
    if (!playing || !player || player.view?.loading || target < 0) return;
    const at = player.positionNow();
    // After going back the song plays from a moment earlier: a press before
    // the line above has come round is too early to mean this one.
    const above = lines.slice(0, target).reverse().find((l) => l.time != null)?.time;
    if (above != null && at < above) return;
    lines = stamp(lines, target, Math.max(above ?? 0, at - REACTION_S * (player.view?.speed ?? 1)));
    cleared = null;
    // Always the very next line, timed or not: around a line that's off,
    // the next ones often are too. Clicking a line goes anywhere else.
    target = nextLine(lines, target + 1);
    if (target < 0) {
      target = nextLine(lines, 0, true);
      // Lines were missed further up: the song goes back there when asked.
      if (target >= 0) started = false;
    }
  }

  function stopSinging() {
    if (!playing || !player || player.view?.loading) return;
    // Only after a line: a song starts silent anyway.
    const from = target < 0 ? lines.length : target;
    if (!lines.slice(0, from).some((l) => l.text && l.time != null)) return;
    const r = pauseAt(lines, target, player.positionNow());
    lines = r.lines;
    target = r.next;
  }

  /** Back or on by a few seconds. Going back while timing, the first line
   * that's heard again is next; its time stays until it's tapped. */
  function skip(by: number) {
    if (!started || !here || !player || player.view?.loading) return;
    let to = Math.max(0, player.positionNow() + by);
    if (by < 0 && target >= 0) {
      const next = heardAgain(lines, target, to);
      // Not right on top of the line that's next: there's time to be ready.
      if (next < target) to = Math.max(0, Math.min(to, lines[next].time! - READY_S));
      target = next;
    }
    now = to;
    void player.seek(to);
  }

  /** Takes the times found automatically; says how many lines got one. */
  function useTimes(words: string[], times: (number | null)[]): number | null {
    const r = applyTimes(lines, words, times);
    if (!r) return null;
    if (r.filled) {
      lines = r.lines;
      auto = true;
      cleared = null;
      target = nextLine(lines, 0, true);
    }
    return r.filled;
  }

  // ----- Fixing lines that have a time -----

  /** The line last clicked or moved: its buttons stay while it plays again. */
  let picked = $state(-1);
  let again: ReturnType<typeof setTimeout> | undefined;
  onMount(() => () => clearTimeout(again));
  function hear(i: number) {
    picked = i;
    started = true;
    void playFrom((lines[i].time ?? 0) - HEAR_S);
  }
  /** Moves a line. With every line timed it plays once the clicks stop, and
   * nothing waits for Space, so listening can't retime the line after it. */
  function move(i: number, by: number) {
    picked = i;
    lines = nudge(lines, i, by);
    clearTimeout(again);
    if (total.timed === total.all) target = -1;
    if (target < 0) again = setTimeout(() => target < 0 && mode === "time" && hear(i), 400);
  }

  /** Goes back to a line to time it again, from a moment before it. */
  function redo(i: number, clear = false) {
    if (i < 0) return;
    clearTimeout(again);
    started = true;
    picked = i;
    target = i;
    const at = lines[i].time ?? lines.slice(0, i).reverse().find((l) => l.time != null)?.time;
    if (clear) lines = lines.map((l, j) => (j === i ? { ...l, time: null } : l));
    void playFrom(at != null ? at - LEAD_S : 0);
  }
  function redoLast() {
    const before = target < 0 ? lines.length : target;
    for (let i = before - 1; i >= 0; i--) if (lines[i].text) return redo(i, true);
  }

  // ----- Shifting: words that all come a little early or late -----

  /** Lines picked to move together. */
  let chosen = $state.raw<ReadonlySet<number>>(new Set());
  /** Where a Shift+click runs from. */
  let anchor = -1;
  // A line added or removed moves the others along: the picks would be off.
  const length = $derived(lines.length);
  $effect(() => {
    void length;
    chosen = new Set();
    anchor = -1;
  });
  const timedIndexes = () => lines.flatMap((l, i) => (l.time != null ? [i] : []));

  function choose(i: number, e: MouseEvent) {
    const next = new Set(chosen);
    if (e.shiftKey && anchor >= 0) {
      for (let j = Math.min(anchor, i); j <= Math.max(anchor, i); j++) if (lines[j].time != null) next.add(j);
    } else {
      if (!next.delete(i)) next.add(i);
      anchor = i;
    }
    chosen = next;
  }

  /** The song plays on, so the change is heard as it happens. */
  function shiftBy(by: number) {
    clearTimeout(again);
    cleared = null;
    lines = shift(lines, chosen, by);
  }

  function close() {
    lyrics.editing = null;
  }
  function leave() {
    if (dirty && !loading) leaving = true;
    else close();
  }

  // Before the player's own keys, and before a focused button takes Space.
  function onKey(e: KeyboardEvent) {
    const stop = () => {
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    if (e.key === "Escape") {
      stop();
      if (leaving) leaving = false;
      else if (mode === "time" && chosen.size) chosen = new Set();
      else leave();
      return;
    }
    if (mode !== "time" || leaving || e.altKey) return;
    if (e.ctrlKey || e.metaKey) {
      if (e.key.toLowerCase() === "a") {
        stop();
        chosen = new Set(timedIndexes());
      }
      return;
    }
    if (chosen.size && ["+", "=", "-"].includes(e.key)) {
      stop();
      shiftBy(e.key === "-" ? -STEP_S : STEP_S);
      return;
    }
    if (e.key === " ") {
      stop();
      if (!e.repeat) space();
    } else if (e.key === "Backspace") {
      stop();
      if (!e.repeat) redoLast();
    } else if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      stop();
      skip(e.key === "ArrowLeft" ? -JUMP_S : JUMP_S);
    } else if (e.key.toLowerCase() === "s") {
      stop();
      if (!e.repeat) stopSinging();
    }
  }

  async function save(own: OwnLine[] | null) {
    if (busy) return;
    busy = true;
    error = null;
    try {
      await lyrics.setOwn(song, own, auto && own != null);
      close();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window onkeydowncapture={onKey} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && leave()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="lyrics-title" tabindex="-1" bind:this={dialog}>
    <header>
      <div class="names">
        <h2 id="lyrics-title">Edit lyrics</h2>
        <span class="quiet">{[song.title, song.artist].filter(Boolean).join(" · ")}</span>
      </div>
      {#if player}
        <div class="pills" role="tablist" aria-label="What to do">
          <button role="tab" class="pill" class:active={mode === "write"} aria-selected={mode === "write"} onclick={() => show("write")}>Write</button>
          <button
            role="tab"
            class="pill"
            class:active={mode === "time"}
            aria-selected={mode === "time"}
            disabled={!total.all}
            title={total.all ? undefined : "Write the words first"}
            onclick={() => show("time")}>Time it</button
          >
        </div>
      {/if}
    </header>

    {#if loading}
      <Loading label="Opening the lyrics" />
    {:else if mode === "write"}
      <textarea
        bind:value={text}
        oninput={typed}
        aria-label="Words"
        spellcheck="false"
        placeholder={"One line for each line sung.\nPaste synced lyrics (LRC) and their times come along."}
      ></textarea>
      <p class="quiet">
        {#if !total.all}
          Saved in Murmur for this song only. Its file isn't changed.
        {:else if total.timed === total.all}
          Every line has its time, so they follow the song.
        {:else if total.timed}
          {total.timed} of {total.all} lines have a time. They follow the song once every line does.
        {:else}
          {total.all} {total.all === 1 ? "line" : "lines"}, not timed.{player ? " Use Time it to make them follow the song." : ""}
        {/if}
      </p>
    {:else}
      <div class="deck">
        {#if started && here}
          <button class="round" title={playing ? "Pause" : "Play"} aria-label={playing ? "Pause" : "Play"} onclick={() => player?.toggle()}>
            <Icon name={playing ? "pause" : "play"} />
          </button>
          <span class="clock tabular">{formatTime(now)}</span>
          <button class="ghost" disabled={waiting} title="Back 5 seconds (Left arrow). Lines you hear again get timed again" onclick={() => skip(-JUMP_S)}>−5 s</button>
          <button class="ghost" disabled={waiting} title="On 5 seconds (Right arrow), past a long intro or break" onclick={() => skip(JUMP_S)}>+5 s</button>
          <button class="ghost" title="Clear the times and time every line again" onclick={startOver}>Start over</button>
          {#if cleared}<button class="ghost" onclick={putBack}>Put the times back</button>{/if}
        {/if}
        <span class="grow"></span>
        <span class="quiet tabular" aria-live="polite">{total.timed} of {total.all} lines timed</span>
      </div>

      <!-- Up here, where it's seen before starting to tap. -->
      {#if !started || auto}
        <div class="auto-slot"><AutoTime {lyrics} {song} words={wordsOf(lines)} use={useTimes} /></div>
      {/if}

      {#if total.stamped}
        <div class="deck shift" role="group" aria-label="Shift timings">
          {#if chosen.size === total.stamped}
            <button class="ghost" onclick={() => (chosen = new Set())}>Select none</button>
          {:else}
            <button class="ghost" title="Ctrl+A. Or click a line's time, Shift+click for a run" onclick={() => (chosen = new Set(timedIndexes()))}>Select all</button>
          {/if}
          {#each [-BIG_STEP_S, -STEP_S, STEP_S, BIG_STEP_S] as by (by)}
            <button
              class="ghost tabular"
              disabled={!chosen.size}
              aria-label={`Selected lines ${Math.abs(by)} seconds ${by < 0 ? "earlier" : "later"}`}
              title={chosen.size ? (by < 0 ? "Earlier" : "Later") : "Select lines first"}
              onclick={() => shiftBy(by)}>{by < 0 ? "−" : "+"}{Math.abs(by)} s</button
            >
          {/each}
          <span class="grow"></span>
          <span class="quiet tabular">{chosen.size ? `${chosen.size} selected` : "Or click times to pick lines."}</span>
        </div>
      {/if}

      <ol class="list" bind:this={list} aria-label="Lines">
        {#each lines as l, i (i)}
          {#if l.text || l.time != null}
            <li class:target={i === target} class:picked={target < 0 && i === picked} class:chosen={chosen.has(i)} class:sung={i === sung} data-i={i}>
              {#if i !== target && l.time != null}
                <button class="time tabular" aria-pressed={chosen.has(i)} aria-label={`Select ${l.text || "singing stops"} at ${stampText(l.time)}`} onclick={(e) => choose(i, e)}>{stampText(l.time)}</button>
              {:else}
                <span class="time tabular">{i === target ? "Next" : ""}</span>
              {/if}
              <button class="words" class:none={!l.text} title={!l.text ? undefined : l.time != null ? "Time this line again" : "Time this line"} disabled={!l.text} onclick={(e) => {
                  if ((e.shiftKey || e.ctrlKey || e.metaKey) && l.time != null) return choose(i, e);
                  anchor = i;
                  redo(i);
                }}>
                <span class="said">{l.text || "Singing stops"}</span>
              </button>
              {#if l.time != null}
                <span class="tools">
                  {#if !l.text}
                    <button class="step" title="Remove" aria-label="Remove" onclick={() => ((lines = lines.filter((_, j) => j !== i)), target > i && target--)}>
                      <Icon name="close" size="sm" />
                    </button>
                  {/if}
                  <button class="step" title="0.1 s earlier" aria-label={`${l.text || "Singing stops"}: 0.1 seconds earlier`} onclick={() => move(i, -STEP_S)}>
                    <Icon name="less" size="sm" />
                  </button>
                  <button class="step" title="0.1 s later" aria-label={`${l.text || "Singing stops"}: 0.1 seconds later`} onclick={() => move(i, STEP_S)}>
                    <Icon name="plus" size="sm" />
                  </button>
                </span>
              {/if}
            </li>
          {:else}
            <li class="gap" aria-hidden="true"></li>
          {/if}
        {/each}
      </ol>

      <div class="stage">
        {#if sound && player}
          <div class="deck" role="group" aria-label="Speed while timing">
            <span class="quiet">Speed while timing</span>
            {#each RATES as r (r)}
              <button class="pill" class:active={rate === r} aria-pressed={rate === r} onclick={() => (rate = r)}>{speedLabel(r)}</button>
            {/each}
          </div>
        {/if}
        {#if target >= 0 && !started}
          <ol class="steps">
            <li>The song plays. Listen for the large line marked “Next”.</li>
            <li>Press <kbd>Space</kbd> right when that line starts. The mark moves on to the line after it.</li>
            <li>Do that for every line. Pressed at the wrong moment? <kbd>Backspace</kbd> goes back a line.</li>
          </ol>
          <button class="primary wide" onclick={begin}>{total.timed ? "Go on timing" : "Play the song and start"} <kbd>Space</kbd></button>
        {:else if target >= 0}
          <p class="cue">{waiting ? "Starting the song…" : playing ? "Press Space when you hear the large line start." : "Paused."}</p>
          <button class="primary wide" disabled={waiting} onclick={space}>
            {playing || waiting ? "This line starts now" : "Play"} <kbd>Space</kbd>
          </button>
          <div class="deck">
            <button class="ghost" disabled={!total.timed} title="Plays again from just before the last line" onclick={redoLast}>Go back a line <kbd>Backspace</kbd></button>
            <button
              class="ghost"
              disabled={!playing}
              title="For a long break with no words: the last line stops being lit"
              onclick={stopSinging}>Singing stops <kbd>S</kbd></button
            >
            <span class="grow"></span>
            {#if total.timed === total.all}
              <button class="ghost" title="The song goes on, and Space times nothing" onclick={() => (target = -1)}>Just listen</button>
            {:else}
              <span class="quiet">Click any line to time it again.</span>
            {/if}
          </div>
        {:else}
          <p class="cue">Every line is timed. One off? Click it and press Space when it starts, or use − and + beside it.</p>
          <button class="ghost check" title="Optional: each line grows as it's sung" onclick={playBack}>Play it back</button>
        {/if}
      </div>
    {/if}

    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}

    {#if leaving}
      <div class="buttons" role="alert">
        <span class="grow">Leave without saving?</span>
        <button class="ghost" onclick={close}>Don't save</button>
        <button class="primary" onclick={() => (leaving = false)}>Keep editing</button>
      </div>
    {:else}
      <div class="buttons">
        {#if hasOwn}
          <button class="ghost" disabled={busy} onclick={() => save(null)}>Remove my lyrics</button>
        {/if}
        <span class="grow"></span>
        <button class="ghost" onclick={leave}>Cancel</button>
        <button class="primary" disabled={busy || loading || !dirty || !total.all} onclick={() => save(lines)}>Save</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    /* As tall as the window, so the window's own height below means that and
       not however long the lyrics are. */
    grid-template-rows: minmax(0, 1fr);
    place-items: center;
    background: var(--color-overlay);
    backdrop-filter: var(--overlay-filter);
  }
  .dialog {
    display: flex;
    flex-direction: column;
    width: min(var(--lookup-width), calc(100% - var(--space-8)));
    height: min(var(--lookup-width), calc(100% - var(--space-8)));
    padding: var(--space-6);
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
    outline: none;
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    margin-bottom: var(--space-4);
  }
  .names {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .names .quiet {
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  h2 {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .pills {
    display: flex;
    gap: var(--space-2);
  }
  .pill {
    height: var(--pill-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface);
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
  }
  .pill:hover:not(.active, :disabled) {
    background: var(--color-surface-hover);
  }
  .pill.active {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  textarea {
    flex: 1;
    width: 100%;
    padding: var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
    line-height: 1.7;
    resize: none;
  }
  .quiet {
    margin: var(--space-3) 0 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .deck {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .deck .quiet {
    margin: 0;
  }
  .grow {
    flex: 1;
  }
  .clock {
    min-width: var(--art-sm);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .auto-slot:not(:empty) {
    margin-top: var(--space-3);
  }
  .stage {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .steps {
    margin: 0;
    padding-left: var(--space-6);
    line-height: 1.7;
    color: var(--color-text-secondary);
  }
  .steps li {
    display: list-item;
    min-height: 0;
    padding: 0;
  }
  .cue {
    margin: 0;
    text-align: center;
    color: var(--color-text-secondary);
  }
  .wide {
    width: 100%;
  }
  .check {
    align-self: center;
    border: var(--border-width) solid var(--color-border-strong);
  }
  kbd {
    margin-left: var(--space-2);
    padding: 0 var(--space-2);
    border: var(--border-width) solid currentColor;
    border-radius: var(--radius-sm);
    font: inherit;
    font-size: var(--font-size-xs);
    opacity: 0.7;
  }
  .steps kbd {
    margin: 0;
  }
  .list {
    flex: 1;
    min-height: 0;
    margin: var(--space-3) 0;
    padding: var(--space-2);
    overflow-y: auto;
    list-style: none;
    border-radius: var(--radius-md);
    background: var(--color-surface);
  }
  li {
    min-height: calc(var(--control-size) + var(--space-1));
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 0 var(--space-3);
    border-radius: var(--radius-md);
  }
  li.gap {
    min-height: var(--space-4);
  }
  li.target,
  li.picked {
    background: var(--color-surface-hover);
  }
  .time {
    flex: none;
    width: var(--art-md);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  button.time {
    align-self: stretch;
    padding: 0;
    border: none;
    background: none;
    text-align: left;
    cursor: pointer;
  }
  button.time:hover {
    color: var(--color-text);
  }
  li.chosen {
    background: var(--color-surface-hover);
  }
  li.chosen .time {
    color: var(--accent, var(--color-accent-fallback));
    font-weight: var(--font-weight-bold);
  }
  .shift {
    margin-top: var(--space-3);
  }
  .shift + .list {
    margin-top: var(--space-2);
  }
  .shift .ghost {
    padding: 0 var(--space-3);
  }
  .words {
    flex: 1;
    min-width: 0;
    padding: var(--space-2) 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    text-align: left;
  }
  /* A line rests a little small and grows to full size while it's sung, as
     in the lyrics view. Full size is the most it takes, so nothing overflows. */
  .said {
    display: block;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    transform: scale(var(--lyric-rest-scale-big));
    transform-origin: left center;
    transition:
      color var(--duration-lyric) var(--ease),
      transform var(--duration-lyric) var(--ease),
      text-shadow var(--duration-lyric) var(--ease);
  }
  .words.none {
    color: var(--color-text-tertiary);
  }
  .words.none .said {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  li.target .words {
    color: var(--color-text);
  }
  li.target .said {
    font-size: var(--font-size-xl);
    transform: none;
  }
  li.sung .words {
    color: var(--accent, var(--color-accent-fallback));
  }
  li.sung .said {
    transform: none;
    text-shadow: var(--lyric-glow);
  }
  .tools {
    display: flex;
    opacity: 0;
  }
  li.picked .tools,
  li:hover .tools,
  li:focus-within .tools {
    opacity: 1;
  }
  .step,
  .round {
    display: grid;
    place-items: center;
    width: var(--control-size);
    height: var(--control-size);
    border: none;
    border-radius: 50%;
    background: transparent;
    color: var(--color-text-secondary);
  }
  .step:hover,
  .round:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .error {
    margin: var(--space-3) 0 0;
    color: var(--color-danger);
    font-size: var(--font-size-sm);
  }
  .buttons {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-top: var(--space-5);
  }
  .ghost,
  .primary {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    font-weight: var(--font-weight-bold);
  }
  button:disabled:not(.words) {
    opacity: 0.5;
  }
  .ghost {
    background: transparent;
    color: var(--color-text);
  }
  .ghost:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .primary {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
</style>
