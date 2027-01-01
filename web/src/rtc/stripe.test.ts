import { describe, expect, it } from 'vitest';
import { decodeLane, encodeLane, EXTRA_LANES } from './lanes';
import { LaneChoice } from './lane-choice';
import { Stripe } from './stripe';

/** A channel that holds what it is given until the test delivers it. */
class FakeChannel {
  readyState = 'open';
  bufferedAmount = 0;
  bufferedAmountLowThreshold = 0;
  onbufferedamountlow: (() => void) | null = null;
  sent: Array<string | Uint8Array> = [];
  send(d: string | Uint8Array): void {
    this.sent.push(typeof d === 'string' ? d : d.slice());
    if (typeof d !== 'string') this.bufferedAmount += d.length;
  }
  drain(): void { this.bufferedAmount = 0; this.onbufferedamountlow?.(); }
}
const asDc = (c: FakeChannel) => c as unknown as RTCDataChannel;
/** A sender whose first channel was found slow: 300 KB a second, twice. */
async function slowSender(chans: FakeChannel[]): Promise<Stripe> {
  let t = 10_000;
  const tx = new Stripe(() => {}, () => {}, () => t);
  for (const c of chans) tx.add(asDc(c));
  await tx.write(bytes(1));
  for (let i = 0; i < 2; i++) {
    for (let n = 0; n < 3; n++) { await tx.write(bytes(100_000)); chans[0]!.drain(); }
    t += 1_000;
  }
  for (const c of chans) c.sent = [];
  return tx;
}
const tick = () => new Promise((r) => setTimeout(r, 0));

function receiver() {
  const got: number[] = [];
  const broken: string[] = [];
  return { got, broken, rx: new Stripe((c) => { for (const b of c) got.push(b); }, (r) => broken.push(r)) };
}
function bytes(n: number, seed = 0): Uint8Array {
  return Uint8Array.from({ length: n }, (_, i) => (i * 31 + seed + (i >> 8)) & 0xff);
}

describe('Stripe', () => {
  it('sends plain bytes on one channel, as before', async () => {
    const a = new FakeChannel();
    const tx = new Stripe(() => {}, () => {});
    tx.add(asDc(a));
    await tx.write(bytes(40_000));
    expect(a.sent.map((s) => s.length)).toEqual([16384, 16384, 7232]);
    expect(tx.carries).toBe(false);
  });

  it('rebuilds the exact stream when lanes deliver in the worst order', async () => {
    const chans = [new FakeChannel(), new FakeChannel(), new FakeChannel()];
    const tx = await slowSender(chans);
    await tx.write(bytes(200_000, 2));
    await tx.write(bytes(5, 3));
    expect(chans[1]!.sent.length).toBeGreaterThan(0);
    expect(chans[2]!.sent.length).toBeGreaterThan(0);

    const { rx, got, broken } = receiver();
    // The extra lanes land first, each backwards; only the first channel is in order.
    for (const c of [chans[2]!, chans[1]!]) for (const m of [...c.sent].reverse()) rx.receive(m as Uint8Array, false);
    expect(got.length).toBe(0);
    for (const m of chans[0]!.sent) {
      if (typeof m === 'string') rx.receiveText(m);
      else rx.receive(m, true);
    }
    expect(Uint8Array.from(got)).toEqual(Uint8Array.from([...bytes(200_000, 2), ...bytes(5, 3)]));
    expect(broken).toEqual([]);
  });

  it('passes over a full lane and never mixes two writes', async () => {
    const a = new FakeChannel();
    const b = new FakeChannel();
    const tx = await slowSender([a, b]);
    a.bufferedAmount = 10_000_000;
    const one = tx.write(bytes(400_000, 4));
    const two = tx.write(bytes(10, 5));
    for (let i = 0; i < 20; i++) { await tick(); b.drain(); }
    await Promise.all([one, two]);
    expect(a.sent).toEqual(['lintel-lanes-1']);
    const { rx, got } = receiver();
    rx.receiveText('lintel-lanes-1');
    for (const m of b.sent) rx.receive(m as Uint8Array, false);
    expect(Uint8Array.from(got)).toEqual(Uint8Array.from([...bytes(400_000, 4), ...bytes(10, 5)]));
  });

  it('stays plain on one channel while that is fast', async () => {
    let t = 10_000;
    const a = new FakeChannel();
    const b = new FakeChannel();
    const tx = new Stripe(() => {}, () => {}, () => t);
    tx.add(asDc(a));
    tx.add(asDc(b));
    for (let i = 0; i < 60; i++) { await tx.write(bytes(65_000)); a.drain(); t += 10; }
    expect(b.sent.length).toBe(0);
    expect(tx.carries).toBe(false);
  });

  it('wakes a waiting write with an error when the link ends', async () => {
    const a = new FakeChannel();
    const tx = new Stripe(() => {}, () => {});
    tx.add(asDc(a));
    a.bufferedAmount = 10_000_000;
    const w = tx.write(bytes(10));
    await tick();
    tx.fail('Peer closed');
    await expect(w).rejects.toThrow('Peer closed');
  });

  it('reports a malformed lane message', () => {
    const { rx, broken } = receiver();
    rx.receive(new Uint8Array(4), false);
    expect(broken).toEqual(['lane-format']);
  });
});

describe('lane signals', () => {
  it('round-trips and refuses anything else', () => {
    const s = { i: 2, type: 'offer' as const, sdp: 'v=0' };
    expect(decodeLane(encodeLane(s))).toEqual(s);
    const raw = (v: unknown) => new TextEncoder().encode(JSON.stringify(v));
    expect(decodeLane(raw({ ...s, i: EXTRA_LANES }))).toBeNull();
    expect(decodeLane(raw({ ...s, type: 'rollback' }))).toBeNull();
    expect(decodeLane(new Uint8Array([1, 2, 3]))).toBeNull();
  });
});

describe('LaneChoice', () => {
  const run = (one: number, all: number, watches: number) => {
    const c = new LaneChoice();
    let wide = 0;
    for (let i = 0; i < watches; i++) { if (c.wide) wide += 1; c.told(c.wide ? all : one); }
    return { c, wide };
  };

  it('never leaves a fast single connection', () => {
    expect(run(20e6, 1e6, 200).wide).toBe(0);
  });

  it('goes wide where that helps and mostly stays there', () => {
    expect(run(0.2e6, 1e6, 200).wide).toBeGreaterThan(160);
  });

  it('comes back when wide does not help, and asks less and less', () => {
    expect(run(1e6, 0.9e6, 200).wide).toBeLessThan(20);
  });

  it('leaves wide again once one connection has recovered', () => {
    const c = new LaneChoice();
    for (let i = 0; i < 8; i++) c.told(c.wide ? 2e6 : 0.5e6);
    expect(c.wide).toBe(true);
    for (let i = 0; i < 20; i++) c.told(c.wide ? 2e6 : 20e6);
    expect(c.wide).toBe(false);
  });
});
