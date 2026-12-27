// "Save image" and "Copy image" for the picture that was right-clicked, at
// the largest size Murmur can get.

import { invoke, isTauri } from "@tauri-apps/api/core";

export interface Picture {
  src: string;
  /** What to call a saved file. */
  name: string;
}

/** The picture under a right-click, if it was on one. */
export function pictureAt(target: EventTarget | null): Picture | null {
  if (!(target instanceof Element)) return null;
  const img =
    target.closest("img") ??
    target.closest(".cover, .pic, .art, .thumb, .face, .avatar")?.querySelector<HTMLImageElement>("img:not(.under)");
  const src = img?.getAttribute("src");
  return src ? { src, name: nameNear(img as Element) } : null;
}

/** The words shown beside a picture, for its file name. */
function nameNear(img: Element): string {
  for (let el = img.parentElement, i = 0; el && i < 5; el = el.parentElement, i++) {
    const words = [...el.querySelectorAll("h1, .title, .name, .t")]
      .slice(0, 1)
      .concat([...el.querySelectorAll(".artist, .by, .a")].slice(0, 1))
      .map((n) => n.textContent?.trim())
      .filter(Boolean);
    if (words.length) return words.reverse().join(" - ");
  }
  return "Cover";
}

/** A name Windows and Linux both take. */
export function fileName(name: string): string {
  // eslint-disable-next-line no-control-regex
  const clean = name.replace(/[<>:"/\\|?*\u0000-\u001f]+/g, " ").replace(/\s+/g, " ").trim().slice(0, 120);
  return `${clean.replace(/^\.+|[. ]+$/g, "") || "Cover"}.png`;
}

/** The same picture's addresses, largest first. */
export function larger(src: string): string[] {
  const out: string[] = [];
  if (/\/\/i\.ytimg\.com\/vi\//.test(src)) out.push(src.replace(/\/[a-z]*default\.jpg.*$/, "/maxresdefault.jpg"));
  else if (/\.googleusercontent\.com\/|\.ggpht\.com\//.test(src)) out.push(src.replace(/=[ws]\d+[^/]*$/, "=s0"));
  else if (/\.sndcdn\.com\//.test(src)) out.push(src.replace(/-(large|t\d+x\d+|crop|small)(\.\w+)$/, "-t500x500$2"));
  else if (/\.mzstatic\.com\//.test(src)) out.push(src.replace(/\/\d+x\d+(bb|cc)\./, "/3000x3000$1."));
  return out.includes(src) ? out : [...out, src];
}

function load(src: string): Promise<HTMLImageElement | null> {
  return new Promise((done) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.referrerPolicy = "no-referrer";
    img.onload = () => done(img);
    img.onerror = () => done(null);
    // Its own address: a copy an <img> cached without CORS can't be read.
    img.src = src.startsWith("data:") || src.startsWith("blob:") ? src : `${src}${src.includes("?") ? "&" : "?"}whole`;
  });
}

async function png(src: string): Promise<Blob> {
  for (const at of larger(src)) {
    const img = await load(at);
    // YouTube answers a size it doesn't have with a 120x90 placeholder.
    if (!img || (at.includes("maxresdefault") && img.naturalWidth <= 120)) continue;
    const canvas = document.createElement("canvas");
    canvas.width = img.naturalWidth;
    canvas.height = img.naturalHeight;
    canvas.getContext("2d")?.drawImage(img, 0, 0);
    const blob = await new Promise<Blob | null>((done) => canvas.toBlob(done, "image/png"));
    if (blob) return blob;
  }
  throw new Error("Couldn't read that picture.");
}

export async function copyPicture(p: Picture): Promise<void> {
  // The clipboard is handed a promise, so the click still counts while it loads.
  await navigator.clipboard.write([new ClipboardItem({ "image/png": png(p.src) })]);
}

/** Asks where, then writes it. Returns false when that was called off. */
export async function savePicture(p: Picture): Promise<boolean> {
  if (!isTauri()) {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(await png(p.src));
    a.download = fileName(p.name);
    a.click();
    URL.revokeObjectURL(a.href);
    return true;
  }
  const bytes = new Uint8Array(await (await png(p.src)).arrayBuffer());
  // The shell asks where, so the page never names a path.
  return invoke<boolean>("save_image", bytes, { headers: { name: encodeURIComponent(fileName(p.name)) } });
}
