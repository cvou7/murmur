<script lang="ts">
  // The phone apps module's settings: one switch that lets
  // Subsonic music apps play the library, and what to type into such an app.
  // Shown only with the module on. Nothing listens until the switch is on.
  import { onMount } from "svelte";
  import Switch from "./Switch.svelte";
  import Loading from "./Loading.svelte";
  import { ApiError, get, post, put } from "../lib/api";

  interface State {
    enabled: boolean;
    username: string;
    password: string;
    port: number;
    reach: "home" | "anywhere";
    streaming: boolean;
    listening: boolean;
    problem: string | null;
    addresses: string[];
    vpn_addresses: string[];
    reading: number;
    last_app: { app: string; at: number } | null;
  }

  let data = $state<State | null>(null);
  let error = $state<string | null>(null);
  let draft = $state({ username: "", password: "", port: "" });
  let timer: ReturnType<typeof setTimeout> | undefined;

  function show(s: State) {
    // What's being typed stays.
    const typing = document.activeElement?.id;
    if (typing !== "phone-username") draft.username = s.username;
    if (typing !== "phone-password") draft.password = s.password;
    if (typing !== "phone-port") draft.port = String(s.port);
    data = s;
    error = null;
    // An app that connects shows up here, so it's clear that it worked.
    clearTimeout(timer);
    if (s.enabled) timer = setTimeout(load, 5000);
  }

  const say = (e: unknown) => (error = e instanceof ApiError ? e.message : String(e));

  async function load() {
    try {
      show(await get<State>("/api/subsonic"));
    } catch (e) {
      say(e);
    }
  }

  async function save(change: Partial<Pick<State, "enabled" | "username" | "password" | "port" | "reach" | "streaming">>) {
    try {
      show(await put<State>("/api/subsonic/settings", change));
    } catch (e) {
      say(e);
    }
  }

  async function newPassword() {
    try {
      show(await post<State>("/api/subsonic/password"));
    } catch (e) {
      say(e);
    }
  }

  function savePort() {
    const port = Number(draft.port.trim());
    if (!Number.isInteger(port) || port < 1024 || port > 65535) {
      error = "The port has to be a number from 1024 to 65535.";
      return;
    }
    if (port !== data?.port) void save({ port });
  }

  const enter = (e: KeyboardEvent) => e.key === "Enter" && (e.currentTarget as HTMLInputElement).blur();

  function ago(at: number): string {
    const minutes = Math.floor((Date.now() / 1000 - at) / 60);
    if (minutes < 1) return "just now";
    if (minutes < 60) return `${minutes} min ago`;
    const hours = Math.floor(minutes / 60);
    if (hours < 24) return `${hours} h ago`;
    return new Date(at * 1000).toLocaleDateString();
  }

  const line = $derived.by(() => {
    if (!data?.enabled) return null;
    if (data.problem) return data.problem;
    if (data.reading > 0) return `Ready. Reading details of ${data.reading.toLocaleString()} songs…`;
    return data.last_app ? `Last connected: ${data.last_app.app}, ${ago(data.last_app.at)}.` : "Ready. No app has connected yet.";
  });

  onMount(() => {
    void load();
    return () => clearTimeout(timer);
  });
</script>

<section aria-labelledby="phone-heading">
  <h3 id="phone-heading" data-words="subsonic android iphone mobile">Phone apps</h3>
  <p class="hint">
    Play your library on your phone with a music app that supports Subsonic, such as Symfonium on Android or Amperfy on iPhone.
    Murmur has to be open on this computer.
  </p>
  {#if data}
    <div class="toggle-row">
      <Switch checked={data.enabled} onchange={(on) => void save({ enabled: on })}>
        <span class="label">Let phone apps connect</span>
        {#if line}<span class="detail" class:problem={data.problem}>{line}</span>{/if}
      </Switch>
    </div>
    {#if data.enabled}
      <div class="setting">
        <span class="label">Server address</span>
        <span class="detail">
          Type this into the app, with the username and password below. If it can't connect, check that your firewall
          allows Murmur.
        </span>
        {#each data.addresses as a (a)}
          <span class="address">{a}</span>
        {:else}
          <span class="detail">This computer isn't on a network right now.</span>
        {/each}
      </div>
      <div class="setting">
        <label class="label" for="phone-username">Username</label>
        <input
          id="phone-username"
          type="text"
          spellcheck="false"
          autocomplete="off"
          bind:value={draft.username}
          onblur={() => draft.username.trim() !== data?.username && void save({ username: draft.username })}
          onkeydown={enter}
        />
      </div>
      <div class="setting">
        <label class="label" for="phone-password">Password</label>
        <span class="detail">Only for phone apps. Use a new one, not one you have elsewhere.</span>
        <div class="actions line">
          <input
            id="phone-password"
            type="text"
            spellcheck="false"
            autocomplete="off"
            bind:value={draft.password}
            onblur={() => draft.password !== data?.password && void save({ password: draft.password })}
            onkeydown={enter}
          />
          <button class="ghost" onclick={() => void newPassword()}>New password</button>
        </div>
      </div>
      <div class="toggle-row">
        <Switch checked={data.streaming} onchange={(on) => void save({ streaming: on })}>
          <span class="label">Include songs that aren't downloaded</span>
          <span class="detail">They take a moment to start: this computer gets them from their site first.</span>
        </Switch>
      </div>
      <details class="advanced">
        <summary>Advanced</summary>
      <div class="toggle-row">
        <Switch checked={data.reach === "anywhere"} onchange={(on) => void save({ reach: on ? "anywhere" : "home" })}>
          <span class="label">Allow devices outside your home network</span>
          <span class="detail">
            Needed for a private VPN such as Tailscale. The connection isn't encrypted, so don't open the port to the
            internet on your router.
          </span>
        </Switch>
      </div>
      {#if data.reach === "anywhere" && data.vpn_addresses.length > 0}
        <div class="setting">
          <span class="label">Address away from home</span>
          <span class="detail">Works anywhere while the phone is connected to the same VPN.</span>
          {#each data.vpn_addresses as a (a)}
            <span class="address">{a}</span>
          {/each}
        </div>
      {/if}
      <div class="setting">
        <label class="label" for="phone-port">Port</label>
        <span class="detail">Change it only if another program uses this one.</span>
        <input id="phone-port" class="short" type="text" inputmode="numeric" bind:value={draft.port} onblur={savePort} onkeydown={enter} />
      </div>
      </details>
      <p class="hint after">
        Phone plays count in Murmur, which also scrobbles them if you've connected an account. Turn off scrobbling in the
        phone app so they aren't sent twice.
      </p>
    {/if}
  {:else if !error}
    <Loading label="Loading phone app settings" />
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</section>

<style>
  .setting input[type="text"] {
    flex: none;
    width: 100%;
    max-width: calc(var(--content-max) / 2);
    margin-top: var(--space-3);
  }
  .setting .line {
    width: 100%;
  }
  .setting .line input[type="text"] {
    margin-top: 0;
  }
  .setting input.short[type="text"] {
    max-width: calc(var(--content-max) / 8);
  }
  .address {
    font-variant-numeric: tabular-nums;
    user-select: text;
  }
  .detail.problem {
    color: var(--color-warning);
  }
  .setting .address {
    margin-top: var(--space-2);
  }
  .hint.after {
    margin: var(--space-5) 0 0;
  }
</style>
