<script lang="ts">
  // Organize files: moves and renames library files into one
  // layout. Nothing moves until the user has seen every move and pressed
  // Move; each run can be undone from History, even after a restart.
  import Said from "../components/Said.svelte";
  import { formatDateTime } from "../lib/dates";
  import { onMount } from "svelte";
  import { isTauri } from "@tauri-apps/api/core";
  import { get, post, put } from "../lib/api";
  import { useLibrary } from "../lib/library.svelte";
  import { relative, runSummary, scopeLabel, type Plan, type Run, type Scope, type Status } from "../lib/organize";
  import type { View } from "../lib/view.svelte";
  import Loading from "../components/Loading.svelte";
  import Switch from "../components/Switch.svelte";
  import ConfirmDialog from "../components/ConfirmDialog.svelte";
  import RowMenu, { divider, type MenuEntry } from "../components/RowMenu.svelte";

  let { view }: { view: View } = $props();
  const library = useLibrary();

  /** Rows drawn before "Show all". */
  const FIRST = 300;

  let status = $state<Status | null>(null);
  let error = $state<string | null>(null);
  // svelte-ignore state_referenced_locally
  let scope = $state<Scope>(view.organizeSongs?.length ? { kind: "songs", ids: [...view.organizeSongs] } : { kind: "library" });
  let pattern = $state("");
  let custom = $state(false);
  let example = $state<{ album: string; single: string } | null>(null);
  let patternError = $state<string | null>(null);
  let removeEmpty = $state(true);
  let auto = $state(false);
  let autoError = $state<string | null>(null);

  let plan = $state<Plan | null>(null);
  let previewing = $state(false);
  let left = $state<Record<number, true>>({});
  let showAll = $state(false);
  let showAllLeft = $state(false);
  let asking = $state(false);
  let running = $state(false);
  let undoing = $state<number | null>(null);
  let lastRun = $state<Run | null>(null);
  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);

  const moves = $derived(plan?.items.filter((i) => i.status === "move") ?? []);
  const stays = $derived(plan?.items.filter((i) => i.status === "left") ?? []);
  const chosen = $derived(moves.filter((i) => !left[i.track_id]).length);
  const preset = $derived(status?.presets.find((p) => p.pattern === pattern) ?? null);

  async function load() {
    try {
      status = await get<Status>("/api/organize");
      if (!pattern) {
        pattern = status.pattern;
        custom = !status.presets.some((p) => p.pattern === pattern);
        removeEmpty = status.remove_empty;
      }
      auto = status.auto_downloads;
      error = null;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
  }

  onMount(() => {
    void load();
  });

  // The pattern, checked as it's typed, with where two songs would go.
  let checkTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const p = pattern;
    if (!p) return;
    clearTimeout(checkTimer);
    checkTimer = setTimeout(async () => {
      try {
        example = await get<{ album: string; single: string }>(`/api/organize/example?pattern=${encodeURIComponent(p)}`);
        patternError = null;
        // New downloads follow the layout on screen.
        if (auto) void put("/api/organize/settings", { auto_downloads: true, pattern: p }).catch(() => {});
      } catch (e) {
        example = null;
        patternError = e instanceof Error ? e.message : String(e);
      }
    }, 250);
    return () => clearTimeout(checkTimer);
  });

  // A new scope or pattern makes the preview out of date.
  function reset() {
    plan = null;
    left = {};
    showAll = false;
    showAllLeft = false;
  }

  function setScope(s: Scope) {
    scope = s;
    reset();
  }

  function setPattern(p: string, own: boolean) {
    pattern = p;
    custom = own;
    reset();
  }

  async function pickFolder() {
    if (!isTauri()) return;
    const { open } = await import("@tauri-apps/plugin-dialog");
    const chosenDir = await open({ title: "Organize a folder", directory: true, defaultPath: status?.folders[0] });
    if (typeof chosenDir === "string" && chosenDir) setScope({ kind: "folder", path: chosenDir });
  }

  function openAt(e: MouseEvent, items: MenuEntry[]) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom, items };
  }

  const scopeItems = $derived.by((): MenuEntry[] => {
    const roots = status?.folders ?? [];
    const out: MenuEntry[] = [{ label: "Whole library", checked: scope.kind === "library", run: () => setScope({ kind: "library" }) }];
    if (view.organizeSongs?.length) {
      const ids = [...view.organizeSongs];
      out.push({ label: scopeLabel({ kind: "songs", ids }, roots), checked: scope.kind === "songs", run: () => setScope({ kind: "songs", ids }) });
    }
    if (roots.length > 1) {
      out.push(divider);
      for (const r of roots) {
        out.push({ label: r, checked: scope.kind === "folder" && scope.path === r, run: () => setScope({ kind: "folder", path: r }) });
      }
    }
    if (isTauri()) {
      out.push(divider, { label: "A folder…", run: () => void pickFolder() });
    }
    return out;
  });

  const patternItems = $derived.by((): MenuEntry[] => [
    ...(status?.presets ?? []).map((p) => ({ label: p.label, checked: !custom && pattern === p.pattern, run: () => setPattern(p.pattern, false) })),
    divider,
    { label: "Your own pattern…", checked: custom, run: () => setPattern(pattern, true) },
  ]);

  async function preview() {
    previewing = true;
    error = null;
    reset();
    try {
      plan = await post<Plan>("/api/organize/preview", { scope, pattern });
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      previewing = false;
    }
  }

  async function run() {
    asking = false;
    running = true;
    error = null;
    try {
      const only = moves.filter((i) => !left[i.track_id]).map((i) => i.track_id);
      lastRun = await post<Run>("/api/organize/run", { scope, pattern, only, remove_empty: removeEmpty });
      reset();
      library.changed();
      await load();
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      running = false;
    }
  }

  async function undo(r: Run) {
    undoing = r.id;
    error = null;
    try {
      const done = await post<Run>(`/api/organize/runs/${r.id}/undo`);
      if (lastRun?.id === done.id) lastRun = done;
      reset();
      library.changed();
      await load();
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      undoing = null;
    }
  }

  async function setAuto(on: boolean) {
    autoError = null;
    try {
      const r = await put<{ auto_downloads: boolean }>("/api/organize/settings", { auto_downloads: on, pattern });
      auto = r.auto_downloads;
    } catch (e) {
      auto = !on;
      autoError = e instanceof Error ? e.message : String(e);
    }
  }

  function setAll(on: boolean) {
    left = on ? {} : Object.fromEntries(moves.map((i) => [i.track_id, true as const]));
  }

  function counts(p: Plan): string {
    const parts = [`${p.to_move.toLocaleString()} to move`, `${p.in_place.toLocaleString()} already in place`];
    if (p.left) parts.push(`${p.left.toLocaleString()} stay where they are`);
    return parts.join(" · ");
  }

  function movedLine(r: Run): string {
    const files = `${r.moved.toLocaleString()} ${r.moved === 1 ? "file" : "files"}`;
    if (!r.folders_removed) return `Moved ${files}.`;
    return `Moved ${files} and removed ${r.folders_removed} empty ${r.folders_removed === 1 ? "folder" : "folders"}.`;
  }

