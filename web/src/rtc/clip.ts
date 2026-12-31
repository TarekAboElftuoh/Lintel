/** Text & clipboard (FrameType.Clip) framing helper for TransferEngine. */
import { store } from '../state/app.svelte';
import { tr } from '../i18n/strings';
import { MAX_BODY, type RawFrame } from '../proto/frame';
import { CLIP_KIND, decodeClip, encodeClip } from '../proto/messages';
import type { LintelLink } from './link';

export class ClipChannel {
  private nextId = 1;
  private buf: { id: number; total: number; kind: number; parts: Uint8Array[]; got: number } | null = null;

  async handle(f: RawFrame, peerName: string): Promise<void> {
    const c = decodeClip(f.body);
    if (!this.buf || this.buf.id !== f.transfer) {
      this.buf = { id: f.transfer, total: c.total, kind: c.kind, parts: [], got: 0 };
    }
    this.buf.parts.push(c.chunk);
    this.buf.got += c.chunk.length;
    if (this.buf.got < this.buf.total) return;

    const full = new Uint8Array(this.buf.total);
    let p = 0;
    for (const part of this.buf.parts) { full.set(part, p); p += part.length; }
    if (this.buf.kind === CLIP_KIND.TEXT) {
      const text = new TextDecoder().decode(full);
      await navigator.clipboard?.writeText(text).catch(() => {});
      store.pushHistory({ title: text.slice(0, 80), peerName, bytes: full.length, received: true, more: 0 });
      store.showToast(`${tr(store.lang, 'web.clip.copied')}: ${text.slice(0, 48)}`);
    }
    this.buf = null;
  }

  async sendText(link: LintelLink, text: string): Promise<void> {
    if (!text) return;
    const bytes = new TextEncoder().encode(text).slice(0, 1024 * 1024);
    const id = this.nextId++;
    for (let off = 0; off < bytes.length; off += MAX_BODY - 5) {
      await link.sendFrame(encodeClip(id, BigInt(off), bytes.length, CLIP_KIND.TEXT, bytes.subarray(off, Math.min(off + MAX_BODY - 5, bytes.length))));
    }
    store.showToast(tr(store.lang, 'web.text.sent'));
  }

  async sendClipboard(link: LintelLink): Promise<void> {
    const text = await navigator.clipboard.readText();
    if (text) await this.sendText(link, text);
  }
}
