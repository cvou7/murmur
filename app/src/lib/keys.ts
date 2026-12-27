// Player keyboard shortcuts, active whenever no text field has focus.

export type KeyAction = "toggle" | "seek-back" | "seek-forward" | "previous" | "next" | "rate" | "locate";

/** Seconds the arrow keys seek. */
export const SEEK_STEP = 5;

function isField(target: EventTarget | null): boolean {
  if (!target || typeof (target as Element).closest !== "function") return false;
  const el = target as HTMLElement;
  if (el.isContentEditable) return true;
  return el.closest("input, textarea, select, [contenteditable='true']") !== null;
}

export function keyAction(
  e: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "target" | "repeat">,
): KeyAction | null {
  if (isField(e.target) || e.altKey || e.shiftKey) return null;
  const mod = e.ctrlKey || e.metaKey;
  switch (e.key) {
    case " ":
      return mod || e.repeat ? null : "toggle";
    case "ArrowLeft":
      return mod ? "previous" : "seek-back";
    case "ArrowRight":
      return mod ? "next" : "seek-forward";
    case "r":
    case "R":
      // Opens the playing song's rating box.
      return mod || e.repeat ? null : "rate";
    case "l":
    case "L":
      // "Locate playing song".
      return mod && !e.repeat ? "locate" : null;
    default:
      return null;
  }
}
