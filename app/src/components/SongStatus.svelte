<script lang="ts">
  // A song's status as one small mark (28), so it lines up down
  // the list. Where it comes from is its own Source column (SourceMark);
  // Status and source are separate.
  //   Downloaded:  a solid circle with a down arrow (kept on this PC)
  //   In library, streamed only: a faint outline cloud
  //   Not in the library: nothing
  //   Waiting:     three dots;  Downloading: a ring that fills
  //   Failed:      a red mark that tries again on click
  // Hovering a row that isn't downloaded shows a download arrow when
  // downloading is possible there.
  import type { ResultStatus } from "../lib/search";
  import type { Site } from "../lib/types";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";

  let {
    status,
    site,
    format = null,
    title = "",
    playlists = [],
    onDownload,
  }: {
    status: ResultStatus;
    /** Where the song comes from, when it's a site. */
    site: Site | null;
    /** The file's format, for the tooltip of a saved song. */
    format?: string | null;
    /** The song's title, for screen readers. */
    title?: string;
    /** Names of the user's playlists that hold the song, for the tooltip. */
    playlists?: string[];
    /** Downloads the song; absent when downloads are off. */
    onDownload?: () => void;
  } = $props();

  // The two marks, in one place so they're easy to change.
  /** A solid disc with a down arrow cut out of it. */
  const DOWNLOADED =
    "M12 3a9 9 0 1 0 0 18 9 9 0 1 0 0-18Zm-.9 4.5h1.8v6l2.2-2.2 1.3 1.3L12 17l-4.4-4.4 1.3-1.3 2.2 2.2Z";
  /** A cloud's outline. */
  const STREAMED = "M7.5 18h9.25a3.75 3.75 0 0 0 .6-7.45A5.25 5.25 0 0 0 7.3 9.3 4.35 4.35 0 0 0 7.5 18Z";

  const siteName = $derived(site === "soundcloud" ? "SoundCloud" : site === "youtube" ? "YouTube Music" : null);
  const tip = $derived.by(() => {
    switch (status.kind) {
      case "local":
        return ["Saved on this computer", format ? format.toUpperCase() : null, siteName ? `from ${siteName}` : null]
          .filter(Boolean)
          .join(" · ");
      case "streaming":
        return `Streaming from ${siteName ?? "the web"}${onDownload ? " · Click to keep a copy" : ""}`;
      case "failed":
        return `Download failed${onDownload ? " · Click to try again" : ""}`;
      case "downloading":
        return status.label;
      default:
        return "";
    }
  });
  const held = $derived(
    playlists.length ? `In ${playlists.length} ${playlists.length === 1 ? "playlist" : "playlists"}: ${playlists.join(", ")}` : "",
  );
  const fullTip = $derived([tip, held].filter(Boolean).join("\n"));
  const label = $derived(title ? `${title}: ${fullTip}` : fullTip);
  // The ring's length: 2πr with r = 9 in a 24 box.
  const RING = 2 * Math.PI * 9;

  function run(e: MouseEvent) {
    e.stopPropagation();
    onDownload?.();
  }
</script>

{#snippet filled()}
  <svg class="glyph" viewBox="0 0 24 24" aria-hidden="true"><path d={DOWNLOADED} fill="currentColor" fill-rule="evenodd" /></svg>
{/snippet}
{#snippet outline()}
  <svg class="glyph faint" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"
    ><path d={STREAMED} /></svg
  >
{/snippet}

<span class="marks" title={fullTip}>
  <span class="slot">
    {#if status.kind === "local"}
      <span class="mark saved" role="img" aria-label={label}>{@render filled()}</span>
    {:else if (status.kind === "streaming" || status.kind === "none") && onDownload}
      <button class="mark swap" aria-label={`Download ${title}`.trim()} title={status.kind === "none" ? "Download" : undefined} onclick={run} ondblclick={(e) => e.stopPropagation()}>
        <span class="rest">{#if status.kind === "streaming"}{@render outline()}{/if}</span>
        <span class="get"><Icon name="download" size="sm" /></span>
      </button>
    {:else if status.kind === "streaming"}
      <span class="mark" role="img" aria-label={label}>{@render outline()}</span>
    {:else if status.kind === "downloading" && status.waiting}
      <span class="mark"><Loading label={label} /></span>
    {:else if status.kind === "downloading"}
      <span class="mark" role="img" aria-label={label}>
        <svg class="ring" viewBox="0 0 24 24" aria-hidden="true">
          <circle class="track" cx="12" cy="12" r="9" />
          {#if status.progress != null}
            <circle class="fill" cx="12" cy="12" r="9" stroke-dasharray={RING} stroke-dashoffset={RING * (1 - status.progress)} />
          {:else}
            <circle class="fill spin" cx="12" cy="12" r="9" stroke-dasharray={`${RING / 4} ${RING}`} />
          {/if}
        </svg>
      </span>
    {:else if status.kind === "failed" && onDownload}
      <button class="mark swap failed" aria-label={`Try downloading ${title} again`.replace("  ", " ")} onclick={run} ondblclick={(e) => e.stopPropagation()}>
        <span class="rest"><Icon name="warning" size="sm" /></span>
        <span class="get"><Icon name="retry" size="sm" /></span>
      </button>
    {:else if status.kind === "failed"}
      <span class="mark failed" role="img" aria-label={label}><Icon name="warning" size="sm" /></span>
    {/if}
  </span>
</span>

<style>
  .marks {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
  }
  .slot {
    width: var(--status-mark);
    height: var(--status-mark);
    display: grid;
    place-items: center;
  }
  .mark {
    position: relative;
    width: var(--status-mark);
    height: var(--status-mark);
    display: grid;
    place-items: center;
    padding: 0;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-tertiary);
  }
  .saved {
    color: var(--color-text);
  }
  .glyph {
    width: var(--icon-sm);
    height: var(--icon-sm);
  }
  .faint {
    opacity: 0.6;
  }
  /* The resting mark gives way to its action on hover (of the row too). */
  .rest,
  .get {
    grid-area: 1 / 1;
    display: grid;
    place-items: center;
    transition: opacity var(--duration-fast) var(--ease);
  }
  .get {
    opacity: 0;
  }
  :global(.row:hover) .swap .rest,
  .swap:hover .rest,
  .swap:focus-visible .rest {
    opacity: 0;
  }
  :global(.row:hover) .swap .get,
  .swap:hover .get,
  .swap:focus-visible .get {
    opacity: 1;
  }
  :global(.row:hover) .swap {
    color: var(--color-text-secondary);
  }
  .swap:hover,
  .swap:focus-visible {
    background: var(--color-surface-active);
    color: var(--color-text);
  }
  .failed,
  :global(.row:hover) .swap.failed {
    color: var(--color-danger);
  }
  .swap.failed:hover {
    color: var(--color-danger-hover);
  }
  .ring {
    width: var(--icon-sm);
    height: var(--icon-sm);
    transform: rotate(-90deg);
  }
  .ring circle {
    fill: none;
    stroke-width: 3;
  }
  .ring .track {
    stroke: var(--color-progress-track);
  }
  .ring .fill {
    stroke: var(--color-text-secondary);
    stroke-linecap: round;
    transition: stroke-dashoffset var(--duration-normal) var(--ease);
  }
  .ring .spin {
    transform-origin: 50% 50%;
    animation: spin var(--duration-sweep) linear infinite;
  }
  .mark :global(.dots) {
    transform: scale(0.75);
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
