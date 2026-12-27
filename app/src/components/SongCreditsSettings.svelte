<script lang="ts">
  // The song credits module's switch. Shown only with the module on.
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import Switch from "./Switch.svelte";
  import { ApiError } from "../lib/api";
  import { useSongCredits } from "../lib/songcredits.svelte";

  const credits = useSongCredits();
  let error = $state<string | null>(null);

  async function set(on: boolean) {
    try {
      await credits?.setEnabled(on);
      error = null;
    } catch (e) {
      error = e instanceof ApiError ? e.message : String(e);
    }
  }

  onMount(() => void credits?.load());
</script>

{#if credits && credits.enabled !== null}
  <section aria-labelledby="song-credits-heading">
    <h3 id="song-credits-heading">Song credits</h3>
    <div class="toggle-row">
      <Switch checked={credits.enabled} onchange={set}>
        <span class="label">Show song credits</span>
        <span class="detail">Producers, writers and engineers in Now Playing and Song info, from your files, the song's page and MusicBrainz.</span>
      </Switch>
    </div>
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
  </section>
{/if}
