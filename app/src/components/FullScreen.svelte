<script lang="ts">
  // The full-screen Now Playing view: the window goes full
  // screen and shows only the playing song, big: its cover, names and, with
  // the lyrics module, its lyrics following along. The song's art, blurred
  // and slowly drifting, fills the whole window behind it, the player bar
  // included, which stays for the controls. Esc, or the button, goes back.
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { isTauri } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { itemCover, type Player } from "../lib/player.svelte";
  import { useArtists } from "../lib/artists.svelte";
  import { useLyrics, nothingToShow, type LyricsHelp } from "../lib/lyrics.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { endSongDrag, startItemDrag } from "../lib/drag.svelte";
  import Cover from "./Cover.svelte";
  import { keptUnder } from "../lib/under.svelte";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";
  import ArtistLine from "./ArtistLine.svelte";
  import LyricsCard from "./LyricsCard.svelte";
  import QueuePanel from "./QueuePanel.svelte";
  import VideoView from "./VideoView.svelte";
  import VideoGlow from "./VideoGlow.svelte";
  import ImmersiveVideo, { type Step } from "./ImmersiveVideo.svelte";
  import RowMenu, { divider, type MenuEntry, type MenuItem } from "./RowMenu.svelte";
  import { queueSong, songMenu, type MenuSong } from "../lib/songmenu";
  import { useLibrary } from "../lib/library.svelte";
  import { useLater } from "../lib/later.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import { usePrivacy } from "../lib/privacy.svelte";
  import { get } from "../lib/api";
  import { useVideos, type SongVideo, type VideoClock } from "../lib/videos.svelte";
  import PickVideo from "./PickVideo.svelte";
  import EffectsPanel from "./EffectsPanel.svelte";
  import { useReact } from "../lib/react.svelte";
  import { piecesIn, type PieceId } from "../lib/layout";
  import { useLayout } from "../lib/layout.svelte";
  import type { ArtistKey, QueueItem, Track } from "../lib/types";

  const GLIDE_MS = 700;

  let {
    player,
    onClose,
    onArtist,
    onTitle,
    mini = false,
    onRelease,
    queueOpen = false,
    onCloseQueue,
    onIdle,
    idleFade = true,
    onIdleFade,
  }: {
    player: Player;
    onClose: () => void;
    onArtist?: (a: ArtistKey, name: string | null) => void;
    /** The title opens the song's album or page; a click leaves full screen. */
    onTitle?: (item: QueueItem) => void;
    /** The mini full view: the same view inside the middle panel, with the
     *  sidebar and player bar still around it. The window doesn't change. */
    mini?: boolean;
    onRelease?: (k: ArtistKey, title: string | null) => void;
    /** The player bar's queue button: Up next opens in a small panel above it. */
    queueOpen?: boolean;
    onCloseQueue?: () => void;
    /** Left alone for a moment: the shell fades the player bar and the pointer out. */
    onIdle?: (idle: boolean) => void;
    idleFade?: boolean;
    onIdleFade?: (on: boolean) => void;
  } = $props();

  /** A middle panel narrower than this has no room for cover and lyrics side by side. */
  const NARROW = 700;
  let width = $state(0);

  const cur = $derived(player.current);
  const oldArt = keptUnder(() => itemCover(player.current), () => player.fade);
  const artistPages = useArtists();
  const libraryCredits = $derived(artistPages?.queueCredits(cur) ?? []);
  // The user's layout: the lyrics on the other side or away, the
  // song away while there are lyrics, and which corner buttons show.
  const layout = useLayout();
  const lyricsStore = useLyrics();
  const lyrics = $derived(layout.isHidden("view.lyrics") ? null : lyricsStore);
  const swapped = $derived(piecesIn(layout.current, "view")[0] === "view.lyrics");
  function hasButton(id: PieceId): boolean {
    if (id === "view.video") return cur != null && videoId != null;
    if (id === "view.more") return cur != null;
    // In the middle panel the effects are the React module's only: nothing fades there.
    return react != null || !mini;
  }
  const playlists = usePlaylists();

  // A song with an official music video gets a "Watch video" button
  // . It's looked up only here, once the song has stayed a moment.
  const videos = useVideos();
  const LOOK_AFTER_MS = 800;
  const songKey = $derived(cur ? (cur.kind === "track" ? `t:${cur.track_id}` : `u:${cur.url}`) : null);
  const named = $derived(Boolean(cur?.title && cur?.artist));
  let found = $state<{ key: string; video: SongVideo | null } | null>(null);
  $effect(() => {
    const key = songKey;
    if (!videos || !key || !named) return;
    const item = untrack(() => cur)!;
    const leave = new AbortController();
    const wait = setTimeout(() => {
      videos.find(item, leave.signal).then(
        (video) => {
          if (video) found = { key, video };
        },
        () => {},
      );
    }, LOOK_AFTER_MS);
    return () => {
      clearTimeout(wait);
      leave.abort();
    };
  });
  const video = $derived(found && found.key === songKey ? found.video : null);
  const videoId = $derived(video?.id ?? null);

  /** The song "Pick a video…" was asked for. */
  let picking = $state<{ key: string; item: QueueItem } | null>(null);
  /** What "Look again" has to say, about the song it was for. */
  let looking = $state<{ key: string; says: string } | null>(null);

  /** Another video (or none) for a song: whatever was playing of the old one stops. */
  function replace(key: string, next: SongVideo | null) {
    if (key === songKey) {
      step = "loading";
      videoFailed = false;
      backToSong();
    }
    found = { key, video: next };
  }

  async function pickVideo(link: string) {
    const { key, item } = picking!;
    replace(key, await videos!.pick(item, link));
    looking = null;
  }

  function lookAgain() {
    const key = songKey;
    if (!videos || !key || !cur) return;
    looking = { key, says: "Looking for a video…" };
    videos.again(cur).then(
      (next) => {
        replace(key, next);
        looking = next ? null : { key, says: "No music video found" };
      },
      () => (looking = { key, says: "Couldn't look for a video" }),
    );
  }
  // "Not found" leaves after a moment.
  $effect(() => {
    if (!looking || looking.says.endsWith("…")) return;
    const wait = setTimeout(() => (looking = null), 4000);
    return () => clearTimeout(wait);
  });

  function pickEntry(): MenuEntry {
    const item = cur!;
    const key = songKey!;
    return { label: "Pick a video…", run: () => (picking = { key, item }) };
  }

  // Three ways to watch, picked from the Video button's menu. "Behind the
  // lyrics" (immersive) puts the muted video behind the song and its lyrics.
  // "In the cover's place" and "Whole screen"
  // play it with its own sound: the song pauses, and going back plays it on
  // from where it was. The video is no part of the queue, so plays and
  // scrobbles stay the song's.
  let watching = $state<{ uid: number; id: string; resume: boolean; fill: boolean; shape?: number } | null>(null);
  /** Stays on for the next songs, until "Off (cover)" is picked. */
  let immersive = $state(false);
  let step = $state<Step>("loading");
  // The cover and its layout stay until a video is really on screen.
  let videoUp = $state(false);
  let behindUp = $state(false);
  // Beside a video the lyrics go by the video's clock.
  // The picture on screen, which the background takes its colours from.
  let placedVideo = $state.raw<HTMLVideoElement | null>(null);
  let behindVideo = $state.raw<HTMLVideoElement | null>(null);
  let videoClock = $state.raw<VideoClock | null>(null);
  let videoFollow = $state<"ready" | "never">("ready");
  /** The video asked for wouldn't play; the song just carried on. */
  let videoFailed = $state(false);
  const WAYS = [
    ["cover", "Off (cover)"],
    ["immersive", "Behind the lyrics"],
    ["video", "In the cover's place"],
    ["fill", "Whole screen"],
  ] as const;
  type Way = (typeof WAYS)[number][0];
  const way = $derived<Way>(watching ? (watching.fill ? "fill" : "video") : immersive && videoId ? "immersive" : "cover");
  const inPlace = $derived(watching != null && videoUp);
  // Behind the lyrics stays up while another way of watching loads.
  const showBehind = $derived(way === "immersive" || (immersive && watching != null && !videoUp && videoId != null));
  const behind = $derived(showBehind && behindUp);
  const glowFrom = $derived(behind ? behindVideo : inPlace && !watching?.fill ? placedVideo : null);
  const STEP_SAYS: Partial<Record<Step, string>> = {
    loading: "Loading the video…",
    lining: "Lining the video up with the song…",
    out: "The video isn't in step here",
    never: "This video can't be lined up with the song",
    failed: "Couldn't play this video",
  };

  function choose(to: Way) {
    if (to === "video" || to === "fill") {
      if (watching) watching.fill = to === "fill";
      else watch(to === "fill");
      return;
    }
    immersive = to === "immersive";
    step = "loading";
    backToSong();
  }
  let videoPlaying = $state(false);
  /** From when the song playing again means the user started it (a stale
   *  event from before the pause can't close the video). */
  let armed = Infinity;

  // The song plays on until the video is ready to take over from it.
  function watch(fill: boolean) {
    if (!cur || !videoId) return;
    armed = Infinity;
    videoUp = false;
    videoFailed = false;
    videoFollow = "ready";
    watching = { uid: cur.uid, id: videoId, resume: false, fill };
    if (effectsOpen) effectsOpen = false;
  }

  function takeOver() {
    if (!watching) return;
    videoUp = true;
    watching.resume = player.playing;
    if (watching.resume) void player.pause().then(() => (armed = performance.now() + 500));
    else armed = 0;
  }

  function close() {
    watching = null;
    videoPlaying = false;
  }

  /** Back the same way: the video stays until the song is going again, from
   *  where the video had got to. */
  function backToSong() {
    const was = watching;
    if (!was) return;
    if (!videoUp || !was.resume || player.playing || cur?.uid !== was.uid) return close();
    const at = videoClock?.positionNow() ?? -1;
    void (async () => {
      if (at >= 0) await player.seek(at);
      await player.toggle();
    })().finally(() => {
      if (watching?.uid === was.uid) close();
    });
  }

  // Another song, or the song started again from the player bar or a media key.
  $effect(() => {
    if (!watching) return;
    if (cur?.uid !== watching.uid || (player.playing && performance.now() > armed)) close();
  });
  // Leaving full screen is going back to the song too.
  onDestroy(() => backToSong());

  // The usual song menu, for the song on screen (the ⋯ among the corner buttons,
  // or a right-click on the cover or title).
  const library = useLibrary();
  const later = useLater();
  const ratings = useRatings();
  const privacy = usePrivacy();
  let menu = $state<{ x: number; y: number; title?: string; items: MenuEntry[] } | null>(null);

  async function openMenu(x: number, y: number) {
    const item = cur;
    if (!item) return;
    const song = await queueSong(item, library);
    const artist = item.pages?.artist ?? (item.kind === "track" ? artistPages?.firstPage({ id: item.track_id }) : null);
    const release = item.pages?.release;
    const stopAfter = player.view?.stop_after ?? false;
    const items = songMenu([song], {
      player,
      library,
      playlists,
      later,
      ratings,
      privacy,
      artist: onArtist && artist ? () => open(artist, item.artist) : null,
      album:
        onRelease && release
          ? () => {
              onClose();
              onRelease(release, null);
            }
          : null,
      end: [
        // With a video, these are in the Video button's menu.
        ...(videos && named && !videoId ? [pickEntry() as MenuItem, { label: "Look again for a video", run: lookAgain }] : []),
        { label: "Stop after this song", on: stopAfter, run: () => void player.setStopAfter(!stopAfter) },
      ],
    });
    menu = { x, y, items };
  }

  function videoMenu(x: number, y: number) {
    const ways: MenuEntry[] = WAYS.map(([id, label]) => ({ label, checked: way === id, run: () => choose(id) }));
    const again = { label: video?.picked ? "Remove my pick" : "Look again", run: lookAgain };
    menu = { x, y, title: video?.visualizer ? "Visualizer" : "Music video", items: [...ways, divider, pickEntry(), again] };
  }

  function contextMenu(e: MouseEvent) {
    e.preventDefault();
    void openMenu(e.clientX, e.clientY);
  }

  const react = useReact();
  let effectsOpen = $state(false);

  onMount(() => {
    if (mini || !isTauri()) return;
    const win = getCurrentWindow();
    void win.setFullscreen(true).catch(() => {});
    return () => void win.setFullscreen(false).catch(() => {});
  });

  // Left alone, the cover, lyrics and waveform stay. Not while paused,
  // with a panel open, after a playback error, or with the pointer resting on a control.
  const IDLE_MS = 3000;
  const CONTROLS = "footer:hover, .wave-strip:hover, .full .corner:hover, .full .queue:hover, .full .video-control:hover, .full .ways:hover";
  let quiet = $state(false);
  let timer = 0;
  let pointer = "";
  const idle = $derived(idleFade && quiet && !effectsOpen && !queueOpen && !menu && !picking && ((player.playing && !player.view?.error) || videoPlaying));
  $effect(() => onIdle?.(idle));

  function wake() {
    // In the middle panel nothing fades: the rest of the app is still in use.
    if (mini) return;
    quiet = false;
    clearTimeout(timer);
    timer = window.setTimeout(rest, IDLE_MS);
  }
  function rest() {
    if (document.querySelector(CONTROLS)) wake();
    else quiet = true;
  }
  /** A real move only: a pointer lying still can still send events. */
  function moved(e: PointerEvent) {
    const at = `${e.clientX},${e.clientY}`;
    if (at === pointer) return;
    pointer = at;
    wake();
  }
  onMount(() => {
    wake();
    return () => {
      clearTimeout(timer);
      onIdle?.(false);
    };
  });

  // A song known to have no lyrics (or none to sing) puts the cover in the middle.
  // The view opens that way too unless lyrics are already in hand, so a song
  // without any never starts aside and slides over. While the next song is being
  // looked up, the layout stays as it was.
  const inHand = untrack(() => (player.current ? lyrics?.known(player.current) : undefined));
  let noLyrics = $state(inHand ? nothingToShow(inHand, true) : true);
  let helps = $state<LyricsHelp[]>([]);
  const side = $derived(lyrics != null && !noLyrics);
  // Over a video, the picture softens where the words are: their
  // side of it, or all of it when the panel is too narrow to have sides.
  const lyricsFade = $derived(!side ? null : mini && width > 0 && width < NARROW ? ("all" as const) : ("side" as const));
  const lyricClock = $derived.by(() => {
    // The cover is still up while the video loads: the song's place is shown.
    if (!watching || !videoUp) return player;
    const clock = videoClock;
    return {
      current: player.current,
      view: player.view,
      positionNow: () => clock?.positionNow() ?? -1,
      seek: async (t: number) => clock?.seek(t),
    };
  });

  // The cover and names glide to the middle when lyrics go away, not jump. They
  // move the other way at once, except while one song is fading into the next.
  let song: HTMLDivElement | undefined = $state();
  let wasSide: boolean | null = null;
  $effect.pre(() => {
    const now = side;
    const changed = wasSide != null && wasSide !== now;
    wasSide = now;
    const el = untrack(() => song);
    if (!changed || (now && !untrack(() => player.fade)) || !el?.animate || window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) return;
    const from = el.getBoundingClientRect().left;
    void tick().then(() => {
      const by = from - el.getBoundingClientRect().left;
      el.animate([{ transform: `translateX(${by}px)` }, { transform: "none" }], { duration: GLIDE_MS, easing: "ease-in-out" });
    });
  });

  let queueBox: HTMLDivElement | undefined = $state();
  /** A click elsewhere in the view closes Up next. The player bar's don't: its
   *  button closes it itself, and skipping along shouldn't. */
  function outsideQueue(e: PointerEvent) {
    if (!queueOpen) return;
    const t = e.target as Element;
    if (!queueBox?.contains(t) && !t.closest("footer, .wave-strip")) onCloseQueue?.();
  }

  function toggleEffects() {
    if (!effectsOpen && queueOpen) onCloseQueue?.();
    effectsOpen = !effectsOpen;
  }

  function openTitle(item: QueueItem) {
    onClose();
    onTitle?.(item);
  }

  function open(a: ArtistKey, name: string | null) {
    onClose();
    onArtist?.(a, name);
  }
