<script lang="ts">
  import { rawOf } from "../lib/plainerror";
  import { speedLabel } from "../lib/sound.svelte";
  import Loading from "./Loading.svelte";
  // The player bar across the bottom: what's playing, the
  // controls, the waveform seek bar, volume, and the queue and now-playing
  // toggles. Only drawn when the playback module is on.
  import { copyLinkItem, openItem } from "../lib/open";
  import { ApiError, post } from "../lib/api";
  import { itemCover, type Player } from "../lib/player.svelte";
  import type { QueueItem, SubmitResult } from "../lib/types";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import VolumeSlider from "./VolumeSlider.svelte";
  import Waveform from "./Waveform.svelte";
  import { useArtists } from "../lib/artists.svelte";
  import { soundcloudSong } from "../lib/pages";
  import ArtistLine from "./ArtistLine.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { endSongDrag, selectText, startItemDrag } from "../lib/drag.svelte";
  import { addQueueItem, playlistItems } from "../lib/songmenu";
  import RowMenu, { divider, isDivider, type MenuEntry } from "./RowMenu.svelte";
  import type { ArtistKey } from "../lib/types";
  import { get } from "../lib/api";
  import { useLibrary } from "../lib/library.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import { useScrobbling } from "../lib/scrobbling.svelte";
  import { useDiscordPresence } from "../lib/discordpresence.svelte";
  import type { Track } from "../lib/types";
  import RatingBox from "./RatingBox.svelte";
  import { useLater } from "../lib/later.svelte";
  import type { Release } from "../lib/types";

  let {
    player,
    downloadsOn,
    queueOpen,
    nowPlayingOpen,
    onToggleQueue,
    onToggleNowPlaying,
    wideWaveform = false,
    onToggleWaveform,
    bassStrip = false,
    onToggleBass,
    onArtist,
    onRelease,
    onTitle,
    onLocate,
    onSound,
    fullScreen = false,
    onToggleFullScreen,
  }: {
    player: Player;
    /** The full-screen Now Playing view is showing. It has its own way out, so
     *  the button here is out of sight but keeps its place: nothing moves. */
    fullScreen?: boolean;
    onToggleFullScreen?: () => void;
    downloadsOn: boolean;
    queueOpen: boolean;
    nowPlayingOpen: boolean;
    onToggleQueue: () => void;
    onToggleNowPlaying: () => void;
    /** The full-width waveform above the bar is showing. */
    wideWaveform?: boolean;
    onToggleWaveform?: () => void;
    /** The bass visualizer's strip is showing. */
    bassStrip?: boolean;
    onToggleBass?: () => void;
    /** Open artist and release pages; absent when search is off. */
    onArtist?: (a: ArtistKey, name: string | null) => void;
    onRelease?: (k: ArtistKey, title: string | null) => void;
    /** The playing song's title opens its album, or its own page (any song kind). */
    onTitle?: (item: QueueItem) => void;
    /** "Locate playing song": back to the list it plays from. */
    onLocate?: () => void;
    /** Opens the sound settings; absent with the Sound module off. */
    onSound?: () => void;
  } = $props();

  const v = $derived(player.view);
  const cur = $derived(player.current);
  const mixing = $derived(!!(v?.shuffle && v.similar && v.can_similar));
  /** A video in the song's place is what the play button plays and pauses. */
  const playing = $derived(player.screen ? player.screen.playing : (v?.playing ?? false));
  // Null when the artists module is off: a library song's artists aren't links then.
  const artistPages = useArtists();
  const libraryCredits = $derived(artistPages?.queueCredits(cur) ?? []);

  // The playing song's rating, small and gray; a faint "Rate"
  // when unrated. A stream is rated through its library entry; one that
  // isn't in the library yet is added first, as rating from a list does.
  // Null when the ratings module is off.
  const ratings = useRatings();
  // Null when neither Last.fm nor ListenBrainz is on.
  const scrobbling = useScrobbling();
  // Null when the Discord module is off.
  const discord = useDiscordPresence();
  const library = useLibrary();
  let rating = $state(false);
  let streamId = $state<{ url: string; id: number | null } | null>(null);
  const trackId = $derived(
    cur?.kind === "track" ? cur.track_id : cur?.kind === "stream" && streamId?.url === cur.url ? streamId.id : null,
  );
  $effect(() => {
    const c = cur;
    void library.version;
    if (!ratings || c?.kind !== "stream") return;
    const url = c.url;
    get<Track>(`/api/tracks/lookup?url=${encodeURIComponent(url)}`)
      .then((t) => (streamId = { url, id: t.id }))
      .catch(() => (streamId = { url, id: null }));
  });
  // The R key.
  let seenRate = ratings?.rateNow ?? 0;
  $effect(() => {
    const n = ratings?.rateNow ?? 0;
    if (n !== seenRate) {
      seenRate = n;
      if (cur) rating = true;
    }
  });

  async function rate(value: number | null) {
    const c = cur;
    if (!ratings || !c) return;
    let id = trackId;
    if (id == null && c.kind === "stream") {
      if (value == null || !c.title) return;
      const t = await library.add({
        url: c.url,
        source_id: "",
        title: c.title,
        artist: c.artist,
        album: null,
        duration: c.duration,
        cover_url: c.cover_url,
        artists: c.pages?.artists,
        artist_page: c.pages?.artist ?? null,
      });
      if (!t) return;
      id = t.id;
      streamId = { url: c.url, id };
    }
    if (id != null) await ratings.set([id], value);
  }
  // Save for later: the playing song, or its album, can
  // be saved from wherever the user is, through the More menu or a
  // right-click on the song. A library song is saved by its link on the site
  // (also used for Open on site); a song only on disk has none. Null when the
  // listen-later module is off.
  const later = useLater();
  const playlists = usePlaylists();
  /** What the Discord button says: on, off, or on but this song is kept off by a list. */
  const discordTip = $derived.by(() => {
    if (!discord) return "";
    if (!discord.enabled) return "Hidden on Discord. Click to show what's playing";
    const h = discord.hidden;
    if (!h) return "Showing on Discord. Click to hide it";
    const why =
      h.kind === "song"
        ? "it's under Don't show on Discord"
        : h.kind === "playlist"
          ? `it's in the playlist “${playlists?.list.find((p) => p.id === h.ref)?.name ?? "a playlist"}”, which is under Don't show on Discord`
          : `it's in ${h.ref}, a folder under Don't show on Discord`;
    return `This song isn't shown on Discord: ${why}. The switch is on for other songs; click to turn it off`;
  });
  let trackUrl = $state<{ id: number; url: string | null } | null>(null);
  $effect(() => {
    const c = cur;
    if (c?.kind !== "track") return;
    const id = c.track_id;
    get<Track>(`/api/tracks/${id}`)
      .then((t) => (trackUrl = { id, url: t.source_url }))
      .catch(() => (trackUrl = { id, url: null }));
  });
  const songUrl = $derived(
    cur?.kind === "stream" ? cur.url : cur?.kind === "track" && trackUrl?.id === cur.track_id ? trackUrl.url : null,
  );
  const savedSong = $derived(later && songUrl ? later.song({ url: songUrl, source_id: "" }) : null);

  function toggleSong() {
    const c = cur;
    if (!later || !c || !songUrl) return;
    if (savedSong) void later.remove(savedSong.id);
    else if (c.title)
      void later.saveSong({
        url: songUrl,
        source_id: "",
        title: c.title,
        artist: c.artist,
        album: null,
        duration: c.duration,
        cover_url: c.cover_url,
        artist_page: c.pages?.artist ?? null,
        release_page: c.pages?.release ?? null,
      });
  }

  // The album is saved with its page's own title and art, read when asked.
  async function saveAlbum(k: { site: Release["site"]; id: string }) {
    if (!later) return;
    try {
      const r = await get<Release>(`/api/search/release?site=${k.site}&id=${encodeURIComponent(k.id)}`);
      await later.savePage({
        kind: "release",
        site: r.site,
        id: r.id,
        title: r.title,
        artist: r.artist,
        cover_url: r.cover_url,
        release_kind: r.kind,
        year: r.year,
        artist_page: r.artist_page,
      });
    } catch (e) {
      player.say(e instanceof ApiError ? e.message : String(e));
    }
  }

  // Saving for later leads the More menu; a right-click on the song opens the
  // same menu.
  const laterItems = $derived.by((): MenuEntry[] => {
    const c = cur;
    if (!later || !c) return [];
    const items: MenuEntry[] = [];
    if (songUrl)
      items.push(
        savedSong
          ? { label: "Remove song from listen later", run: toggleSong }
          : { label: "Save song for later", run: toggleSong },
      );
    const release = c.pages?.release;
    if (release) {
      const saved = later.page("release", release);
      items.push(
        saved
          ? { label: "Remove album from listen later", run: () => void later.remove(saved.id) }
          : { label: "Save album for later", run: () => void saveAlbum(release) },
      );
    }
    return items;
  });

  function openContext(e: MouseEvent) {
    if (!cur) return;
    if (!moreItems.some((i) => !isDivider(i))) return;
    e.preventDefault();
    menu = { x: e.clientX, y: e.clientY };
  }

  let downloading = $state(false);

  async function download() {
    if (cur?.kind !== "stream" || downloading) return;
    downloading = true;
    try {
      const r = await post<SubmitResult>("/api/downloads", { url: cur.url });
      player.say(
        r.result === "already_downloaded"
          ? "Already in your library."
          : r.result === "already_queued"
            ? "Already downloading."
            : "Downloading. It'll be in your library when it's done.",
      );
    } catch (e) {
      player.say(e instanceof ApiError ? e.message : String(e));
    } finally {
      downloading = false;
    }
  }

  // The song's other actions live in one "More" menu, so the bar stays calm
  // as modules add their own (lyrics, ratings and the rest).
  // Grouped the way a song row's menu is.
  // The menu reads the items live, so it fills in as the song's link arrives.
  let menu = $state<{ x: number; y: number } | null>(null);
  const moreItems = $derived.by((): MenuEntry[] => {
    const c = cur;
    if (!c) return [];
    const items: MenuEntry[] = [];
    // Add to playlist (it used to be its own "+" here): every song can go
    // in one, so the menu is always there with the playlists module on.
    if (playlists && (c.kind === "track" || c.title))
      items.push({ label: "Add to playlist", items: playlistItems(playlists, (p) => addQueueItem(playlists, c, p)) });
    items.push(...laterItems, divider);
    if (c.kind === "stream" && downloadsOn) items.push({ label: "Download", run: download });
    items.push(divider);
    if (onLocate) items.push({ label: "Locate playing song", run: onLocate });
    const artist = c.pages?.artist ?? (c.kind === "track" ? artistPages?.firstPage({ id: c.track_id }) : null);
    if (onArtist && artist) items.push({ label: "Go to artist", run: () => onArtist(artist, c.artist) });
    const release = c.pages?.release;
    if (onRelease && release) items.push({ label: "Go to album", run: () => onRelease(release, null) });
    items.push(divider);
    const copy = copyLinkItem(songUrl, (text) => player.say(text));
    if (copy) items.push(copy);
    const open = openItem(songUrl, (e) => player.say(String(e)));
    if (open) items.push(open);
    items.push(divider);
    const stopAfter = v?.stop_after ?? false;
    items.push({ label: "Stop after this song", on: stopAfter, run: () => void player.setStopAfter(!stopAfter) });
    if (onSound) items.push({ label: "Sound…", run: onSound });
    const off: MenuEntry[] = v?.sleep_ends_at ? [{ label: "Sleep timer off", run: () => void player.setSleep(null) }, divider] : [];
    const times: MenuEntry[] = SLEEP_MINUTES.map((m) => ({ label: `In ${m} minutes`, run: () => void player.setSleep(m) }));
    items.push({ label: "Sleep timer", items: [...off, ...times] });
    return items;
  });

  function openMore(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.top };
  }

  const repeatLabel = $derived(
    v?.repeat === "one" ? "Repeat: this song" : v?.repeat === "all" ? "Repeat: all" : "Repeat: off",
  );

  const SLEEP_MINUTES = [15, 30, 45, 60, 90];
  // Minutes left on the sleep timer, re-read while it runs.
  let clock = $state(Date.now());
  $effect(() => {
    if (!player.view?.sleep_ends_at) return;
    clock = Date.now();
    const t = setInterval(() => (clock = Date.now()), 5000);
    return () => clearInterval(t);
  });
  const sleepLeft = $derived(
    player.view?.sleep_ends_at ? Math.max(1, Math.ceil((player.view.sleep_ends_at - clock / 1000) / 60)) : null,
  );
