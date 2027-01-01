/** Receiving side of the strict dialect. Frames change the books at once; hashing and disk work run in line behind. */
import { FrameType, LEAF_SIZE, type RawFrame } from '../../proto/frame';
import { ACK_STATUS, decodeOffer, DONE_SCOPE, encodeAbort, encodeAccept, encodeAck, encodeDecline } from '../../proto/messages';
import { blake3Hash, ctEqual, fileRootFromLeaves } from '../../proto/blake3';
import { checkQuota, type ReceiveSink } from '../../storage/sink';
import type { RxFile } from './rx-file';
import { list, newRx, sinkOf, type Rx, type RxHost } from './rx-books';
import { bodyView, CODE, decodeManifest, errorFrame, leafCount, leafLen, Violation, WHOLE_TRANSFER } from './wire';

const MAX_TRIES = 3;
const MAX_TOMBSTONES = 64;

export class StrictReceiver {
  private rx: Rx | null = null;
  private disk: Promise<void> = Promise.resolve();
  private readonly over = new Map<number, number | null>();

  constructor(private readonly host: RxHost) {}

  get activeId(): number { return this.rx?.id ?? 0; }

  private ack(rx: Rx, file: number, offset: number, len: number, status: number): void {
    this.host.send(encodeAck(rx.id, file, BigInt(offset), BigInt(len), status));
  }

  private ackSettled(rx: Rx, index: number, file: RxFile): void {
    if (file.committed) this.ack(rx, index, 0, file.size, ACK_STATUS.FILE_COMMITTED);
    else this.ack(rx, index, 0, 0, ACK_STATUS.FILE_SKIPPED);
  }

  /** `f.transfer` is known to be the peer's. */
  frame(f: RawFrame): void {
    const size = f.kind === FrameType.Range ? f.body.length : 0;
    const rx = this.rx;
    if (rx?.id !== f.transfer) {
      this.host.release(size);
      if (f.kind === FrameType.Abort || f.kind === FrameType.Error) return;
      const code = this.over.get(f.transfer);
      if (code === undefined) {
        if (f.kind !== FrameType.Offer) throw new Violation('unknown transfer');
        this.offer(f);
      } else if (code !== null) this.host.send(encodeAbort(f.transfer, code));
      else if (!size) this.host.send(encodeAck(f.transfer, 0, 0n, 0n, ACK_STATUS.TRANSFER_DONE));
      return;
    }
    if (f.kind === FrameType.Abort) this.close(rx, bodyView(f.body).getUint16(0, false));
    else if (f.kind === FrameType.Error) this.senderError(rx, f);
    else if (f.kind === FrameType.Offer) { if (rx.accepted) this.host.send(encodeAccept(rx.id, rx.accepted)); }
    else if (!rx.accepted) throw new Violation('not accepted');
    else if (f.kind === FrameType.Manifest) this.manifest(rx, f);
    else if (f.kind === FrameType.Range) this.range(rx, f);
    else this.done(rx, f);
  }

  private offer(f: RawFrame): void {
    const o = decodeOffer(f.body);
    if (this.rx || this.host.busy()) { this.host.send(encodeDecline(f.transfer, CODE.BUSY)); return; }
    const rx = newRx({ id: f.transfer, title: o.title, entries: o.entries, bytes: Number(o.bytes) });
    this.rx = rx;
    void checkQuota(rx.bytes).then((fits) => {
      if (this.rx !== rx) return;
      if (fits) this.host.offered(rx);
      else { this.host.send(encodeDecline(rx.id, CODE.NO_SPACE)); this.close(rx, CODE.NO_SPACE); }
    });
  }

  answer(id: number, conflict: number, first: ReceiveSink | null): void {
    const rx = this.rx;
    if (!rx || rx.id !== id || rx.accepted) { void first?.abort().catch(() => {}); return; }
    if (conflict === 0) { this.host.send(encodeDecline(id, CODE.DECLINED)); this.close(rx, CODE.DECLINED); return; }
    rx.accepted = conflict;
    rx.first = first;
    this.host.send(encodeAccept(id, conflict));
    this.host.started();
  }

