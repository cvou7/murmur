<script lang="ts">
  import Said from "../components/Said.svelte";
  import { formatDateTime } from "../lib/dates";
  import Switch from "../components/Switch.svelte";
  // Settings of the modules that are on, in four groups: playback,
  // library, sharing and backup.
  import { onMount } from "svelte";
  import { get, post, put } from "../lib/api";
  import { isTauri } from "@tauri-apps/api/core";
  import { useLibrary } from "../lib/library.svelte";
  import type { OnAdd, OutputDevices } from "../lib/types";
  import { usePlayer } from "../lib/player.svelte";
  import { ApiError } from "../lib/api";
  import Loading from "../components/Loading.svelte";
  import ScrobbleSettings from "../components/ScrobbleSettings.svelte";
  import PrivacySettings from "../components/PrivacySettings.svelte";
  import LyricsSettings from "../components/LyricsSettings.svelte";
  import SongCreditsSettings from "../components/SongCreditsSettings.svelte";
  import DiscordSettings from "../components/DiscordSettings.svelte";
  import ReactSettings from "../components/ReactSettings.svelte";
  import SoundSettings from "../components/SoundSettings.svelte";
  import BackupSettings from "../components/BackupSettings.svelte";
  import { startTour } from "../lib/tour.svelte";
  import AboutSettings from "../components/AboutSettings.svelte";
  import RowMenu, { divider, type MenuEntry } from "../components/RowMenu.svelte";
  import type { View } from "../lib/view.svelte";
  import "./settings.css";

  let {
    view,
    playbackOn = false,
    searchOn = false,
    libraryOn = false,
    organizeOn = false,
    musicbeeOn = false,
    lastfmOn = false,
    listenbrainzOn = false,
    lyricsOn = false,
    songCreditsOn = false,
    discordOn = false,
    reactOn = false,
    backupOn = false,
    duplicatesOn = false,
  }: { view: View; playbackOn?: boolean; searchOn?: boolean; libraryOn?: boolean; organizeOn?: boolean; musicbeeOn?: boolean; lastfmOn?: boolean; listenbrainzOn?: boolean; lyricsOn?: boolean; songCreditsOn?: boolean; discordOn?: boolean; reactOn?: boolean; backupOn?: boolean; duplicatesOn?: boolean } = $props();
  const library = useLibrary();

  interface ScanReport {
    found: number;
    added: number;
    changed?: number;
    moved?: number;
    missing?: number;
    unreadable: number;
    missing_folders: string[];
    finished_at: string;
  }
  interface LibraryStatus {
    folders: string[];
    scanning: boolean;
    last_scan: ScanReport | null;
  }
  let folders = $state<LibraryStatus | null>(null);
  let folderError = $state<string | null>(null);
  let timer: ReturnType<typeof setTimeout> | null = null;

  /** Whether similar songs play on; null until the backend has said. */
  let autoplay = $state<boolean | null>(null);
  let autoplayError = $state<string | null>(null);

  async function loadAutoplay() {
    if (!playbackOn || !searchOn) return;
    try {
      autoplay = (await get<{ on: boolean }>("/api/playback/autoplay")).on;
    } catch {
      /* the switch stays hidden */
    }
  }

  async function setAutoplay(on: boolean) {
    autoplay = on;
    try {
      await post("/api/playback/autoplay", { on });
      autoplayError = null;
    } catch (e) {
      autoplay = !on;
      autoplayError = e instanceof Error ? e.message : String(e);
    }
  }

  async function loadFolders() {
    if (!libraryOn) return;
    try {
      const before = folders?.scanning;
      folders = await get<LibraryStatus>("/api/library");
      folderError = null;
      if (before && !folders.scanning) library.changed();
      if (folders.scanning) timer = setTimeout(loadFolders, 1000);
    } catch (e) {
      folderError = e instanceof Error ? e.message : String(e);
    }
  }

  async function rescan() {
    try {
      const r = await post<{ status: LibraryStatus }>("/api/library/scan");
      folders = r.status;
      if (timer) clearTimeout(timer);
      timer = setTimeout(loadFolders, 500);
    } catch (e) {
      folderError = e instanceof Error ? e.message : String(e);
    }
  }

  // Library folders: added and taken off here, read-only either way.
  let newFolder = $state("");
  let savingFolders = $state(false);

  async function saveFolders(list: string[], hideRemoved = false) {
    savingFolders = true;
    try {
      folders = await put<LibraryStatus>("/api/library/folders", { folders: list, hide_removed: hideRemoved });
      if (hideRemoved) library.changed();
      folderError = null;
      newFolder = "";
      if (timer) clearTimeout(timer);
      timer = setTimeout(loadFolders, 500);
    } catch (e) {
      folderError = e instanceof Error ? e.message : String(e);
    } finally {
      savingFolders = false;
    }
  }

  // Taking a folder off the list asks first, and offers to hide its songs
  // . The files stay where they are either way.
  let removing = $state<{ folder: string; songs: number | null; hide: boolean } | null>(null);
  async function askRemove(f: string) {
    removing = { folder: f, songs: null, hide: false };
    try {
      const r = await get<{ songs: number }>(`/api/library/folders/songs?path=${encodeURIComponent(f)}`);
      if (removing?.folder === f) removing.songs = r.songs;
    } catch {
      /* the count is only shown when known */
    }
  }
  async function confirmRemove() {
    if (!folders || !removing) return;
    const { folder, hide } = removing;
    removing = null;
    await saveFolders(
      folders.folders.filter((x) => x !== folder),
      hide,
    );
  }

  async function addFolder() {
    if (!folders) return;
    let path = newFolder.trim();
    if (!path && isTauri()) {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const chosen = await open({ title: "Add a library folder", directory: true });
      if (typeof chosen !== "string") return;
      path = chosen;
    }
    if (path) await saveFolders([...folders.folders, path]);
  }

  // Output device: the devices mpv sees now, read again when
  // the window comes back into focus (one may have been plugged in).
  const player = usePlayer();
  let devices = $state<OutputDevices | null>(null);
  let deviceError = $state<string | null>(null);
  let switching = $state<string | null | undefined>(undefined);

  async function loadDevices() {
    if (!player || !playbackOn) return;
    try {
      devices = await player.devices();
      deviceError = null;
    } catch (e) {
      deviceError = e instanceof ApiError ? e.message : String(e);
    }
  }

  async function chooseDevice(name: string | null) {
    if (!player || !devices || switching !== undefined) return;
    switching = name;
    try {
      await player.setDevice(name);
      devices = { ...devices, chosen: name, missing: false };
      deviceError = null;
    } catch (e) {
      deviceError = e instanceof ApiError ? e.message : String(e);
      await loadDevices();
    } finally {
      switching = undefined;
    }
  }

  // The devices open in Murmur's own menu, with a check by the chosen one.
  let deviceMenu = $state<{ x: number; y: number } | null>(null);
  const deviceItems = $derived.by((): MenuEntry[] => {
    if (!devices) return [];
    const d = devices;
    return [
      { label: "System default", checked: d.chosen == null || d.missing, run: () => void chooseDevice(null) },
      divider,
      ...d.devices.map((x) => ({ label: x.description, checked: d.chosen === x.name, run: () => void chooseDevice(x.name) })),
    ];
  });
  function openDevices(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    deviceMenu = { x: r.left, y: r.bottom };
  }

  onMount(() => {
    void loadAutoplay();
    loadFolders();
    loadDevices();
    return () => {
      if (timer) clearTimeout(timer);
    };
  });

  const ON_ADD: { value: OnAdd; label: string; detail: string }[] = [
    { value: "ask", label: "Ask every time", detail: "Murmur asks before downloading a song you add." },
    { value: "always", label: "Always download", detail: "Songs you add are saved to your library folder." },
    { value: "never", label: "Never download", detail: "Songs you add stream until you download them." },
  ];
  const onAdd = $derived(ON_ADD.find((o) => o.value === library.settings.on_add) ?? ON_ADD[0]);
  let onAddMenu = $state<{ x: number; y: number } | null>(null);
  const onAddItems = $derived<MenuEntry[]>(
    ON_ADD.map((o) => ({ label: o.label, checked: o.value === onAdd.value, run: () => void library.setOnAdd(o.value) })),
  );
  function openOnAdd(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    onAddMenu = { x: r.left, y: r.bottom };
  }

  const playbackGroup = $derived(playbackOn || lyricsOn || songCreditsOn || reactOn);
  const libraryGroup = $derived(libraryOn || duplicatesOn || musicbeeOn || library.downloadsOn);
  const sharingGroup = $derived(lastfmOn || listenbrainzOn || discordOn);

  // Jump links: the groups on this page, in order.
  const groups = $derived(
    [
      { id: "settings-playback", label: "Playback", on: playbackGroup },
      { id: "settings-library", label: "Library", on: libraryGroup },
      { id: "settings-sharing", label: "Sharing", on: sharingGroup },
      { id: "settings-appearance", label: "Appearance", on: true },
      { id: "settings-backup", label: "Backup", on: backupOn },
    ].filter((g) => g.on),
  );
  const jump = (id: string) => document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" });

  const TABS = [
    { all: true, label: "All views" },
    { all: false, label: "Main views" },
  ] as const;
  const tabsName = $derived(TABS.find((t) => t.all === view.allTabs)?.label ?? "All views");
  let tabsMenu = $state<{ x: number; y: number } | null>(null);
  const tabsItems = $derived<MenuEntry[]>(
    TABS.map((t) => ({ label: t.label, checked: t.all === view.allTabs, run: () => view.setAllTabs(t.all) })),
  );
  function openTabs(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    tabsMenu = { x: r.left, y: r.bottom };
  }

  const CORNERS = [
    { value: "sharp", label: "Sharp" },
    { value: "rounded", label: "Rounded" },
    { value: "rounder", label: "Rounder" },
  ] as const;
  const cornersName = $derived(CORNERS.find((c) => c.value === view.corners)?.label ?? "Rounded");
  let cornersMenu = $state<{ x: number; y: number } | null>(null);
  const cornersItems = $derived<MenuEntry[]>(
    CORNERS.map((c) => ({ label: c.label, checked: c.value === view.corners, run: () => view.setCorners(c.value) })),
  );
  function openCorners(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    cornersMenu = { x: r.left, y: r.bottom };
  }
