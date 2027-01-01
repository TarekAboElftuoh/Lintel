/** Multi-GB file transfer + CLIP frame engine (CREDIT backpressure, instantaneous Pause/Resume, 1 MiB BLAKE3). */
import { store, type ConflictPolicy } from '../state/app.svelte';
import { formatBytes } from '../i18n/bidi';
import { fill, tr } from '../i18n/strings';
import { FrameType, LEAF_SIZE, MAX_BODY, type RawFrame } from '../proto/frame';
import {
  ACK_STATUS, decodeAck, decodeCredit, decodeHello, decodeManifestEntry, decodeOffer, decodePause,
  DONE_SCOPE, encodeAbort, encodeAccept, encodeAck, encodeCredit, encodeDecline,
  encodeDone, encodeManifestEntry, encodeOffer, encodePause,
} from '../proto/messages';
import { blake3Hash, ctEqual, fileRootFromLeaves } from '../proto/blake3';
import { checkQuota, openReceiveSink, prepareSaveSink, type ReceiveSink } from '../storage/sink';
import type { QueuedFile } from '../storage/files';
import { sanitizeDeviceName } from './session-helpers';
import { PauseGate } from './pause-gate';
import { ClipChannel } from './clip';
import type { LintelLink } from './link';

const RECV_WINDOW = 8 * 1024 * 1024;

export class TransferEngine {
  private creditGranted = 0; private creditUsed = 0;
  private creditWaiters: Array<() => void> = [];
  private offerWaiter: ((accepted: boolean) => void) | null = null;
  private readonly gate = new PauseGate();
  private cancelled = false; private sendRun = 0; private sendingId = 0; private droppedId = 0; private nextTransferId = 1; private activeTransferId = 0;
  private readonly clip = new ClipChannel();
  private preopenedSink: ReceiveSink | null = null; private recvSink: ReceiveSink | null = null;
  private recvLeafChunks: Uint8Array[] = []; private recvLeafBytes = 0; private recvLeaves: Uint8Array[] = [];
  private recvFileTotal = 0; private recvFileName = ''; private recvTotalBytes = 0; private recvDoneBytes = 0;
  private recvEntries = 0; private recvFirstName = ''; private recvTransferId = 0; private recvStartMs = 0;
  private recvCreditGranted = RECV_WINDOW; private recvCreditReleased = 0; private recvCreditInit = false;
  private recvCreditHeld = false;

  private syncPaused(next: boolean): void {
    this.gate.set(next); store.paused = next;
    if (next) { store.speedBps = 0; store.etaSec = 0; }
  }
  private flushHeldCredit(link: LintelLink): void {
    if (!this.recvCreditHeld) return;
    this.recvCreditHeld = false; this.recvCreditGranted = this.recvCreditReleased + RECV_WINDOW;
    void link.sendFrame(encodeCredit(BigInt(this.recvCreditGranted))).catch(() => {});
  }
  setPaused(link: LintelLink | null, next: boolean): void {
    this.syncPaused(next); if (!link) return;
    void link.sendFrame(encodePause(this.activeTransferId || this.recvTransferId, next)).catch(() => {});
    if (!next) this.flushHeldCredit(link);
  }

  wasAway(ms: number): void { this.gate.leaveOut(ms); }