  private manifest(rx: Rx, f: RawFrame): void {
    const entries = decodeManifest(f.body);
    if (f.file > rx.files.length || (rx.manifestDone && f.file === rx.files.length)) throw new Violation('manifest order');
    const repeat = f.file < rx.files.length;
    if (!list(rx, f.file, entries)) { this.fail(rx, CODE.LIMIT); return; }
    for (let i = f.file; repeat && i < f.file + entries.length; i++) {
      const file = rx.files[i];
      if (file?.settled) this.ackSettled(rx, i, file);
    }
    this.ack(rx, f.file, 0, entries.length, ACK_STATUS.MANIFEST_RX);
  }

  private file(rx: Rx, index: number): RxFile {
    const file = rx.files[index];
    if (!file) throw new Violation('unlisted file');
    return file;
  }

  private range(rx: Rx, f: RawFrame): void {
    const file = this.file(rx, f.file);
    const offset = Number(f.offset);
    const len = f.body.length;
    if (offset + len > file.size) throw new Violation('range outside the file');
    const kept = file.settled ? 0 : file.add(offset, f.body);
    rx.held += kept;
    this.host.release(len - kept);
    this.ack(rx, f.file, offset, len, ACK_STATUS.STORED);
    if (!kept) return;
    this.count(rx, kept);
    for (let leaf = Math.floor(offset / LEAF_SIZE); leaf * LEAF_SIZE < offset + len; leaf++) this.check(rx, f.file, file, leaf);
  }

  private count(rx: Rx, bytes: number): void {
    rx.done = Math.max(0, rx.done + bytes);
    this.host.progress(rx.done, rx.bytes);
  }

  private done(rx: Rx, f: RawFrame): void {
    const scope = f.body[0];
    const payload = f.body.subarray(1);
    if (scope === DONE_SCOPE.MANIFEST && payload.length === 4) {
      if (bodyView(payload).getUint32(0, false) !== rx.files.length) throw new Violation('manifest count');
      rx.manifestDone = true;
      this.ack(rx, 0, 0, rx.files.length, ACK_STATUS.MANIFEST_DONE);
      this.complete(rx);
    } else if (scope === DONE_SCOPE.TRANSFER && payload.length === 0) {
      rx.transferDone = true;
      this.complete(rx);
    } else if (scope === DONE_SCOPE.LEAF && payload.length === 32) {
      const file = this.file(rx, f.file);
      const leaf = Number(f.offset) / LEAF_SIZE;
      if (!Number.isInteger(leaf) || leaf >= leafCount(file.size)) throw new Violation('leaf offset');
      if (file.settled && !file.committed) this.ack(rx, f.file, 0, 0, ACK_STATUS.FILE_SKIPPED);
      else if (file.isVerified(leaf)) this.ack(rx, f.file, Number(f.offset), leafLen(file.size, leaf), ACK_STATUS.VERIFIED);
      else { file.holdDigest(leaf, payload); this.check(rx, f.file, file, leaf); }
    } else if (scope === DONE_SCOPE.FILE && payload.length === 32 && f.offset === 0n) {
      const file = this.file(rx, f.file);
      if (file.settled) this.ackSettled(rx, f.file, file);
      else if (!file.root) { file.root = payload; this.queue(rx, file, () => this.commit(rx, f.file, file)); }
    } else throw new Violation('done');
  }

  /** Work for the disk, in order. It is dropped once the transfer is over. */
  private queue(rx: Rx, file: RxFile, work: () => Promise<void>): void {
    this.disk = this.disk.then(async () => {
      if (this.rx !== rx) return;
      try { await work(); } catch (e) {
        const full = e instanceof DOMException && e.name === 'QuotaExceededError';
        // Its sink was closed under it by a skip: nothing is wrong with the disk.
        if (this.rx === rx && !file.settled) this.fail(rx, full ? CODE.NO_SPACE : CODE.DISK);
      }
    });
  }

  private check(rx: Rx, index: number, file: RxFile, leaf: number): void {
    const whole = file.take(leaf);
    if (!whole) return;
    const len = whole.bytes.length;
    this.queue(rx, file, async () => {
      const hash = await blake3Hash(whole.bytes);
      if (this.rx !== rx) return;
      if (file.settled) { this.drop(rx, len); return; }
      if (!ctEqual(hash, whole.digest)) {
        this.count(rx, -len);
        rx.held -= len;
        const again = file.reject(leaf) <= MAX_TRIES;
        if (again) this.ack(rx, index, leaf * LEAF_SIZE, len, ACK_STATUS.RESEND);
        // After the request, and at once: later leaves wait for this one and may fill the whole window.
        this.host.release(len, true);
        if (!again) this.skip(rx, index, file, CODE.DIGEST);
        return;
      }
      file.accept(leaf, hash, whole.bytes);
      this.ack(rx, index, leaf * LEAF_SIZE, len, ACK_STATUS.VERIFIED);
      // A file of one leaf is opened only to be finished, so 200 small ones never stand open together.
      if (file.leafCount > 1) await this.write(rx, file);
      if (file.root) await this.commit(rx, index, file);
    });
  }

