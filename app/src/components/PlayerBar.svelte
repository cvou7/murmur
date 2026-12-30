<script lang="ts">
  import { rawOf } from "../lib/plainerror";
  import { speedLabel, useSound } from "../lib/sound.svelte";
  import Loading from "./Loading.svelte";
  // The player bar across the bottom: what's playing, the
  // controls, the waveform seek bar, volume, and the queue and now-playing
  // toggles. Only drawn when the playback module is on.
  import { useMenus } from "../lib/entitymenu.svelte";
  import { itemCover, type Player } from "../lib/player.svelte";
  import type { QueueItem } from "../lib/types";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import VolumeSlider from "./VolumeSlider.svelte";
  import SoundPopup from "./SoundPopup.svelte";
  import Waveform from "./Waveform.svelte";
  import { useArtists } from "../lib/artists.svelte";
  import { soundcloudSong } from "../lib/pages";
  import ArtistLine from "./ArtistLine.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { endSongDrag, selectText, startItemDrag } from "../lib/drag.svelte";
  import type { ArtistKey } from "../lib/types";
  import { get } from "../lib/api";
  import { useLibrary } from "../lib/library.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import { useScrobbling } from "../lib/scrobbling.svelte";
  import { useDiscordPresence } from "../lib/discordpresence.svelte";
  import type { Track } from "../lib/types";
  import RatingBox from "./RatingBox.svelte";
  import { useLayout } from "../lib/layout.svelte";
  import type { PieceId, ZoneId } from "../lib/layout";
  import LayoutPiece from "./LayoutPiece.svelte";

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
    onTitle,
    onSound,
    onSoundPopup,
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
    /** Opens artist pages; absent when search is off. */
    onArtist?: (a: ArtistKey, name: string | null) => void;
    /** The playing song's title opens its album, or its own page (any song kind). */
    onTitle?: (item: QueueItem) => void;
    /** Opens the sound settings; absent with the Sound module off. */
    onSound?: () => void;
    /** The Sound popup opened or closed (full screen holds still while it's up). */
    onSoundPopup?: (open: boolean) => void;
  } = $props();

  const v = $derived(player.view);
  // Null when the Sound module is off.
  const sound = useSound();
  /** What the Sound popup opened from, while it's up. */
  let soundFrom = $state<HTMLElement | null>(null);
  $effect(() => onSoundPopup?.(!!soundFrom));
  function toggleSound(from: HTMLElement | null) {
    soundFrom = soundFrom ? null : from;
  }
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
  // The song's other actions live in one menu, the same one Now Playing and
  // the full views open (lib/entitymenu). Null outside the shell.
  const menus = useMenus();
  let moreButton: HTMLElement | null = null;
  let bar: HTMLElement | undefined = $state();
  // With its button hidden (Edit layout), the Sound popup opens from the menu.
  $effect(() => {
    if (!menus) return;
    menus.sound = sound && layout.isHidden("bar.sound") ? () => (soundFrom = moreButton ?? bar ?? null) : null;
    return () => (menus.sound = null);
  });

  /** Anywhere on the bar that isn't a control, the song's title and artist included. */
  function openContext(e: MouseEvent) {
    // The waveform's own menu (highlights) comes first.
    if (!cur || e.defaultPrevented || layout.editing) return;
    const on = e.target as Element;
    if (!on.closest(".text") && on.closest('button, input, select, a, [role="slider"]')) return;
    void menus?.playing(e, cur);
  }

  function openMore(e: MouseEvent) {
    if (!cur) return;
    moreButton = e.currentTarget as HTMLElement;
    const r = moreButton.getBoundingClientRect();
    void menus?.playingAt({ x: r.left, y: r.top }, cur);
  }

  const repeatLabel = $derived(
    v?.repeat === "one" ? "Repeat: this song" : v?.repeat === "all" ? "Repeat: all" : "Repeat: off",
  );

  // Where each control sits, and which are hidden. A control whose
  // module is off, or that has nothing to do now, isn't there at all; while
  // the layout is edited the ones that come and go are all there to place.
  const layout = useLayout();
  function exists(id: PieceId): boolean {
    const editing = layout.editing;
    switch (id) {
      case "bar.rating":
        return !!ratings && (!!cur || editing);
      case "bar.more":
        return editing || !!cur;
      case "bar.scrobble":
        return !!scrobbling && scrobbling.connected.length > 0;
      case "bar.discord":
        return !!discord && discord.hasId;
      case "bar.bass":
        return !!onToggleBass;
      case "bar.waveform":
        return !!onToggleWaveform;
      case "bar.sound":
        return !!sound;
      case "bar.fullscreen":
        return editing || !!onToggleFullScreen;
      default:
        return true;
    }
  }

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

