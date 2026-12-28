// Search in Settings. It reads the page as it is, so a setting is found by the
// words it shows (and any in `data-words`) without a second list to keep up.
// What doesn't match is marked `data-miss`, which the stylesheet hides.

/** One setting. A section without any is found, or not, as a whole. */
const ROW = ".setting, .toggle-row";

/** An element's text, its pieces apart, and any extra words it carries. */
function textOf(el: Element): string {
  const parts = [el, ...el.querySelectorAll("[data-words]")].map((e) => e.getAttribute("data-words") ?? "");
  const nodes = el.ownerDocument.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  while (nodes.nextNode()) parts.push(nodes.currentNode.nodeValue ?? "");
  return parts.join(" ");
}

/** Every word starts some word of the text: "port" finds Port, not "support". */
function says(text: string, words: string[]): boolean {
  const lower = ` ${text.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ")}`;
  return words.every((w) => lower.includes(` ${w}`));
}

function mark(el: Element, miss: boolean) {
  el.toggleAttribute("data-miss", miss);
}

/**
 * Shows only what matches `query` under `root`, now and as sections finish
 * loading, and reports the sections with a match. Folds holding a match open,
 * and close again when the search ends.
 */
export function searchSettings(root: HTMLElement, query: string, report: (sections: Set<string> | null) => void) {
  const words = query.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  const opened: HTMLDetailsElement[] = [];

  function apply() {
    const found = new Set<string>();
    for (const pane of root.querySelectorAll<HTMLElement>("[data-section]")) {
      // A section's own name finds all of it.
      const whole = says(pane.dataset.name ?? "", words);
      for (const section of pane.querySelectorAll("section")) {
        const rows = [...section.querySelectorAll(ROW)];
        const heading = section.querySelector("h3");
        const all = whole || (heading != null && says(textOf(heading), words));
        const hits = rows.filter((row) => all || says(textOf(row), words));
        const shown = all || hits.length > 0 || (rows.length === 0 && says(textOf(section), words));
        rows.forEach((row) => mark(row, !hits.includes(row)));
        mark(section, !shown);
        if (!shown) continue;
        found.add(pane.dataset.section!);
        for (const row of hits) {
          const fold = row.closest("details");
          if (fold && !fold.open) {
            fold.open = true;
            opened.push(fold);
          }
        }
      }
    }
    report(found);
  }

  if (words.length === 0) {
    root.querySelectorAll("[data-miss]").forEach((el) => mark(el, false));
    report(null);
    return { stop() {} };
  }
  apply();
  const watch = new MutationObserver(apply);
  watch.observe(root, { childList: true, subtree: true, characterData: true });
  return {
    stop() {
      watch.disconnect();
      opened.forEach((fold) => (fold.open = false));
    },
  };
}
