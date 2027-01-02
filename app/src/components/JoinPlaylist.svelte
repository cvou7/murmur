<script lang="ts">
  // Joining a friend's playlist with the code they sent. It can take until one
  // of them opens Murmur; the wait goes on with the dialog closed, and the
  // library panel says so.
  import { onMount, untrack } from "svelte";
  import { ApiError } from "../lib/api";
  import type { Shared } from "../lib/shared.svelte";
  import Loading from "./Loading.svelte";
  import Said from "./Said.svelte";

  let { shared, onOpen }: { shared: Shared; onOpen: (id: number, name: string) => void } = $props();

  let code = $state("");
  let name = $state(untrack(() => shared.name ?? ""));
  /** The one being waited for: the one just asked, or one from before. */
  let id = $state<string | null>(untrack(() => shared.pending[0]?.id ?? null));
  let error = $state<string | null>(null);
  let busy = $state(false);
  let input: HTMLTextAreaElement | undefined = $state();
  let dialog: HTMLElement | undefined = $state();

  const list = $derived(shared.lists.find((l) => l.id === id) ?? null);
  const close = () => (shared.joining = false);
  onMount(() => (input ?? dialog)?.focus());

  // It opens as soon as it's here.
  $effect(() => {
    if (list?.status !== "on" || list.playlist_id == null) return;
    const [playlist, title] = [list.playlist_id, list.title ?? ""];
    untrack(() => {
      close();
      onOpen(playlist, title);
    });
  });

  async function run(what: () => Promise<unknown>) {
    if (busy) return;
    busy = true;
    error = null;
    try {
      await what();
    } catch (e) {
      error = e instanceof ApiError ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  const ready = $derived(code.trim() !== "" && name.trim() !== "");
  const join = () => ready && run(async () => (id = await shared.join(code, name)));

  const giveUp = () =>
    run(async () => {
      if (list) await shared.forget(list);
      id = null;
      code = "";
    });
</script>

<svelte:window
  onkeydowncapture={(e) => {
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopImmediatePropagation();
    close();
  }}
/>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && close()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="join-title" tabindex="-1" bind:this={dialog}>
    <h2 id="join-title">Join a shared playlist</h2>
    {#if list?.status === "waiting"}
      <p role="status">Looking for your friend's Murmur. This works once it's open, so you can close this and carry on.</p>
      <Loading label="Looking for your friend's Murmur" />
      {#if shared.relay === false}
        <p class="small">No connection between Murmurs yet. Check that you're online.</p>
      {/if}
    {:else if list?.status === "removed"}
      <p role="alert">That code doesn't work any more. Ask your friend for a new one.</p>
    {:else}
      <label>
        Invite code
        <textarea bind:this={input} bind:value={code} rows="3" spellcheck="false" autocomplete="off" placeholder="murmur-…"></textarea>
      </label>
      <label>
        Your name, as your friends see it
        <input bind:value={name} maxlength="40" onkeydown={(e) => e.key === "Enter" && void join()} />
      </label>
      <p class="small">Your Murmurs connect straight to each other when they can, so friends could see your internet address, as in a call.</p>
    {/if}
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
    <div class="buttons">
      {#if list?.status === "waiting"}
        <button class="ghost" disabled={busy} onclick={() => void giveUp()}>Stop trying</button>
        <button class="primary" onclick={close}>Close</button>
      {:else if list?.status === "removed"}
        <button class="ghost" onclick={() => void giveUp().then(close)}>Close</button>
        <button class="primary" disabled={busy} onclick={() => void giveUp()}>Use another code</button>
      {:else}
        <button class="ghost" onclick={close}>Cancel</button>
        <button class="primary" disabled={busy || !ready} onclick={() => void join()}>Join</button>
      {/if}
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    background: var(--color-overlay);
    backdrop-filter: var(--overlay-filter);
  }
  .dialog {
    width: var(--dialog-width);
    max-width: calc(100% - var(--space-8));
    padding: var(--space-6);
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
    outline: none;
  }
  h2 {
    margin: 0 0 var(--space-4);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    line-height: var(--line-height-tight);
  }
  p {
    margin: 0 0 var(--space-3);
    color: var(--color-text-secondary);
  }
  .small {
    margin: var(--space-3) 0 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    margin-top: var(--space-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  input,
  textarea {
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
  }
  input {
    height: var(--button-height);
    padding: 0 var(--space-4);
  }
  textarea {
    padding: var(--space-3) var(--space-4);
    resize: none;
    word-break: break-all;
  }
  .error {
    margin: var(--space-3) 0 0;
    color: var(--color-danger);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-3);
    margin-top: var(--space-6);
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
    color: var(--color-text);
  }
  .ghost:hover {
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