</script>

<svelte:window
  onpointermove={moved}
  onpointerdown={(e) => {
    wake();
    outsideQueue(e);
  }}
  onwheel={wake}
  onkeydown={(e) => {
    wake();
    // An open panel takes the Escape for itself (the effects close their own).
    if (e.key !== "Escape" || e.defaultPrevented || effectsOpen || menu || picking) return;
    // Beside the rest of the app, Escape in a text box or a menu is theirs.
    if (mini && (e.target as Element).closest?.('input, textarea, [role="menu"], [role="dialog"]')) return;
    if (queueOpen) onCloseQueue?.();
    else onClose();
  }}
/>

<!-- The buttons in the corner, in the user's order. -->
{#snippet button(id: PieceId)}
  {#if id === "view.video"}
      <button
        class="corner video-button"
        class:on={way !== "cover"}
        title="Music video"
        aria-label="Music video"
        aria-haspopup="menu"
        onclick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          videoMenu(r.left, r.bottom);
        }}
      >
        <Icon name="video" size="sm" />
      </button>
  {:else if id === "view.more"}
      <button
        class="corner song-more"
        title="More for this song"
        aria-label="More for this song"
        aria-haspopup="menu"
        onclick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          void openMenu(r.left, r.bottom);
        }}
      >
        <Icon name="more" size="sm" filled />
      </button>
  {:else if id === "view.effects"}
    <!-- Its own press doesn't count as a click outside the panel, so it can close it. -->
    <button
      class="corner effects"
      title="Effects"
      aria-label="Effects"
      aria-haspopup="dialog"
      aria-expanded={effectsOpen}
      onpointerdown={(e) => e.stopPropagation()}
      onclick={toggleEffects}
    >
      <Icon name="effects" size="sm" />
    </button>
  {/if}
{/snippet}

