/**
 * Strict engine for one link to native Lintel, which speaks docs/protocol.md to the letter.
 * Same methods as TransferEngine, so the controller can use either. Credit counts for the life of the link.
 */
import { store, type ConflictPolicy } from '../../state/app.svelte';
import { formatBytes } from '../../i18n/bidi';
import { fill, tr } from '../../i18n/strings';
import { FrameType, type RawFrame } from '../../proto/frame';
import { decodeCredit, encodeCredit } from '../../proto/messages';
import { prepareSaveSink } from '../../storage/sink';
import type { QueuedFile } from '../../storage/files';
import { ClipChannel } from '../clip';
import { PauseGate } from '../pause-gate';
import type { LintelLink } from '../link';
import { StrictReceiver } from './receiver';
import type { RxInfo } from './rx-books';
import { StrictSender } from './sender';
import { cadenceFrame, CODE, errorFrame, keyIsLarger, newTransferId, pongFrame, Violation } from './wire';

const RECV_WINDOW = 8 * 1024 * 1024;
/** Native sends PING at least this often, and each one is answered. */
const CADENCE_MS = 5000;

export class StrictSession {
  private readonly larger: boolean;
  private readonly gate = new PauseGate();
  private readonly clip = new ClipChannel();
  private clips: Promise<void> = Promise.resolve();
  private tx: StrictSender | null = null;
  private readonly rx: StrictReceiver;
  private txGranted = 0; private txUsed = 0;
  private creditWaiters: Array<() => void> = [];
  private rxGranted = RECV_WINDOW; private rxReceived = 0; private rxReleased = 0; private rxUrgent = false;
  private startMs = 0;
  private closed = false;

  constructor(private readonly link: LintelLink) {
    this.larger = keyIsLarger(link.localKey, link.peerKey);
    this.rx = new StrictReceiver({
      send: (f) => this.post(f),
      release: (n, now) => { this.rxReleased += n; this.rxUrgent ||= now ?? false; this.grant(); },
      busy: () => this.tx !== null,
      offered: (info) => this.offered(info),
      started: () => this.begin(true),
      progress: (done, total) => this.progress(done, total),
      ended: (info, skipped, code) => this.received(info, skipped, code),
    });
  }

  /** Right after HELLO. */
  start(): void {
    this.post(cadenceFrame(CADENCE_MS));
    this.post(encodeCredit(BigInt(this.rxGranted)));
  }

  private get peerName(): string { return store.peers.find((p) => p.id === this.link.peer.peerId)?.name ?? 'Peer'; }
  private post(f: RawFrame): void { if (!this.closed) void this.link.sendFrame(f).catch(() => {}); }

  /** Pause on the receiving side is only this: no new credit. */
  private grant(): void {
    const next = this.rxReleased + RECV_WINDOW;
    if (this.gate.isPaused || next === this.rxGranted) return;
    if (!this.rxUrgent && next - this.rxGranted < RECV_WINDOW / 4) return;
    this.rxUrgent = false;
    this.rxGranted = next;
    this.post(encodeCredit(BigInt(next)));
  }

  async handleFrame(_link: LintelLink, f: RawFrame): Promise<void> {
    try { this.route(f); } catch (e) {
      // ERROR(12) needs a moment to leave before the caller closes the link.
      await this.link.sendFrame(errorFrame(0, 0, CODE.PROTOCOL)).catch(() => {});
      await new Promise((r) => setTimeout(r, 100));
      throw e;
    }
  }

  private route(f: RawFrame): void {
    const ours = f.transfer >>> 31 === (this.larger ? 1 : 0);
    switch (f.kind) {
      case FrameType.Ping: this.post(pongFrame(f.body)); return;
      case FrameType.Pong: case FrameType.Cadence: case FrameType.Paths: return;
      case FrameType.Credit: {
        const granted = Number(decodeCredit(f.body));
        if (granted < this.txGranted) throw new Violation('credit decreased');
        this.txGranted = granted;
        this.wakeCredit();
        return;
      }
      case FrameType.Clip: this.clips = this.clips.then(() => this.clip.handle(f, this.peerName)).catch(() => {}); return;
      case FrameType.Accept: case FrameType.Decline: case FrameType.Ack:
        if (!ours) throw new Violation('transfer id');
        this.answered(f);
        return;
      case FrameType.Abort: case FrameType.Error:
        if (f.transfer === 0) {
          if (f.kind === FrameType.Abort) { this.tx?.abort(false); this.rx.abort(false); }
        } else if (!ours) this.rx.frame(f);
        else this.answered(f);
        return;
      case FrameType.Offer: case FrameType.Manifest: case FrameType.Range: case FrameType.Done:
        if (ours || f.transfer === 0) throw new Violation('transfer id');
        if (f.kind === FrameType.Range) {
          this.rxReceived += f.body.length;
          if (this.rxReceived > this.rxGranted) throw new Violation('credit exceeded');
        }
        this.rx.frame(f);
        return;
      default: throw new Violation('unexpected frame');
    }
  }

