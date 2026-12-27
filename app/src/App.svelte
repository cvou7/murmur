<script lang="ts">
  import BrowserGuard from "./components/BrowserGuard.svelte";
  import { onMount } from "svelte";
  import { connect } from "./lib/backend";
  import { View } from "./lib/view.svelte";
  import TopBar from "./components/TopBar.svelte";
  import Connecting from "./components/Connecting.svelte";
  import Shell from "./components/Shell.svelte";
  import Welcome from "./components/Welcome.svelte";
  import UpdateNotice from "./components/UpdateNotice.svelte";

  const view = new View();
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

  // Corner rounding is one attribute on the page; the tokens do the rest.
  $effect(() => {
    document.documentElement.dataset.corners = view.corners;
  });

  onMount(start);
</script>

<BrowserGuard />

<div class="app">
  {#if modules}
    <Shell {view} {modules} />
    <!-- A new install's first start. Changed folders reload the lists. -->
    <Welcome {modules} onChanged={() => location.reload()} />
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
