<script lang="ts">
  // Settings > Backup: how often the app's data is backed up,
  // an optional second folder, "Back up now", the list of backups, and
  // restore (from the list or a file). Shown only with the backup module on.
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import RowMenu, { divider, type MenuEntry } from "./RowMenu.svelte";
  import { ApiError } from "../lib/api";
  import { restartBackend } from "../lib/backend";
  import * as b from "../lib/backup";

  let data = $state<b.BackupOverview | null>(null);
  let error = $state<string | null>(null);
  let note = $state("");
  let working = $state(false);
  let notice = $state<string | null>(null);
  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  let confirmRestore = $state<{ info: b.BackupInfo; which: { name: string } | { path: string } } | null>(null);
  let confirmDelete = $state<b.BackupInfo | null>(null);
  let replaceAsk = $state<{ path: string; resolve: (yes: boolean) => void } | null>(null);
  let restartNeeded = $state(false);

  const say = (e: unknown) => (error = e instanceof ApiError ? e.message : e instanceof Error ? e.message : String(e));

  async function load() {
    try {
      data = await b.overview();
      restartNeeded = data.restore_pending;
      error = null;
    } catch (e) {
      say(e);
    }
  }

  async function save(next: Partial<b.BackupSettings>) {
    if (!data) return;
    try {
      data.settings = await b.saveSettings({ ...data.settings, ...next });
      error = null;
    } catch (e) {
      say(e);
    }
  }

  async function now() {
    working = true;
    notice = null;
    try {
      const made = await b.backUpNow(note);
      note = "";
      notice = `Backed up: ${b.contents(made.counts)}.`;
      await load();
    } catch (e) {
      say(e);
      await load();
    } finally {
      working = false;
    }
  }

  async function chooseCopyFolder() {
    const dir = await b.pickFolder("Also copy backups to");
    if (dir) await save({ copy_to: dir });
  }

  async function askRestore(which: { name: string } | { path: string }) {
    try {
      const info = await b.check(which);
      confirmRestore = { info, which };
      error = null;
    } catch (e) {
      say(e);
    }
  }

  async function restoreFromFile() {
    const path = await b.pickFile();
    if (path) await askRestore({ path });
  }

  async function answerRestore(yes: boolean) {
    const r = confirmRestore;
    confirmRestore = null;
    if (!yes || !r) return;
    working = true;
    notice = "Restoring…";
    try {
      await b.stageRestore(r.which);
      if (await restartBackend()) {
        // Everything on screen came from the old data: start fresh.
        location.reload();
        return;
      }
      restartNeeded = true;
      notice = null;
    } catch (e) {
      notice = null;
      say(e);
    } finally {
      working = false;
    }
  }

  async function answerDelete(yes: boolean) {
    const d = confirmDelete;
    confirmDelete = null;
    if (!yes || !d) return;
    try {
      await b.remove(d.name);
      await load();
    } catch (e) {
      say(e);
    }
  }

  async function copy(info: b.BackupInfo) {
    try {
      const path = await b.saveCopy(info, (p) => new Promise<boolean>((resolve) => (replaceAsk = { path: p, resolve })));
      if (path) notice = `Saved a copy at ${path}.`;
    } catch (e) {
      say(e);
    }
  }

  function open(e: MouseEvent, items: MenuEntry[]) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom, items };
  }

  const FREQ: { value: b.Frequency; label: string }[] = [
    { value: "daily", label: "Every day" },
    { value: "weekly", label: "Every week" },
    { value: "off", label: "Off" },
  ];
  const KEEP = [5, 10, 20, 50];

  function rowMenu(e: MouseEvent, info: b.BackupInfo) {
    open(e, [
      { label: "Restore…", icon: "undo", run: () => void askRestore({ name: info.name }) },
      { label: "Save a copy…", icon: "export", run: () => void copy(info) },
      divider,
      { label: "Delete", icon: "trash", run: () => (confirmDelete = info) },
    ]);
  }

  onMount(load);
</script>