  async handleFrame(link: LintelLink, f: RawFrame): Promise<void> {
    const peerName = store.peers.find((p) => p.id === link.peer.peerId)?.name ?? 'Peer';
    // What was still on its way when this side cancelled receiving.
    const data = f.kind === FrameType.Manifest || f.kind === FrameType.Range || f.kind === FrameType.Done;
    if (data && this.droppedId !== 0 && f.transfer === this.droppedId) return;
    if (f.kind === FrameType.Hello) {
      const clean = sanitizeDeviceName(decodeHello(f.body).name);
      if (clean) {
        store.peers = store.peers.map((p) => (p.id === link.peer.peerId ? { ...p, name: clean } : p));
        if (store.selectedPeerId === link.peer.peerId) store.activePeerName = clean;
      }
    } else if (f.kind === FrameType.Cadence) {
      const remotePaused = decodePause(f.body);
      if (remotePaused !== null) {
        this.syncPaused(remotePaused);
        if (!remotePaused) this.flushHeldCredit(link);
      }
    } else if (f.kind === FrameType.Credit) {
      this.creditGranted = Math.max(this.creditGranted, Number(decodeCredit(f.body)));
      for (const w of this.creditWaiters.splice(0)) w();
    } else if (f.kind === FrameType.Accept || f.kind === FrameType.Decline) {
      this.offerWaiter?.(f.kind === FrameType.Accept); this.offerWaiter = null;
    } else if (f.kind === FrameType.Offer) {
      const o = decodeOffer(f.body);
      if (!(await checkQuota(Number(o.bytes)))) {
        store.showToast(tr(store.lang, 'web.storage.low'));
        await link.sendFrame(encodeDecline(f.transfer, 4));
        return;
      }
      this.gate.reset(); store.paused = false; this.recvCreditHeld = false; this.droppedId = 0;
      this.recvTransferId = f.transfer; this.activeTransferId = f.transfer;
      this.recvTotalBytes = Number(o.bytes); this.recvDoneBytes = 0; store.transferredBytes = 0;
      this.recvEntries = o.entries; this.recvFirstName = o.title;
      this.recvCreditGranted = RECV_WINDOW; this.recvCreditReleased = 0; this.recvCreditInit = false;
      this.recvStartMs = performance.now();
      store.offer = { peerId: link.peer.peerId, peerName, transferId: f.transfer, title: o.title, entries: o.entries, bytes: Number(o.bytes), conflict: 1 };
      if (store.autoAccept) await this.answerOffer(link, true, store.skipExisting ? 2 : 1, false);
      else store.sheet = 'offer';
    } else if (f.kind === FrameType.Manifest) {
      const entry = decodeManifestEntry(f.body);
      const pre = this.preopenedSink; this.preopenedSink = null;
      this.recvTransferId = f.transfer; this.activeTransferId = f.transfer;
      this.recvFileName = entry.path; this.recvFileTotal = Number(entry.size);
      if (!this.recvFirstName) {
        this.recvFirstName = entry.path; this.recvTotalBytes = this.recvFileTotal;
        this.recvEntries = 1; this.recvStartMs = performance.now();
      }
      this.recvLeaves = []; this.recvLeafChunks = []; this.recvLeafBytes = 0;
      this.recvSink = await openReceiveSink(entry.path, this.recvFileTotal, pre);
      store.receiving = true; store.activePeerName = peerName; store.phase = 'active';
      await link.sendFrame(encodeAck(f.transfer, f.file, 0n, 1n, ACK_STATUS.MANIFEST_RX));
      if (!this.recvCreditInit) { this.recvCreditInit = true; await link.sendFrame(encodeCredit(BigInt(this.recvCreditGranted))); }
    } else if (f.kind === FrameType.Range) {
      this.recvLeafChunks.push(f.body); this.recvLeafBytes += f.body.length; this.recvDoneBytes += f.body.length;
      this.updateProgress(this.recvDoneBytes, this.recvTotalBytes || this.recvFileTotal, this.recvStartMs);
      await link.sendFrame(encodeAck(f.transfer, f.file, f.offset, BigInt(f.body.length), ACK_STATUS.STORED));
    } else if (f.kind === FrameType.Done) {
      await this.handleDone(link, f, peerName);
    } else if (f.kind === FrameType.Abort) {
      // A late one, about a transfer that is over, must not end the next.
      if (f.transfer !== (this.sendingId || this.recvTransferId)) return;
      if (this.sendingId) this.stopSending();
      this.gate.reset(); store.paused = false; await this.abortReceive();
      store.triggerCancelPulse(); store.phase = 'idle';
    } else if (f.kind === FrameType.Clip) { await this.clip.handle(f, peerName);
    } else if (f.kind === FrameType.Ack) { decodeAck(f.body);
    } else if (f.kind === FrameType.Lanes) { void link.peer.laneSignal(f.body, (body) => link.sendLane(body)); }
  }

  private stopSending(): void {
    this.cancelled = true; this.sendingId = 0;
    this.offerWaiter?.(false); this.offerWaiter = null;
    for (const w of this.creditWaiters.splice(0)) w();
  }
  private async abortReceive(): Promise<void> {
    await this.recvSink?.abort().catch(() => {}); await this.preopenedSink?.abort().catch(() => {});
    this.recvSink = null; this.preopenedSink = null;
  }
  private updateProgress(done: number, total: number, startMs: number): void {
    // What was already on its way may still land after Pause; it is counted on Resume, not shown moving.
    if (this.gate.isPaused) { store.speedBps = 0; store.etaSec = 0; return; }
    store.transferredBytes = done; store.progress = total > 0 ? Math.min(1, done / total) : 1;
    store.speedBps = done / this.gate.activeElapsedSec(startMs);
    store.etaSec = store.speedBps > 0 ? Math.max(0, (total - done) / store.speedBps) : 0;
  }