</script>

<div class="scroll" data-scroll>
  <section class="organize">
    <header>
      <h1>Organize files</h1>
      <p class="lede">
        Moves and renames your music files into one layout, inside the library folder each one is in. You see every move first, nothing is ever overwritten, and each run can be undone.
      </p>
    </header>

    {#if !status && !error}
      <Loading label="Loading" />
    {:else if status}
      <div class="setup">
        <div class="field">
          <span class="label">What</span>
          <button class="pick" aria-haspopup="menu" onclick={(e) => openAt(e, scopeItems)} disabled={running || previewing}>
            <span class="current">{scopeLabel(scope, status.folders)}</span>
            <span class="chev" aria-hidden="true">⌄</span>
          </button>
        </div>
        <div class="field">
          <span class="label">Layout</span>
          <button class="pick" aria-haspopup="menu" onclick={(e) => openAt(e, patternItems)} disabled={running || previewing}>
            <span class="current">{custom ? "Your own pattern" : (preset?.label ?? pattern)}</span>
            <span class="chev" aria-hidden="true">⌄</span>
          </button>
        </div>
        {#if custom}
          <div class="field own">
            <input
              type="text"
              spellcheck="false"
              aria-label="Your own pattern"
              value={pattern}
              oninput={(e) => setPattern((e.currentTarget as HTMLInputElement).value, true)}
            />
            <p class="hint">Fields: {"{artist}"} {"{album}"} {"{year}"} {"{track}"} {"{disc}"} {"{title}"}. A / starts a folder. The file keeps its own extension.</p>
          </div>
        {/if}
        {#if patternError}
          <p class="error" role="alert"><Said text={patternError} /></p>
        {:else if example}
          <p class="example">
            <span class="detail">An album song</span> <span class="path">{example.album}</span><br />
            <span class="detail">A single</span> <span class="path">{example.single}</span>
          </p>
        {/if}
        <p class="hint">
          The artist folder uses the album artist, else the song's first artist. Songs with no album, or whose album is just the song itself, go to Singles.
        </p>
        <div class="auto">
          <Switch checked={auto} onchange={(on) => void setAuto(on)}>
            <span class="label-text">Organize new downloads automatically</span>
            <span class="detail">Songs you download from now on move into this layout a couple of minutes after they finish. Songs that need review or would clash stay where they are and are listed in History, and every move can be undone there.</span>
          </Switch>
          {#if autoError}<p class="error" role="alert"><Said text={autoError} /></p>{/if}
        </div>
        <div class="actions">
          <button class="primary" onclick={preview} disabled={previewing || running || !!patternError || !pattern}>Preview</button>
          {#if previewing}<Loading label="Working out the moves" />{/if}
        </div>
      </div>

      {#if lastRun}
        <div class="result" role="status">
          {#if lastRun.undone_at}
            <p>Undone: {lastRun.moved_back.toLocaleString()} {lastRun.moved_back === 1 ? "file" : "files"} moved back.</p>
          {:else}
            <p>{movedLine(lastRun)}</p>
            <button class="ghost" onclick={() => lastRun && undo(lastRun)} disabled={undoing !== null}>{undoing === lastRun.id ? "Undoing…" : "Undo"}</button>
          {/if}
          {#each [...lastRun.failed, ...lastRun.undo_left] as p (p.path)}
            <p class="problem"><span class="title">{p.title}</span> · {p.reason}<span class="path"> {p.path}</span></p>
          {/each}
        </div>
      {/if}

      {#if plan}
        <div class="summary">
          <p class="counts tabular">{counts(plan)}</p>
          {#if plan.to_move}
            <Switch bind:checked={removeEmpty}>Remove folders left empty</Switch>
            <div class="actions">
              <button class="primary" onclick={() => (asking = true)} disabled={running || chosen === 0}>
                {running ? "Moving…" : `Move ${chosen.toLocaleString()} ${chosen === 1 ? "file" : "files"}`}
              </button>
              {#if running}<Loading label="Moving files" />{/if}
              <button class="text-button" onclick={() => setAll(chosen !== moves.length)} disabled={running}>
                {chosen === moves.length ? "Leave all out" : "Take all"}
              </button>
            </div>
          {/if}
        </div>

        {#if moves.length}
          <div class="group">
            <h2>To move <span class="count tabular">{moves.length.toLocaleString()}</span></h2>
            <ul>
              {#each showAll ? moves : moves.slice(0, FIRST) as m (m.track_id)}
                <li class="move" class:out={left[m.track_id]}>
                  <Switch
                    checked={!left[m.track_id]}
                    title={left[m.track_id] ? "Left out" : "Moves"}
                    onchange={(on) => {
                      if (on) delete left[m.track_id];
                      else left[m.track_id] = true;
                    }}
                  />
                  <div class="names">
                    <div class="title">{m.title}{#if m.artist}<span class="artist"> · {m.artist}</span>{/if}</div>
                    <div class="path from">{relative(m.from, m.root)}</div>
                    <div class="path to"><span aria-hidden="true">→ </span>{relative(m.to ?? "", m.root)}</div>
                  </div>
                </li>
              {/each}
            </ul>
            {#if !showAll && moves.length > FIRST}
              <button class="text-button more" onclick={() => (showAll = true)}>Show all {moves.length.toLocaleString()}</button>
            {/if}
          </div>
        {/if}

        {#if stays.length}
          <div class="group">
            <h2>Stay where they are <span class="count tabular">{stays.length.toLocaleString()}</span></h2>
            <p class="lede">Murmur never guesses or overwrites, so these aren't moved.</p>
            <ul>
              {#each showAllLeft ? stays : stays.slice(0, FIRST) as s (s.track_id)}
                <li>
                  <div class="title">{s.title}{#if s.artist}<span class="artist"> · {s.artist}</span>{/if}</div>
                  <div class="reason">{s.reason}</div>
                  <div class="path">{relative(s.from, s.root)}</div>
                </li>
              {/each}
            </ul>
            {#if !showAllLeft && stays.length > FIRST}
              <button class="text-button more" onclick={() => (showAllLeft = true)}>Show all {stays.length.toLocaleString()}</button>
            {/if}
          </div>
        {/if}

        {#if !plan.to_move && !plan.left}
          <p class="lede">Every song here is already in place.</p>
        {/if}
      {/if}

      {#if status.runs.length}
        <div class="group">
          <h2>History</h2>
          <ul>
            {#each status.runs as r (r.id)}
              <li class="run">
                <div class="names">
                  <div class="title">{formatDateTime(r.started_at)} <span class="artist">· {r.scope}</span></div>
                  <div class="path">{runSummary(r)}</div>
                  {#each r.left_in_place ?? [] as p (p.path)}
                    <div class="path">{p.title} · {p.reason}</div>
                  {/each}
                </div>
                {#if !r.undone_at}
                  <button class="ghost" onclick={() => undo(r)} disabled={undoing !== null || running}>{undoing === r.id ? "Undoing…" : "Undo"}</button>
                {/if}
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    {/if}
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
  </section>
</div>

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

{#if asking}
  <ConfirmDialog
    title={`Move ${chosen.toLocaleString()} ${chosen === 1 ? "file" : "files"}?`}
    note="They're moved and renamed inside their library folders. Nothing is overwritten, and you can undo the whole run from History."
    confirm="Move"
    tone="primary"
    onAnswer={(yes) => (yes ? void run() : (asking = false))}
  />
{/if}

<style>
  /* The content area doesn't scroll itself: each screen does. */
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }
  .organize {
    padding: var(--space-6);
    max-width: var(--about-width);
  }
  h1 {
    margin: 0;
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  h2 {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .lede,
  .hint {
    margin: var(--space-1) 0 0;
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .setup {
    margin-top: var(--space-6);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .field {
    display: flex;
    align-items: center;
    gap: var(--space-4);
  }
  .field.own {
    flex-direction: column;
    align-items: stretch;
    gap: var(--space-1);
  }
  .label {
    min-width: var(--space-8);
    flex: none;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .detail {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .pick {
    max-width: 100%;
    min-width: 0;
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .pick:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .current {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chev {
    color: var(--color-text-tertiary);
  }
  input {
    height: var(--button-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
    font-size: var(--font-size-sm);
  }
  .example {
    margin: 0;
    line-height: 1.7;
  }
  .auto {
    margin-top: var(--space-3);
  }
  .auto .detail {
    display: block;
  }
  .label-text {
    display: block;
    color: var(--color-text);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    margin-top: var(--space-2);
  }
  .primary,
  .ghost {
    flex: none;
    height: var(--button-height);
    padding: 0 var(--space-5);
    border-radius: var(--radius-pill);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .primary {
    border: none;
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
  .ghost {
    border: var(--border-width) solid var(--color-border-strong);
    background: transparent;
  }
  .ghost:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .text-button {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    font-size: var(--font-size-sm);
    cursor: pointer;
  }
  .text-button:hover:not(:disabled) {
    color: var(--color-text);
  }
  .more {
    margin-top: var(--space-3);
  }
  .result,
  .summary {
    margin-top: var(--space-6);
    padding: var(--space-4) var(--space-5);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-lg);
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-3);
  }
  .result p,
  .counts {
    margin: 0;
  }
  .problem {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    overflow-wrap: anywhere;
  }
  .group {
    margin-top: var(--space-7);
  }
  .count {
    margin-left: var(--space-2);
    color: var(--color-text-tertiary);
    font-weight: var(--font-weight-regular);
  }
  ul {
    margin: var(--space-3) 0 0;
    padding: 0;
    list-style: none;
  }
  li {
    padding: var(--space-2) 0;
  }
  li.move,
  li.run {
    display: flex;
    align-items: flex-start;
    gap: var(--space-4);
  }
  li.run {
    align-items: center;
    justify-content: space-between;
  }
  li.move.out .names {
    opacity: 0.45;
  }
  .names {
    min-width: 0;
  }
  .title {
    font-weight: var(--font-weight-medium);
  }
  .artist {
    color: var(--color-text-secondary);
    font-weight: var(--font-weight-regular);
  }
  .path,
  .reason {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
    overflow-wrap: anywhere;
  }
  .path.to {
    color: var(--color-text-secondary);
  }
  .reason {
    color: var(--color-text-secondary);
  }
  .error {
    color: var(--color-warning);
    font-size: var(--font-size-sm);
  }
</style>
