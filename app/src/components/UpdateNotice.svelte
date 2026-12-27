<script lang="ts">
  // A newer version, offered once per start. Nothing is installed until
  // Install is pressed, because installing closes the app.
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import { appInfo, checkForUpdate, installUpdate } from "../lib/updates";

  let version = $state<string | null>(null);
  let installing = $state(false);
  let error = $state<string | null>(null);

  onMount(async () => {
    try {
      if ((await appInfo())?.updates) version = await checkForUpdate();
    } catch {
      /* offline: Settings can check again */
    }
  });

  async function install() {
    installing = true;
    error = null;
    try {
      await installUpdate();
    } catch (e) {
      error = String(e);
      installing = false;
    }
  }
</script>

{#if version}
  <aside class="notice" aria-live="polite">
    <p class="title">Murmur {version} is ready</p>
    <p class="note">Installing closes Murmur and opens it again, so the music stops for a moment.</p>
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
    <div class="buttons">
      <button class="ghost" disabled={installing} onclick={() => (version = null)}>Later</button>
      <button class="primary" disabled={installing} onclick={install}>{installing ? "Installing…" : "Install"}</button>
    </div>
  </aside>
{/if}

<style>
  .notice {
    position: fixed;
    right: var(--space-5);
    top: calc(var(--titlebar-height) + var(--topbar-height));
    z-index: 15;
    width: var(--notice-width);
    padding: var(--space-5);
    background: var(--color-surface-raised);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  p {
    margin: 0;
  }
  .title {
    font-weight: var(--font-weight-bold);
  }
  .note,
  .error {
    margin-top: var(--space-2);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .error {
    color: var(--color-warning);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-3);
    margin-top: var(--space-4);
  }
  button {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    font-weight: var(--font-weight-bold);
  }
  .ghost {
    background: transparent;
  }
  .ghost:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .primary {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
</style>
