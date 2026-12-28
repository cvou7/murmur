<script lang="ts">
  // Highlights' two switches (Settings > Playback).
  import { onMount } from "svelte";
  import { useHighlights } from "../lib/highlights.svelte";
  import Switch from "./Switch.svelte";

  const parts = useHighlights();
  onMount(() => void parts?.loadSettings());
</script>

{#if parts?.settings}
  <section aria-labelledby="parts-heading">
    <h3 id="parts-heading">Highlights</h3>
    <div class="toggle-row">
      <Switch checked={parts.settings.skip} onchange={(on) => void parts.change({ skip: on })}>
        <span class="label">Jump to highlights</span>
        <span class="detail">Songs with a highlight play from there. To mark one, use the highlights button beside the seek bar.</span>
      </Switch>
    </div>
    <div class="toggle-row">
      <Switch checked={parts.settings.keep_playing} onchange={(on) => void parts.change({ keep_playing: on })}>
        <span class="label">Keep playing after a highlight</span>
        <span class="detail">Play the rest of the song instead of going to the next one.</span>
      </Switch>
    </div>
  </section>
{/if}
