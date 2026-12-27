/** Where a header's menu opens: at the pointer for a right-click, under the
 *  button for its "More". */
export function menuAt(e: MouseEvent): { x: number; y: number } {
  if (e.type === "contextmenu") {
    e.preventDefault();
    return { x: e.clientX, y: e.clientY };
  }
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  return { x: r.left, y: r.bottom };
}
