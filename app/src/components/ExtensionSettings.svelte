<script lang="ts">
  // The browser extension's settings: connect a browser with a
  // short code, see which ones are connected, and disconnect them. Shown only
  // with the module on.
  import { onMount } from "svelte";
  import Loading from "./Loading.svelte";
  import { openLink } from "../lib/open";
  import { ApiError, del, get, post } from "../lib/api";

  const HOW = "https://cvou7.github.io/murmur/docs/browser-extension.html";

  interface Browser {
    id: number;
    name: string;
    connected_at: string;
  }
  interface State {
    browsers: Browser[];
    /** A code is waiting to be typed in (it runs out after five minutes). */
    waiting: boolean;
  }

  let conn = $state<State | null>(null);
  let code = $state<string | null>(null);
  let note = $state<string | null>(null);
  let error = $state<string | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  const words = (e: unknown) => (e instanceof ApiError ? e.message : String(e));

  async function load() {
    clearTimeout(timer);
    try {
      const before = conn?.browsers.length ?? 0;
      conn = await get<State>("/api/extension");
      error = null;
      if (code && !conn.waiting) {
        code = null;
        note = conn.browsers.length > before ? "Connected." : "That code has run out.";
      }
    } catch (e) {
      error = words(e);
    }
    if (code) timer = setTimeout(load, 1500);
  }

  async function connect() {
    note = null;
    try {
      code = (await post<{ code: string }>("/api/extension/code")).code;
      await load();
    } catch (e) {
      error = words(e);
    }
  }

  async function cancel() {
    code = null;
    clearTimeout(timer);
    try {
      await del("/api/extension/code");
    } catch (e) {
      error = words(e);
    }
  }

  async function disconnect(b: Browser) {
    note = null;
    try {
      await del(`/api/extension/browsers/${b.id}`);
      await load();
    } catch (e) {
      error = words(e);
    }
  }

  onMount(() => {
    void load();
    return () => {
      clearTimeout(timer);
      // Leaving the screen ends a code nobody can see any more.
      if (code) void del("/api/extension/code").catch(() => {});
    };
  });
</script>

<section aria-labelledby="extension-heading">
  <h3 id="extension-heading">Browser extension</h3>
  <p class="hint">
    Add songs, artists and albums from YouTube, YouTube Music and SoundCloud pages. A connected browser can only add
    things. Websites can't reach Murmur.
  </p>
  {#if conn}
    {#if conn.browsers.length > 0}
      <ul class="entries">
        {#each conn.browsers as b (b.id)}
          <li>
            <span>{b.name} · connected {new Date(b.connected_at).toLocaleDateString(undefined, { dateStyle: "medium" })}</span>
            <button class="text-button" aria-label={`Disconnect ${b.name}`} onclick={() => void disconnect(b)}>Disconnect</button>
          </li>
        {/each}
      </ul>
    {/if}
    {#if code}
      <p class="detail">Click Murmur's icon in your browser and type this code:</p>
      <p class="code tabular" aria-label={`Code ${code.split("").join(" ")}`}>{code.slice(0, 3)} {code.slice(3)}</p>
      <div class="actions">
        <button class="ghost" onclick={() => void cancel()}>Cancel</button>
      </div>
    {:else}
      <div class="actions">
        <button class="ghost" onclick={() => void connect()}>Connect a browser…</button>
        <button class="ghost" onclick={() => void openLink(HOW)}>Get the extension</button>
        {#if note}<span class="detail" role="status">{note}</span>{/if}
      </div>
    {/if}
  {:else if !error}
    <Loading label="Loading browser extension settings" />
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</section>

<style>
  .code {
    margin: var(--space-3) 0 0;
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
    user-select: all;
  }
</style>
