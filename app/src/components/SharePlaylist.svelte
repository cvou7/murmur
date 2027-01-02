<script lang="ts">
  // Sharing one playlist with friends: starts it, then shows who's in it and
  // what they may do, and makes invite codes. Somebody who isn't the owner
  // sees the people and can leave.
  import { onMount, untrack } from "svelte";
  import { ApiError } from "../lib/api";
  import { inIt, nameOf, presence, type Friend, type Role, type Shared } from "../lib/shared.svelte";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";
  import RowMenu, { divider, type MenuEntry } from "./RowMenu.svelte";
  import Said from "./Said.svelte";

  let { shared, playlist }: { shared: Shared; playlist: { id: number; name: string } } = $props();

  const ROLES: Record<Role, string> = { edit: "Can edit", listen: "Can only listen" };

  const list = $derived(shared.of(playlist.id));
  const people = $derived(list ? inIt(list) : []);
  let name = $state(untrack(() => shared.name ?? ""));
  let role = $state<Role>("edit");
  let made = $state<{ code: string; days: number; role: Role } | null>(null);
  let copied = $state(false);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let ending = $state(false);
  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  let dialog: HTMLElement | undefined = $state();
  let nameInput: HTMLInputElement | undefined = $state();

  const close = () => (shared.sharing = null);
  onMount(() => (nameInput ?? dialog)?.focus());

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

  const share = () => name.trim() && run(() => shared.share(playlist.id, name));

  async function copy(text: string) {
    copied = false;
    try {
      await navigator.clipboard.writeText(text);
      copied = true;
    } catch {
      /* the code is shown, to copy by hand */
    }
  }

  const invite = () =>
    run(async () => {
      if (!list) return;
      const as = role;
      made = { ...(await shared.invite(list, as)), role: as };
      await copy(made.code);
    });

  const endCodes = () =>
    run(async () => {
      if (!list) return;
      await shared.endCodes(list);
      made = null;
    });

  const leave = () =>
    run(async () => {
      if (!list) return;
      await shared.leave(list);
      close();
    });

  function under(e: MouseEvent, items: MenuEntry[]) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom, items };
  }

  function pickRole(e: MouseEvent) {
    under(
      e,
      (Object.keys(ROLES) as Role[]).map((r) => ({
        label: ROLES[r],
        checked: role === r,
        run: () => {
          role = r;
          // The code on screen gives the other role.
          made = null;
        },
      })),
    );
  }

  function personMenu(e: MouseEvent, p: Friend) {
    const l = list;
    if (!l) return;
    under(e, [
      ...(Object.keys(ROLES) as Role[]).map((r) => ({
        label: ROLES[r],
        checked: p.role === r,
        run: () => void (p.role !== r && run(() => shared.setRole(l, p.id, r))),
      })),
      divider,
      { label: "Remove from this playlist", run: () => void run(() => shared.setRole(l, p.id, "removed")) },
    ]);
  }
</script>

<svelte:window
  onkeydowncapture={(e) => {
    if (e.key !== "Escape" || menu) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    close();
  }}
