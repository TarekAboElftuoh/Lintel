/** Text & PNG screenshot (FrameType.Clip, kind=1/2) framing helper for TransferEngine. */
import { store } from '../state/app.svelte';
import { tr } from '../i18n/strings';
import { MAX_BODY, type RawFrame } from '../proto/frame';
import { CLIP_KIND, decodeClip, encodeClip } from '../proto/messages';
import {
  assertClipPngBound,
  copyPngToClipboard,
  MAX_CLIP_PNG_BYTES,
  MAX_CLIP_TEXT_BYTES,
  normalizeClipboardImageToPng,
  readClipboardContent,
} from './clip-image';
import type { LintelLink } from './link';

const CHUNK_CAP = MAX_BODY - 5;

export class ClipChannel {
  private nextId = 1;
  private buf: { id: number; total: number; kind: number; parts: Uint8Array[]; got: number } | null = null;

  async handle(f: RawFrame, peerName: string): Promise<void> {
    const c = decodeClip(f.body);
    const maxAllowed = c.kind === CLIP_KIND.PNG ? MAX_CLIP_PNG_BYTES : MAX_CLIP_TEXT_BYTES;
    if (c.total <= 0 || c.total > maxAllowed) {
      this.buf = null;
      return;
    }
    if (!this.buf || this.buf.id !== f.transfer) {
      this.buf = { id: f.transfer, total: c.total, kind: c.kind, parts: [], got: 0 };
    }
    this.buf.parts.push(c.chunk);
    this.buf.got += c.chunk.length;
    if (this.buf.got < this.buf.total) return;

    const full = new Uint8Array(this.buf.total);
    let p = 0;
    for (const part of this.buf.parts) {
      const slice = part.length + p > full.length ? part.subarray(0, full.length - p) : part;
      full.set(slice, p);
      p += slice.length;
    }
    const kind = this.buf.kind;
    this.buf = null;

    if (kind === CLIP_KIND.TEXT) {
      const text = new TextDecoder().decode(full);
      await navigator.clipboard?.writeText(text).catch(() => {});
      store.pushHistory({ title: text.slice(0, 80), peerName, bytes: full.length, received: true, more: 0 });
      store.showToast(`${tr(store.lang, 'web.clip.copied')}: ${text.slice(0, 48)}`);
    } else if (kind === CLIP_KIND.PNG) {
      const copy = new Uint8Array(full.byteLength);
      copy.set(full);
      const url = URL.createObjectURL(new Blob([copy], { type: 'image/png' }));
      const focused = typeof document !== 'undefined' && typeof document.hasFocus === 'function' && document.hasFocus();
      const autoCopied = store.clipboardSync && focused ? await copyPngToClipboard(full) : false;
      store.setReceivedClip({
        id: crypto.randomUUID(),
        peerName,
        bytes: full,
        size: full.length,
        url,
        at: Date.now(),
        autoCopied,
      });
      store.pushHistory({
        title: tr(store.lang, 'web.clip.screenshot'),
        peerName,
        bytes: full.length,
        received: true,
        more: 0,
      });
      store.ripple();
      if (autoCopied) store.showToast(tr(store.lang, 'web.clip.imageCopied'));
    }
  }

  async sendText(link: LintelLink, text: string): Promise<void> {
    if (!text) return;
    const bytes = new TextEncoder().encode(text).slice(0, MAX_CLIP_TEXT_BYTES);
    const id = this.nextId++;
    for (let off = 0; off < bytes.length; off += CHUNK_CAP) {
      const chunk = bytes.subarray(off, Math.min(off + CHUNK_CAP, bytes.length));
      await link.sendFrame(encodeClip(id, BigInt(off), bytes.length, CLIP_KIND.TEXT, chunk));
    }
    store.showToast(tr(store.lang, 'web.text.sent'));
  }

  async sendImage(link: LintelLink, pngBytes: Uint8Array, peerName?: string): Promise<void> {
    assertClipPngBound(pngBytes);
    const id = this.nextId++;
    for (let off = 0; off < pngBytes.length; off += CHUNK_CAP) {
      const chunk = pngBytes.subarray(off, Math.min(off + CHUNK_CAP, pngBytes.length));
      await link.sendFrame(encodeClip(id, BigInt(off), pngBytes.length, CLIP_KIND.PNG, chunk));
    }
    store.pushHistory({
      title: tr(store.lang, 'web.clip.screenshot'),
      peerName: peerName ?? store.selectedPeer?.name ?? 'Peer',
      bytes: pngBytes.length,
      received: false,
      more: 0,
    });
    store.ripple();
    store.showToast(tr(store.lang, 'web.clip.imageSent'));
  }

  async sendClipboard(link: LintelLink): Promise<void> {
    const content = await readClipboardContent();
    if (!content) return;
    if (content.kind === 'image') {
      const png = await normalizeClipboardImageToPng(content.blob);
      await this.sendImage(link, png);
    } else {
      await this.sendText(link, content.text);
    }
  }
}
