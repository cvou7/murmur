<!-- A song row's number. Pointing at the row puts a play button in its place,
     or a pause button on the song that's playing. -->
<script lang="ts">
  import Icon from "./Icon.svelte";
  import { usePlayer } from "../lib/player.svelte";

  let {
    number,
    current,
    title,
    onPlay,
    centered = false,
  }: {
    number: number;
    /** This row's song is the one in the player. */
    current: boolean;
    title: string;
    /** Absent where the song can't be played: the number then stays. */
    onPlay?: () => void;
    centered?: boolean;
  } = $props();

  const player = usePlayer();
  const playing = $derived(current && (player?.playing ?? false));
  const label = $derived(playing ? "Pause" : "Play");

  function click(e: MouseEvent) {
    // The second click of a double-click must not pause what the first started.
    if (e.detail > 1) return;
    if (current) void player?.toggle();
    else onPlay?.();
  }
</script>

<span class="cell" class:centered class:playable={player && onPlay}>
  <span class="number tabular">{#if playing}<Icon name="volume" size="sm" />{:else}{number}{/if}</span>
  {#if player && onPlay}
    <button title={label} aria-label={`${label} ${title}`} onclick={click}>
      <Icon name={playing ? "pause" : "play"} size="sm" filled />
    </button>
  {/if}
</span>

<style>
  /* The number and the button share one spot, so nothing moves on hover. */
  .cell {
    display: grid;
    align-items: center;
    justify-items: end;
  }
  .centered {
    justify-items: center;
  }
  .number,
  button {
    grid-area: 1 / 1;
  }
  .number {
    display: grid;
  }
  button {
    display: grid;
    place-items: center;
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text);
    opacity: 0;
  }
  :global(.row:hover) .playable .number,
  .cell:has(button:focus-visible) .number {
    visibility: hidden;
  }
  :global(.row:hover) button,
  button:focus-visible {
    opacity: 1;
  }
</style>
