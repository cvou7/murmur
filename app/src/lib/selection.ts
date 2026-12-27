// Clearing a text selection.
// Most of the window can't be selected (base.css), and in the web view a
// click on such a part leaves an earlier selection standing. So a click on
// anything that isn't selectable text clears it (a draggable
// title included), as it would on a web page.

function selectable(el: Element): boolean {
  if (el.closest("input, textarea, [contenteditable='true']")) return true;
  // A title that drags its song can't be selected by pressing on it either.
  if (el.closest("[draggable='true']")) return false;
  return getComputedStyle(el).userSelect !== "none";
}

/** Clears the selection when a press lands outside selectable text. */
export function clearStraySelection(e: PointerEvent) {
  if (e.button !== 0) return; // A right-click keeps it, for copying.
  const sel = window.getSelection();
  if (!sel || sel.isCollapsed) return;
  const t = e.target;
  if (t instanceof Element && selectable(t)) return;
  sel.removeAllRanges();
}

/** Listens on the whole window, before anything else handles the press. */
export function watchSelection() {
  window.addEventListener("pointerdown", clearStraySelection, true);
}
