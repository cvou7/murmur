<script lang="ts">
  // Which version this is, and, in builds that can update, checking for one.
  // Only the desktop app knows these, so nothing shows in a plain browser.
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import { appInfo, checkForUpdate, installUpdate, type AppInfo } from "../lib/updates";

  let info = $state<AppInfo | null>(null);
  let newer = $state<string | null>(null);
  let message = $state<string | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);

  onMount(async () => {
    try {
      info = await appInfo();
    } catch {
      /* an older shell: no section */
    }
  });

  async function run(job: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await job();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  const check = () =>
    run(async () => {
      message = null;
      newer = await checkForUpdate();
      if (!newer) message = "You have the latest version.";
    });
</script>

{#if info}
  <div class="group">
    <section aria-labelledby="about-heading">
      <h3 id="about-heading">About</h3>
      <p class="hint">Murmur {info.version}</p>
      {#if info.updates}
        <div class="actions">
          {#if newer}
            <button class="primary" disabled={busy} onclick={() => void run(installUpdate)}>Install {newer}</button>
            <span class="detail">Murmur closes, installs and opens again.</span>
          {:else}
            <button class="ghost" disabled={busy} onclick={check}>{busy ? "Checking…" : "Check for updates"}</button>
            {#if message}<span class="detail" role="status">{message}</span>{/if}
          {/if}
        </div>
        {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
      {/if}
    </section>
  </div>
{/if}
