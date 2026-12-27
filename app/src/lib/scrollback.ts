// Puts a page back at the scroll position it was left at. Each screen marks
// the element that scrolls with `data-scroll`.

/** How long to wait for a long list to draw far enough down. */
const PATIENCE_MS = 4000;

export function scrollerOf(root: ParentNode | undefined): HTMLElement | null {
  return root?.querySelector<HTMLElement>("[data-scroll]") ?? null;
}

/**
 * Scrolls the open page to `top`, waiting while its rows are still being
 * drawn. The user scrolling, clicking or typing first ends the wait. Returns
 * a function that calls it off.
 */
export function restoreScroll(root: HTMLElement, top: number): () => void {
  if (top <= 0) {
    // A new visit, on a screen that may have stayed up from the last page.
    const el = scrollerOf(root);
    if (el) el.scrollTop = 0;
    return () => {};
  }
  const until = performance.now() + PATIENCE_MS;
  const inputs = ["wheel", "pointerdown", "keydown", "touchstart"];
  let frame = 0;
  const stop = () => {
    cancelAnimationFrame(frame);
    for (const e of inputs) window.removeEventListener(e, stop, true);
  };
  const step = () => {
    const el = scrollerOf(root);
    if (el) {
      const reach = el.scrollHeight - el.clientHeight;
      if (reach >= top || performance.now() > until) {
        el.scrollTop = Math.min(top, Math.max(0, reach));
        return stop();
      }
    } else if (performance.now() > until) return stop();
    frame = requestAnimationFrame(step);
  };
  for (const e of inputs) window.addEventListener(e, stop, true);
  frame = requestAnimationFrame(step);
  return stop;
}
