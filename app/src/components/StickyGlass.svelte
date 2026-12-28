<script lang="ts">
  // Goes first inside a bar that stays put while a list scrolls under it. In
  // a glass surface a see-through bar would show the rows, so this
  // paints the window's backdrop again, exactly in place and only as big as
  // the bar: at rest nothing shows, and the rows go out of sight under it.
  // (A blur can't do it: near its edges the rows show through.)
  // `floating` is for a whole panel that lies over the page: the same cover
  // shows in it as in one beside the page. The panel brings its own tint.
  import { useGlass } from "../lib/glass";
  import GlassBackdrop from "./GlassBackdrop.svelte";

  let { floating = false }: { floating?: boolean } = $props();

  const glass = useGlass();
</script>

{#if glass?.on}
  <div class="pane" class:floating aria-hidden="true"><GlassBackdrop art={glass.art} panel={!floating} /></div>
{/if}

<style>
  .pane {
    position: absolute;
    inset: 0;
    z-index: -1;
    clip-path: inset(0);
    pointer-events: none;
  }
  .floating {
    clip-path: inset(0 round var(--radius-lg));
  }
</style>
