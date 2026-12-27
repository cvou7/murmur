// What the last pages showed, kept while the app runs. Going
// back or forward draws a page from this at once, at the scroll position it was
// left at; the page then asks the backend again quietly, so changes made in
// the meantime still show.

import { Recent } from "./recent";

/** Entries, not pages: a page may keep two or three. */
const KEEP = 40;
let pages = new Recent(KEEP);

export function kept<T>(key: string): T | undefined {
  return pages.get(key) as T | undefined;
}

export function keep(key: string, value: unknown) {
  pages.set(key, value);
}

export function clearKept() {
  pages = new Recent(KEEP);
}
