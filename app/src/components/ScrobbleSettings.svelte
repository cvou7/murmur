<script lang="ts">
  // Last.fm or ListenBrainz in Settings: connecting the account
  // and what Murmur tells the service. Optional: Murmur keeps its own play log
  // either way, and nothing is sent until you connect.
  import Said from "./Said.svelte";
  import { formatDateTime } from "../lib/dates";
  import { onMount } from "svelte";
  import Switch from "./Switch.svelte";
  import Loading from "./Loading.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { openLastfm } from "../lib/open";
  import { useScrobbling } from "../lib/scrobbling.svelte";
  import * as lf from "../lib/lastfm";
  import type { View } from "../lib/view.svelte";

  let { view, service, importOn = false }: { view: View; service: lf.Service; importOn?: boolean } = $props();
  const name = $derived(lf.NAMES[service]);
  // The player bar's switch; null when it isn't there (and in tests).
  const scrobbling = useScrobbling();

  let st = $state<lf.Status | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let key = $state("");
  let secret = $state("");
  // Between opening Last.fm's page and pressing "I've approved it".
  let waiting = $state(false);
  let confirmDisconnect = $state(false);
  let showNotSent = $state(false);
  let timer: ReturnType<typeof setTimeout> | null = null;

  const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

  async function load() {
    try {
      st = await lf.status(service);
      error = null;
    } catch (e) {
      error = msg(e);
    }
    // Waiting plays are sent in the background; keep the count current.
    if (timer) clearTimeout(timer);
    if (st?.connected && st.queue.pending > 0) timer = setTimeout(load, 5000);
  }

  async function run(f: () => Promise<lf.Status | void>) {
    busy = true;
    try {
      const r = await f();
      if (r) st = r;
      error = null;
      void scrobbling?.load();
    } catch (e) {
      error = msg(e);
    } finally {
      busy = false;
    }
  }

  const saveKeys = () =>
    run(async () => {
      const r = await lf.saveCredentials(key.trim(), secret.trim());
      key = "";
      secret = "";
      return r;
    });

  let token = $state("");
  const saveToken = () =>
    run(async () => {
      const r = await lf.saveToken(token.trim());
      token = "";
      return r;
    });

  const connect = () =>
    run(async () => {
      const { url } = await lf.connectStart();
      await openLastfm(url);
      waiting = true;
    });

  const finish = () =>
    run(async () => {
      const r = await lf.connectFinish();
      waiting = false;
      return r;
    });

  async function answerDisconnect(yes: boolean) {
    confirmDisconnect = false;
    if (!yes) return;
    await run(async () => {
      const r = await lf.disconnect(service);
      waiting = false;
      return r;
    });
  }

  // Read again when the player bar's switch changes.
  $effect(() => {
    void scrobbling?.version;
    void load();
  });

  onMount(() => {
    return () => {
      if (timer) clearTimeout(timer);
    };
  });

</script>

