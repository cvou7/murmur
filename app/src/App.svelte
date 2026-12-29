<script lang="ts">
  import BrowserGuard from "./components/BrowserGuard.svelte";
  import { onMount } from "svelte";
  import { connect } from "./lib/backend";
  import { View } from "./lib/view.svelte";
  import { Appearance, layTokens, provideAppearance } from "./lib/appearance.svelte";
  import TopBar from "./components/TopBar.svelte";
  import Connecting from "./components/Connecting.svelte";
  import Shell from "./components/Shell.svelte";
  import Welcome from "./components/Welcome.svelte";
  import UpdateNotice from "./components/UpdateNotice.svelte";
  import WhatsNew from "./components/WhatsNew.svelte";

  const view = new View();
  const appearance = provideAppearance(new Appearance(view));
  let modules = $state<string[] | null>(null);
  let error = $state<string | null>(null);

  async function start() {
    error = null;
    try {
      const c = await connect();
      modules = c.modules;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
  }

  // The look is tokens on the page. Before anything draws, so what paints with
  // them (the waveform) already finds the new ones.
  $effect.pre(() => {
    document.documentElement.dataset.surface = view.surface;
    document.documentElement.dataset.corners = view.corners;
    layTokens(appearance.look.tokens);
  });

  onMount(start);
</script>

<BrowserGuard />

<div class="app" class:night={appearance.night}>
  {#if modules}
    <Shell {view} {modules} />
    <!-- A new install's first start. Changed folders reload the lists. -->
    <Welcome {modules} onChanged={() => location.reload()} />
    <WhatsNew />
    <UpdateNotice />
  {:else}
    <TopBar />
    <Connecting {error} onRetry={start} />
  {/if}
</div>

<style>
  .app {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
</style>
