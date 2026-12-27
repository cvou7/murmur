// Long song lists draw in pieces: the first rows at once, so the page opens
// without a freeze, then the rest a frame at a time. Every row still ends up
// in the page, so selecting, dragging and "Locate playing song" work as before.

/** Rows drawn with the page: more than any window shows. */
export const FIRST_ROWS = 100;
/** Rows added each frame after that. */
export const STEP_ROWS = 100;

/**
 * How many of `total()` rows to draw now. It starts over when `key()` changes
 * (another list). Call from a component's script.
 */
export function progressive(total: () => number, key: () => unknown): { readonly count: number } {
  let count = $state(FIRST_ROWS);
  $effect.pre(() => {
    key();
    count = FIRST_ROWS;
  });
  $effect(() => {
    if (count >= total()) return;
    // After the next paint, so the rows drawn so far are seen first.
    let timer: ReturnType<typeof setTimeout> | undefined;
    const frame = requestAnimationFrame(() => {
      timer = setTimeout(() => (count += STEP_ROWS));
    });
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(timer);
    };
  });
  return {
    get count() {
      return count;
    },
  };
}
