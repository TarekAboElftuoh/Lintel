/** Clipboard image/PNG normalization (<= 16 MiB), Async Clipboard read/write, and PNG download helpers. */

export const MAX_CLIP_TEXT_BYTES = 1024 * 1024;
export const MAX_CLIP_PNG_BYTES = 16 * 1024 * 1024;

const PNG_MAGIC = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a] as const;

export type ClipboardReadResult =
  | { kind: 'image'; blob: Blob }
  | { kind: 'text'; text: string }
  | null;

export function isPngBytes(bytes: Uint8Array): boolean {
  if (bytes.length < PNG_MAGIC.length) return false;
  for (let i = 0; i < PNG_MAGIC.length; i++) {
    if (bytes[i] !== PNG_MAGIC[i]) return false;
  }
  return true;
}

export function assertClipPngBound(bytes: Uint8Array): void {
  if (bytes.length === 0) throw new Error('CLIP_IMAGE_EMPTY');
  if (bytes.length > MAX_CLIP_PNG_BYTES) throw new Error('CLIP_IMAGE_TOO_LARGE');
}

async function blobToPngViaCanvas(blob: Blob): Promise<Uint8Array> {
  if (typeof createImageBitmap === 'function' && typeof OffscreenCanvas !== 'undefined') {
    const bmp = await createImageBitmap(blob);
    try {
      const canvas = new OffscreenCanvas(bmp.width, bmp.height);
      const ctx = canvas.getContext('2d');
      if (!ctx) throw new Error('CLIP_CANVAS_UNAVAILABLE');
      ctx.drawImage(bmp, 0, 0);
      const out = await canvas.convertToBlob({ type: 'image/png' });
      return new Uint8Array(await out.arrayBuffer());
    } finally {
      bmp.close();
    }
  }
  if (typeof document === 'undefined') throw new Error('CLIP_CANVAS_UNAVAILABLE');
  const url = URL.createObjectURL(blob);
  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image();
      el.onload = () => resolve(el);
      el.onerror = () => reject(new Error('CLIP_IMAGE_DECODE_FAILED'));
      el.src = url;
    });
    const canvas = document.createElement('canvas');
    canvas.width = img.naturalWidth || img.width;
    canvas.height = img.naturalHeight || img.height;
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('CLIP_CANVAS_UNAVAILABLE');
    ctx.drawImage(img, 0, 0);
    const out = await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob((b) => (b ? resolve(b) : reject(new Error('CLIP_PNG_ENCODE_FAILED'))), 'image/png');
    });
    return new Uint8Array(await out.arrayBuffer());
  } finally {
    URL.revokeObjectURL(url);
  }
}

/** Ensures clipboard image blobs (PNG/JPEG/WebP/etc.) are clean PNG bytes <= 16 MiB. */
export async function normalizeClipboardImageToPng(blob: Blob): Promise<Uint8Array> {
  if (blob.size === 0) throw new Error('CLIP_IMAGE_EMPTY');
  const raw = new Uint8Array(await blob.arrayBuffer());
  const png = blob.type === 'image/png' || isPngBytes(raw) ? raw : await blobToPngViaCanvas(blob);
  assertClipPngBound(png);
  return png;
}

/** Reads an image or plain text from the system clipboard (must be called from a user gesture). */
export async function readClipboardContent(): Promise<ClipboardReadResult> {
  const clip = typeof navigator !== 'undefined' ? navigator.clipboard : undefined;
  if (!clip) throw new Error('CLIP_UNSUPPORTED');

  if (typeof clip.read === 'function') {
    const items = await clip.read();
    for (const item of items) {
      if (item.types.includes('image/png')) {
        return { kind: 'image', blob: await item.getType('image/png') };
      }
      const imgType = item.types.find((t) => t.startsWith('image/'));
      if (imgType) {
        return { kind: 'image', blob: await item.getType(imgType) };
      }
    }
    for (const item of items) {
      if (item.types.includes('text/plain')) {
        const text = (await (await item.getType('text/plain')).text()).trim();
        if (text) return { kind: 'text', text };
      }
    }
    return null;
  }

  if (typeof clip.readText === 'function') {
    const text = (await clip.readText()).trim();
    return text ? { kind: 'text', text } : null;
  }

  throw new Error('CLIP_UNSUPPORTED');
}

/** Copies PNG bytes to the system clipboard using ClipboardItem when supported. */
export async function copyPngToClipboard(bytes: Uint8Array): Promise<boolean> {
  try {
    if (typeof navigator === 'undefined' || !navigator.clipboard?.write || typeof ClipboardItem === 'undefined') {
      return false;
    }
    if (typeof ClipboardItem.supports === 'function' && !ClipboardItem.supports('image/png')) {
      return false;
    }
    const copy = new Uint8Array(bytes.byteLength);
    copy.set(bytes);
    const blob = new Blob([copy], { type: 'image/png' });
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]);
    return true;
  } catch {
    return false;
  }
}

/** Triggers a direct browser download for a received PNG screenshot. */
export function savePngBytes(bytes: Uint8Array, filename?: string): void {
  if (typeof document === 'undefined') return;
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  const url = URL.createObjectURL(new Blob([copy], { type: 'image/png' }));
  const a = document.createElement('a');
  a.href = url;
  a.download = filename ?? `lintel-screenshot-${Date.now()}.png`;
  document.body.appendChild(a);
  a.click();
  a.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 1500);
}
