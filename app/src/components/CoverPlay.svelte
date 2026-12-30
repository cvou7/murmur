<script lang="ts">
  // The play button that shows over a cover in the library panel while its row
  // is hovered. It lies beside the row's button, not inside it, and takes the
  // row's place for drags and the right-click menu where it covers it.
  import Icon from "./Icon.svelte";

  let {
    name,
    playing,
    grid,
    depth = 0,
    onClick,
    onMenu,
    onDragStart,
    onDragEnd,
    drop,
  }: {
    name: string;
    playing: boolean;
    /** The cover fills the top of a tile, rather than starting a row. */
    grid: boolean;
    /** How many folders in the row is. */
    depth?: number;
    onClick: () => void;
    onMenu: (e: MouseEvent) => void;
    onDragStart?: (e: DragEvent) => void;
    onDragEnd?: () => void;
    /** The row's drop target, so songs dropped on the cover land the same. */
    drop?: string;
  } = $props();
</script>

<button
  class="cover-play"
  class:grid
  style:--depth={depth}
  title={playing ? "Pause" : "Play"}
  aria-label={`${playing ? "Pause" : "Play"} ${name} in the library`}
  draggable={onDragStart ? "true" : "false"}
  onclick={onClick}
  oncontextmenu={onMenu}
  ondragstart={onDragStart}
  ondragend={onDragEnd}
  data-drop={drop}
>
  <Icon name={playing ? "pause" : "play"} size="sm" filled />
</button>

<style>
  .cover-play {
    position: absolute;
    top: 50%;
    left: calc(var(--space-3) + var(--space-5) * var(--depth));
    width: var(--art-sm);
    height: var(--art-sm);
    transform: translateY(-50%);
    display: grid;
    place-items: center;
    padding: 0;
    border: none;
    border-radius: var(--radius-art);
    background: var(--color-art-overlay);
    color: var(--color-on-overlay);
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease);
  }
  .grid {
    top: var(--space-2);
    left: var(--space-3);
    width: calc(100% - 2 * var(--space-3));
    height: auto;
    aspect-ratio: 1;
    transform: none;
  }
  :global(.play-host:hover) > .cover-play,
  .cover-play:focus-visible {
    opacity: 1;
  }
</style>
