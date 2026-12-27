<script lang="ts">
  // The Discord module's settings: one switch to show the song
  // playing on the user's Discord profile, and the application ID Discord
  // needs for it. With Murmur's own ID built in, the field sits under
  // Advanced. Shown only with the module on. Everything stays on this PC:
  // Murmur only talks to the Discord app running here.
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import Switch from "./Switch.svelte";
  import Loading from "./Loading.svelte";
  import { ApiError, get, put } from "../lib/api";
  import { useDiscordPresence } from "../lib/discordpresence.svelte";

  interface State {
    enabled: boolean;
    client_id: string;
    built_in?: boolean;
    connected: boolean;
    error: string | null;
    showing: string | null;
  }

  const quick = useDiscordPresence();
  let conn = $state<State | null>(null);
  let error = $state<string | null>(null);
  let draft = $state("");
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function load() {
    try {
      conn = await get<State>("/api/discord");
      if (document.activeElement?.id !== "discord-id") draft = conn.client_id;
      error = null;
    } catch (e) {
      error = e instanceof ApiError ? e.message : String(e);
    }
    // Discord is found (or lost) a moment after a change, and on its own later.
    clearTimeout(timer);
    if (conn?.enabled) timer = setTimeout(load, 4000);
  }

  async function save(change: { enabled?: boolean; client_id?: string }) {
    try {
      conn = await put<State>("/api/discord/settings", change);
      void quick?.load();
      draft = conn.client_id;
      error = null;
      clearTimeout(timer);
      timer = setTimeout(load, 800);
    } catch (e) {
      error = e instanceof ApiError ? e.message : String(e);
    }
  }

  const line = $derived(
    !conn?.enabled
      ? null
      : conn.connected
        ? conn.showing
          ? `Showing “${conn.showing}” on your profile.`
          : "Connected to Discord. Nothing is playing."
        : (conn.error ?? "Looking for Discord…"),
  );

  // The player bar's switch changed it: read it again.
  $effect(() => {
    if (quick && quick.version > 0) void load();
  });

  onMount(() => {
    void load();
    return () => clearTimeout(timer);
  });
</script>

{#snippet idField()}
  <label class="setting field">
    <span class="label">Discord application ID</span>
    <span class="detail">
      {#if conn?.built_in}
        Leave empty to use Murmur's own. To show a different name after “Listening to”, create an application at
        discord.com/developers/applications and paste its ID here.
      {:else}
        Discord needs an application ID to show a status. Create an application at discord.com/developers/applications and
        paste its ID here. The application's name appears after “Listening to”.
      {/if}
    </span>
    <input
      id="discord-id"
      type="text"
      inputmode="numeric"
      spellcheck="false"
      placeholder="For example 123456789012345678"
      bind:value={draft}
      onblur={() => draft.trim() !== conn?.client_id && void save({ client_id: draft })}
      onkeydown={(e) => e.key === "Enter" && (e.currentTarget as HTMLInputElement).blur()}
    />
  </label>
{/snippet}

<section aria-labelledby="discord-heading">
  <h3 id="discord-heading">Discord</h3>
  <p class="hint">
    Shows what you're playing on your Discord profile while Discord is open on this computer. For YouTube and SoundCloud
    songs, people can click through to listen. Songs under “Don't show on Discord” are never shown.
  </p>
  {#if conn}
    <div class="toggle-row">
      <Switch checked={conn.enabled} onchange={(on) => void save({ enabled: on })}>
        <span class="label">Show what I'm playing on Discord</span>
        {#if line}<span class="detail">{line}</span>{/if}
      </Switch>
    </div>
    {#if conn.built_in}
      <details class="advanced">
        <summary>Advanced</summary>
        {@render idField()}
      </details>
    {:else}
      {@render idField()}
    {/if}
  {:else if !error}
    <Loading label="Loading Discord settings" />
  {/if}
  {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
</section>

<style>
  .advanced {
    margin-top: var(--space-4);
  }
  summary {
    cursor: pointer;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .field input[type="text"] {
    flex: none;
    width: 100%;
    max-width: calc(var(--content-max) / 2);
    margin-top: var(--space-3);
  }
</style>
