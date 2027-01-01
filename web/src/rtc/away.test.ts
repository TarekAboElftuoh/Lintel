import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FrameType, type RawFrame } from '../proto/frame';
import { DONE_SCOPE, encodeAbort, encodeAccept, encodeCredit, encodeDone, encodeManifestEntry, encodeOffer } from '../proto/messages';
import { store } from '../state/app.svelte';
import { AWAY_MS, NATIVE_MS, Quiet, WOKE_MS } from './away';
import { Lanes } from './lanes';
import type { LintelLink } from './link';
import { RtcPeer } from './peer';
import { TransferEngine } from './transfer';

class FakePC {
  static all: FakePC[] = [];
  connectionState = 'new'; iceConnectionState = 'new'; iceGatheringState = 'complete'; signalingState = 'stable';
  localDescription = { type: 'offer', sdp: 'v=0' };
  closed = false;
  onconnectionstatechange: (() => void) | null = null;
  oniceconnectionstatechange: (() => void) | null = null;
  readonly dc = { readyState: 'open', close: vi.fn(), send: vi.fn(), onclose: null };
  constructor() { FakePC.all.push(this); }
  createDataChannel(): unknown { return this.dc; }
  async createOffer(): Promise<unknown> { return this.localDescription; }
  async setLocalDescription(): Promise<void> {}
  async getStats(): Promise<Map<string, unknown>> { return new Map(); }
  close(): void { this.closed = true; }
  go(state: string): void { this.connectionState = this.iceConnectionState = state; this.oniceconnectionstatechange?.(); this.onconnectionstatechange?.(); }
}

