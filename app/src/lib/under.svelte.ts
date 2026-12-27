// The image a crossfade is leaving: kept underneath while the new one fades in
// over it, so the picture never dips to nothing between them.
import { untrack } from "svelte";

/** Call while a component starts up. `current` is the old image, or null when nothing is blending. */
export function keptUnder(url: () => string | null, blend: () => number): { readonly current: string | null } {
  let under = $state<string | null>(null);
  let shown: string | null = null;
  $effect.pre(() => {
    const next = url();
    if (next === shown) return;
    const before = shown;
    shown = next;
    under = untrack(blend) > 0 ? before : null;
  });
  $effect(() => {
    // The fade ended or was cut short.
    if (!blend()) under = null;
  });
  return {
    get current() {
      return under;
    },
  };
}