<section aria-labelledby={`${service}-heading`}>
  <h3 id={`${service}-heading`}>{name}</h3>
  <p class="hint">
    Optional. Connect to send what you play to {name} and to bring your {name} history over. Murmur keeps its own play
    history either way.
  </p>
  {#if service === "lastfm" && !st?.connected}
    <p class="hint warn">Last.fm now requires Last.fm Pro to create and use API keys. Without Pro, use ListenBrainz.</p>
  {/if}

  {#if !st}
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{:else}<Loading label={`Loading ${name}`} />{/if}
  {:else if st.connected}
    <p class="who">Connected as <strong>{st.user}</strong></p>
    <div class="toggle-row">
      <Switch checked={st.scrobble} onchange={(on) => run(() => lf.setSettings(service, { scrobble: on }))}>
        <span class="label">Scrobble</span>
        <span class="detail">Sends each song to {name} once it counts as a play.</span>
      </Switch>
    </div>
    <div class="toggle-row">
      <Switch checked={st.now_playing} onchange={(on) => run(() => lf.setSettings(service, { now_playing: on }))}>
        <span class="label">Show what's playing</span>
        <span class="detail">Shows the current song on your {name} profile. Paused while scrobbling is off.</span>
      </Switch>
    </div>
    {#if st.error}<p class="hint warn" role="status"><Said text={st.error} /></p>{/if}
    {#if st.queue.pending > 0}
      <p class="hint">
        {st.queue.pending.toLocaleString()} {st.queue.pending === 1 ? "play is" : "plays are"} waiting to be sent.
        <button class="text-button" disabled={busy} onclick={() => run(() => lf.flush(service))}>Send now</button>
      </p>
    {/if}
    {#if st.not_sent.length}
      <p class="hint">
        {st.not_sent.length}{st.queue.not_sent > st.not_sent.length ? "+" : ""} {st.not_sent.length === 1 ? "play" : "plays"} {name} didn't take.
        <button class="text-button" onclick={() => (showNotSent = !showNotSent)}>{showNotSent ? "Hide" : "Show"}</button>
      </p>
      {#if showNotSent}
        <ul class="not-sent">
          {#each st.not_sent as n (n.ts + n.title)}
            <li><span>{n.artist} – {n.title}</span><span class="detail">{formatDateTime(n.ts * 1000)} · {n.note ?? ""}</span></li>
          {/each}
        </ul>
      {/if}
    {/if}
    <div class="actions">
      {#if importOn}<button class="ghost" onclick={() => view.go("import")}>Import my history…</button>{/if}
      <button class="ghost" disabled={busy} onclick={() => (confirmDisconnect = true)}>Disconnect</button>
    </div>
  {:else if service === "lastfm" && st.configured}
    <p class="hint">
      Your API key is saved. Press Connect to Last.fm, allow Murmur in your browser, then press “I've allowed it”.
    </p>
    <div class="actions">
      {#if waiting}
        <button class="ghost" disabled={busy} onclick={finish}>{busy ? "Checking…" : "I've allowed it"}</button>
        <button class="text-button" disabled={busy} onclick={connect}>Open Last.fm again</button>
      {:else}
        <button class="ghost" disabled={busy} onclick={connect}>Connect to Last.fm</button>
      {/if}
      <button class="text-button" onclick={() => run(async () => { waiting = false; return lf.disconnect(service); })}>Use a different key</button>
    </div>
  {:else if service === "listenbrainz"}
    <p class="hint">
      Paste your user token from listenbrainz.org/settings. It's free, and the token is only sent to ListenBrainz. To bring
      old Last.fm scrobbles along, run the Last.fm importer on that site, then import your history here.
    </p>
    <div class="actions keys">
      <input type="password" bind:value={token} placeholder="User token" spellcheck="false" autocomplete="off" aria-label="ListenBrainz user token" />
      <button class="ghost" disabled={busy || !token.trim()} onclick={saveToken}>Connect</button>
    </div>
  {:else}
    <p class="hint">
      Create an API key at last.fm/api/account/create (any name, no callback URL), then paste the key and shared secret
      here. They're only sent to Last.fm.
    </p>
    <div class="actions keys">
      <input type="text" bind:value={key} placeholder="API key" spellcheck="false" autocomplete="off" aria-label="Last.fm API key" />
      <input type="password" bind:value={secret} placeholder="Shared secret" spellcheck="false" autocomplete="off" aria-label="Last.fm shared secret" />
      <button class="ghost" disabled={busy || !key.trim() || !secret.trim()} onclick={saveKeys}>Save</button>
    </div>
  {/if}
  {#if error && st}<p class="error" role="alert"><Said text={error} /></p>{/if}
</section>

{#if confirmDisconnect}
  <ConfirmDialog
    title={`Disconnect ${name}?`}
    note="Murmur stops sending plays, and plays still waiting to be sent are dropped. Your Murmur play log, and history you already brought over, stay."
    confirm="Disconnect"
    onAnswer={answerDisconnect}
  />
{/if}

<style>
  .who {
    margin: 0;
  }
  .not-sent {
    list-style: none;
    margin: 0 0 var(--space-4);
    padding: 0;
    font-size: var(--font-size-sm);
  }
  .not-sent li {
    padding: var(--space-1) 0;
  }
</style>
