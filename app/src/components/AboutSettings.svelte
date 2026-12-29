<script lang="ts">
  // Which version this is, checking for a newer one in builds that can update,
  // and sending feedback. Only the desktop app knows these, so nothing shows in a plain browser.
  import DownloadProgress from "./DownloadProgress.svelte";
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import { copyDetails, details, openFeedback, systemName } from "../lib/feedback";
  import { appInfo, checkForUpdate, installUpdate, type AppInfo, type UpdateProgress } from "../lib/updates";
  import { openWhatsNew } from "../lib/whatsnew.svelte";

  let info = $state<AppInfo | null>(null);
  let newer = $state<string | null>(null);
  let message = $state<string | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let progress = $state<UpdateProgress | null>(null);
  let system = $state<string | null>(null);
  let copied = $state<string | null>(null);
  let failed = $state<string | null>(null);

  const line = $derived(info && system ? details(info.version, system) : null);

  onMount(async () => {
    try {
      info = await appInfo();
    } catch {
      /* an older shell: no section */
    }
    system = await systemName();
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

  const install = () =>
    run(async () => {
      try {
        await installUpdate((p) => (progress = p));
      } finally {
        progress = null;
      }
    });

  async function send(text: string) {
    failed = null;
    copied = null;
    try {
      if (await openFeedback(text)) copied = "Copied, ready to paste";
    } catch (e) {
      failed = String(e);
    }
  }

  async function copy(text: string) {
    copied = null;
    copied = (await copyDetails(text)) ? "Copied" : "Couldn't copy";
  }
</script>

{#if info}
    <section aria-labelledby="about-heading">
      <h3 id="about-heading">About</h3>
      <p class="hint">Murmur {info.version}</p>
      <div class="actions">
        <button class="ghost" onclick={() => openWhatsNew(info!.version)}>What's new</button>
      </div>
      {#if info.updates}
        <div class="actions">
          {#if newer}
            <button class="primary" disabled={busy} onclick={() => void install()}>Install {newer}</button>
            <span class="detail">Murmur closes, installs and opens again.</span>
          {:else}
            <button class="ghost" disabled={busy} onclick={check}>{busy ? "Checking…" : "Check for updates"}</button>
            {#if message}<span class="detail" role="status">{message}</span>{/if}
          {/if}
        </div>
        {#if progress}<DownloadProgress {progress} />{/if}
        {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
      {/if}
      {#if line}
        <div class="setting" data-words="bug idea report problem issue github help">
          <span class="label">Feedback</span>
          <span class="detail">
            Send feedback opens GitHub in your browser and copies the line below, to paste into a bug report. Nothing is sent
            until you submit it there, and issues are public. No GitHub account? Copy the details and send them with your
            message.
          </span>
          <span class="detail">The line, with nothing else in it: <strong>{line}</strong></span>
          <div class="actions">
            <button class="ghost" onclick={() => void send(line)}>Send feedback</button>
            <button class="ghost" onclick={() => void copy(line)}>Copy details</button>
            {#if copied}<span class="detail" role="status">{copied}</span>{/if}
          </div>
          {#if failed}<p class="error" role="alert"><Said text={failed} /></p>{/if}
        </div>
      {/if}
    </section>
{/if}