<section class="full" class:night={mini} style:--accent={player.accent} bind:clientWidth={width} class:narrow={mini && width > 0 && width < NARROW} class:mini class:filling={watching?.fill && videoUp} class:idle aria-label={mini ? "Mini full view" : "Full screen"}>
  {#if cur}
    {@const art = itemCover(cur)}
    <div class="backdrop" class:video={glowFrom != null} aria-hidden="true">
      {#if oldArt.current}
        <div class="glows">
          <div class="glow one" style:background-image={`url("${oldArt.current}")`}></div>
          <div class="glow two" style:background-image={`url("${oldArt.current}")`}></div>
        </div>
      {/if}
      {#key art}
        {#if art}
          <div class="glows" class:blend-in={oldArt.current != null} style:--blend={`${player.fade}s`}>
            <div class="glow one" style:background-image={`url("${art}")`}></div>
            <div class="glow two" style:background-image={`url("${art}")`}></div>
          </div>
        {/if}
      {/key}
      {#if glowFrom}
        <VideoGlow source={glowFrom} />
      {/if}
      {#if showBehind && videos && videoId}
        {#key `${cur.uid}:${videoId}`}
          <ImmersiveVideo {videos} {videoId} item={cur} {player} fade={lyricsFade} onStep={(s) => (step = s)} onShown={(up) => (behindUp = up)} onElement={(el) => (behindVideo = el)} />
        {/key}
      {/if}
      <div class="shade" class:over-video={behind} class:beside={behind && lyricsFade === "side"} class:under={behind && lyricsFade === "all"}></div>
      <!-- The React module: the whole backdrop lifts with the bass. -->
      <div class="beat"></div>
    </div>
  {/if}
  <div class="corners">
  {#if helps.length && lyrics && !noLyrics && !(inPlace && watching?.fill)}
    <div class="corner helps">
      {#each helps as h (h.label)}
        <button class="help" class:needs={h.needs} class:busy={h.busy} aria-pressed={h.on} onclick={() => void h.toggle()}>{h.label}{#if h.percent}, {h.percent}%{/if}{#if h.busy} <Loading label="Translating the lyrics" />{/if}</button>
      {/each}
    </div>
  {/if}
  {#each layout.show("viewButtons", hasButton, way !== "cover" ? "view.video" : null) as id (id)}
    {@render button(id)}
  {/each}
  {#if mini}
    <button class="corner" title="Close (Esc)" aria-label="Close mini full view" onclick={onClose}>
      <Icon name="close" size="sm" />
    </button>
  {:else}
    <button class="corner" title="Exit full screen (Esc)" aria-label="Exit full screen" onclick={onClose}>
      <Icon name="fullscreen-exit" size="sm" />
    </button>
  {/if}
  </div>
  {#if effectsOpen}
    <EffectsPanel {react} {player} lyricsOn={lyrics != null} {idleFade} onIdleFade={mini ? undefined : onIdleFade} onClose={() => (effectsOpen = false)} />
  {/if}
  {#if watching && !videoUp}
    <p class="step" role="status">{STEP_SAYS.loading}</p>
  {:else if inPlace && side && !watching?.fill && videoFollow !== "ready"}
    <p class="step" role="status">The lyrics can't follow this video</p>
  {:else if (watching && !videoUp) || videoFailed}
    <p class="step" role="status">{videoFailed ? STEP_SAYS.failed : STEP_SAYS.loading}</p>
  {:else if looking && looking.key === songKey}
    <p class="step" role="status">{looking.says}</p>
  {:else if way === "immersive" && STEP_SAYS[step]}
    <p class="step" role="status">{STEP_SAYS[step]}</p>
  {/if}
  {#if cur}
    <div class="stage" class:with-side={side} class:swapped class:solo={side && !inPlace && !behind && layout.isHidden("view.song")} class:watching={inPlace} class:immersed={behind}>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="song" bind:this={song} oncontextmenu={contextMenu}>
        {#if watching && videos}
          {#key watching.id}
            <VideoView {videos} videoId={watching.id} {player} onClose={backToSong} onPlaying={(p) => (videoPlaying = p)} fill={watching.fill} onShown={takeOver} onFailed={() => {
                videoFailed = true;
                close();
              }} item={cur} onClock={(c) => (videoClock = c)} onFollow={(f) => (videoFollow = f)} onElement={(el) => (placedVideo = el)} onShape={(r) => watching && (watching.shape = r)} />
          {/key}
        {/if}
        {#if !inPlace && !behind}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="art" draggable={playlists ? "true" : undefined} ondragstart={(e) => startItemDrag(e, cur)} ondragend={endSongDrag}>
            <Cover src={itemCover(cur)} size="fill" pulse roomy blend={player.fade} look={player.coverLook()} />
          </div>
        {/if}
        {#key cur.uid}
          <div class="names" class:blend-in={player.fade > 0} style:--blend={`${player.fade / 2}s`} style:--ratio={inPlace ? watching?.shape : null}>
            <h1 class="title" title={cur.title ?? ""}>
              {#if onTitle && cur.title}
                <button class="title-link" onclick={() => openTitle(cur)}>{cur.title}</button>
              {:else}{cur.title ?? ""}{/if}
            </h1>
            {#if cur.artist}
              <p class="artist">
                <ArtistLine
                  artist={cur.artist}
                  page={cur.pages?.artist}
                  credits={libraryCredits.length ? libraryCredits : (cur.pages?.artists ?? [])}
                  onArtist={onArtist ? open : undefined}
                />
              </p>
            {/if}
          </div>
        {/key}
      </div>
      {#if lyrics}
        <!-- Kept while hidden: it is what finds out whether the next song has lyrics. -->
        <!-- A video runs on its own time, so beside one the lines go by where its sound has the song. -->
        <div class="lyrics" hidden={noLyrics || (inPlace && watching?.fill)}>
          <LyricsCard player={lyricClock} item={cur} {lyrics} big onEmpty={(empty) => (noLyrics = empty)} onHelps={(h) => (helps = h)} />
        </div>
      {/if}
    </div>
  {:else}
    <p class="empty">Nothing playing.</p>
  {/if}
  {#if queueOpen}
    <div class="up-next" bind:this={queueBox}>
      <QueuePanel {player} onClose={() => onCloseQueue?.()} compact />
    </div>
  {/if}
</section>

<!-- Outside the view, so it lands where asked in the mini view too. -->
{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} title={menu.title} onClose={() => (menu = null)} />
{/if}

{#if picking}
  <PickVideo title={picking.item.title ?? "this song"} suggest={() => videos!.suggest(picking!.item)} onPick={pickVideo} onClose={() => (picking = null)} />
{/if}

<style>
  .full {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }
  /* Fixed, under everything in the window (the shell isolates it), so the
     art runs behind the player bar as well. */
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: -1;
    overflow: hidden;
    background: radial-gradient(circle at 30% 40%, var(--accent, var(--color-surface-raised)), var(--color-bg) 75%);
  }
  /* A video brings its own colours: the cover's step aside. */
  .backdrop.video {
    background: var(--color-bg);
  }
  .backdrop.video .glow {
    display: none;
  }
  .beat {
    position: absolute;
    inset: 0;
    background: var(--accent, var(--color-text));
    mix-blend-mode: screen;
    opacity: min(0.7, calc(var(--react-back, 0) * 0.12));
    pointer-events: none;
  }
  .glows {
    position: absolute;
    inset: 0;
  }
  .glow {
    position: absolute;
    width: 120vmax;
    height: 120vmax;
    background-size: cover;
    background-position: center;
    filter: blur(var(--full-blur)) saturate(1.6) brightness(0.6);
    border-radius: 50%;
  }
  .glow.one {
    left: -40vmax;
    top: -50vmax;
  }
  .glow.two {
    right: -45vmax;
    bottom: -60vmax;
    transform: rotate(180deg);
    opacity: 0.8;
  }
  @media (prefers-reduced-motion: no-preference) {
    .glow.one {
      animation: drift var(--duration-drift) ease-in-out infinite alternate;
    }
    .glow.two {
      animation: drift-back var(--duration-drift) ease-in-out infinite alternate;
    }
  }
  @keyframes drift {
    from {
      transform: translate(0, 0) rotate(0deg);
    }
    to {
      transform: translate(12vmax, 8vmax) rotate(40deg);
    }
  }
  @keyframes drift-back {
    from {
      transform: translate(0, 0) rotate(180deg);
    }
    to {
      transform: translate(-10vmax, -6vmax) rotate(140deg);
    }
  }
  .shade {
    position: absolute;
    inset: 0;
    background: var(--full-shade);
  }
  .corners {
    position: absolute;
    top: var(--space-5);
    right: var(--space-5);
    z-index: 1;
    display: flex;
    gap: var(--space-3);
  }
  .corner {
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-art-disc);
    color: var(--color-text);
    opacity: 0.6;
    transition: opacity var(--duration-slow) var(--ease);
  }
  .corner:hover,
  .corner.on,
  .corner[aria-expanded="true"] {
    opacity: 1;
    background: var(--color-art-disc-hover);
  }
  /* The mini view sizes itself by the middle panel, not the window, and its
     art stays inside the panel instead of running behind the whole window. */
  .full.mini {
    isolation: isolate;
    container-type: size;
    --full-art: var(--mini-full-art);
    --full-gap: var(--mini-full-gap);
    --full-blur: var(--mini-full-blur);
    --full-video: var(--mini-full-video);
  }
  .mini .backdrop {
    position: absolute;
  }
  .mini .stage {
    padding: 0 var(--space-6);
  }
  /* Too narrow for both side by side: the lyrics get it all (the song is named
     in the player bar and the side panel). A video keeps its place. */
  .narrow .stage.with-side {
    grid-template-columns: minmax(0, 1fr);
  }
  .narrow .stage.with-side .song {
    display: none;
  }
  /* In the narrower panel the lines start below the corner buttons, not under them. */
  .mini .lyrics {
    margin-top: calc(var(--space-5) + var(--control-size));
  }
  .stage {
    position: relative;
    height: 100%;
    display: grid;
    grid-template-columns: var(--full-art);
    grid-template-rows: minmax(0, 1fr);
    justify-content: center;
    align-items: center;
    column-gap: var(--full-gap);
    padding: 0 var(--space-8);
  }
  .stage.with-side {
    grid-template-columns: var(--full-art) minmax(0, var(--full-lyrics-width));
  }
  /* The lyrics on the left, the song on the right. */
  .full:not(.narrow) .stage.with-side.swapped {
    grid-template-columns: minmax(0, var(--full-lyrics-width)) var(--full-art);
  }
  .full:not(.narrow) .stage.watching.with-side.swapped {
    grid-template-columns: minmax(0, var(--full-lyrics-width)) minmax(0, var(--full-video-side));
  }
  .swapped .lyrics {
    order: -1;
  }
  /* Only the lyrics. */
  .full .stage.with-side.solo {
    grid-template-columns: minmax(0, var(--full-lyrics-width));
  }
  .stage.solo .song {
    display: none;
  }
  .song {
    width: var(--full-art);
    display: flex;
    flex-direction: column;
    /* Room for the cover's full 14% swell (8.5% of its size) under it. */
    gap: max(var(--space-6), calc(var(--full-art) * 0.085));
  }
  .art {
    width: var(--full-art);
  }
  /* A video takes the cover's place, as wide as the window's height allows. */
  .stage.watching {
    grid-template-columns: var(--full-video);
  }
  /* With lyrics the video is the left half, the names under it like a cover's. */
  .stage.watching.with-side {
    grid-template-columns: minmax(0, var(--full-video-side)) minmax(0, var(--full-lyrics-width));
  }
  .watching.with-side .song {
    width: 100%;
    --full-video: var(--full-video-side);
  }
  .watching .song {
    width: var(--full-video);
    gap: var(--space-5);
  }
  /* A 4:3 or upright video is narrower than its column: the names keep to the
     picture's edges, at the same width as VideoView gives it. */
  .stage.watching .names {
    width: min(100%, calc(var(--full-video) * 9 / 16 * var(--ratio, 16 / 9)));
    align-self: center;
  }
  /* The rounding and the shadow belong to the cover itself, so they shrink and swell with it
     (the React module). The frame around it draws nothing, and the cover always keeps the
     frame's old corner rounding, not the small one it has in lists. */
  .art :global(.cover) {
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-full-art);
  }
  .step {
    position: absolute;
    z-index: 1;
    left: var(--space-5);
    bottom: var(--space-3);
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    transition: opacity var(--duration-slow) var(--ease);
  }
  .idle .step {
    opacity: 0;
  }
  /* Behind lyrics the video stays sharp and in its own colours: only what's
     under the names and the words is dimmed. */
  .shade.over-video {
    background: var(--immersive-shade);
  }
  .shade.over-video.beside {
    background: var(--immersive-shade-side), var(--immersive-shade);
  }
  .shade.over-video.under {
    background: var(--immersive-shade-all);
  }
  /* The video is the picture: the cover steps aside and the names sit low. */
  .stage.immersed .song {
    align-self: end;
    padding-bottom: var(--space-8);
  }
  /* Over a video the words keep to the right, clear of the sharp picture,
     and stand a little brighter against it. */
  .stage.immersed.with-side {
    grid-template-columns: minmax(0, 1fr) minmax(0, var(--immersive-lyrics-width));
  }
  .narrow .stage.immersed.with-side {
    grid-template-columns: minmax(0, 1fr);
  }
  .immersed .lyrics {
    --color-lyric-rest-big: var(--immersive-lyric-rest);
    --lyric-glow: var(--immersive-lyric-glow);
    text-shadow: var(--immersive-text-shadow);
  }
  .immersed .names {
    text-shadow: var(--immersive-text-shadow);
  }
  .names {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
    container-type: inline-size;
  }
  /* On its own in the middle, the names sit under the middle of the cover. */
  .stage:not(.with-side) .names,
  .stage:not(.with-side) .title-link {
    text-align: center;
  }
  .idle .corner {
    opacity: 0;
  }
  .title,
  .artist {
    user-select: text;
  }
  .title {
    margin: 0;
    font-size: var(--font-size-xl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  /* A narrow column (a small window) gets a smaller title, so that words still
     fit. Lines break between words; a word too long even so ends
     in "…" (the whole title is the tooltip). */
  .title {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: clamp(var(--font-size-lg), 14cqw, var(--font-size-xl));
  }
  .title-link {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .title-link:hover {
    text-decoration: underline;
  }
  .artist {
    margin: 0;
    font-size: var(--font-size-lg);
    color: var(--color-text-secondary);
  }
  /* The lyrics column reaches out beside the text, so the sung line's glow
     has room, and fades the lines out at the top and bottom. */
  /* The switches for what's under the lyrics: words, left of Effects. */
  .corner.helps {
    right: calc(var(--space-5) + 2 * (var(--control-size) + var(--space-3)));
    display: flex;
    width: auto;
    background: none;
  }
  .help {
    height: 100%;
    padding: 0 var(--space-3);
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .help:hover,
  .help[aria-pressed="true"] {
    color: var(--color-text);
    background: var(--color-art-disc-hover);
  }
  .help.busy {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }
  .help.busy :global(.dots) {
    padding: 0;
  }
  /* Out of the way until the mouse is where they are; a wanted download and a
     translation on its way stay in sight. */
  @media (hover: hover) {
    .help:not(.needs, .busy) {
      opacity: 0;
      transition: opacity var(--duration-fast) var(--ease);
    }
    .corner.helps:hover .help,
    .corner.helps:has(:focus-visible) .help {
      opacity: 1;
    }
    .idle .help:not(.needs, .busy) {
      opacity: 0;
    }
  }
  .help.needs {
    color: var(--color-text);
    background: var(--color-art-disc-hover);
  }
  .lyrics[hidden] {
    display: none;
  }
  .lyrics {
    align-self: stretch;
    min-height: 0;
    margin-inline: calc(-1 * var(--lyric-glow-room-big));
    -webkit-mask-image: var(--lyrics-fade-big);
    mask-image: var(--lyrics-fade-big);
    animation: blend-in var(--duration-slow) var(--ease);
  }
  /* Above the queue button, the size of a menu; the list scrolls. */
  .up-next {
    position: absolute;
    z-index: 2;
    right: var(--space-4);
    bottom: var(--space-3);
    width: var(--queue-pop-width);
    height: var(--queue-pop-height);
    max-height: calc(100% - var(--space-4));
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  .empty {
    position: relative;
    margin: var(--space-8);
    color: var(--color-text-tertiary);
  }
  /* Fill screen covers the window from wherever the view is drawn: nothing
     here may keep the video in a box or under the player bar. */
  .full.full.filling {
    isolation: auto;
    container-type: normal;
    z-index: auto;
  }
  /* Over a filled screen only the Video button stays, to pick another way. */
  .filling .corners {
    position: fixed;
    z-index: 11;
  }
  .filling .corner:not(.video-button) {
    display: none;
  }
</style>
