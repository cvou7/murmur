// Getting a picture the user chose ready to be a playlist's cover:
// scaled down to a square-friendly size and saved as a JPEG, so a huge photo
// never makes the app slow or fills the database.

/** The longest side kept, in pixels. */
export const PICTURE_SIDE = 800;

/** Whether the file looks like a picture a web view can open. */
export function isPicture(file: Pick<File, "type" | "name">): boolean {
  return /^image\/(png|jpe?g|webp|gif|bmp|avif)$/.test(file.type) || /\.(png|jpe?g|webp|gif|bmp|avif)$/i.test(file.name);
}

/** The size to draw a picture at: its own, or scaled so its longest side is `max`. */
export function fitSize(width: number, height: number, max = PICTURE_SIDE): { width: number; height: number } {
  const longest = Math.max(width, height);
  if (longest <= max) return { width, height };
  const k = max / longest;
  return { width: Math.max(1, Math.round(width * k)), height: Math.max(1, Math.round(height * k)) };
}

/** Scales a picture down and returns it as a JPEG. */
export async function preparePicture(file: Blob): Promise<Blob> {
  const bitmap = await createImageBitmap(file).catch(() => null);
  if (!bitmap) throw new Error("That file isn't a picture Murmur can open.");
  const { width, height } = fitSize(bitmap.width, bitmap.height);
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("Couldn't prepare the picture.");
  // A transparent picture sits on black, like the rest of the app, rather than going blank in a JPEG.
  ctx.fillStyle = "#000";
  ctx.fillRect(0, 0, width, height);
  ctx.drawImage(bitmap, 0, 0, width, height);
  bitmap.close();
  const out = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/jpeg", 0.9));
  if (!out) throw new Error("Couldn't prepare the picture.");
  return out;
}
