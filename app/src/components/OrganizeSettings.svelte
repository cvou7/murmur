<script lang="ts">
  // Organizing, in Settings > Library: moves and renames library files into one
  // layout. Nothing moves until the user has seen every move and pressed
  // Move; each run can be undone from History, even after a restart.
  import Said from "./Said.svelte";
  import { formatDateTime } from "../lib/dates";
  import { onMount, tick, untrack } from "svelte";
  import { isTauri } from "@tauri-apps/api/core";
  import { get, post, put } from "../lib/api";
  import { useLibrary } from "../lib/library.svelte";
  import { relative, runSummary, scopeLabel, type Plan, type Run, type Scope, type Status } from "../lib/organize";
  import type { View } from "../lib/view.svelte";
  import Loading from "./Loading.svelte";
  import Switch from "./Switch.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import RowMenu, { divider, type MenuEntry } from "./RowMenu.svelte";

  let { view }: { view: View } = $props();
  const library = useLibrary();

  /** Rows drawn before "Show all": the rest of Settings stays within reach. */
  const FIRST = 8;
  /** Time for the parts above to fill in before scrolling to this one. */
  const SETTLE_MS = 150;

  let status = $state<Status | null>(null);
  let error = $state<string | null>(null);
  let scope = $state<Scope>({ kind: "library" });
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
      auto = status.auto;
      error = null;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
  }

  let section = $state<HTMLElement>();
  let showHistory = $state(false);

  let loaded: Promise<void> = Promise.resolve();
  onMount(() => {
    loaded = load();
  });

  // Asked for from a song's menu or the command palette: start over with those
  // songs (or the whole library), and bring this part into view.
  $effect(() => {
    if (!view.showOrganize) return;
    untrack(() => {
      view.showOrganize = false;
      const ids = view.organizeSongs;
      setScope(ids?.length ? { kind: "songs", ids: [...ids] } : { kind: "library" });
      // Once this part has its height: before that there's nothing to scroll to.
      void loaded.then(tick).then(() => setTimeout(() => section?.scrollIntoView?.({ block: "start" }), SETTLE_MS));
    });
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
        // Songs that move on their own follow the layout on screen.
        if (auto) void put("/api/organize/settings", { auto: true, pattern: p }).catch(() => {});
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
      const r = await put<{ auto: boolean }>("/api/organize/settings", { auto: on, pattern });
      auto = r.auto;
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

<section aria-labelledby="organize-heading" bind:this={section}>
  <h3 id="organize-heading">Organizing</h3>
  <p class="hint">Moves and renames your music files into one layout, inside the library folder each one is in. You see every move first, nothing is ever overwritten, and each run can be undone.</p>
    {#if !status && !error}
      <Loading label="Loading" />
    {:else if status}
      <div class="toggle-row">
        <Switch checked={auto} onchange={(on) => void setAuto(on)}>
          <span class="label">Organize files automatically</span>
          <span class="detail">New downloads move into the layout below a couple of minutes after they finish. When you change a song's artist, album or title, its file moves to match. Songs that need review or would clash stay where they are and are listed in History, and every move can be undone there.</span>
        </Switch>
        {#if autoError}<p class="error" role="alert"><Said text={autoError} /></p>{/if}
      </div>
      <div class="setup" data-words="move rename folders">
        <div class="field">
          <span class="name">What</span>
          <button class="pick" aria-haspopup="menu" onclick={(e) => openAt(e, scopeItems)} disabled={running || previewing}>
            <span class="current">{scopeLabel(scope, status.folders)}</span>
            <span class="chev" aria-hidden="true">⌄</span>
          </button>
        </div>
        <div class="field">
          <span class="name">Layout</span>
          <button class="pick" aria-haspopup="menu" onclick={(e) => openAt(e, patternItems)} disabled={running || previewing}>
            <span class="current">{custom ? "Your own pattern" : (preset?.label ?? pattern)}</span>
            <span class="chev" aria-hidden="true">⌄</span>
          </button>
        </div>
        {#if custom}
          <div class="own">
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
            <span class="detail">An album song <span class="path">{example.album}</span></span>
            <span class="detail">A single <span class="path">{example.single}</span></span>
          </p>
        {/if}
        <p class="hint">
          The artist folder follows the artist you see in Murmur. An album by several artists stays together under its album artist. Songs with no album, or whose album is just the song itself, go to Singles.
        </p>
        <div class="actions">
          <button class="ghost" onclick={preview} disabled={previewing || running || !!patternError || !pattern}>Organize now</button>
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
            <h4>To move <span class="count tabular">{moves.length.toLocaleString()}</span></h4>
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
            <h4>Stay where they are <span class="count tabular">{stays.length.toLocaleString()}</span></h4>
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
          <button class="text-button" aria-expanded={showHistory} onclick={() => (showHistory = !showHistory)}>{showHistory ? "Hide history" : "History"}</button>
          {#if showHistory}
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
          {/if}
        </div>
      {/if}
    {/if}
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
</section>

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
  /* The page's look is settings.css; this is what only organizing has. */
  .setup {
    margin-top: var(--space-4);
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-3);
  }
  .field {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    max-width: 100%;
  }
  .own {
    align-self: stretch;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .name {
    min-width: var(--space-8);
    flex: none;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .setup .hint,
  .example {
    margin: 0;
  }
  h4 {
    margin: 0;
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-bold);
  }
  .more {
    margin-top: var(--space-3);
  }
  .result,
  .summary {
    margin-top: var(--space-5);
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
    margin-top: var(--space-6);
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
</style>