describe('the other side goes away for a while', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    FakePC.all = [];
    vi.stubGlobal('RTCPeerConnection', FakePC);
    vi.stubGlobal('window', { setTimeout: (f: () => void, ms: number) => setTimeout(f, ms), clearTimeout: (id: number) => clearTimeout(id), setInterval: (f: () => void, ms: number) => setInterval(f, ms), clearInterval: (id: number) => clearInterval(id) });
  });
  afterEach(() => { vi.restoreAllMocks(); vi.useRealTimers(); vi.unstubAllGlobals(); });

  async function peer(paired: boolean, ms = AWAY_MS) {
    const log: string[] = [];
    const p = new RtcPeer('p', true, false, {
      onSignalSdp: () => {}, onSignalIce: () => {}, onOpen: () => {}, onBytes: () => {}, onLane: () => {},
      onAway: (away) => log.push(away ? 'away' : 'back'), onFailed: (r) => log.push(r), onClose: () => log.push('closed'),
    }, true);
    await p.start();
    if (paired) p.keepThroughAway(ms);
    const pc = FakePC.all[0]!;
    pc.go('connected');
    return { p, pc, log };
  }

  it('keeps a paired link that the browser already calls failed, and goes on when it is back', async () => {
    const { pc, log } = await peer(true);
    pc.go('disconnected'); await vi.advanceTimersByTimeAsync(10_000);
    pc.go('failed'); await vi.advanceTimersByTimeAsync(90_000);
    expect(log).toEqual(['away']);
    pc.go('connected'); await vi.advanceTimersByTimeAsync(AWAY_MS * 2);
    expect(log).toEqual(['away', 'back']);
    expect(pc.closed).toBe(false);
  });

  it('waits for the PC program too, but not for minutes', async () => {
    const { pc, log } = await peer(true, NATIVE_MS);
    pc.go('disconnected'); pc.go('failed'); await vi.advanceTimersByTimeAsync(20_000);
    expect(log).toEqual(['away']);
    await vi.advanceTimersByTimeAsync(NATIVE_MS);
    expect(log).toEqual(['away', 'disconnected', 'closed']);
  });

  it('does not show a short gap', async () => {
    const { pc, log } = await peer(true);
    pc.go('disconnected'); await vi.advanceTimersByTimeAsync(1000); pc.go('connected');
    await vi.advanceTimersByTimeAsync(5000);
    expect(log).toEqual([]);
  });

  it('gives up in the end and closes the connection for real', async () => {
    const { pc, log } = await peer(true);
    pc.go('disconnected'); await vi.advanceTimersByTimeAsync(AWAY_MS + 2000);
    expect(log).toEqual(['away', 'disconnected', 'closed']);
    expect(pc.closed).toBe(true);
  });

  it('does not count the time in which this page itself was frozen', async () => {
    const { pc, log } = await peer(true);
    pc.go('disconnected'); await vi.advanceTimersByTimeAsync(3000);
    const now = performance.now.bind(performance);
    vi.spyOn(performance, 'now').mockImplementation(() => now() + 3_600_000);
    await vi.advanceTimersByTimeAsync(5000);
    pc.go('connected');
    expect(log).toEqual(['away', 'back']);
  });

  it('gives up soon when it was this page that slept and the other side is gone', async () => {
    const { pc, log } = await peer(true);
    await vi.advanceTimersByTimeAsync(3000);
    const now = performance.now.bind(performance);
    vi.spyOn(performance, 'now').mockImplementation(() => now() + 60_000);
    pc.go('disconnected'); await vi.advanceTimersByTimeAsync(WOKE_MS + 4000);
    expect(log).toEqual(['away', 'disconnected', 'closed']);
  });

  it('still fails fast before pairing', async () => {
    const a = await peer(false);
    a.pc.go('disconnected'); await vi.advanceTimersByTimeAsync(6500);
    expect(a.log).toEqual(['disconnected', 'closed']);
    FakePC.all = [];
    const b = await peer(false);
    b.pc.go('failed');
    expect(b.log).toEqual(['ice-failed', 'closed']);
  });

  it('shows a running transfer as waiting while nothing comes in, and only then', async () => {
    const quiet = new Quiet();
    await vi.advanceTimersByTimeAsync(6000); expect(quiet.check(true)).toBe(0);
    await vi.advanceTimersByTimeAsync(3000); expect(quiet.check(true)).toBe(9000);
    quiet.heard(); expect(quiet.check(true)).toBe(0);
    await vi.advanceTimersByTimeAsync(60_000); expect(quiet.check(false)).toBe(0);
    store.phase = 'active'; store.paused = false; store.quiet = true;
    expect(store.shownPhase).toBe('stalled');
    store.quiet = false;
    expect(store.shownPhase).toBe('active');
    store.phase = 'idle';
  });

  it('gives up an extra lane only when the link itself is well', async () => {
    let settling = true; let lost = 0;
    const lanes = new Lanes({ iceServers: async () => [], onLane: () => {}, settling: () => settling, onLost: () => { lost += 1; } });
    void lanes.open(async () => {});
    await vi.advanceTimersByTimeAsync(10);
    const pc = FakePC.all[0]!;
    pc.go('disconnected'); await vi.advanceTimersByTimeAsync(8000);
    pc.go('failed'); await vi.advanceTimersByTimeAsync(60_000);
    expect(lost).toBe(0);
    settling = false; await vi.advanceTimersByTimeAsync(8000);
    expect(lost).toBe(1);
    lanes.close();
  });

  it('cancels at once on a silent link, and the old run stays over when it wakes', async () => {
    const sent: RawFrame[] = []; let wake = () => {}; let silent = false;
    const link = { peer: { peerId: 'p' }, sendFrame: async (f: RawFrame) => {
      if (silent) await new Promise<void>((r) => { const w = wake; wake = () => { w(); r(); }; });
      sent.push(f);
    } } as unknown as LintelLink;
    const files = [{ file: new File([new Uint8Array(200_000)], 'a.bin'), relPath: 'a.bin' }];
    const engine = new TransferEngine();
    const first = engine.sendFiles(link, 'Phone', files);
    await vi.advanceTimersByTimeAsync(1);
    silent = true;
    await engine.handleFrame(link, encodeAccept(1, 1));
    await vi.advanceTimersByTimeAsync(1);
    await engine.cancel(link);
    expect(store.phase).toBe('idle');
    void engine.sendFiles(link, 'Phone', files);
    await engine.handleFrame(link, encodeCredit(8_000_000n));
    silent = false; wake();
    await first; await vi.advanceTimersByTimeAsync(10);
    expect(sent.filter((f) => f.kind === FrameType.Range && f.transfer === 1)).toEqual([]);
    expect(store.phase).toBe('waiting');
    await engine.cancel(link);
  });

  it('stops sending when the receiver cancels, but not for a late cancel of an older transfer', async () => {
    const sent: RawFrame[] = [];
    const link = { peer: { peerId: 'p' }, sendFrame: async (f: RawFrame) => { sent.push(f); } } as unknown as LintelLink;
    const files = [{ file: new File([new Uint8Array(900_000)], 'a.bin'), relPath: 'a.bin' }];
    const engine = new TransferEngine(); const before = store.history.length;
    for (const id of [1, 2]) {
      const run = engine.sendFiles(link, 'Phone', files);
      await vi.advanceTimersByTimeAsync(1);
      await engine.handleFrame(link, encodeAccept(id, 1));
      await engine.handleFrame(link, encodeCredit(100_000n));
      if (id === 2) { await engine.handleFrame(link, encodeAbort(1, 1)); expect(store.phase).toBe('active'); }
      await engine.handleFrame(link, encodeAbort(id, 1)); await run;
      expect(store.phase).toBe('idle');
    }
    expect(sent.some((f) => f.kind === FrameType.Done && f.body[0] === DONE_SCOPE.TRANSFER)).toBe(false);
    expect(store.history.length).toBe(before);
  });

  it('stays cancelled on the receiving side when late frames arrive, and takes the next offer', async () => {
    const link = { peer: { peerId: 'p' }, sendFrame: async () => {} } as unknown as LintelLink;
    const engine = new TransferEngine();
    await engine.handleFrame(link, encodeOffer(4, 2, 10n, 'a')); await engine.answerOffer(link, true, 1, false);
    await engine.handleFrame(link, encodeManifestEntry(4, 0, 'a', 5n, 0n));
    await engine.cancel(link);
    await engine.handleFrame(link, encodeManifestEntry(4, 1, 'b', 5n, 0n));
    await engine.handleFrame(link, encodeDone(4, 0, 0n, DONE_SCOPE.TRANSFER));
    expect(store.phase).toBe('idle');
    await engine.handleFrame(link, encodeOffer(5, 1, 5n, 'c')); await engine.answerOffer(link, true, 1, false);
    await engine.handleFrame(link, encodeManifestEntry(5, 0, 'c', 5n, 0n));
    expect(store.phase).toBe('active');
    await engine.cancel(link);
  });
});
