<script lang="ts">
  import type { IconName } from "../lib/modules";

  type Name =
    | "copy"
    | "cut"
    | "paste"
    | IconName
    | "minimize"
    | "maximize"
    | "close"
    | "retry"
    | "warning"
    | "play"
    | "pause"
    | "next"
    | "previous"
    | "shuffle"
    | "shuffle-similar"
    | "repeat"
    | "queue"
    | "volume"
    | "mute"
    | "panel"
    | "expand"
    | "shrink"
    | "sidebar"
    | "more"
    | "plus"
    | "check"
    | "artist"
    | "external"
    | "waveform"
    | "highlight"
    | "bass"
    | "tune"
    | "equalizer"
    | "chevron"
    | "up"
    | "down"
    | "undo"
    | "battle"
    | "scrobble"
    | "scrobble-off"
    | "discord"
    | "discord-off"
    | "fullscreen"
    | "fullscreen-exit"
    | "mini-full"
    | "effects"
    | "playlist-add"
    | "folder-add"
    | "later-off"
    | "trash"
    | "star"
    | "disc"
    | "info"
    | "edit"
    | "export"
    | "locate"
    | "stop"
    | "link"
    | "sort"
    | "organize"
    | "tag"
    | "play-next"
    | "import"
    | "playlist-remove"
    | "folder-open"
    | "grid"
    | "list"
    | "compact-list"
    | "compact-grid"
    | "folder-out"
    | "columns"
    | "lyrics"
    | "less"
    | "image"
    | "autoplaylist"
    | "video"
    | "discover"
    | "pin"
    | "grip"
    | "eye"
    | "eye-off"
    | "layout"
    | "friends";
  let { name, size = "md", filled = false }: { name: Name; size?: "sm" | "md"; filled?: boolean } = $props();

  /** The crossed-out icons: another icon with a slash cut through it. */
  const OFF = { "scrobble-off": "scrobble", "later-off": "later", "discord-off": "discord", "eye-off": "eye" } as const;
  type Off = keyof typeof OFF;
  const isOff = (n: Name): n is Off => n in OFF;

  const paths: Record<Exclude<Name, Off>, string> = {
    copy: "M9 9h10v11H9zM5 15V4h10",
    cut: "M6 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6Zm0 12a3 3 0 1 0 0-6 3 3 0 0 0 0 6ZM8.5 8 20 18M8.5 16 20 6",
    paste: "M9 4h6v3H9zM9 5H6v15h12V5h-3",
    songs: "M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0Zm12-2a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z",
    download: "M12 3v12m0 0-5-5m5 5 5-5M4 19h16",
    back: "M15 18l-6-6 6-6",
    forward: "M9 18l6-6-6-6",
    minimize: "M5 12h14",
    maximize: "M6 6h12v12H6z",
    close: "M6 6l12 12M18 6 6 18",
    retry: "M4 12a8 8 0 0 1 14-5.3M20 4v5h-5M20 12a8 8 0 0 1-14 5.3M4 20v-5h5",
    warning: "M12 4 2.5 20h19L12 4Zm0 6v4m0 3v.01",
    play: "M7 4.5v15L19.5 12 7 4.5Z",
    pause: "M7 5h3v14H7zM14 5h3v14h-3z",
    next: "M6 5.5v13l9.5-6.5L6 5.5ZM18 5v14",
    previous: "M18 5.5v13L8.5 12 18 5.5ZM6 5v14",
    shuffle: "M16 4h4v4M4 20 20 4M20 16v4h-4M15 15l5 5M4 4l5 5",
    // Shuffle with a plus: similar songs mixed in.
    "shuffle-similar": "M17 4h4v4M9 20 21 4M21 16v4h-4M16 15l5 5M9 4l4 5M1.5 12h6M4.5 9v6",
    repeat: "M17 3l3 3-3 3M4 11V9a3 3 0 0 1 3-3h13M7 21l-3-3 3-3M20 13v2a3 3 0 0 1-3 3H4",
    queue: "M4 6h12M4 12h12M4 18h7M15 15v6l5-3-5-3Z",
    volume: "M4 9v6h4l5 4V5L8 9H4ZM16.5 8.5a5 5 0 0 1 0 7M19 6a8.5 8.5 0 0 1 0 12",
    mute: "M4 9v6h4l5 4V5L8 9H4ZM16 9.5l5 5M21 9.5l-5 5",
    panel: "M4 4h16v16H4zM14 4v16",
    expand: "M14 4h6v6M20 4l-7 7M10 20H4v-6M4 20l7-7",
    shrink: "M20 10h-6V4M14 10l7-7M4 14h6v6M10 14l-7 7",
    // A plain wave with tall peaks: the bass visualizer.
    bass: "M2 12c1.7-8 3.3-8 5 0s3.3 8 5 0 3.3-8 5 0 3.3 8 5 0",
    fullscreen: "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5",
    // A cover beside lines of lyrics: the full view, in the middle panel.
    "mini-full": "M3 5h18v14H3zM6.5 9.5h5v5h-5zM14.5 10h3M14.5 14h3",
    "fullscreen-exit": "M9 4v5H4M20 9h-5V4M15 20v-5h5M4 15h5v5",
    // Three upright sliders: the sound settings.
    equalizer: "M6 4v5M6 13v7M4 11h4M12 4v11M12 19v1M10 17h4M18 4v1M18 9v11M16 7h4",
    // Two sparkles: the effects panel in full screen .
    effects: "M10 4l1.8 5.2L17 11l-5.2 1.8L10 18l-1.8-5.2L3 11l5.2-1.8L10 4ZM18 3v5M15.5 5.5h5M18 17v4M16 19h4",
    sidebar: "M4 4h16v16H4zM10 4v16",
    // Brackets around a stretch of waveform: a part of the song.
    highlight: "M7 4H4v16h3M17 4h3v16h-3M9 10v4M12 8v8M15 10v4",
    // Three round dots, drawn solid so they read at small sizes.
    more: "M4.5 12a1.5 1.5 0 1 0 3 0 1.5 1.5 0 1 0-3 0M10.5 12a1.5 1.5 0 1 0 3 0 1.5 1.5 0 1 0-3 0M16.5 12a1.5 1.5 0 1 0 3 0 1.5 1.5 0 1 0-3 0",
    plus: "M12 5v14M5 12h14",
    check: "M4.5 12.5l5 5L19.5 7",
    // Two people: shared with friends.
    friends: "M9 11.5a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7ZM2.5 19.5a6.5 6.5 0 0 1 13 0M16 4.8a3.5 3.5 0 0 1 0 6.4M18 13.6a6.5 6.5 0 0 1 3.5 5.9",
    artist: "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8ZM4.5 20a7.5 7.5 0 0 1 15 0",
    external: "M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5",
    // Sliders: search with more than words (Advanced search; Settings' old icon).
    tune: "M4 6h9M17 6h3M4 12h3M11 12h9M4 18h11M19 18h1M15 4v4M9 10v4M17 16v4",
    // A small downward chevron: opens more fields under a box.
    chevron: "M7 10l5 5 5-5",
    // Real arrows (the order of a list), unlike the chevrons that open and close.
    up: "M12 19V5M6 11l6-6 6 6",
    down: "M12 5v14M6 13l6 6 6-6",
    undo: "M9 14 4 9l5-5M4 9h11a5 5 0 0 1 0 10h-3",
    // Two swords crossed (battle mode).
    battle: "M4 4l16 16M13.5 19.5l6-6M20 4L4 20M10.5 19.5l-6-6",
    // A dot sending out signals.
    scrobble: "M12 13.5a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3ZM8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7M5.5 5.5a9 9 0 0 0 0 13M18.5 5.5a9 9 0 0 1 0 13",
    // Discord's own mark (Simple Icons, CC0), drawn solid.
    discord: "M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z",
    // The menu icons: one family, 24px, 2px strokes, no fills.
    "playlist-add": "M3 6h12M3 11h12M3 16h6M18 13v7M14.5 16.5h7",
    "folder-add": "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7ZM12 10.5v5M9.5 13h5",
    trash: "M4 7h16M10 11v5M14 11v5M6 7l1 13h10l1-13M9 7V4h6v3",
    star: "M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8L3.5 9.7l5.9-.9L12 3.5Z",
    disc: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18ZM12 14.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5Z",
    info: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18ZM12 11v5M12 8v.01",
    resolve: "M10 19l-6.4-6.4a2 2 0 0 1-.6-1.4V5a2 2 0 0 1 2-2h6.2a2 2 0 0 1 1.4.6L19 10M7.5 7.5v.01M13 17l3 3 5.5-6",
    edit: "M4 20h4L19 9l-4-4L4 16v4ZM13.5 6.5l4 4",
    export: "M12 15V4m0 0L8 8m4-4 4 4M5 14v5h14v-5",
    locate: "M12 3v4M12 17v4M3 12h4M17 12h4M12 15.5a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7Z",
    stop: "M7 7h10v10H7z",
    link: "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1",
    // Files sorted into folders (Organize files).
    organize: "M5 3.5v13a2 2 0 0 0 2 2h4M5 8h6M14 5h6.5v6H14zM14 15.5h6.5v6H14z",
    // A label: a song's details (Look up metadata).
    tag: "M3 5a2 2 0 0 1 2-2h6.2a2 2 0 0 1 1.4.6l7.8 7.8a2 2 0 0 1 0 2.8l-6.2 6.2a2 2 0 0 1-2.8 0L3.6 12.6a2 2 0 0 1-.6-1.4V5ZM7.5 7.5v.01",
    // A song at the top of the list, not the Next button's skip.
    "play-next": "M4 3.5v8l6.5-4-6.5-4ZM14.5 7.5H20M4 15.5h16M4 20.5h16",
    import: "M13 4h5a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-5M3.5 12H14M10 8l4 4-4 4",
    "playlist-remove": "M3 6h12M3 11h12M3 16h6M14 16.5h7.5",
    // A folder on this PC; the plain one is a playlist folder.
    "folder-open":
      "M3 18V7a2 2 0 0 1 2-2h4l2 2h6a2 2 0 0 1 2 2v1.5M3 18l2.6-6.3a2 2 0 0 1 1.9-1.2H21.5l-2.8 7.2a2 2 0 0 1-1.9 1.3H4a1 1 0 0 1-1-1",
    "folder-out": "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7ZM12 16v-5.5M9.5 13l2.5-2.5 2.5 2.5",
    sort: "M4 7h16M4 12h11M4 17h6",
    grid: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z",
    list: "M9 6h11M9 12h11M9 18h11M4 6h.01M4 12h.01M4 18h.01",
    "compact-list": "M4 6h16M4 10h16M4 14h16M4 18h16",
    "compact-grid": "M4 4h4v4H4zM10 4h4v4h-4zM16 4h4v4h-4zM4 10h4v4H4zM10 10h4v4h-4zM16 10h4v4h-4zM4 16h4v4H4zM10 16h4v4h-4zM16 16h4v4h-4z",
    columns: "M4 5h16v14H4zM9.3 5v14M14.7 5v14",
    // The other half of "plus": a little less (a line's time, 0.1 s at a go).
    less: "M5 12h14",
    // A sheet of words, one line sung after the other.
    lyrics: "M4 5h13M4 10h8M4 15h16M4 20h6",
    // A screen with a play mark: the song's music video.
    video: "M3 6h18v12H3zM10 9l5 3-5 3V9Z",
    image: "M4 5h16v14H4zM4 16l5-5 4 4 2-2 5 5M9 9.5a1 1 0 1 0 0-.01",
    search: "M11 18a7 7 0 1 1 0-14 7 7 0 0 1 0 14ZM20 20l-4-4",
    // Five upright bars, like the waveform strip it turns on
    // . Gaps as wide as the bars, so they stay apart at 16px.
    waveform: "M4 10v4M8 6.5v11M12 4v16M16 8v8M20 10.5v3",
    // A bookmark: saved for later.
    // A clock face with a hand turning back: what was played.
    stats: "M4 20.5h16M7 20v-7M12 20V4.5M17 20v-11",
    history: "M4 12a8.5 8.5 0 1 0 2.6-6.1L3.5 9M3.5 4v5h5M12.5 7.5V12l3 2",
    later: "M6.5 3.5h11v17L12 16l-5.5 4.5v-17Z",
    // A compass: somewhere new (Discover).
    discover: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18ZM15.8 8.2l-2.2 5.4-5.4 2.2 2.2-5.4 5.4-2.2Z",
    // Edit layout: a handle to drag by, shown or hidden, and a window's panels.
    grip: "M9 6v.01M15 6v.01M9 12v.01M15 12v.01M9 18v.01M15 18v.01",
    eye: "M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12ZM12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z",
    layout: "M4 4h16v16H4zM4 15h16M10 4v11",
    pin: "M8 4h8M9.5 4v6l-3 4h11l-3-4V4M12 14v6",
    playlist: "M3 6h12M3 11h12M3 16h7M20 5v11a2.5 2.5 0 1 1-2.5-2.5H20",
    // The playlist lines with a bolt: it fills itself.
    autoplaylist: "M3 6h9M3 11h6M3 16h6M18.5 4l-4.5 7h5.5L14.5 20",
    folder: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7Z",
    // A gear (the sliders went to Advanced search).
    settings: "M12 9a3 3 0 1 0 0 6 3 3 0 1 0 0-6ZM19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z",
  };

  const shape = $derived(isOff(name) ? OFF[name] : name);
  const solid = $derived(shape === "discord");
  // The mask that leaves a gap around the slash. Its own id each time: one
  // shared with an icon that's hidden would stop working.
  const cut = $props.id();
</script>

<svg class="icon {size}" class:bold={name === "check"} class:filled={filled || name === "more"} class:solid viewBox="0 0 24 24" aria-hidden="true">
  {#if isOff(name)}
    <!-- Lines need a wider gap than a solid shape for it to show. -->
    <mask id={cut} maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="24">
      <rect width="24" height="24" fill="white" stroke="none" />
      <path d="M4 4l16 16" stroke="black" stroke-width={solid ? 4.5 : 6.5} stroke-linecap="round" />
    </mask>
    <path d={paths[shape]} mask={`url(#${cut})`} />
    <path class="slash" d="M4 4l16 16" />
  {:else}
    <path d={paths[shape]} />
  {/if}
</svg>

<style>
  .icon {
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  /* A tick is two short lines: at the usual width it looks broken. */
  .bold {
    stroke-width: 3;
  }
  .filled {
    fill: currentColor;
  }
  /* Drawn as one shape with holes, not as lines. */
  .solid {
    fill: currentColor;
    fill-rule: evenodd;
    stroke: none;
  }
  .slash {
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
  }
  .sm {
    width: var(--icon-sm);
    height: var(--icon-sm);
  }
  .md {
    width: var(--icon-md);
    height: var(--icon-md);
  }
</style>
