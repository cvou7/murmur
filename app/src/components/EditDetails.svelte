<script lang="ts">
  // "Edit details" for a playlist, like Spotify's: its picture on
  // the left (choose one, or go back to the songs' cover), its name and
  // description, and a name and description. Name and description are saved with
  // Save; a picture change happens at once (and can be undone).
  import { onMount, untrack } from "svelte";
  import type { CoverTile } from "../lib/types";
  import Cover from "./Cover.svelte";
  import FolderCover from "./FolderCover.svelte";
  import Icon from "./Icon.svelte";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";

  let {
    item,
    picture,
    covers,
    onPicture,
    onClear,
    onSave,
    onClose,
    fixed = null,
  }: {
    /** Without a description (an auto playlist) that field isn't shown. */
    item: { name: string; description?: string | null };
    /** The address of the picture the user chose, or null for the songs' cover. */
    picture: string | null;
    covers: CoverTile[];
    /** Lets the screen check and store the chosen picture. */
    onPicture: (file: File | undefined) => void;
    onClear: () => void;
    onSave: (name: string, description: string) => void;
    onClose: () => void;
    /** Why the name and description can't be changed, when they can't. */
    fixed?: string | null;
  } = $props();

  // Starts from the playlist as it was when the dialog opened.
  let name = $state(untrack(() => item.name));
  let description = $state(untrack(() => item.description ?? ""));
  const described = $derived(item.description !== undefined);
  let nameInput: HTMLInputElement | undefined = $state();
  let fileInput: HTMLInputElement | undefined = $state();
  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);

  const valid = $derived(name.trim().length > 0);
  onMount(() => {
    nameInput?.focus();
    nameInput?.select();
  });

  function save() {
    if (!valid) return;
    onSave(name.trim(), description.trim());
  }

  function pictureMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: r.left,
      y: r.bottom + 4,
      items: [
        { label: "Choose picture…", icon: "image", run: () => fileInput?.click() },
        ...(picture != null ? [{ label: "Use the songs' cover", icon: "songs" as const, run: onClear }] : []),
      ],
    };
  }

</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape" && !menu) onClose();
  }}
/>

<div class="backdrop">
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="edit-title">
    <h2 id="edit-title">Edit details</h2>
    <div class="grid">
      <button class="pic" title="Change picture" aria-label="Change picture" onclick={pictureMenu}>
        {#if picture}
          <Cover src={picture} size="fill" />
        {:else}
          <FolderCover {covers} size="fill" icon="playlist" />
        {/if}
        <span class="over"><Icon name="image" /><span>Change picture</span></span>
      </button>
      <div class="fields">
        <label>
          <span>Name</span>
          <input bind:this={nameInput} bind:value={name} readonly={fixed != null} maxlength="200" onkeydown={(e) => e.key === "Enter" && save()} />
        </label>
        {#if described}
        <label>
            <span>Description</span>
            <textarea bind:value={description} readonly={fixed != null} maxlength="1000" rows="4" placeholder="Add a description"></textarea>
          </label>
        {/if}
        {#if fixed}<p class="fixed">{fixed}</p>{/if}
      </div>
    </div>
    <div class="buttons">
      <button class="ghost" onclick={onClose}>Cancel</button>
      <button class="primary" disabled={!valid} onclick={save}>Save</button>
    </div>
  </div>
  <!-- In here, so it's above the dialog. -->
  {#if menu}
    <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
  {/if}
</div>

<input
  bind:this={fileInput}
  type="file"
  accept="image/png,image/jpeg,image/webp,image/gif"
  hidden
  aria-label="Choose a picture for the playlist"
  onchange={(e) => {
    const input = e.currentTarget as HTMLInputElement;
    onPicture(input.files?.[0]);
    input.value = "";
  }}
/>

<style>
  .fixed {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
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
    width: calc(var(--dialog-width) * 1.4);
    max-width: calc(100% - var(--space-8));
    padding: var(--space-6);
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  h2 {
    margin: 0 0 var(--space-5);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .grid {
    display: flex;
    gap: var(--space-5);
    align-items: flex-start;
  }
  .pic {
    position: relative;
    flex: none;
    width: calc(var(--art-sm) * 4);
    padding: 0;
    border: none;
    border-radius: var(--radius-art);
    background: none;
    overflow: hidden;
    color: var(--color-text);
  }
  .over {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    background: var(--color-art-overlay);
    color: var(--color-on-overlay);
    font-size: var(--font-size-sm);
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease);
  }
  .pic:hover .over,
  .pic:focus-visible .over {
    opacity: 1;
  }
  .fields {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  label > span {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  input,
  textarea {
    width: 100%;
    padding: var(--space-2) var(--space-3);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
  }
  textarea {
    resize: vertical;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-3);
    margin-top: var(--space-6);
  }
  .buttons button {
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
  .primary:disabled {
    opacity: 0.5;
  }
</style>