</script>

<div data-scroll class="screen settings">
  <h1>Settings</h1>
  <nav class="jump" aria-label="Settings groups">
    {#each groups as g (g.id)}
      <button onclick={() => jump(g.id)}>{g.label}</button>
    {/each}
  </nav>

  {#if playbackGroup}
    <div class="group" id="settings-playback">
      <h2>Playback</h2>
  {#if playbackOn}
    <section aria-labelledby="player-heading">
      <h3 id="player-heading">Player</h3>
      <div class="toggle-row">
        <Switch checked={view.wideWaveform} onchange={(on) => view.setWideWaveform(on)}>
          <span class="label">Full-width waveform</span>
          <span class="detail">A detailed waveform above the player bar. Click or drag it to seek.</span>
        </Switch>
      </div>
      {#if searchOn && autoplay != null}
        <div class="toggle-row">
          <Switch checked={autoplay} onchange={(on) => void setAutoplay(on)}>
            <span class="label">Autoplay</span>
            <span class="detail">When your songs run out, similar ones keep playing from YouTube Music and SoundCloud. Nothing is added to your library or downloaded.</span>
          </Switch>
        </div>
        {#if autoplayError}<p class="error" role="alert"><Said text={autoplayError} /></p>{/if}
      {/if}
      <!-- Set only with the discovery module on. -->
      {#if library.startMix}
        <div class="toggle-row">
          <Switch checked={!view.recommendedOff} onchange={(on) => view.setRecommended(on)}>
            <span class="label">Recommended songs</span>
            <span class="detail">Songs that go with a playlist, suggested under it.</span>
          </Switch>
        </div>
      {/if}
      {#if searchOn}
        <div class="toggle-row">
          <Switch checked={view.waveComments} onchange={(on) => view.setWaveComments(on)}>
            <span class="label">SoundCloud comments on the waveform</span>
            <span class="detail">Timed comments show along the full-width waveform. Point at one to read it, click it to play from there.</span>
          </Switch>
        </div>
      {/if}
      <div class="toggle-row">
        <Switch checked={view.bassStrip} onchange={(on) => view.setBassStrip(on)}>
          <span class="label">Bass visualizer</span>
          <span class="detail">A line in the cover's colour that vibrates with the song's bass, in its own strip. It stays still if your system asks for less motion.</span>
        </Switch>
      </div>
      {#if player}
        <div class="setting">
          <span class="label">Output device</span>
          <span class="detail">Where Murmur plays. System default follows your computer's sound output.</span>
          {#if devices}
            {@const current = devices.missing ? "System default" : (devices.devices.find((d) => d.name === devices?.chosen)?.description ?? "System default")}
            <button
              id="device-select"
              class="pick"
              aria-haspopup="menu"
              aria-label={`Output device: ${current}`}
              disabled={switching !== undefined}
              onclick={openDevices}
            >
              <span class="current">{current}</span>
              <span class="chev" aria-hidden="true">⌄</span>
            </button>
            {#if devices.missing}
              <p class="hint warn">Your chosen device isn't connected, so the system default is playing. Murmur switches back when it returns.</p>
            {/if}
          {:else if !deviceError}
            <Loading label="Loading output devices" />
          {/if}
          {#if deviceError}<p class="error" role="alert"><Said text={deviceError} /></p>{/if}
        </div>
      {/if}
    </section>
  {/if}
      <SoundSettings {view} />
      {#if reactOn}
        <ReactSettings others={!view.bassOnly} onOthers={(on) => view.setBassOnly(!on)} />
      {/if}
      {#if lyricsOn}
        <LyricsSettings />
      {/if}
      {#if songCreditsOn}
        <SongCreditsSettings />
      {/if}
    </div>
  {/if}

  {#if libraryGroup}
    <div class="group" id="settings-library">
      <h2>Library</h2>
  {#if libraryOn}
    <section aria-labelledby="library-heading">
      <h3 id="library-heading">Library folders</h3>
      <p class="hint">Music in these folders shows up in Songs, and changes are picked up while Murmur runs. Murmur only changes files it downloaded, or when you ask it to{#if organizeOn}, as with Organize files{/if}. Removing a folder here deletes nothing.</p>
      {#if folders}
        <ul class="entries folders">
          {#each folders.folders as f (f)}
            <li class:missing={folders.last_scan?.missing_folders.includes(f)}>
              <span>{f}{#if folders.last_scan?.missing_folders.includes(f)} · can't be read{/if}</span>
              <button
                class="text-button"
                disabled={savingFolders}
                aria-label={`Remove ${f}`}
                onclick={() => void askRemove(f)}>Remove</button
              >
            </li>
            {#if removing && removing.folder === f}
              <li class="remove-ask">
                <span class="detail">Remove this folder? Its files stay where they are.</span>
                <Switch bind:checked={removing.hide}>
                  Also hide its {removing.songs == null ? "" : `${removing.songs.toLocaleString()} `}{removing.songs === 1 ? "song" : "songs"} from Songs, search and artist pages
                </Switch>
                <span class="detail">Hidden songs keep their ratings, plays and playlists, and come back if you add the folder again.</span>
                <div class="actions">
                  <button class="ghost" onclick={() => (removing = null)}>Cancel</button>
                  <button class="ghost" disabled={savingFolders} onclick={confirmRemove}>Remove</button>
                </div>
              </li>
            {/if}
          {/each}
        </ul>
        <div class="add-folder">
          <input type="text" bind:value={newFolder} placeholder={isTauri() ? "Type a path, or press Add folder to pick one" : "Folder path"} spellcheck="false" onkeydown={(e) => e.key === "Enter" && addFolder()} />
          <button class="ghost" disabled={savingFolders} onclick={addFolder}>Add folder</button>
        </div>
        <div class="actions">
          <button class="ghost" onclick={rescan} disabled={folders.scanning}>{folders.scanning ? "Scanning…" : "Rescan"}</button>
          {#if folders.last_scan && !folders.scanning}
            {@const r = folders.last_scan}
            <span class="detail tabular">
              {r.found.toLocaleString()} {r.found === 1 ? "song" : "songs"} in the folders{#if r.added}, {r.added.toLocaleString()} new{/if}{#if r.changed}, {r.changed.toLocaleString()} changed{/if}{#if r.moved}, {r.moved.toLocaleString()} moved{/if}{#if r.missing}, {r.missing.toLocaleString()} missing{/if}{#if r.unreadable}, {r.unreadable.toLocaleString()} without readable tags{/if} · last scan {formatDateTime(r.finished_at)}
            </span>
          {/if}
        </div>
        <div class="actions">
          <button class="ghost" onclick={() => view.go("check")}>Missing files…</button>
          {#if duplicatesOn}
            <button class="ghost" onclick={() => view.openResolve("copies")}>Find duplicates…</button>
          {/if}
          {#if organizeOn}
            <button class="ghost" onclick={() => view.openOrganize(null)}>Organize files…</button>
          {/if}
        </div>
      {/if}
      {#if folderError}<p class="error" role="alert"><Said text={folderError} /></p>{/if}
    </section>
  {/if}

  {#if duplicatesOn && !libraryOn}
    <section aria-labelledby="duplicates-heading">
      <h3 id="duplicates-heading">Duplicates</h3>
      <p class="hint">Find songs that are in your library more than once.</p>
      <div class="actions">
        <button class="ghost" onclick={() => view.openResolve("copies")}>Find duplicates…</button>
      </div>
    </section>
  {/if}

  {#if library.downloadsOn}
    <section aria-labelledby="downloads-heading">
      <h3 id="downloads-heading">Downloads</h3>
      <div class="setting">
        <span class="label">When you add a song to your library</span>
        <span class="detail">{onAdd.detail}</span>
        <button class="pick" aria-haspopup="menu" aria-label={`When you add a song: ${onAdd.label}`} onclick={openOnAdd}>
          <span>{onAdd.label}</span>
          <span class="chev" aria-hidden="true">⌄</span>
        </button>
      </div>
    </section>
  {/if}

  {#if musicbeeOn}
    <section aria-labelledby="import-heading">
      <h3 id="import-heading">Import</h3>
      <p class="hint">Bring in ratings, play counts, dates added and playlists from another player. You see everything before it's saved.</p>
      <div class="actions">
        <button class="ghost" onclick={() => view.go("import")}>Import…</button>
      </div>
    </section>
  {/if}

    </div>
  {/if}

  {#if sharingGroup}
    <div class="group" id="settings-sharing">
      <h2>Sharing</h2>
      {#if listenbrainzOn}
        <ScrobbleSettings {view} service="listenbrainz" importOn={true} />
      {/if}
      {#if lastfmOn}
        <ScrobbleSettings {view} service="lastfm" importOn={true} />
      {/if}
      {#if lastfmOn || listenbrainzOn}
        <PrivacySettings scope="scrobble" />
      {/if}
      {#if discordOn}
        <DiscordSettings />
        <PrivacySettings scope="discord" />
      {/if}
    </div>
  {/if}

  <div class="group" id="settings-appearance">
    <h2>Appearance</h2>
    <section aria-labelledby="corners-heading">
      <div class="setting">
        <span class="label" id="corners-heading">Corners</span>
        <span class="detail">How rounded covers, rows, panels and buttons are.</span>
        <button class="pick" aria-haspopup="menu" aria-label={`Corners: ${cornersName}`} onclick={openCorners}>
          <span class="current">{cornersName}</span>
          <span class="chev" aria-hidden="true">⌄</span>
        </button>
      </div>
    </section>
    <section aria-labelledby="tabs-heading">
      <div class="setting">
        <span class="label" id="tabs-heading">Top bar</span>
        <span class="detail">Which views have their own button at the top. The others are in the ⋯ menu, and a narrow window always keeps it.</span>
        <button class="pick" aria-haspopup="menu" aria-label={`Top bar: ${tabsName}`} onclick={openTabs}>
          <span class="current">{tabsName}</span>
          <span class="chev" aria-hidden="true">⌄</span>
        </button>
      </div>
    </section>
  </div>

  {#if backupOn}
    <div class="group" id="settings-backup">
      <BackupSettings />
    </div>
  {/if}

  <div class="group">
    <section aria-labelledby="tour-heading">
      <h3 id="tour-heading">Tour</h3>
      <p class="hint">A short walk through the main parts of Murmur.</p>
      <div class="actions">
        <button class="ghost" onclick={startTour}>Show the tour</button>
      </div>
    </section>
  </div>

  <AboutSettings />
</div>

{#if tabsMenu}
  <RowMenu x={tabsMenu.x} y={tabsMenu.y} items={tabsItems} onClose={() => (tabsMenu = null)} />
{/if}
{#if cornersMenu}
  <RowMenu x={cornersMenu.x} y={cornersMenu.y} items={cornersItems} onClose={() => (cornersMenu = null)} />
{/if}
{#if deviceMenu}
  <RowMenu x={deviceMenu.x} y={deviceMenu.y} items={deviceItems} onClose={() => (deviceMenu = null)} />
{/if}
{#if onAddMenu}
  <RowMenu x={onAddMenu.x} y={onAddMenu.y} items={onAddItems} onClose={() => (onAddMenu = null)} />
{/if}

<svelte:window onfocus={loadDevices} />

<style>
  .screen {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-6);
  }
  h1 {
    margin: 0 0 var(--space-6);
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  .jump {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: calc(-1 * var(--space-3)) 0 var(--space-6);
  }
  .jump button {
    height: var(--pill-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
    color: var(--color-text);
  }
  .jump button:hover {
    background: var(--color-surface-hover);
  }
  .folders.entries li.remove-ask {
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-lg);
  }
  .add-folder {
    display: flex;
    gap: var(--space-2);
    margin-bottom: var(--space-4);
  }
  .folders li.missing {
    color: var(--color-warning);
  }
</style>