/>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && close()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="share-list-title" tabindex="-1" bind:this={dialog}>
    <h2 id="share-list-title">{list && !list.mine ? playlist.name : `Share ${playlist.name}`}</h2>

    {#if !list}
      <p>Everybody you invite gets this playlist in their own Murmur, and it stays the same for all of you. Only song names and links are shared, never your files.</p>
      <label>
        Your name, as your friends see it
        <input bind:this={nameInput} bind:value={name} maxlength="40" onkeydown={(e) => e.key === "Enter" && void share()} />
      </label>
      <p class="small">Your Murmurs connect straight to each other when they can, so friends could see your internet address, as in a call.</p>
    {:else}
      {#if shared.relay === false}
        <p class="small" role="status">Looking for the connection between Murmurs. Without it friends can't be found; changes are kept and sent later.</p>
      {/if}
      <ul class="people" aria-label="People">
        {#each people as p (p.id)}
          <li>
            <span class="dot" class:on={p.online || p.me} aria-hidden="true"></span>
            <span class="who">
              <span class="n">{nameOf(p)}</span>
              <span class="small">{presence(p)}</span>
            </span>
            {#if p.role == null}
              <span class="role">Owner</span>
            {:else if list.mine}
              <button class="pick" disabled={busy} aria-label={`What ${nameOf(p)} can do`} onclick={(e) => personMenu(e, p)}>
                {ROLES[p.role as Role]}<Icon name="chevron" size="sm" />
              </button>
            {:else}
              <span class="role">{ROLES[p.role as Role]}</span>
            {/if}
          </li>
        {/each}
      </ul>

      {#if list.mine}
        <div class="invite">
          <h3>Invite friends</h3>
          <div class="line">
            <button class="pick" disabled={busy} aria-label="What they can do" onclick={pickRole}>
              {ROLES[role]}<Icon name="chevron" size="sm" />
            </button>
            {#if made}
              <input class="code" readonly value={made.code} aria-label="Invite code" onfocus={(e) => e.currentTarget.select()} />
              <button class="primary" onclick={() => made && void copy(made.code)}>{copied ? "Copied" : "Copy"}</button>
            {:else}
              <button class="primary" disabled={busy} onclick={() => void invite()}>Copy invite code</button>
            {/if}
          </div>
          {#if made}
            <p class="small" role="status">
              Send it privately: anybody who has it can join. They paste it in + and “Join a shared playlist…”. It works for {made.days} days, for as many friends as you like.
            </p>
          {/if}
          {#if list.codes > 0}
            <p class="small line">
              <span>{list.codes === 1 ? "1 code still works." : `${list.codes} codes still work.`}</span>
              <button class="text" disabled={busy} onclick={() => void endCodes()}>{list.codes === 1 ? "End it" : "End them"}</button>
            </p>
          {/if}
        </div>
      {/if}
    {/if}

    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}

    {#if ending && list}
      <p class="small" role="status">
        {list.mine
          ? "Everybody keeps the playlist as it is now, and it stops updating."
          : "You keep the playlist as it is now, and it stops updating."}
      </p>
    {/if}
    <div class="buttons">
      {#if busy}<Loading label="One moment" />{/if}
      {#if !list}
        <button class="ghost" onclick={close}>Cancel</button>
        <button class="primary" disabled={busy || !name.trim()} onclick={() => void share()}>Share</button>
      {:else if ending}
        <button class="ghost" onclick={() => (ending = false)}>Cancel</button>
        <button class="danger" disabled={busy} onclick={() => void leave()}>{list.mine ? "Stop sharing" : "Leave"}</button>
      {:else}
        <button class="ghost end" onclick={() => (ending = true)}>{list.mine ? "Stop sharing" : "Leave playlist"}</button>
        <button class="ghost" onclick={close}>Close</button>
      {/if}
    </div>
  </div>
  <!-- In here, so it's above the dialog. -->
  {#if menu}
    <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
  {/if}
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
    width: calc(var(--dialog-width) * 1.2);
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
    overflow-wrap: anywhere;
  }
  h3 {
    margin: 0 0 var(--space-3);
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-bold);
  }
  p {
    margin: 0 0 var(--space-3);
    color: var(--color-text-secondary);
  }
  .small {
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    margin: var(--space-4) 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  input {
    height: var(--button-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
  }
  .people {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: calc(var(--row-height) * 5);
    overflow-y: auto;
  }
  .people li {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: var(--row-height);
  }
  .dot {
    flex: none;
    width: var(--space-2);
    height: var(--space-2);
    border-radius: var(--radius-pill);
    border: var(--border-width) solid var(--color-text-tertiary);
  }
  .dot.on {
    border-color: var(--color-text);
    background: var(--color-text);
  }
  .who {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .n {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .role {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .invite {
    margin-top: var(--space-4);
    padding-top: var(--space-4);
    border-top: var(--border-width) solid var(--color-border);
  }
  .line {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .invite .small {
    margin: var(--space-3) 0 0;
  }
  .code {
    flex: 1;
    min-width: 0;
    text-overflow: ellipsis;
  }
  .error {
    margin: var(--space-3) 0 0;
    color: var(--color-danger);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: var(--space-3);
    margin-top: var(--space-6);
  }
  button {
    flex: none;
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    font-weight: var(--font-weight-bold);
  }
  .pick {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0 var(--space-3) 0 var(--space-4);
    border-radius: var(--radius-md);
    background: var(--color-surface-active);
    color: var(--color-text);
    font-weight: inherit;
  }
  .pick:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .text {
    height: auto;
    padding: 0;
    background: transparent;
    color: var(--color-text);
    font-size: var(--font-size-sm);
  }
  .text:hover {
    text-decoration: underline;
  }
  .ghost {
    background: transparent;
    color: var(--color-text);
  }
  .ghost:hover {
    background: var(--color-surface-hover);
  }
  .end {
    margin-right: auto;
    color: var(--color-danger);
  }
  .primary {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
  .danger {
    background: var(--color-danger);
    color: var(--color-primary-text);
  }
  .danger:hover:not(:disabled) {
    background: var(--color-danger-hover);
  }
</style>
