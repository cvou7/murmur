<script lang="ts">
  // "Possible match" in a result's status cell: a library song
  // with the same names and length. Never shown as in the library until the
  // user says it's the same song.
  import { post } from "../lib/api";
  import { useLibrary } from "../lib/library.svelte";
  import { formatTime } from "../lib/player.svelte";
  import type { SearchResult } from "../lib/types";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";

  let { r }: { r: SearchResult } = $props();
  const library = useLibrary();
  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);

  async function answer(same: boolean) {
    const p = r.possible;
    if (!p) return;
    try {
      await post("/api/search/match", { url: r.url, source_id: r.source_id || null, track_id: p.track_id, same });
      if (same) r.library = { track_id: p.track_id, downloaded: p.downloaded };
      r.possible = null;
    } catch (e) {
      library.say(e);
    }
  }

  function open(e: MouseEvent) {
    const p = r.possible;
    if (!p) return;
    e.stopPropagation();
    const length = p.duration != null ? ` (${formatTime(p.duration)})` : "";
    const name = `“${p.title}”${p.artist ? ` by ${p.artist}` : ""}${length}`;
    menu = {
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: `Same song as ${name}`, run: () => answer(true) },
        { label: "Not the same song", run: () => answer(false) },
      ],
    };
  }
</script>

{#if r.possible}
  <button
    class="possible"
    title={`Maybe in your library as “${r.possible.title}”${r.possible.artist ? ` by ${r.possible.artist}` : ""}`}
    onclick={open}
    ondblclick={(e) => e.stopPropagation()}>Possible match</button
  >
{/if}

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  .possible {
    padding: var(--space-1) var(--space-3);
    border: var(--border-width) dashed var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    font-size: var(--font-size-xs);
    cursor: pointer;
  }
  .possible:hover {
    color: var(--color-text);
    border-color: var(--color-text-secondary);
  }
</style>
