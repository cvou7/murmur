<script lang="ts">
  // What was played or added on today's date in earlier years. Nothing is
  // drawn when there's nothing.
  import { useMenus } from "../lib/entitymenu.svelte";
  import { onMount } from "svelte";
  import { get, songArt } from "../lib/api";
  import { usePlayer } from "../lib/player.svelte";
  import { rowSpec } from "../lib/pages";
  import { counted, daySongRow, pastDays, type DaySong, type PastDay } from "../lib/stats";
  import type { Track } from "../lib/types";
  import Cover from "./Cover.svelte";

  let { library }: { library: Map<number, Track> } = $props();

  /** Songs named per year and list before the rest are only counted. */
  const SHOWN = 2;
  const player = usePlayer();
  let days = $state<PastDay[]>([]);

  onMount(() => {
    get<{ days: PastDay[] }>(`/api/stats/days?ranges=${pastDays()}`)
      .then((r) => (days = r.days ?? []))
      // An extra: the rest of the page doesn't wait on it or complain.
      .catch(() => {});
  });

  const lists = (d: PastDay) =>
    [
      { name: "Played", songs: d.played },
      { name: "Added", songs: d.added },
    ].filter((l) => l.songs.length);

  function menu(e: MouseEvent, s: DaySong) {
    const row = daySongRow(s, library);
    if (!row.unavailable) void menus?.song(e, { ...row, ...rowSpec(row) });
  }

  function play(s: DaySong) {
    const row = daySongRow(s, library);
    // A song only a service knows has nothing to play.
    if (!row.unavailable) void player?.playItems([rowSpec(row)]);
  }

  // Null outside the shell; the right-click then does nothing.
  const menus = useMenus();
</script>

{#if days.length}
  <section aria-label="On this day">
    <h2>On this day</h2>
    <div class="years">
      {#each days as d (d.from)}
        <div class="year">
          <h3 class="tabular">{new Date(d.from * 1000).getFullYear()}</h3>
          {#each lists(d) as l (l.name)}
            <p>{l.name} {counted(l.songs.length, "song")}</p>
            {#each l.songs.slice(0, SHOWN) as s, i (i)}
              <button onclick={() => play(s)} oncontextmenu={(e) => menu(e, s)}>
                <Cover src={songArt(daySongRow(s, library))} size="xs" />
                <span class="text">
                  <span>{s.title || "Unknown song"}</span>
                  <small>{s.artist ?? ""}</small>
                </span>
              </button>
            {/each}
            {#if l.songs.length > SHOWN}
              <p>and {l.songs.length - SHOWN} more</p>
            {/if}
          {/each}
        </div>
      {/each}
    </div>
  </section>
{/if}

<style>
  section {
    margin-bottom: var(--space-7);
  }
  h2 {
    margin: 0 0 var(--space-4);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  /* Side by side, scrolling sideways when there are many years. */
  .years {
    display: flex;
    gap: var(--space-4);
    overflow-x: auto;
  }
  .year {
    flex: none;
    width: var(--status-width);
    padding: var(--space-4);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-lg);
    background: var(--color-surface);
  }
  h3 {
    margin: 0;
    font-size: var(--font-size-xl);
    font-weight: var(--font-weight-heavy);
  }
  p {
    margin: var(--space-3) 0 var(--space-2);
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  button {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    width: 100%;
    padding: var(--space-2) 0;
    border: none;
    border-radius: var(--radius-md);
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
  }
  button:hover {
    background: var(--color-surface-hover);
  }
  .text {
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .text span,
  small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
</style>