<section aria-labelledby="backup-heading">
  <h2 id="backup-heading">Backup</h2>
  <p class="hint">
    Saves your playlists, ratings, plays, settings, links and lyrics, but not your music files. It includes your Last.fm
    and ListenBrainz sign-ins, so keep copies private.
  </p>
  {#if data}
    {@const s = data.settings}
    <div class="row">
      <span class="label">Back up automatically</span>
      <button class="pick" aria-haspopup="menu" onclick={(e) => open(e, FREQ.map((f) => ({ label: f.label, checked: s.frequency === f.value, run: () => void save({ frequency: f.value }) })))}>
        <span>{FREQ.find((f) => f.value === s.frequency)?.label}</span><span class="chev" aria-hidden="true">⌄</span>
      </button>
      {#if s.frequency !== "off"}
        <span class="detail">keeping the last</span>
        <button class="pick" aria-haspopup="menu" aria-label={`Keep the last ${s.keep}`} onclick={(e) => open(e, KEEP.map((k) => ({ label: `${k} backups`, checked: s.keep === k, run: () => void save({ keep: k }) })))}>
          <span>{s.keep}</span><span class="chev" aria-hidden="true">⌄</span>
        </button>
      {/if}
    </div>
    <div class="row">
      <span class="label">Also copy to</span>
      {#if s.copy_to}
        <span class="path" title={s.copy_to}>{s.copy_to}</span>
        <button class="text-button" onclick={chooseCopyFolder}>Change</button>
        <button class="text-button" onclick={() => void save({ copy_to: null })}>Stop</button>
      {:else}
        <button class="text-button" onclick={chooseCopyFolder}>Choose a folder…</button>
        <span class="detail">another drive or a synced folder</span>
      {/if}
    </div>

    <div class="row now">
      <input type="text" placeholder="Note (optional)" maxlength="200" bind:value={note} aria-label="Note for this backup" onkeydown={(e) => e.key === "Enter" && !working && void now()} />
      <button class="primary" disabled={working} onclick={now}>Back up now</button>
      <button class="ghost" disabled={working} onclick={restoreFromFile}>Restore from file…</button>
    </div>
    {#if working}<Loading label="Working" />{/if}
    {#if notice}<p class="hint" role="status">{notice}</p>{/if}
    {#if restartNeeded}
      <p class="hint warn" role="alert">The restore is ready. Close and reopen Murmur to finish it.</p>
    {/if}
    {#if data.problem}<p class="error" role="alert"><Said text={data.problem} /></p>{/if}

    {#if data.backups.length}
      <ul class="list" aria-label="Backups">
        {#each data.backups as info (info.name)}
          <li>
            <div class="what">
              <span class="label">{b.when(info.created_at)} <span class="kind">· {b.KIND_LABEL[info.kind]}</span></span>
              {#if info.note}<span class="detail note">{info.note}</span>{/if}
              <span class="detail">{b.contents(info.counts)} · {b.size(info.size)}</span>
            </div>
            <button class="more" aria-label={`More for the backup from ${b.when(info.created_at)}`} aria-haspopup="menu" onclick={(e) => rowMenu(e, info)}><Icon name="more" size="sm" /></button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="hint">No backups yet. The first automatic one is made a minute after Murmur starts.</p>
    {/if}
  {:else if !error}
    <Loading label="Loading backups" />
  {/if}
  {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
</section>

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}
{#if confirmRestore}
  {@const r = confirmRestore.info}
  <ConfirmDialog
    title="Restore this backup?"
    note={`Your playlists, ratings, plays and settings go back to how they were on ${b.when(r.created_at)} (${b.contents(r.counts)}). What's here now is backed up first, so this can be undone by restoring that. Murmur restarts to finish.`}
    confirm="Restore"
    tone="primary"
    onAnswer={answerRestore}
  />
{/if}
{#if confirmDelete}
  <ConfirmDialog
    title="Delete this backup?"
    note={`The backup from ${b.when(confirmDelete.created_at)} is deleted for good.`}
    confirm="Delete"
    onAnswer={answerDelete}
  />
{/if}
{#if replaceAsk}
  <ConfirmDialog
    title="Replace this file?"
    note={`${replaceAsk.path} already exists and Murmur didn't make it. A copy of it is kept in Murmur's backups folder.`}
    confirm="Replace"
    onAnswer={(yes) => {
      replaceAsk?.resolve(yes);
      replaceAsk = null;
    }}
  />
{/if}

<style>
  .row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-3);
    margin-bottom: var(--space-4);
  }
  /* In a row the words sit beside the controls. */
  .row > span.label,
  .row > span.detail {
    display: inline;
  }
  .path {
    min-width: 0;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .list li {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-md);
  }
  .list li:hover,
  .more:hover {
    background: var(--color-surface-hover);
  }
  .what {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .kind {
    font-weight: var(--font-weight-regular);
    color: var(--color-text-secondary);
  }
  .note {
    color: var(--color-text);
  }
  .more {
    display: grid;
    place-items: center;
    width: var(--control-size);
    height: var(--control-size);
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
  }
</style>
