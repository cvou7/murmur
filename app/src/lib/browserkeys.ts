/** A web browser's shortcut that has no place in an app: find, print, save the
 *  page, view its source, downloads, history, open a file, caret browsing and,
 *  in an installed app, reload. Murmur's own uses of these keys run as usual. */
export function browserKey(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey">, installed: boolean): boolean {
  const key = e.key.toLowerCase();
  if (installed && key === "f5") return true;
  if (key === "f3" || key === "f7") return true;
  if (!(e.ctrlKey || e.metaKey) || e.altKey) return false;
  if (key === "r") return installed;
  return ["f", "g", "h", "j", "o", "p", "s", "u"].includes(key);
}