  /** Late answers about an older transfer are dropped. */
  private answered(f: RawFrame): void {
    if (this.tx?.id !== f.transfer) return;
    this.tx.frame(f);
    // It may be over, or done with the file that waits for credit.
    this.wakeCredit();
  }
  private wakeCredit(): void { for (const w of this.creditWaiters.splice(0)) w(); }
  private async credit(bytes: number, over: () => boolean): Promise<void> {
    while (!over() && this.txUsed + bytes > this.txGranted) await new Promise<void>((r) => this.creditWaiters.push(r));
    if (!over()) this.txUsed += bytes;
  }

  private begin(receiving: boolean): void {
    this.resume();
    this.startMs = performance.now();
    store.receiving = receiving; store.activePeerName = this.peerName;
    store.transferredBytes = 0; store.progress = 0; store.speedBps = 0; store.phase = 'active';
  }
  private resume(): void { this.gate.reset(); store.paused = false; this.grant(); }

  private progress(done: number, total: number): void {
    if (this.gate.isPaused) { store.speedBps = 0; store.etaSec = 0; return; }
    store.transferredBytes = done; store.progress = total > 0 ? Math.min(1, done / total) : 1;
    store.speedBps = done / this.gate.activeElapsedSec(this.startMs);
    store.etaSec = store.speedBps > 0 ? Math.max(0, (total - done) / store.speedBps) : 0;
  }

  private finished(title: string, bytes: number, entries: number, received: boolean, skipped: number): void {
    store.transferredBytes = bytes; store.progress = 1;
    store.endNote = fill(store.lang, 'dock.end', { size: formatBytes(bytes) });
    store.phase = skipped > 0 ? 'failed' : 'done';
    store.pushHistory({ title, peerName: this.peerName, bytes, received, more: Math.max(0, entries - 1) });
    store.ripple();
  }

  private offered(info: RxInfo): void {
    store.offer = { peerId: this.link.peer.peerId, peerName: this.peerName, transferId: info.id, title: info.title, entries: info.entries, bytes: info.bytes, conflict: 1 };
    if (store.autoAccept) void this.answerOffer(this.link, true, store.skipExisting ? 2 : 1, false);
    else store.sheet = 'offer';
  }

  private received(info: RxInfo, skipped: number, code: number | null): void {
    if (store.offer?.transferId === info.id) { store.offer = null; if (store.sheet === 'offer') store.sheet = 'none'; }
    this.resume();
    if (code === null) { this.finished(info.title, info.bytes, info.entries, true, skipped); return; }
    if (code === CODE.NO_SPACE) store.showToast(tr(store.lang, 'web.storage.low'));
    if (!this.closed && store.phase === 'active') this.stopped(code);
  }
  private stopped(code: number): void {
    if (code === CODE.CANCELLED) { store.triggerCancelPulse(); store.phase = 'idle'; } else store.phase = code === CODE.DECLINED ? 'idle' : 'failed';
  }

  async answerOffer(_link: LintelLink, accept: boolean, conflict: ConflictPolicy, fromGesture = true): Promise<void> {
    const o = store.offer; if (!o) return;
    const first = accept && fromGesture && o.entries === 1 ? await prepareSaveSink(o.title, o.bytes) : null;
    store.offer = null; store.sheet = 'none';
    this.rx.answer(o.transferId, accept ? conflict : 0, first);
  }

  async sendFiles(_link: LintelLink, peerName: string, items: QueuedFile[]): Promise<void> {
    if (this.closed || this.tx || this.rx.activeId || items.length === 0) return;
    const tx = new StrictSender(newTransferId(this.larger), items, {
      send: (f) => this.link.sendFrame(f),
      credit: (n, over) => this.credit(n, over),
      gate: this.gate,
      accepted: () => this.begin(false),
      progress: (done, total) => this.progress(done, total),
    });
    this.tx = tx;
    this.resume();
    store.receiving = false; store.activePeerName = peerName; store.transferredBytes = 0; store.progress = 0; store.phase = 'waiting';
    try {
      if (await tx.run()) {
        this.finished(items[0]!.relPath, tx.total, items.length, false, tx.skipped);
        if (tx.skipped === 0) store.tray = [];
      } else if (!this.closed) this.stopped(tx.code ?? CODE.CANCELLED);
    } finally {
      this.tx = null;
      this.resume();
    }
  }

  setPaused(_link: LintelLink | null, next: boolean): void {
    if (!this.tx && !this.rx.activeId) return;
    this.gate.set(next); store.paused = next;
    if (next) { store.speedBps = 0; store.etaSec = 0; } else this.grant();
  }

  async cancel(_link: LintelLink | null): Promise<void> {
    this.tx?.abort(); this.rx.abort();
    this.wakeCredit();
  }

  /** The PC program refuses these from a browser: never claim that they went. */
  private async filesOnly(): Promise<void> { store.showToast(tr(store.lang, 'web.text.no')); }
  sendText(_link: LintelLink, _text: string): Promise<void> { return this.filesOnly(); }
  sendImage(_link: LintelLink, _png: Uint8Array, _peerName?: string): Promise<void> { return this.filesOnly(); }
  sendClipboard(_link: LintelLink): Promise<void> { return this.filesOnly(); }

  onPeerClosed(): void {
    if (this.closed) return;
    this.closed = true;
    this.tx?.abort(false); this.rx.abort(false);
    this.wakeCredit();
    this.gate.reset(); store.paused = false;
    if (store.phase === 'waiting' || store.phase === 'active') store.phase = 'failed';
  }
}