  private async handleDone(link: LintelLink, f: RawFrame, peerName: string): Promise<void> {
    const scope = f.body[0]!; const digest = f.body.subarray(1);
    if (scope === DONE_SCOPE.LEAF) {
      const merged = new Uint8Array(this.recvLeafBytes);
      let p = 0;
      for (const c of this.recvLeafChunks) { merged.set(c, p); p += c.length; }
      this.recvLeafChunks = []; this.recvLeafBytes = 0;
      const hash = await blake3Hash(merged);
      if (!ctEqual(hash, digest)) { await link.sendFrame(encodeAck(f.transfer, f.file, f.offset, BigInt(merged.length), ACK_STATUS.RESEND)); return; }
      this.recvLeaves.push(hash);
      try { await this.recvSink?.writeChunk(merged); } catch {
        await this.abortReceive(); store.phase = 'failed'; store.showToast(tr(store.lang, 'web.storage.low'));
        await link.sendFrame(encodeAbort(f.transfer, 4)).catch(() => {}); return;
      }
      this.recvCreditReleased += merged.length;
      if (this.recvCreditReleased + RECV_WINDOW - this.recvCreditGranted >= RECV_WINDOW / 4) {
        if (this.gate.isPaused) this.recvCreditHeld = true;
        else { this.recvCreditGranted = this.recvCreditReleased + RECV_WINDOW; await link.sendFrame(encodeCredit(BigInt(this.recvCreditGranted))); }
      }
      await link.sendFrame(encodeAck(f.transfer, f.file, f.offset, BigInt(merged.length), ACK_STATUS.VERIFIED));
    } else if (scope === DONE_SCOPE.FILE) {
      const root = await fileRootFromLeaves(this.recvLeaves);
      if (!ctEqual(root, digest)) { await this.abortReceive(); store.phase = 'failed'; return; }
      try { await this.recvSink?.commit(); } catch { await this.abortReceive(); store.phase = 'failed'; store.showToast(tr(store.lang, 'web.storage.low')); return; }
      this.recvSink = null;
      await link.sendFrame(encodeAck(f.transfer, f.file, 0n, BigInt(this.recvFileTotal), ACK_STATUS.FILE_COMMITTED));
    } else if (scope === DONE_SCOPE.TRANSFER) {
      this.gate.reset(); store.paused = false;
      await link.sendFrame(encodeAck(f.transfer, 0, 0n, 0n, ACK_STATUS.TRANSFER_DONE));
      const total = this.recvTotalBytes || this.recvFileTotal;
      const title = this.recvFirstName || this.recvFileName;
      store.transferredBytes = total; store.progress = 1; store.phase = 'done';
      store.endNote = fill(store.lang, 'dock.end', { size: formatBytes(total) });
      store.pushHistory({ title, peerName, bytes: total, received: true, more: Math.max(0, this.recvEntries - 1) });
      store.ripple();
    }
  }

  async answerOffer(link: LintelLink, accept: boolean, conflict: ConflictPolicy, fromGesture = true): Promise<void> {
    const o = store.offer; if (!o) return;
    const pre = accept && fromGesture && o.entries === 1 ? await prepareSaveSink(o.title, o.bytes) : null;
    this.preopenedSink = pre; store.offer = null; store.sheet = 'none';
    await link.sendFrame(accept ? encodeAccept(o.transferId, conflict) : encodeDecline(o.transferId, 2));
  }

