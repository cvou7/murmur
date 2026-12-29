<script lang="ts">
  // The song credits module's switch. Shown only with the module on.
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import Switch from "./Switch.svelte";
  import { ApiError } from "../lib/api";
  import { useSongCredits } from "../lib/songcredits.svelte";

  const credits = useSongCredits();
  let error = $state<string | null>(null);

  async function set(change: Promise<void> | undefined) {
    try {
      await change;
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
      <Switch checked={credits.enabled} onchange={(on) => void set(credits.setEnabled(on))}>
        <span class="label">Show song credits</span>
        <span class="detail">Producers, writers and engineers in Now Playing and Song info, from your files, the song's page and MusicBrainz.</span>
      </Switch>
    </div>
    {#if credits.enabled && credits.lookAll}
      {@const all = credits.lookAll}
      <div class="toggle-row">
        <Switch checked={all.on} onchange={(on) => void set(credits.setLookAll(on))}>
          <span class="label">Look up every song</span>
          <span class="detail">
            Finds more producers for artist pages, search and auto playlists. Asks each song's page and MusicBrainz slowly in the background, so a big library takes hours. Otherwise a song is looked up when you open its credits.
            {#if all.on}
              {all.left ? `${all.left.toLocaleString()} of ${all.total.toLocaleString()} songs left.` : "Every song is looked up."}
            {/if}
          </span>
        </Switch>
      </div>
    {/if}
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
  </section>
{/if}
