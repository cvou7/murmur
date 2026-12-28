<script lang="ts">
  // "Let this PC time it", under Time it's own start button. It
  // needs a one-time download, asked for here; then it runs for this song
  // when asked, and its times go onto the lines to check and save.
  import Said from "./Said.svelte";
  import { onMount, untrack } from "svelte";
  import { ApiError } from "../lib/api";
  import { megabytes, type AutoStatus, type LyricsSong, type LyricsStore } from "../lib/lyrics.svelte";

  let {
    lyrics,
    song: asked,
    words,
    use,
  }: {
    lyrics: LyricsStore;
    song: LyricsSong;
    /** The lines with words, as they are now. */
    words: string[];
    /** Puts times on the lines; how many got one, or null for other words. */
    use: (words: string[], times: (number | null)[]) => number | null;
  } = $props();

  // svelte-ignore state_referenced_locally
  const song = untrack(() => asked);
  const POLL_MS = 1000;

  let status = $state<AutoStatus | null>(null);
  let error = $state<string | null>(null);
  let outcome = $state<string | null>(null);
  /** This PC can't be asked about the song: it has no file to listen to. */
  let fileless = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let gone = false;
  let taking = false;

  const fail = (e: unknown) => (error = e instanceof ApiError ? e.message : String(e));

  /** The run, and what these words need downloaded. */
  async function current(): Promise<AutoStatus> {
    const [s, files] = await Promise.all([lyrics.autoStatus(song), lyrics.autoNeeds(words)]);
    return { ...s, files };
  }

  async function took(s: AutoStatus) {
    status = s;
    const job = s.job;
    if (job && job.state !== "running" && !taking) {
      taking = true;
      if (job.state === "failed") error = job.error;
      else {
        const filled = use(job.lines, job.times);
        const none = job.times.every((t) => t == null);
        if (filled == null) outcome = "The words changed while it listened, so nothing was timed.";
        else if (none) outcome = "These words couldn't be matched to the singing, so nothing was timed.";
        else
          outcome = `Timed ${filled} of ${job.lines.length} lines. The rest it wasn't sure of. Play it back, fix any, then Save.`;
      }
      // Taken (or told why not): the run is done with.
      status = await lyrics.autoStop(song).then(current).catch(() => s);
      taking = false;
    }
    again();
  }

  /** Asks again while something is moving. */
  function again() {
    clearTimeout(timer);
    if (gone || !status) return;
    if (status.files.downloaded != null || status.job?.state === "running" || status.busy)
      timer = setTimeout(() => void current().then(took, fail), POLL_MS);
  }

  async function ask(what: () => Promise<unknown>) {
    error = null;
    outcome = null;
    try {
      await what();
      await took(await current());
    } catch (e) {
      fail(e);
    }
  }

  onMount(() => {
    if (song.kind !== "track") fileless = true;
    // No file (not downloaded, or left the library): say so.
    else void current().then(took, () => (fileless = true));
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  });
</script>

{#if fileless}
  <p class="auto">Download the song to have this computer time it automatically.</p>
{:else if status?.files.supported}
  <div class="auto" role="group" aria-label="Time automatically">
    {#if status.job?.state === "running"}
      <progress max="1" value={status.job.progress} aria-label="Timing the song"></progress>
      <p>
        Listening to the song, {Math.round(status.job.progress * 100)}%. It takes a few minutes, and goes on if you close
        this.
      </p>
      <button onclick={() => void ask(() => lyrics.autoStop(song))}>Stop</button>
    {:else if status.files.downloaded != null}
      <progress max={status.files.size} value={status.files.downloaded} aria-label="Downloading"></progress>
      <p>Downloading, {megabytes(status.files.downloaded)} of {megabytes(status.files.size)}.</p>
    {:else if !status.files.installed}
      <p>This PC can time it for you. That needs a one-time download of {megabytes(status.files.size)}.</p>
      <button onclick={() => void ask(() => lyrics.autoDownload(words))}>Download</button>
    {:else if status.busy}
      <p>Another song is being timed.</p>
    {:else}
      <p>This PC can time it for you. It takes a few minutes, and leaves lines it isn't sure of for you.</p>
      <button disabled={!words.length} onclick={() => void ask(() => lyrics.autoStart(song, words))}
        >Time it automatically</button
      >
    {/if}
    {#if outcome}<p class="outcome" role="status">{outcome}</p>{/if}
    {#if error ?? status.files.error}<p class="error" role="alert"><Said text={error ?? status.files.error} /></p>{/if}
  </div>
{/if}

<style>
  .auto {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  p {
    flex: 1;
    min-width: 0;
    margin: 0;
  }
  progress {
    width: 100%;
    accent-color: var(--color-primary-bg);
  }
  button {
    height: var(--pill-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
  }
  button:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .outcome,
  .error {
    flex-basis: 100%;
  }
  .error {
    color: var(--color-danger);
  }
</style>
