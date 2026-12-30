/** Multi-GB file transfer + CLIP frame engine (CREDIT backpressure & 1 MiB BLAKE3 leaves). */
import { store, type ConflictPolicy } from '../state/app.svelte';
import { formatBytes } from '../i18n/bidi';
import { fill, tr } from '../i18n/strings';
import { FrameType, LEAF_SIZE, MAX_BODY, type RawFrame } from '../proto/frame';
import {
  ACK_STATUS, CLIP_KIND, decodeAck, decodeClip, decodeCredit, decodeManifestEntry, decodeOffer,
  DONE_SCOPE, encodeAbort, encodeAccept, encodeAck, encodeClip, encodeCredit, encodeDecline,
  encodeDone, encodeManifestEntry, encodeOffer,
} from '../proto/messages';
import { blake3Hash, ctEqual, fileRootFromLeaves } from '../proto/blake3';
import { checkQuota, openReceiveSink, type ReceiveSink } from '../storage/sink';
import type { QueuedFile } from '../storage/files';
import type { LintelLink } from './link';

const RECV_WINDOW = 8 * 1024 * 1024;

export class TransferEngine {
  private creditGranted = 0;
  private creditUsed = 0;
  private creditWaiters: Array<() => void> = [];
  private offerWaiter: ((accepted: boolean) => void) | null = null;
  private cancelled = false;
  private nextTransferId = 1;
  private nextClipId = 1;

  private recvSink: ReceiveSink | null = null;
  private recvLeafChunks: Uint8Array[] = [];
  private recvLeafBytes = 0;
  private recvLeaves: Uint8Array[] = [];
  private recvFileTotal = 0;
  private recvFileDone = 0;
  private recvFileName = '';
  private recvTransferId = 0;
  private recvStartMs = 0;
  private recvCreditGranted = RECV_WINDOW;
  private recvCreditReleased = 0;
  private clipBuf: { id: number; total: number; kind: number; parts: Uint8Array[]; got: number } | null = null;

  async handleFrame(link: LintelLink, f: RawFrame): Promise<void> {
    const peerName = store.peers.find((p) => p.id === link.peer.peerId)?.name ?? 'Peer';
    if (f.kind === FrameType.Credit) {
      this.creditGranted = Number(decodeCredit(f.body));
      for (const w of this.creditWaiters.splice(0)) w();
    } else if (f.kind === FrameType.Accept || f.kind === FrameType.Decline) {
      this.offerWaiter?.(f.kind === FrameType.Accept);
      this.offerWaiter = null;
    } else if (f.kind === FrameType.Offer) {
      const o = decodeOffer(f.body);
      if (!(await checkQuota(Number(o.bytes)))) {
        store.showToast(tr(store.lang, 'web.storage.low'));
        await link.sendFrame(encodeDecline(f.transfer, 4));
        return;
      }
      store.offer = { peerId: link.peer.peerId, peerName, transferId: f.transfer, title: o.title, entries: o.entries, bytes: Number(o.bytes), conflict: 1 };
      if (store.autoAccept) await this.answerOffer(link, true, store.skipExisting ? 2 : 1);
      else store.sheet = 'offer';
    } else if (f.kind === FrameType.Manifest) {
      const entry = decodeManifestEntry(f.body);
      this.recvTransferId = f.transfer; this.recvFileName = entry.path; this.recvFileTotal = Number(entry.size);
      this.recvFileDone = 0; this.recvLeaves = []; this.recvLeafChunks = []; this.recvLeafBytes = 0;
      this.recvStartMs = performance.now(); this.recvSink = await openReceiveSink(entry.path, this.recvFileTotal);
      store.receiving = true; store.activePeerName = peerName; store.phase = 'active';
      this.recvCreditGranted = RECV_WINDOW; this.recvCreditReleased = 0;
      await link.sendFrame(encodeAck(f.transfer, f.file, 0n, 1n, ACK_STATUS.MANIFEST_RX));
      await link.sendFrame(encodeCredit(BigInt(this.recvCreditGranted)));
    } else if (f.kind === FrameType.Range) {
      this.recvLeafChunks.push(f.body);
      this.recvLeafBytes += f.body.length;
      this.recvFileDone += f.body.length;
      this.updateProgress(this.recvFileDone, this.recvFileTotal, this.recvStartMs);
      await link.sendFrame(encodeAck(f.transfer, f.file, f.offset, BigInt(f.body.length), ACK_STATUS.STORED));
    } else if (f.kind === FrameType.Done) {
      await this.handleDone(link, f, peerName);
    } else if (f.kind === FrameType.Abort) {
      await this.recvSink?.abort();
      this.recvSink = null;
      store.cancels += 1;
      store.phase = 'idle';
    } else if (f.kind === FrameType.Clip && store.clipboardSync) {
      await this.handleClip(f);
    } else if (f.kind === FrameType.Ack) {
      decodeAck(f.body);
    }
  }