</script>

<footer class="bar" aria-label="Player">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="now" data-tour={cur ? "now-song" : undefined} oncontextmenu={openContext}>
    {#if cur}
      <!-- The cover and title drag the song onto a playlist, like a row. -->
      <span class="grab" draggable={playlists ? "true" : undefined} ondragstart={(e) => startItemDrag(e, cur)} ondragend={endSongDrag} aria-hidden="true">
        <Cover src={itemCover(cur)} size="md" blend={player.fade} />
      </span>
      {#key cur.uid}
        <div class="text" class:blend-in={player.fade > 0} style:--blend={`${player.fade / 2}s`}>
          <div class="title" title={cur.title ?? ""} draggable={playlists ? "true" : undefined} ondragstart={(e) => startItemDrag(e, cur)} ondragend={endSongDrag} ondblclick={selectText}>
            {#if onTitle && cur.title}
              <button class="title-link" onclick={() => onTitle(cur)}>{cur.title}</button>
            {:else}{#if cur.title}{cur.title}{:else if cur.kind === "stream"}<Loading label="Loading the song" />{/if}{/if}
          </div>
          <div class="artist" title={cur.artist ?? ""}>
            <ArtistLine artist={cur.artist} page={cur.pages?.artist} credits={libraryCredits.length ? libraryCredits : (cur.pages?.artists ?? [])} {onArtist} />
            {#if v?.other_copy}
              <span class="copy" title={`Age-restricted on YouTube, so this plays the same song from ${v.other_copy}`}>· from {v.other_copy}</span>
            {/if}
          </div>
        </div>
      {/key}

      <!-- The song's actions as one quiet group right after its title and artist. -->
      <div class="actions">
      {#if ratings}
        <span class="rating">
          <RatingBox
            value={ratings.rating(trackId)}
            label={cur.title ?? "the playing song"}
            wheel
            bind:editing={rating}
            quiet
            onSave={(r) => void rate(r)}
          />
        </span>
      {/if}
      {#if moreItems.some((e) => !isDivider(e))}
        <button class="ctl" title="More" aria-label="More for the playing song" aria-haspopup="menu" onclick={openMore}>
          <Icon name="more" size="sm" filled />
        </button>
      {/if}
      </div>
    {/if}
  </div>

  <div class="middle">
    <div class="controls">
      <button
        class="ctl"
        class:on={v?.shuffle}
        title={!v?.shuffle ? "Shuffle: off" : mixing ? "Shuffle: on, with similar songs" : "Shuffle: on"}
        aria-label="Shuffle"
        aria-pressed={v?.shuffle ?? false}
        onclick={() => player.cycleShuffle()}
      >
        <Icon name={mixing ? "shuffle-similar" : "shuffle"} size="sm" />
      </button>
      <button class="ctl" title="Previous" aria-label="Previous" disabled={!cur} onclick={() => player.previous()}>
        <Icon name="previous" size="sm" filled />
      </button>
      <button
        class="main"
        class:loading={v?.loading && v?.playing}
        title={playing ? "Pause" : "Play"}
        aria-label={playing ? "Pause" : "Play"}
        disabled={!cur}
        onclick={() => (player.screen ? player.screen.toggle() : player.toggle())}
      >
        <Icon name={playing ? "pause" : "play"} filled />
      </button>
      <button class="ctl" title="Next" aria-label="Next" disabled={!cur} onclick={() => player.next()}>
        <Icon name="next" size="sm" filled />
      </button>
      <button
        class="ctl repeat"
        class:on={v?.repeat !== "off"}
        title={repeatLabel}
        aria-label={repeatLabel}
        onclick={() => player.cycleRepeat()}
      >
        <Icon name="repeat" size="sm" />
        {#if v?.repeat === "one"}<span class="one">1</span>{/if}
      </button>
    </div>
    <Waveform {player} variant="plain" />
  </div>

  <div class="right">
    <!-- Two groups, so a narrow window stacks them instead of running into the seek bar. -->
    <div class="group extras">
    {#if player.notice && !rawOf(player.notice)}
      <p class="notice" role="status" title={player.notice}>{player.notice}</p>
    {:else if v?.stop_after && cur}
      <button class="stop-after" title="Turn off: keep playing after this song" onclick={() => player.setStopAfter(false)}>Stops after this song</button>
    {:else if sleepLeft != null}
      <button class="stop-after" title="Turn off the sleep timer" onclick={() => player.setSleep(null)}>Pauses in {sleepLeft} min</button>
    {/if}
    {#if onSound && (v?.speed ?? 1) !== 1}
      <button class="speed tabular" title="Playing at another speed. Click to change it" onclick={onSound}>{speedLabel(v?.speed ?? 1)}</button>
    {/if}
    {#if scrobbling && scrobbling.connected.length}
      <button
        class="ctl"
        class:on={scrobbling.on}
        title={scrobbling.on ? "Scrobbling is on. Click to pause it" : "Scrobbling is paused. Click to turn it on"}
        aria-label="Scrobbling"
        aria-pressed={scrobbling.on}
        onclick={() => void scrobbling.toggle()}
      >
        <Icon name={scrobbling.on ? "scrobble" : "scrobble-off"} size="sm" />
      </button>
    {/if}
    {#if discord && discord.hasId}
      <button
        class="ctl"
        class:on={discord.enabled && !discord.hidden}
        class:dim={discord.enabled && !!discord.hidden}
        title={discordTip}
        aria-label="Show on Discord"
        aria-pressed={discord.enabled}
        onclick={() => void discord.toggle()}
      >
        <Icon name={discord.enabled && !discord.hidden ? "discord" : "discord-off"} size="sm" />
      </button>
    {/if}
    {#if onToggleBass}
      <button
        class="ctl"
        class:on={bassStrip}
        title="Bass visualizer"
        aria-label="Bass visualizer"
        aria-pressed={bassStrip}
        onclick={onToggleBass}
      >
        <Icon name="bass" size="sm" />
      </button>
    {/if}
    {#if onToggleWaveform}
      <button
        class="ctl"
        class:on={wideWaveform}
        title="Full-width waveform"
        aria-label="Full-width waveform"
        aria-pressed={wideWaveform}
        onclick={onToggleWaveform}
      >
        <Icon name="waveform" size="sm" />
      </button>
    {/if}
    </div>
    <div class="group">
    <button class="ctl" data-tour="nowplaying-button" class:on={nowPlayingOpen} title="Now playing" aria-label="Now playing panel" aria-pressed={nowPlayingOpen} onclick={onToggleNowPlaying}>
      <Icon name="panel" size="sm" />
    </button>
    <button class="ctl" class:on={queueOpen} title="Queue" aria-label="Queue" aria-pressed={queueOpen} onclick={onToggleQueue}>
      <Icon name="queue" size="sm" />
    </button>
    <button
      class="ctl"
      title={v?.muted ? "Unmute" : "Mute"}
      aria-label={v?.muted ? "Unmute" : "Mute"}
      onclick={() => player.setMuted(!v?.muted)}
    >
      <Icon name={v?.muted || v?.volume === 0 ? "mute" : "volume"} size="sm" />
    </button>
    <VolumeSlider volume={v?.volume ?? 80} muted={v?.muted ?? false} onSet={(to) => player.setVolume(to)} />
    {#if onToggleFullScreen}
      <button
        class="ctl"
        data-tour="fullscreen-button"
        title={fullScreen ? "Exit full screen" : "Full screen"}
        aria-label="Full screen"
        aria-pressed={fullScreen}
        disabled={!cur && !fullScreen}
        onclick={onToggleFullScreen}
      >
        <Icon name={fullScreen ? "fullscreen-exit" : "fullscreen"} size="sm" />
      </button>
    {/if}
    </div>
  </div>
</footer>

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={moreItems} onClose={() => (menu = null)} />
{/if}

<style>
  .bar {
    flex: none;
    height: var(--player-height);
    display: grid;
    grid-template-columns: minmax(0, 3fr) minmax(0, 4fr) minmax(0, 3fr);
    align-items: center;
    gap: var(--space-5);
    padding: 0 var(--space-5) var(--panel-gap);
  }
  .now {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    min-width: 0;
  }
  .text {
    min-width: 0;
  }
  .actions {
    flex: none;
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }
  .rating {
    flex: none;
    display: flex;
  }
  .grab {
    display: grid;
    flex: none;
  }
  /* The song's names can be selected and copied; a drag on
     the title still drags the song, so select with a double or triple click. */
  .title,
  .artist {
    user-select: text;
  }
  .title,
  .artist {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-weight: var(--font-weight-medium);
  }
  .artist {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .copy {
    color: var(--color-text-secondary);
  }
  .title-link {
    max-width: 100%;
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title-link:hover {
    text-decoration: underline;
  }
  .middle {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1);
    min-width: 0;
  }
  .controls {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .ctl {
    position: relative;
    flex: none;
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
    transition: color var(--duration-fast) var(--ease);
  }
  .ctl:hover:not(:disabled) {
    color: var(--color-text);
  }
  .ctl:disabled {
    color: var(--color-text-tertiary);
    cursor: default;
  }
  .ctl.dim {
    opacity: 0.55;
  }
  .ctl.on {
    color: var(--accent, var(--color-accent-fallback));
  }
  .one {
    position: absolute;
    top: 0;
    right: 0;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-heavy);
    line-height: 1;
  }
  .main {
    width: var(--control-main);
    height: var(--control-main);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    transition: background var(--duration-fast) var(--ease);
  }
  .main:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
  .main:disabled {
    background: var(--color-surface-active);
    cursor: default;
  }
  .main.loading {
    animation: pulse var(--duration-slow) var(--ease) infinite alternate;
  }
  @keyframes pulse {
    to {
      opacity: 0.6;
    }
  }
  .right {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    flex-wrap: wrap;
    align-content: center;
    min-width: 0;
  }
  .group {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    min-width: 0;
  }
  /* The extras take what room the line has; a long note gets cut, never a button. */
  .extras {
    max-width: 100%;
  }
  .notice {
    flex: 1;
    min-width: 0;
    margin: 0 var(--space-3) 0 0;
    font-size: var(--font-size-xs);
    color: var(--color-warning);
    text-align: right;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    user-select: text;
  }
  /* A quiet reminder that playback stops after this song; a click turns it off. */
  .stop-after {
    flex: 1;
    min-width: 0;
    margin: 0 var(--space-3) 0 0;
    padding: 0;
    border: none;
    background: none;
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
    text-align: right;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .speed {
    flex: none;
    padding: 0 var(--space-2);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: none;
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .speed:hover {
    color: var(--color-text);
  }
  .stop-after:hover {
    color: var(--color-text-secondary);
  }
</style>
