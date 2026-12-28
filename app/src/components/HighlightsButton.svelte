<script lang="ts">
  // The one place for highlights, beside the player bar's seek bar: mark and
  // edit them, play only them, remove them. Lit while only highlights play.
  import { useHighlights } from "../lib/highlights.svelte";
  import { withoutPart, type Part } from "../lib/parts";
  import { formatTime, type Player } from "../lib/player.svelte";
  import type { QueueItem } from "../lib/types";
  import Icon from "./Icon.svelte";
  import RowMenu, { divider, type MenuEntry } from "./RowMenu.svelte";

  let { player, song, parts }: { player: Player; song: QueueItem; parts: Part[] } = $props();

  const highlights = useHighlights()!;
  const only = $derived(player.view?.highlights_only ?? false);
  const marking = $derived(highlights.isMarking(song));
  let menu = $state<{ x: number; y: number } | null>(null);

  // Marking is for the song it was started on; Escape gives it up.
  $effect(() => {
    if (highlights.marking && !highlights.isMarking(song)) highlights.stopMarking();
  });

  const items = $derived.by((): MenuEntry[] => {
    const [s, now] = [song, parts];
    const list: MenuEntry[] = [
      { label: now.length ? "Edit highlights" : "Mark a highlight", run: () => highlights.mark(s) },
      { label: "Play only highlights", on: only, run: () => void player.setHighlightsOnly(!only) },
    ];
    if (now.length) list.push(divider);
    for (const [i, [a, b]] of now.entries())
      list.push({
        label: `Remove highlight ${formatTime(a)} – ${formatTime(b)}`,
        icon: "trash",
        run: () => void highlights.save(s, withoutPart(now, i), "Removed a highlight"),
      });
    if (now.length > 1)
      list.push({ label: "Remove all highlights", run: () => void highlights.save(s, [], "Removed the highlights") });
    return list;
  });

  function press(e: MouseEvent) {
    if (marking) return highlights.stopMarking();
    if (menu) return void (menu = null);
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.top };
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && highlights.stopMarking()} />

<button
  class:on={only || marking}
  title={only ? "Highlights (playing only highlights)" : "Highlights"}
  aria-label="Highlights"
  aria-haspopup="menu"
  onclick={press}
>
  <Icon name="highlight" size="sm" />
</button>
{#if menu}
  <RowMenu x={menu.x} y={menu.y} {items} onClose={() => (menu = null)} />
{/if}

<style>
  button {
    display: inline-flex;
    flex: none;
    padding: var(--space-1);
    border: none;
    background: none;
    color: var(--color-text-secondary);
  }
  button:hover {
    color: var(--color-text);
  }
  button.on {
    color: var(--accent, var(--color-accent-fallback));
  }
</style>