  private drop(rx: Rx, bytes: number): void { rx.held -= bytes; this.host.release(bytes); }

  private sink(rx: Rx, file: RxFile): Promise<ReceiveSink> { return sinkOf(rx, file, () => this.rx === rx); }

  private async write(rx: Rx, file: RxFile): Promise<void> {
    for (let bytes = file.ready.get(file.nextWrite); bytes; bytes = file.ready.get(file.nextWrite)) {
      await (await this.sink(rx, file)).writeChunk(bytes);
      if (this.rx !== rx || file.settled) return;
      file.ready.delete(file.nextWrite);
      file.nextWrite += 1;
      this.drop(rx, bytes.length);
    }
  }

  private async commit(rx: Rx, index: number, file: RxFile): Promise<void> {
    if (file.settled || !file.root || !file.allVerified) return;
    if (!ctEqual(await fileRootFromLeaves(file.digests), file.root)) { this.skip(rx, index, file, CODE.DIGEST); return; }
    if (this.rx !== rx) return;
    await this.write(rx, file);
    const sink = await this.sink(rx, file);
    if (this.rx !== rx || file.settled) return;
    // From here the sink is its own: a cancel must not undo a finished file.
    rx.sinks.delete(file);
    try { await sink.commit(); } catch (e) { await sink.abort().catch(() => {}); throw e; }
    // The sender may have given the file up in the meantime.
    if (this.rx !== rx || file.settled) return;
    file.settled = file.committed = true;
    rx.open -= 1;
    this.ack(rx, index, 0, file.size, ACK_STATUS.FILE_COMMITTED);
    this.complete(rx);
  }

  /** The sender cannot read a file, or gives up the whole transfer. */
  private senderError(rx: Rx, f: RawFrame): void {
    const code = bodyView(f.body).getUint16(0, false);
    if (f.file === WHOLE_TRANSFER) { this.close(rx, code); return; }
    const file = this.file(rx, f.file);
    if (!file.settled) this.skip(rx, f.file, file, code);
  }

  private skip(rx: Rx, index: number, file: RxFile, code: number): void {
    file.settled = true;
    rx.open -= 1;
    rx.skipped += 1;
    void rx.sinks.get(file)?.abort().catch(() => {});
    rx.sinks.delete(file);
    this.drop(rx, file.clear());
    this.ack(rx, index, 0, 0, ACK_STATUS.FILE_SKIPPED);
    this.host.send(errorFrame(rx.id, index, code));
    this.complete(rx);
  }

  private complete(rx: Rx): void {
    if (!rx.manifestDone || !rx.transferDone || rx.open > 0) return;
    this.ack(rx, 0, 0, 0, ACK_STATUS.TRANSFER_DONE);
    this.close(rx, null);
  }

  private fail(rx: Rx, code: number): void {
    this.host.send(errorFrame(rx.id, WHOLE_TRANSFER, code));
    this.close(rx, code);
  }

  /** Ends the transfer here; the caller has told the sender. */
  private close(rx: Rx, code: number | null): void {
    if (this.rx !== rx) return;
    this.rx = null;
    this.over.set(rx.id, code);
    if (this.over.size > MAX_TOMBSTONES) this.over.delete(this.over.keys().next().value!);
    for (const sink of [...rx.sinks.values(), rx.first]) void sink?.abort().catch(() => {});
    this.host.release(rx.held);
    rx.held = 0;
    this.host.ended(rx, rx.skipped, code);
  }

  /** `tell` is false when the link is gone. */
  abort(tell = true): void {
    const rx = this.rx;
    if (!rx) return;
    if (tell) this.host.send(encodeAbort(rx.id, CODE.CANCELLED));
    this.close(rx, CODE.CANCELLED);
  }
}
