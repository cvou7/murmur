<script lang="ts">
  // An error in plain words, with the technical text behind "Details". For
  // Murmur's own sentences, just the sentence.
  import { plainError, rawOf } from "../lib/plainerror";

  let { text }: { text: string | null | undefined } = $props();
  const said = $derived(plainError(text ?? ""));
  const raw = $derived(said.raw ?? rawOf(said.text));
  let open = $state(false);
</script>

{said.text}{#if raw}
  <button type="button" onclick={() => (open = !open)} aria-expanded={open}>Details</button>
  {#if open}<code>{raw}</code>{/if}
{/if}

<style>
  button {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    text-decoration: underline;
  }
  code {
    display: block;
    margin-top: var(--space-2);
    color: var(--color-text-tertiary);
    font-size: var(--font-size-xs);
    word-break: break-word;
    user-select: text;
  }
</style>