  private updateProgress(done: number, total: number, startMs: number): void {
    const elapsed = Math.max(0.05, (performance.now() - startMs) / 1000);
    store.speedBps = done / elapsed;
    store.progress = total > 0 ? done / total : 1;
    store.etaSec = store.speedBps > 0 ? Math.max(0, (total - done) / store.speedBps) : 0;
  }

  private async handleDone(link: LintelLink, f: RawFrame, peerName: string): Promise<void> {
    const scope = f.body[0]!;
    const digest = f.body.subarray(1);
    if (scope === DONE_SCOPE.LEAF) {
      const merged = new Uint8Array(this.recvLeafBytes);
      let p = 0;
      for (const c of this.recvLeafChunks) { merged.set(c, p); p += c.length; }
      this.recvLeafChunks = [];
      this.recvLeafBytes = 0;
      const hash = await blake3Hash(merged);
      if (!ctEqual(hash, digest)) {
        await link.sendFrame(encodeAck(f.transfer, f.file, f.offset, BigInt(merged.length), ACK_STATUS.RESEND));
        return;
      }
      this.recvLeaves.push(hash);
      await this.recvSink?.writeChunk(merged);
      this.recvCreditReleased += merged.length;
      if (this.recvCreditReleased + RECV_WINDOW - this.recvCreditGranted >= RECV_WINDOW / 4) {
        this.recvCreditGranted = this.recvCreditReleased + RECV_WINDOW;
        await link.sendFrame(encodeCredit(BigInt(this.recvCreditGranted)));
      }
      await link.sendFrame(encodeAck(f.transfer, f.file, f.offset, BigInt(merged.length), ACK_STATUS.VERIFIED));
    } else if (scope === DONE_SCOPE.FILE) {
      const root = await fileRootFromLeaves(this.recvLeaves);
      if (!ctEqual(root, digest)) {
        await this.recvSink?.abort();
        store.phase = 'failed';
        return;
      }
      await this.recvSink?.commit();
      this.recvSink = null;
      await link.sendFrame(encodeAck(f.transfer, f.file, 0n, BigInt(this.recvFileTotal), ACK_STATUS.FILE_COMMITTED));
    } else if (scope === DONE_SCOPE.TRANSFER) {
      await link.sendFrame(encodeAck(f.transfer, 0, 0n, 0n, ACK_STATUS.TRANSFER_DONE));
      store.progress = 1;
      store.phase = 'done';
      store.endNote = fill(store.lang, 'dock.end', { size: formatBytes(this.recvFileTotal) });
      store.pushHistory({ title: this.recvFileName, peerName, bytes: this.recvFileTotal, received: true, more: 0 });
      store.ripple();
    }
  }

  private async handleClip(f: RawFrame): Promise<void> {
    const c = decodeClip(f.body);
    if (!this.clipBuf || this.clipBuf.id !== f.transfer) {
      this.clipBuf = { id: f.transfer, total: c.total, kind: c.kind, parts: [], got: 0 };
    }
    this.clipBuf.parts.push(c.chunk);
    this.clipBuf.got += c.chunk.length;
    if (this.clipBuf.got >= this.clipBuf.total) {
      const full = new Uint8Array(this.clipBuf.total);
      let p = 0;
      for (const part of this.clipBuf.parts) { full.set(part, p); p += part.length; }
      if (this.clipBuf.kind === CLIP_KIND.TEXT) {
        await navigator.clipboard?.writeText(new TextDecoder().decode(full)).catch(() => {});
        store.showToast(tr(store.lang, 'web.clip.copied'));
      }
      this.clipBuf = null;
    }
  }

