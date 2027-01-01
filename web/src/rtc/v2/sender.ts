/** Offering side of the strict dialect: one transfer, start to ACK(6). */
import { FrameType, LEAF_SIZE, MAX_BODY, type RawFrame } from '../../proto/frame';
import { ACK_STATUS, decodeAck, DONE_SCOPE, encodeAbort, encodeDone, encodeOffer } from '../../proto/messages';
import { blake3Hash, fileRootFromLeaves } from '../../proto/blake3';
import type { QueuedFile } from '../../storage/files';
import type { PauseGate } from '../pause-gate';
import { bodyView, CODE, type Entry, errorFrame, leafCount, leafLen, manifestBatch, manifestCount, uniquePath, Violation, WHOLE_TRANSFER } from './wire';

/** Listed files not yet answered for: more wait, so the other side's queues stay short. */
const MAX_OPEN = 256;

export interface TxHost {
  /** Resolves once the connection has room for more. */
  send(frame: RawFrame): Promise<void>;
  /** Resolves when the other side takes this many more file bytes, or at once when `over` turns true. */
  credit(bytes: number, over: () => boolean): Promise<void>;
  gate: PauseGate;
  accepted(): void;
  progress(done: number, total: number): void;
}

export class StrictSender {
  readonly total: number;
  /** Files that did not arrive. */
  skipped = 0;
  /** Why it ended early. */
  code: number | null = null;
  private readonly entries: Entry[];
  private readonly settled: boolean[];
  private settledCount = 0;
  private readonly again: Array<{ file: number; leaf: number }> = [];
  private accepted = false;
  private listed = 0; private batch: { first: number; count: number } | null = null;
  private manifestDone = false; private complete = false;
  private stored = 0;
  private waiters: Array<() => void> = [];

  constructor(readonly id: number, private readonly items: QueuedFile[], private readonly host: TxHost) {
    const taken = new Set<string>();
    this.entries = items.map(({ file, relPath }) => ({
      path: uniquePath(relPath, taken), file: { size: file.size, mtimeMs: file.lastModified },
    }));
    this.settled = items.map(() => false);
    this.total = items.reduce((sum, it) => sum + it.file.size, 0);
  }

  private get over(): boolean { return this.code !== null; }
  private wake(): void { for (const w of this.waiters.splice(0)) w(); }
  private async until(ready: () => boolean): Promise<void> {
    while (!this.over && !ready()) await new Promise<void>((r) => this.waiters.push(r));
  }

  /** True once the other side has confirmed the whole transfer. */
  async run(): Promise<boolean> {
    await this.host.send(encodeOffer(this.id, this.entries.length, BigInt(this.total), this.entries[0]!.path));
    await this.until(() => this.accepted);
    if (this.over) return false;
    this.host.accepted();
    while (this.listed < this.entries.length && !this.over) {
      const { frame, count } = manifestBatch(this.id, this.entries, this.listed);
      const first = this.listed;
      this.batch = { first, count };
      await this.host.send(frame);
      await this.until(() => this.batch === null);
      for (let i = first; i < first + count && !this.over; i++) {
        await this.until(() => i - this.settledCount < MAX_OPEN);
        if (!this.settled[i]) await this.sendFile(i);
      }
    }
    while (!this.over && this.settledCount < this.entries.length) {
      await this.resend();
      await this.until(() => this.again.length > 0 || this.settledCount === this.entries.length);
    }
    if (this.over) return false;
    await this.host.send(encodeDone(this.id, 0, 0n, DONE_SCOPE.MANIFEST, manifestCount(this.entries.length)));
    await this.until(() => this.manifestDone);
    if (this.over) return false;
    await this.host.send(encodeDone(this.id, 0, 0n, DONE_SCOPE.TRANSFER));
    await this.until(() => this.complete);
    return !this.over;
  }

  private async resend(): Promise<void> {
    for (let next = this.again.shift(); next && !this.over; next = this.again.shift()) {
      if (!this.settled[next.file]) await this.sendLeaf(next.file, next.leaf);
    }
  }

