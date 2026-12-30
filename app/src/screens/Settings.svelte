<script lang="ts">
  import Said from "../components/Said.svelte";
  import { formatDateTime } from "../lib/dates";
  import Switch from "../components/Switch.svelte";
  // Settings of the modules that are on: a list of sections on the left, one
  // shown at a time, and a search that reads across all of them.
  import { onMount, untrack } from "svelte";
  import { searchSettings } from "../lib/settingssearch";
  import { get, post, put } from "../lib/api";
  import { isTauri } from "@tauri-apps/api/core";
  import { useLibrary } from "../lib/library.svelte";
  import { useSound } from "../lib/sound.svelte";
  import type { OnAdd, OutputDevices } from "../lib/types";
  import { usePlayer } from "../lib/player.svelte";
  import { ApiError } from "../lib/api";
  import Loading from "../components/Loading.svelte";
  import ScrobbleSettings from "../components/ScrobbleSettings.svelte";
  import PrivacySettings from "../components/PrivacySettings.svelte";
  import LyricsSettings from "../components/LyricsSettings.svelte";
  import SongCreditsSettings from "../components/SongCreditsSettings.svelte";
  import DiscordSettings from "../components/DiscordSettings.svelte";
  import ExtensionSettings from "../components/ExtensionSettings.svelte";
  import SubsonicSettings from "../components/SubsonicSettings.svelte";
  import ReactSettings from "../components/ReactSettings.svelte";
  import SoundSettings from "../components/SoundSettings.svelte";
  import HighlightsSettings from "../components/HighlightsSettings.svelte";
  import OrganizeSettings from "../components/OrganizeSettings.svelte";
  import BackupSettings from "../components/BackupSettings.svelte";
  import { startTour } from "../lib/tour.svelte";
  import AppearanceSettings from "../components/AppearanceSettings.svelte";
  import AboutSettings from "../components/AboutSettings.svelte";
  import StartupSettings from "../components/StartupSettings.svelte";
  import { startupState, type Startup } from "../lib/startup";
  import RowMenu, { divider, type MenuEntry } from "../components/RowMenu.svelte";
  import type { View } from "../lib/view.svelte";
  import "./settings.css";

  let {
    view,
    playbackOn = false,
    searchOn = false,
    libraryOn = false,
    organizeOn = false,
    lastfmOn = false,
    listenbrainzOn = false,
    lyricsOn = false,
    songCreditsOn = false,
    discordOn = false,
    extensionOn = false,
    subsonicOn = false,
    reactOn = false,
    backupOn = false,
    duplicatesOn = false,
    onLayout,
  }: { view: View; playbackOn?: boolean; searchOn?: boolean; libraryOn?: boolean; organizeOn?: boolean; lastfmOn?: boolean; listenbrainzOn?: boolean; lyricsOn?: boolean; songCreditsOn?: boolean; discordOn?: boolean; extensionOn?: boolean; subsonicOn?: boolean; reactOn?: boolean; backupOn?: boolean; duplicatesOn?: boolean; /** Starts editing the layout; absent with that module off. */ onLayout?: () => void } = $props();
  const library = useLibrary();
  const soundOn = useSound() != null;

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

  // Opening at sign-in; null where the app has no such setting.
  let startup = $state<Startup | null>(null);

  onMount(() => {
    void startupState().then((s) => (startup = s));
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

  // The sections in the list: only those with something in them.
  const sections = $derived(
    [
      { id: "playback", label: "Playback", on: playbackOn },
      { id: "appearance", label: "Appearance", on: true },
      { id: "lyrics", label: "Lyrics", on: lyricsOn || songCreditsOn },
      { id: "react", label: "React to music", on: reactOn },
      { id: "library", label: "Library", on: libraryOn || duplicatesOn || organizeOn || library.downloadsOn },
      { id: "accounts", label: "Accounts", on: lastfmOn || listenbrainzOn || discordOn },
      { id: "devices", label: "Devices", on: subsonicOn || extensionOn },
      { id: "startup", label: "Startup", on: startup != null },
      { id: "backup", label: "Backup and about", on: true },
    ].filter((x) => x.on),
  );
  const current = $derived(sections.find((x) => x.id === view.settingsSection) ?? sections[0]);

  // Settings sits between the side panels, so its room depends on them and on
  // the window: the list narrows, and then gives way to a menu above the page.
  const NARROW_BELOW = 860;
  const STACKED_BELOW = 500;
  let width = $state(0);
  const narrow = $derived(width > 0 && width < NARROW_BELOW);
  const stacked = $derived(width > 0 && width < STACKED_BELOW);
  let sectionMenu = $state<{ x: number; y: number } | null>(null);
  const sectionItems = $derived<MenuEntry[]>(sections.map((x) => ({ label: x.label, checked: x.id === current.id, run: () => choose(x.id) })));
  function openSections(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    sectionMenu = { x: r.left, y: r.bottom };
  }

  let query = $state("");
  let found = $state<Set<string> | null>(null);
  let pages = $state<HTMLElement>();
  const searching = $derived(query.trim() !== "");
  $effect(() => {
    if (!pages) return;
    const search = searchSettings(pages, query, (ids) => (found = ids));
    return () => search.stop();
  });
  function choose(id: string) {
    query = "";
    view.settingsSection = id;
    if (pages) pages.scrollTop = 0;
  }
  // The player bar's sound button: the sound settings are in Playback.
  untrack(() => {
    if (view.showSound) view.settingsSection = "playback";
  });

</script>

<div class="screen settings" class:narrow class:stacked bind:clientWidth={width}>
  <aside>
    <h1>Settings</h1>
    <input
      class="find"
      type="search"
      placeholder="Search settings"
      aria-label="Search settings"
      spellcheck="false"
      bind:value={query}
      onkeydown={(e) => {
        if (e.key !== "Escape" || !query) return;
        e.preventDefault();
        query = "";
      }}
    />
    {#if stacked}
      <button class="section-pick" aria-haspopup="menu" aria-label={`Section: ${current.label}`} onclick={openSections}>
        <span>{searching ? "Results" : current.label}</span>
        <span aria-hidden="true">⌄</span>
      </button>
    {:else}
      <nav aria-label="Settings sections">
        {#each sections as x (x.id)}
          <button
            class:on={!searching && current.id === x.id}
            class:dim={searching && !found?.has(x.id)}
            aria-current={!searching && current.id === x.id ? "page" : undefined}
            onclick={() => choose(x.id)}>{x.label}</button
          >
        {/each}
      </nav>
    {/if}
  </aside>

  <div data-scroll class="panes" class:searching bind:this={pages}>
    {#if searching && found && found.size === 0}
      <p class="none" role="status">No settings match “{query.trim()}”.</p>
    {/if}
  {#if playbackOn}
    <div class="pane" data-section="playback" data-name="Playback" hidden={searching ? !found?.has("playback") : current.id !== "playback"}>
      <h2>Playback</h2>
    <section aria-labelledby="player-heading">
      <h3 id="player-heading" class="twin">Player</h3>
      {#if searchOn && autoplay != null}
        <div class="toggle-row">
          <Switch checked={autoplay} onchange={(on) => void setAutoplay(on)}>
            <span class="label" data-words="similar songs">Autoplay</span>
            <span class="detail">When your songs run out, similar ones play from YouTube Music and SoundCloud.</span>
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
      {#if player}
        <div class="setting">
          <span class="label" data-words="speakers headphones">Output device</span>
          <span class="detail">Where Murmur plays.</span>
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
      <SoundSettings {view} />
      <HighlightsSettings />
    </div>
  {/if}
    <div class="pane" data-section="appearance" data-name="Appearance" hidden={searching ? !found?.has("appearance") : current.id !== "appearance"}>
      <h2>Appearance</h2>
      <AppearanceSettings {view} {playbackOn} {soundOn} />
      <section aria-labelledby="around-heading">
        <h3 id="around-heading">Around the player</h3>
    {#if playbackOn}
        <div class="toggle-row">
          <Switch checked={view.wideWaveform} onchange={(on) => view.setWideWaveform(on)}>
            <span class="label">Full-width waveform</span>
            <span class="detail">Above the player bar. Click or drag it to seek.</span>
          </Switch>
        </div>
      {#if searchOn && playbackOn}
        <div class="toggle-row">
          <Switch checked={view.waveComments} onchange={(on) => view.setWaveComments(on)}>
            <span class="label">SoundCloud comments on the waveform</span>
            <span class="detail">Timed comments along the full-width waveform. Click one to play from there.</span>
          </Switch>
        </div>
      {/if}
        <div class="toggle-row">
          <Switch checked={view.bassStrip} onchange={(on) => view.setBassStrip(on)}>
            <span class="label">Bass visualizer</span>
            <span class="detail">A line that moves with the bass, in the cover's color.</span>
          </Switch>
        </div>
    {/if}
    {#if onLayout}
        <div class="setting">
          <span class="label" id="layout-heading">Layout</span>
          <span class="detail">Move or hide the panels, buttons and cards, and keep layouts to switch between.</span>
          <div class="actions">
            <button class="ghost" onclick={onLayout}>Edit layout…</button>
          </div>
        </div>
    {/if}
      </section>
    </div>
  {#if lyricsOn || songCreditsOn}
    <div class="pane" data-section="lyrics" data-name="Lyrics" hidden={searching ? !found?.has("lyrics") : current.id !== "lyrics"}>
      <h2>Lyrics</h2>
      {#if lyricsOn}
        <LyricsSettings />
      {/if}
      {#if songCreditsOn}
        <SongCreditsSettings />
      {/if}
    </div>
  {/if}
  {#if reactOn}
    <div class="pane" data-section="react" data-name="React to music" hidden={searching ? !found?.has("react") : current.id !== "react"}>
      <h2>React to music</h2>
      <ReactSettings others={!view.bassOnly} onOthers={(on) => view.setBassOnly(!on)} />
    </div>
  {/if}
  {#if libraryOn || duplicatesOn || organizeOn || library.downloadsOn}
    <div class="pane" data-section="library" data-name="Library" hidden={searching ? !found?.has("library") : current.id !== "library"}>
      <h2>Library</h2>
  {#if libraryOn}
    <section aria-labelledby="library-heading">
      <h3 id="library-heading">Library folders</h3>
      <p class="hint">Music in these folders shows up in Songs, and changes are picked up while Murmur runs. Murmur only changes files it downloaded, or when you ask it to.</p>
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
      {/if}
      {#if folderError}<p class="error" role="alert"><Said text={folderError} /></p>{/if}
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

  {#if organizeOn}
    <OrganizeSettings {view} />
  {/if}

  {#if libraryOn || duplicatesOn}
    <section aria-labelledby="cleanup-heading">
      <h3 id="cleanup-heading">Clean up</h3>
      <p class="hint" data-words="duplicates missing leftover files metadata fixes">
        {[duplicatesOn ? "Merge duplicates" : "", libraryOn ? "deal with missing and leftover files" : "", "fix song details"].filter(Boolean).join(", ").replace(/^./, (c) => c.toUpperCase())}.
      </p>
      <div class="actions">
        <button class="ghost" onclick={() => view.openResolve(duplicatesOn ? "copies" : "files")}>Clean up library…</button>
      </div>
    </section>
  {/if}

    </div>
  {/if}
  {#if lastfmOn || listenbrainzOn || discordOn}
    <div class="pane" data-section="accounts" data-name="Accounts" hidden={searching ? !found?.has("accounts") : current.id !== "accounts"}>
      <h2>Accounts</h2>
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
  {#if subsonicOn || extensionOn}
    <div class="pane" data-section="devices" data-name="Devices" hidden={searching ? !found?.has("devices") : current.id !== "devices"}>
      <h2>Devices</h2>
      {#if subsonicOn}
        <SubsonicSettings />
      {/if}
      {#if extensionOn}
        <ExtensionSettings />
      {/if}
    </div>
  {/if}
    {#if startup}
      <div class="pane" data-section="startup" data-name="Startup" hidden={searching ? !found?.has("startup") : current.id !== "startup"}>
        <h2>Startup</h2>
        <StartupSettings bind:startup />
      </div>
    {/if}
    <div class="pane" data-section="backup" data-name="Backup and about" hidden={searching ? !found?.has("backup") : current.id !== "backup"}>
      <h2>Backup and about</h2>
      {#if backupOn}
        <BackupSettings />
      {/if}
    <section aria-labelledby="tour-heading">
      <h3 id="tour-heading">Tour</h3>
      <p class="hint">A short walk through the main parts of Murmur.</p>
      <div class="actions">
        <button class="ghost" onclick={startTour}>Show the tour</button>
      </div>
    </section>
      <AboutSettings />
    </div>
  </div>
</div>

{#if sectionMenu}
  <RowMenu x={sectionMenu.x} y={sectionMenu.y} items={sectionItems} onClose={() => (sectionMenu = null)} />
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
    display: flex;
    overflow: hidden;
  }
  aside {
    flex: none;
    width: var(--settings-list-width);
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    overflow-y: auto;
    padding: var(--space-6) var(--space-5);
    border-right: var(--border-width) solid var(--color-border);
  }
  h1 {
    margin: 0;
    padding: 0 var(--space-4);
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  .find {
    flex: none;
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--font-size-sm);
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  nav button {
    flex: none;
    height: var(--button-height);
    padding: 0 var(--space-4);
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
    font-weight: var(--font-weight-medium);
    text-align: left;
  }
  nav button:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  nav button.on {
    background: var(--color-surface-active);
    color: var(--color-text);
  }
  nav button.dim {
    color: var(--color-text-tertiary);
  }
  .panes {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    padding: var(--space-6) var(--space-7) var(--space-8);
  }
  .none {
    margin: 0;
    color: var(--color-text-secondary);
  }
  .narrow aside {
    width: var(--settings-list-narrow);
    padding: var(--space-5) var(--space-3);
  }
  .narrow h1 {
    font-size: var(--font-size-xl);
  }
  .narrow .panes {
    padding: var(--space-5) var(--space-5) var(--space-7);
  }
  .stacked {
    flex-direction: column;
  }
  .stacked aside {
    flex-direction: row;
    align-items: center;
    width: auto;
    border-right: none;
    border-bottom: var(--border-width) solid var(--color-border);
  }
  .stacked h1 {
    display: none;
  }
  .stacked .find {
    flex: 1;
    min-width: 0;
  }
  .section-pick {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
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
