// The right-click menu of a text box, or of text that's selected.

import { isTauri } from "@tauri-apps/api/core";
import { divider, type MenuEntry } from "../components/RowMenu.svelte";

type Box = HTMLInputElement | HTMLTextAreaElement | HTMLElement;

const PLAIN = /^(text|search|url|email|password|tel|number|)$/;

export function textBox(target: EventTarget | null): Box | null {
  if (!(target instanceof Element)) return null;
  const el = target.closest<HTMLElement>("input, textarea, [contenteditable]:not([contenteditable='false'])");
  if (!el) return null;
  if (el instanceof HTMLInputElement && !PLAIN.test(el.getAttribute("type") ?? "")) return null;
  return el;
}

async function clipboardText(): Promise<string> {
  // The web view asks the user before a page may read the clipboard; the app reads it itself.
  if (isTauri()) return (await import("@tauri-apps/plugin-clipboard-manager")).readText();
  return navigator.clipboard.readText();
}

/** The box's menu. What was selected stays selected while it's open. */
export function boxMenu(box: Box, failed: (e: unknown) => void): MenuEntry[] {
  const field = box instanceof HTMLInputElement || box instanceof HTMLTextAreaElement ? box : null;
  const start = field?.selectionStart ?? null;
  const end = field?.selectionEnd ?? null;
  const range = field ? null : (window.getSelection()?.rangeCount ? window.getSelection()!.getRangeAt(0).cloneRange() : null);
  const selected = field ? start != null && end != null && end > start : !!range && !range.collapsed;
  const locked = !!field && (field.readOnly || field.disabled);
  const secret = field instanceof HTMLInputElement && field.type === "password";

  /** Puts the focus and the selection back, then does the thing. */
  const back = (then: () => void) => () => {
    box.focus({ preventScroll: true });
    if (field && start != null && end != null) field.setSelectionRange(start, end);
    else if (range) {
      window.getSelection()?.removeAllRanges();
      window.getSelection()?.addRange(range);
    }
    then();
  };
  // execCommand keeps the box's own undo history, which setting its value wouldn't.
  const command = (name: string, value?: string) => back(() => void document.execCommand(name, false, value));

  const items: MenuEntry[] = [];
  if (!locked) items.push({ label: "Undo", icon: "retry", run: command("undo") }, divider);
  if (selected && !secret) {
    if (!locked) items.push({ label: "Cut", run: command("cut") });
    items.push({ label: "Copy", run: command("copy") });
  }
  if (!locked)
    items.push({
      label: "Paste",
      run: () =>
        void clipboardText().then((text) => {
          if (text) command("insertText", text)();
        }, failed),
    });
  items.push(divider, { label: "Select all", run: back(() => (field ? field.select() : document.execCommand("selectAll"))) });
  return items;
}

/** "Copy" for selected text, when the right-click was on it. */
export function selectionMenu(target: EventTarget | null): MenuEntry[] {
  const s = window.getSelection();
  if (!s || s.isCollapsed || !s.toString().trim() || !(target instanceof Node) || !s.containsNode(target, true)) return [];
  const text = s.toString();
  return [{ label: "Copy", run: () => void navigator.clipboard.writeText(text) }];
}