<!-- Each control on its own, so the user can put it anywhere in the bar. -->
{#snippet control(id: PieceId)}
  {#if id === "bar.rating" && ratings}
    <span class="rating">
      <RatingBox
        value={ratings.rating(trackId)}
        label={cur?.title ?? "the playing song"}
        wheel
        bind:editing={rating}
        quiet
        onSave={(r) => void rate(r)}
      />
    </span>
  {:else if id === "bar.more"}
    <button class="ctl" title="More" aria-label="More for the playing song" aria-haspopup="menu" onclick={openMore}>
      <Icon name="more" size="sm" filled />
    </button>
  {:else if id === "bar.shuffle"}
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
  {:else if id === "bar.previous"}
    <button class="ctl" title="Previous" aria-label="Previous" disabled={!cur} onclick={() => player.previous()}>
      <Icon name="previous" size="sm" filled />
    </button>
  {:else if id === "bar.play"}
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
  {:else if id === "bar.next"}
    <button class="ctl" title="Next" aria-label="Next" disabled={!cur} onclick={() => player.next()}>
      <Icon name="next" size="sm" filled />
    </button>
  {:else if id === "bar.repeat"}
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
  {:else if id === "bar.scrobble" && scrobbling}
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
  {:else if id === "bar.discord" && discord}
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
  {:else if id === "bar.bass"}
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
  {:else if id === "bar.waveform"}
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
  {:else if id === "bar.sound"}
    <!-- At another speed the button says which, small under its icon: the icon
         stays, and nothing beside it moves. -->
    {@const speed = v?.speed ?? 1}
    <button
      class="ctl"
      class:on={!!soundFrom || speed !== 1}
      title={speed === 1 ? "Equalizer, speed and crossfade" : `Playing at ${speedLabel(speed)}. Equalizer, speed and crossfade`}
      aria-label="Sound"
      data-sound-button
      aria-haspopup="dialog"
      aria-expanded={!!soundFrom}
      onclick={(e) => toggleSound(e.currentTarget)}
    >
      <Icon name="equalizer" size="sm" />
      {#if speed !== 1}<span class="rate tabular">{speedLabel(speed)}</span>{/if}
    </button>
  {:else if id === "bar.nowplaying"}
    <button class="ctl" data-tour="nowplaying-button" class:on={nowPlayingOpen} title="Now playing" aria-label="Now playing panel" aria-pressed={nowPlayingOpen} onclick={onToggleNowPlaying}>
      <Icon name="panel" size="sm" />
    </button>
  {:else if id === "bar.queue"}
    <button class="ctl" class:on={queueOpen} title="Queue" aria-label="Queue" aria-pressed={queueOpen} onclick={onToggleQueue}>
      <Icon name="queue" size="sm" />
    </button>
  {:else if id === "bar.volume"}
    {@render loudness()}
  {:else if id === "bar.fullscreen"}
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
{/snippet}

{#snippet loudness()}
  <button
    class="ctl"
    title={v?.muted ? "Unmute" : "Mute"}
    aria-label={v?.muted ? "Unmute" : "Mute"}
    onclick={() => player.setMuted(!v?.muted)}
  >
    <Icon name={v?.muted || v?.volume === 0 ? "mute" : "volume"} size="sm" />
  </button>
  <VolumeSlider volume={v?.volume ?? 80} muted={v?.muted ?? false} onSet={(to) => player.setVolume(to)} />
{/snippet}

{#snippet pieces(zone: ZoneId)}
  {#each layout.show(zone, exists, rating ? "bar.rating" : null) as id (id)}
    <LayoutPiece {id} {zone}>{@render control(id)}</LayoutPiece>
  {/each}
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<footer class="bar {layout.current.bar}" aria-label="Player" bind:this={bar} oncontextmenu={openContext}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="now" data-tour={cur ? "now-song" : undefined}>
    {#if cur}
      <!-- The cover and title drag the song onto a playlist, like a row. -->
      <span class="grab" draggable={playlists ? "true" : undefined} ondragstart={(e) => startItemDrag(e, cur)} ondragend={endSongDrag} aria-hidden="true">
        <Cover src={itemCover(cur)} size="md" blend={player.fade} look={player.coverLook()} />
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

    {/if}
    {#if cur || layout.editing}
      <!-- The song's actions as one quiet group right after its title and artist. -->
      <div class="actions" data-zone="barLeft" data-dir="x">{@render pieces("barLeft")}</div>
    {/if}
  </div>

  <div class="middle">
    <div class="controls" data-zone="barCenter" data-dir="x">{@render pieces("barCenter")}</div>
    <Waveform {player} variant="plain" />
  </div>

  <!-- What comes and goes floats above the bar, so it never pushes an icon. -->
  {#if player.notice && !rawOf(player.notice)}
    <p class="above notice" role="status" title={player.notice}>{player.notice}</p>
  {:else if v?.stop_after && cur}
    <button class="above stop-after" title="Turn off: keep playing after this song" onclick={() => player.setStopAfter(false)}>Stops after this song</button>
  {:else if sleepLeft != null}
    <button class="above stop-after" title="Turn off the sleep timer" onclick={() => player.setSleep(null)}>Pauses in {sleepLeft} min</button>
  {/if}

  <div class="right">
    <!-- Two groups, so a narrow window stacks them instead of running into the seek bar. -->
    <div class="group extras">
    <div class="group" data-zone="barExtras" data-dir="x">{@render pieces("barExtras")}</div>
    </div>
    <div class="group" data-zone="barRight" data-dir="x">{@render pieces("barRight")}</div>
  </div>
</footer>

{#if sound && soundFrom}
  <SoundPopup
    {sound}
    anchor={soundFrom}
    onAll={() => ((soundFrom = null), onSound?.())}
    onClose={() => (soundFrom = null)}
  />
{/if}

<style>
  .bar {
    position: relative;
    flex: none;
    height: var(--player-height);
    display: grid;
    grid-template-columns: minmax(0, 3fr) minmax(0, 4fr) minmax(0, 3fr);
    align-items: center;
    gap: var(--space-5);
    padding: 0 var(--space-5) var(--panel-gap);
  }
  /* The bar's height, from Edit layout. Slim has the controls and the seek bar on one line. */
  .bar.slim {
    --player-height: var(--player-height-slim);
    --art-md: var(--art-sm);
  }
  .bar.slim .middle {
    flex-direction: row;
    gap: var(--space-4);
  }
  .bar.tall {
    --player-height: var(--player-height-tall);
    --art-md: var(--art-tall);
    --control-main: var(--control-main-tall);
  }
  .bar.tall .title {
    font-size: var(--font-size-lg);
  }
  .bar.tall .middle {
    gap: var(--space-3);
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
    container-type: inline-size;
  }
  /* A tight column gives up some of the volume slider before it stacks: with
     every optional button (nine of them) still one line in a 1280px window. */
  .right :global(.volume) {
    width: clamp(var(--volume-width-narrow), calc(100cqw - var(--control-size) * 9), var(--volume-width));
  }
  .group {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    min-width: 0;
  }
  .extras .group {
    flex: none;
  }
  /* A short message or a reminder: a small chip just above the bar's right
     end, out of the row so nothing beside it moves. */
  .above {
    position: absolute;
    z-index: 3;
    right: var(--space-5);
    bottom: calc(100% + var(--space-2));
    max-width: min(var(--dialog-width), calc(100% - var(--space-5) * 2));
    margin: 0;
    padding: var(--space-2) var(--space-4);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-xs);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
    box-shadow: var(--shadow-float);
  }
  .notice {
    color: var(--color-warning);
    user-select: text;
  }
  /* A quiet reminder that playback stops after this song, or of the sleep
     timer; a click turns it off. */
  .stop-after {
    color: var(--color-text-secondary);
  }
  /* Out of the row, under the icon, so neither the icon nor its neighbours move. */
  .rate {
    position: absolute;
    left: 50%;
    top: calc(50% + var(--icon-sm) / 2);
    transform: translateX(-50%);
    white-space: nowrap;
    pointer-events: none;
    font-size: var(--font-size-badge);
    font-weight: var(--font-weight-heavy);
    line-height: 1;
  }
  .stop-after:hover {
    color: var(--color-text);
  }
</style>