  async answerOffer(link: LintelLink, accept: boolean, conflict: ConflictPolicy): Promise<void> {
    const o = store.offer;
    store.offer = null;
    store.sheet = 'none';
    if (!o) return;
    await link.sendFrame(accept ? encodeAccept(o.transferId, conflict) : encodeDecline(o.transferId, 2));
  }

  async sendFiles(link: LintelLink, peerName: string, items: QueuedFile[]): Promise<void> {
    const totalBytes = items.reduce((s, it) => s + it.file.size, 0);
    const transferId = this.nextTransferId++;
    this.cancelled = false; this.creditGranted = 0; this.creditUsed = 0;
    store.receiving = false; store.activePeerName = peerName; store.progress = 0; store.phase = 'waiting';

    await link.sendFrame(encodeOffer(transferId, items.length, BigInt(totalBytes), items[0]!.relPath));
    const accepted = await new Promise<boolean>((r) => { this.offerWaiter = r; });
    if (!accepted) { store.phase = 'idle'; return; }

    store.phase = 'active';
    const startMs = performance.now();
    let sentTotal = 0;

    for (let idx = 0; idx < items.length; idx++) {
      const { file, relPath } = items[idx]!;
      await link.sendFrame(encodeManifestEntry(transferId, idx, relPath, BigInt(file.size), BigInt(file.lastModified)));
      const leaves: Uint8Array[] = [];

      for (let leafStart = 0; leafStart < file.size; leafStart += LEAF_SIZE) {
        if (this.cancelled) return;
        const leafBytes = new Uint8Array(await file.slice(leafStart, Math.min(leafStart + LEAF_SIZE, file.size)).arrayBuffer());
        const leafDigest = await blake3Hash(leafBytes);
        leaves.push(leafDigest);

        for (let off = 0; off < leafBytes.length; off += MAX_BODY) {
          while (store.paused && !this.cancelled) await new Promise((r) => setTimeout(r, 100));
          if (this.cancelled) return;
          const chunk = leafBytes.subarray(off, Math.min(off + MAX_BODY, leafBytes.length));
          while (this.creditUsed + chunk.length > this.creditGranted && !this.cancelled) {
            await new Promise<void>((r) => this.creditWaiters.push(r));
          }
          if (this.cancelled) return;
          this.creditUsed += chunk.length;
          await link.sendFrame({ kind: FrameType.Range, transfer: transferId, file: idx, offset: BigInt(leafStart + off), body: chunk });
          sentTotal += chunk.length;
          this.updateProgress(sentTotal, totalBytes, startMs);
        }
        await link.sendFrame(encodeDone(transferId, idx, BigInt(leafStart), DONE_SCOPE.LEAF, leafDigest));
      }
      await link.sendFrame(encodeDone(transferId, idx, 0n, DONE_SCOPE.FILE, await fileRootFromLeaves(leaves)));
    }

    await link.sendFrame(encodeDone(transferId, 0, 0n, DONE_SCOPE.TRANSFER));
    store.progress = 1;
    store.phase = 'done';
    store.endNote = fill(store.lang, 'dock.end', { size: formatBytes(totalBytes) });
    store.pushHistory({ title: items[0]!.relPath, peerName, bytes: totalBytes, received: false, more: items.length - 1 });
    store.tray = [];
    store.ripple();
  }

  async sendText(link: LintelLink, text: string): Promise<void> {
    if (!text) return;
    const bytes = new TextEncoder().encode(text).slice(0, 1024 * 1024);
    const id = this.nextClipId++;
    for (let off = 0; off < bytes.length; off += MAX_BODY - 5) {
      await link.sendFrame(encodeClip(id, BigInt(off), bytes.length, CLIP_KIND.TEXT, bytes.subarray(off, Math.min(off + MAX_BODY - 5, bytes.length))));
    }
    store.showToast(tr(store.lang, 'web.text.sent'));
  }

  async sendClipboard(link: LintelLink): Promise<void> {
    const text = await navigator.clipboard.readText();
    if (text) await this.sendText(link, text);
  }

  async cancel(link: LintelLink | null): Promise<void> {
    this.cancelled = true;
    for (const w of this.creditWaiters.splice(0)) w();
    await this.recvSink?.abort().catch(() => {});
    this.recvSink = null;
    if (link) await link.sendFrame(encodeAbort(this.recvTransferId, 1)).catch(() => {});
    store.cancels += 1;
    store.phase = 'idle';
  }
}