  private async sendFile(index: number): Promise<void> {
    const leaves: Uint8Array[] = [];
    for (let leaf = 0; leaf < leafCount(this.items[index]!.file.size); leaf++) {
      await this.resend();
      const digest = await this.sendLeaf(index, leaf);
      if (!digest) return;
      leaves.push(digest);
    }
    await this.host.send(encodeDone(this.id, index, 0n, DONE_SCOPE.FILE, await fileRootFromLeaves(leaves)));
  }

  /** Null when the file or the transfer is over. */
  private async sendLeaf(index: number, leaf: number): Promise<Uint8Array | null> {
    const stop = (): boolean => this.over || this.settled[index]!;
    const { file } = this.items[index]!;
    const start = leaf * LEAF_SIZE;
    await this.host.gate.wait(stop);
    if (stop()) return null;
    let bytes: Uint8Array;
    try {
      bytes = new Uint8Array(await file.slice(start, start + leafLen(file.size, leaf)).arrayBuffer());
    } catch {
      // Moved, changed or taken away since it was picked. The other side answers ACK(8).
      if (!stop()) await this.host.send(errorFrame(this.id, index, CODE.SOURCE_CHANGED));
      return null;
    }
    const digest = await blake3Hash(bytes);
    for (let off = 0; off < bytes.length; off += MAX_BODY) {
      const body = bytes.subarray(off, off + MAX_BODY);
      await this.host.gate.wait(stop);
      await this.host.credit(body.length, stop);
      if (stop()) return null;
      await this.host.send({ kind: FrameType.Range, transfer: this.id, file: index, offset: BigInt(start + off), body });
    }
    if (stop()) return null;
    await this.host.send(encodeDone(this.id, index, BigInt(start), DONE_SCOPE.LEAF, digest));
    return digest;
  }

  /** `f.transfer` is this one. */
  frame(f: RawFrame): void {
    if (this.over) return;
    if (f.kind === FrameType.Accept) this.accepted = true;
    else if (f.kind === FrameType.Decline || f.kind === FrameType.Abort) this.stop(bodyView(f.body).getUint16(0, false));
    else if (f.kind === FrameType.Error) {
      // A file's own error comes with ACK(8), which counts it.
      if (f.file === WHOLE_TRANSFER) this.stop(bodyView(f.body).getUint16(0, false));
    } else if (f.kind === FrameType.Ack) this.ack(f);
    this.wake();
  }

  private ack(f: RawFrame): void {
    const { len, status } = decodeAck(f.body);
    if (status === ACK_STATUS.MANIFEST_RX) {
      if (this.batch?.first !== f.file || this.batch.count !== Number(len)) return;
      this.listed = f.file + Number(len);
      this.batch = null;
    } else if (status === ACK_STATUS.MANIFEST_DONE) this.manifestDone = true;
    else if (status === ACK_STATUS.TRANSFER_DONE) this.complete = true;
    else {
      const size = this.entries[f.file]?.file?.size;
      if (size === undefined || Number(f.offset) + Number(len) > size) throw new Violation('ack outside the file');
      if (status === ACK_STATUS.STORED) {
        this.stored = Math.min(this.total, this.stored + Number(len));
        this.host.progress(this.stored, this.total);
      } else if (status === ACK_STATUS.RESEND) {
        const leaf = Number(f.offset) / LEAF_SIZE;
        if (!Number.isInteger(leaf) || Number(len) !== leafLen(size, leaf)) throw new Violation('resend');
        this.stored = Math.max(0, this.stored - Number(len));
        this.again.push({ file: f.file, leaf });
      } else if (status === ACK_STATUS.FILE_COMMITTED || status === ACK_STATUS.FILE_SKIPPED) {
        if (this.settled[f.file]) return;
        this.settled[f.file] = true;
        this.settledCount += 1;
        if (status === ACK_STATUS.FILE_SKIPPED) this.skipped += 1;
      }
    }
  }

  private stop(code: number): void { this.code ??= code; this.host.gate.wakeAll(); this.wake(); }

  /** `tell` is false when the link is gone. */
  abort(tell = true): void {
    if (this.over || this.complete) return;
    this.stop(CODE.CANCELLED);
    if (tell) void this.host.send(encodeAbort(this.id, CODE.CANCELLED)).catch(() => {});
  }
}
