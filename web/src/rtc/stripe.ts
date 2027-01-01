/**
 * One ordered byte stream over several DataChannels.
 *
 * A browser halves the pace of a connection on every lost packet, so one connection crawls on
 * mobile data. Several share the loss. Everything here is below the Noise records: it carries
 * sealed bytes only and can at worst lose or stall them, never read or change them unnoticed.
 *
 * The stream starts plain on the first channel. MARK ends that part; after it, every message on
 * any channel is a 4-byte sequence number and a slice.
 */
import { LaneChoice } from './lane-choice';

export const SLICE = 16 * 1024;
export const LOW_WATER = 64 * 1024;
const HIGH_WATER = 128 * 1024;
const WATCH_MS = 1000;
const WATCH_LEAST = 256 * 1024;
const MARK = 'lintel-lanes-1';
/** 64 MiB out of order: far above the 8 MiB a sender may have on its way. */
const MAX_HELD = 4096;

interface Waiter { resolve: () => void; reject: (err: Error) => void }

export class Stripe {
  private readonly lanes: RTCDataChannel[] = [];
  private waiters: Waiter[] = [];
  private tail: Promise<void> = Promise.resolve();
  private striped = false;
  private nextOut = 0;
  private watchStart = 0;
  private watchBytes = 0;
  private waited = false;
  private readonly choice = new LaneChoice();
  private marked = false;
  private nextIn = 0;
  private readonly held = new Map<number, Uint8Array>();

  constructor(
    private readonly onBytes: (chunk: Uint8Array) => void,
    private readonly onBroken: (reason: string) => void,
    private readonly now: () => number = () => performance.now(),
  ) {}

  /** The first channel is the one the handshake ran on. */
  add(dc: RTCDataChannel): void {
    dc.bufferedAmountLowThreshold = LOW_WATER;
    dc.onbufferedamountlow = () => this.wake();
    this.lanes.push(dc);
    this.wake();
  }

  get size(): number { return this.lanes.length; }
  get carries(): boolean { return this.striped; }

  private wake(): void { for (const w of this.waiters.splice(0)) w.resolve(); }

  fail(reason: string): void {
    for (const w of this.waiters.splice(0)) w.reject(new Error(reason));
  }

  /** Writes run one after another: two records never mix. */
  write(data: Uint8Array): Promise<void> {
    const run = this.tail.then(() => this.push(data));
    this.tail = run.catch(() => {});
    return run;
  }

  private async push(data: Uint8Array): Promise<void> {
    const first = this.lanes[0];
    if (!first || first.readyState !== 'open') throw new Error('DataChannel not open');
    for (let off = 0; off < data.length; off += SLICE) {
      this.watch();
      if (!this.striped && this.choice.wide) {
        first.send(MARK);
        this.striped = true;
      }
      const lane = await this.room();
      const slice = data.subarray(off, Math.min(off + SLICE, data.length));
      this.watchBytes += slice.length;
      if (!this.striped) { lane.send(slice as Uint8Array<ArrayBuffer>); continue; }
      const msg = new Uint8Array(4 + slice.length);
      new DataView(msg.buffer).setUint32(0, this.nextOut, false);
      this.nextOut = (this.nextOut + 1) >>> 0;
      msg.set(slice, 4);
      lane.send(msg);
    }
  }

  /** Once a second, while there is enough to send: tell the choice how fast it went. */
  private watch(): void {
    const now = this.now();
    const ms = now - this.watchStart;
    if (ms < WATCH_MS) return;
    // A gap without writes (paused, nothing to send) says nothing about the network.
    const told = this.watchBytes >= WATCH_LEAST && (this.waited || ms < WATCH_MS * 4);
    if (told && this.lanes.length > 1) this.choice.told((this.watchBytes / ms) * 1000);
    this.watchStart = now; this.watchBytes = 0; this.waited = false;
  }

  /** The emptiest channel, once one has room. A lane in trouble stays full and is passed over. */
  private async room(): Promise<RTCDataChannel> {
    for (;;) {
      const pool = this.choice.wide ? this.lanes : this.lanes.slice(0, 1);
      let best: RTCDataChannel | null = null;
      for (const dc of pool) {
        if (dc.readyState === 'open' && (!best || dc.bufferedAmount < best.bufferedAmount)) best = dc;
      }
      if (!best) throw new Error('DataChannel closed');
      if (best.bufferedAmount < HIGH_WATER) return best;
      this.waited = true;
      await new Promise<void>((resolve, reject) => this.waiters.push({ resolve, reject }));
    }
  }

  receiveText(text: string): void {
    if (text !== MARK || this.marked) return;
    this.marked = true;
    this.release();
  }

  receive(bytes: Uint8Array, first: boolean): void {
    if (first && !this.marked) { this.onBytes(bytes); return; }
    if (bytes.length < 5) { this.onBroken('lane-format'); return; }
    const seq = new DataView(bytes.buffer, bytes.byteOffset, 4).getUint32(0, false);
    this.held.set(seq, bytes.subarray(4));
    if (this.held.size > MAX_HELD) { this.held.clear(); this.onBroken('lane-overflow'); return; }
    if (this.marked) this.release();
  }

  private release(): void {
    for (let next = this.held.get(this.nextIn); next; next = this.held.get(this.nextIn)) {
      this.held.delete(this.nextIn);
      this.nextIn = (this.nextIn + 1) >>> 0;
      this.onBytes(next);
    }
  }
}
