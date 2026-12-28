<script lang="ts">
  // Looks for a newer version at start and every few hours after, and offers
  // it. Nothing is installed until Install is pressed, because installing
  // closes the app.
  import DownloadProgress from "./DownloadProgress.svelte";
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import { appInfo, checkForUpdate, installUpdate, type UpdateProgress } from "../lib/updates";

  let version = $state<string | null>(null);
  let installing = $state(false);
  let error = $state<string | null>(null);
  let progress = $state<UpdateProgress | null>(null);

  // A check that fails is tried again soon: at start the network or a VPN may
  // not be up yet. After these, it waits for the next regular one.
  const RETRIES = [30_000, 120_000, 600_000];
  const RECHECK = 4 * 3_600_000;
  /** The version Later was pressed on: not offered again until the next start. */
  let dismissed: string | null = null;

  onMount(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let gone = false;
    let failures = 0;
    async function look() {
      let wait = RECHECK;
      try {
        const found = await checkForUpdate();
        failures = 0;
        if (!installing && found !== dismissed) version = found;
      } catch {
        // The shell logs why. Settings can also check by hand.
        wait = RETRIES[failures++] ?? RECHECK;
      }
      if (!gone) timer = setTimeout(look, wait);
    }
    void (async () => {
      try {
        if ((await appInfo())?.updates && !gone) await look();
      } catch {
        /* an older shell: nothing to look with */
      }
    })();
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  });

  function later() {
    dismissed = version;
    version = null;
  }

  async function install() {
    installing = true;
    error = null;
    try {
      await installUpdate((p) => (progress = p));
    } catch (e) {
      error = String(e);
      installing = false;
      progress = null;
    }
  }
</script>

{#if version}
  <aside class="notice" aria-live="polite">
    <p class="title">Murmur {version} is ready</p>
    <p class="note">Installing closes Murmur and opens it again, so the music stops for a moment.</p>
    {#if progress}<DownloadProgress {progress} />{/if}
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
    <div class="buttons">
      <button class="ghost" disabled={installing} onclick={later}>Later</button>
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
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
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