  async sendFiles(link: LintelLink, peerName: string, items: QueuedFile[]): Promise<void> {
    const totalBytes = items.reduce((s, it) => s + it.file.size, 0);
    const transferId = this.nextTransferId++;
    this.activeTransferId = transferId; this.sendingId = transferId; this.cancelled = false;
    // A cancelled run may still wait for a silent link: a newer one must not wake it up again.
    const run = ++this.sendRun; const isCancelled = () => this.cancelled || run !== this.sendRun;
    this.creditGranted = 0; this.creditUsed = 0; this.gate.reset(); store.paused = false;
    store.receiving = false; store.activePeerName = peerName; store.transferredBytes = 0; store.progress = 0; store.phase = 'waiting';
    const offerPromise = new Promise<boolean>((r) => { this.offerWaiter = r; });
    await link.sendFrame(encodeOffer(transferId, items.length, BigInt(totalBytes), items[0]!.relPath));
    const accepted = await offerPromise;
    if (run !== this.sendRun) return;
    if (!accepted || this.cancelled) { this.sendingId = 0; store.phase = 'idle'; return; }

    store.phase = 'active';
    const startMs = performance.now();
    let sentTotal = 0;
    for (let idx = 0; idx < items.length; idx++) {
      const { file, relPath } = items[idx]!;
      await this.gate.wait(isCancelled); if (isCancelled()) return;
      await link.sendFrame(encodeManifestEntry(transferId, idx, relPath, BigInt(file.size), BigInt(file.lastModified)));
      const leaves: Uint8Array[] = [];
      for (let leafStart = 0; leafStart < file.size; leafStart += LEAF_SIZE) {
        await this.gate.wait(isCancelled); if (isCancelled()) return;
        const leafBytes = new Uint8Array(await file.slice(leafStart, Math.min(leafStart + LEAF_SIZE, file.size)).arrayBuffer());
        const leafDigest = await blake3Hash(leafBytes);
        leaves.push(leafDigest);
        for (let off = 0; off < leafBytes.length; off += MAX_BODY) {
          await this.gate.wait(isCancelled); if (isCancelled()) return;
          const chunk = leafBytes.subarray(off, Math.min(off + MAX_BODY, leafBytes.length));
          while (this.creditUsed + chunk.length > this.creditGranted && !isCancelled()) {
            await new Promise<void>((r) => this.creditWaiters.push(r));
          }
          await this.gate.wait(isCancelled); if (isCancelled()) return;
          this.creditUsed += chunk.length;
          await link.sendFrame({ kind: FrameType.Range, transfer: transferId, file: idx, offset: BigInt(leafStart + off), body: chunk });
          if (isCancelled()) return;
          sentTotal += chunk.length;
          this.updateProgress(sentTotal, totalBytes, startMs);
        }
        await this.gate.wait(isCancelled); if (isCancelled()) return;
        await link.sendFrame(encodeDone(transferId, idx, BigInt(leafStart), DONE_SCOPE.LEAF, leafDigest));
      }
      await this.gate.wait(isCancelled); if (isCancelled()) return;
      await link.sendFrame(encodeDone(transferId, idx, 0n, DONE_SCOPE.FILE, await fileRootFromLeaves(leaves)));
    }
    await this.gate.wait(isCancelled); if (isCancelled()) return;
    await link.sendFrame(encodeDone(transferId, 0, 0n, DONE_SCOPE.TRANSFER));
    if (isCancelled()) return;
    this.sendingId = 0; this.gate.reset(); store.paused = false;
    store.transferredBytes = totalBytes; store.progress = 1; store.phase = 'done';
    store.endNote = fill(store.lang, 'dock.end', { size: formatBytes(totalBytes) });
    store.pushHistory({ title: items[0]!.relPath, peerName, bytes: totalBytes, received: false, more: items.length - 1 });
    store.tray = []; store.ripple();
  }

  async sendText(link: LintelLink, text: string): Promise<void> { await this.clip.sendText(link, text); }
  async sendImage(link: LintelLink, pngBytes: Uint8Array, peerName?: string): Promise<void> { await this.clip.sendImage(link, pngBytes, peerName); }
  async sendClipboard(link: LintelLink): Promise<void> { await this.clip.sendClipboard(link); }
  onPeerClosed(): void {
    this.stopSending(); this.gate.reset(); store.paused = false;
    void this.abortReceive();
    if (store.phase === 'waiting' || store.phase === 'active') store.phase = 'failed';
  }
  async cancel(link: LintelLink | null): Promise<void> {
    if (!this.sendingId) this.droppedId = this.recvTransferId;
    this.stopSending(); this.gate.reset(); store.paused = false;
    await this.abortReceive();
    // Not waited for: on a silent link it leaves only when the other side is back.
    if (link) void link.sendFrame(encodeAbort(this.activeTransferId || this.recvTransferId, 1)).catch(() => {});
    store.triggerCancelPulse(); store.phase = 'idle';
  }
}
