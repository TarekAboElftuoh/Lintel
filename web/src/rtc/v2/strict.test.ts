/** Guards for the strict dialect. The proof against the real Rust engine is a local harness, not here. */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { CAPS, CHANNEL_WEBRTC, FrameType, LEAF_SIZE, type RawFrame } from '../../proto/frame';
import { ACK_STATUS, decodeAck, decodeCredit, decodeHello, decodeOffer, DONE_SCOPE, encodeDone, encodeHello, encodeOffer } from '../../proto/messages';
import { blake3Hash, fileRootFromLeaves } from '../../proto/blake3';
import { store } from '../../state/app.svelte';
import type { LintelLink } from '../link';
import { StrictSession } from './session';
import { bodyView, cleanPath, decodeManifest, errorFrame, manifestBatch, uniquePath } from './wire';

const saved: Uint8Array[] = [];
const gate = { hold: null as Promise<void> | null };
vi.mock('../../storage/sink', () => ({
  checkQuota: async () => true,
  prepareSaveSink: async () => null,
  openReceiveSink: async () => {
    const parts: Uint8Array[] = [];
    return {
      async writeChunk(c: Uint8Array) { await gate.hold; parts.push(c); },
      async commit() { saved.push(new Uint8Array(await new Blob(parts as BlobPart[]).arrayBuffer())); },
      async abort() {},
    };
  },
}));

const BIG = new Uint8Array(32).fill(9);
const SMALL = new Uint8Array(32).fill(1);
const tick = (ms = 15) => new Promise((r) => setTimeout(r, ms));

/** The peer has the larger key, so its transfer ids have bit 31. */
function session(local = SMALL, peer = BIG) {
  const sent: RawFrame[] = [];
  const link = { peer: { peerId: 'pc' }, localKey: local, peerKey: peer, sendFrame: async (f: RawFrame) => { sent.push(f); } } as unknown as LintelLink;
  const s = new StrictSession(link);
  s.start();
  const acks = (status: number) => sent.filter((f) => f.kind === FrameType.Ack && decodeAck(f.body).status === status);
  return { s, sent, acks, feed: (f: RawFrame) => s.handleFrame(link, f), link };
}
const ID = 0x80000007;
const range = (file: number, offset: number, body: Uint8Array): RawFrame => ({ kind: FrameType.Range, transfer: ID, file, offset: BigInt(offset), body });
const data = (size: number) => Uint8Array.from({ length: size }, (_, i) => (i * 31 + (i >> 9)) & 0xff);

describe('strict dialect', () => {
  beforeEach(() => {
    saved.length = 0; gate.hold = null;
    store.peers = [{ id: 'pc', name: 'PC', kind: 'laptop', paired: true, lane: 'lan', connected: true }];
    store.phase = 'idle'; store.autoAccept = true; store.offer = null; store.paused = false;
  });

  it('answers PING and says its rhythm in four bytes', async () => {
    const { sent, feed } = session();
    expect(sent[0]!.kind).toBe(FrameType.Cadence);
    expect(sent[0]!.body.length).toBe(4);
    await feed({ kind: FrameType.Ping, transfer: 0, file: 0, offset: 0n, body: new Uint8Array(8).fill(3) });
    expect(sent.at(-1)).toMatchObject({ kind: FrameType.Pong, body: new Uint8Array(8).fill(3) });
  });

  it('places interleaved ranges by file and offset, asks again for a bad leaf, keeps good bytes', async () => {
    const { feed, acks } = session();
    const a = data(LEAF_SIZE + 500);
    const b = data(300);
    await feed(encodeOffer(ID, 3, BigInt(a.length + b.length), 't'));
    await tick();
    const entries = [{ path: 'a', file: { size: a.length, mtimeMs: 0 } }, { path: 'dir', file: null }, { path: 'b', file: { size: b.length, mtimeMs: 0 } }];
    await feed(manifestBatch(ID, entries, 0).frame);
    expect(Number(decodeAck(acks(ACK_STATUS.MANIFEST_RX)[0]!.body).len)).toBe(3);
    const half = LEAF_SIZE / 2;
    const leaf0 = await blake3Hash(a.slice(0, LEAF_SIZE));
    const leaf1 = await blake3Hash(a.slice(LEAF_SIZE));
    const bad = a.slice(0, half); bad[5]! ^= 1;
    await feed(range(0, LEAF_SIZE - 100, a.slice(LEAF_SIZE - 100)));
    await feed(range(2, 0, b));
    await feed(range(0, 0, bad));
    await feed(range(0, half, a.slice(half, LEAF_SIZE)));
    await feed(encodeDone(ID, 0, BigInt(LEAF_SIZE), DONE_SCOPE.LEAF, leaf1));
    await feed(encodeDone(ID, 0, 0n, DONE_SCOPE.LEAF, leaf0));
    await tick();
    expect(acks(ACK_STATUS.RESEND)).toHaveLength(1);
    await feed(range(0, 0, a.slice(0, LEAF_SIZE)));
    await feed(encodeDone(ID, 0, 0n, DONE_SCOPE.LEAF, leaf0));
    await feed(encodeDone(ID, 0, 0n, DONE_SCOPE.FILE, await fileRootFromLeaves([leaf0, leaf1])));
    const hashB = await blake3Hash(b);
    await feed(encodeDone(ID, 2, 0n, DONE_SCOPE.LEAF, hashB));
    await feed(encodeDone(ID, 2, 0n, DONE_SCOPE.FILE, await fileRootFromLeaves([hashB])));
    await tick();
    expect(acks(ACK_STATUS.TRANSFER_DONE)).toHaveLength(0);
    await feed(encodeDone(ID, 0, 0n, DONE_SCOPE.MANIFEST, new Uint8Array([0, 0, 0, 3])));
    await feed(encodeDone(ID, 0, 0n, DONE_SCOPE.TRANSFER));
    expect(acks(ACK_STATUS.TRANSFER_DONE)).toHaveLength(1);
    expect(saved.map((x) => x.length)).toEqual([a.length, b.length]);
    expect(saved[0]).toEqual(a);
    expect(store.phase).toBe('done');
  });

  it('gives back every byte of credit after a cancel, and never less than before', async () => {
    const { s, sent, feed, link } = session();
    const size = 6 * LEAF_SIZE;
    for (let round = 0; round < 3; round++) {
      const id = ID + round;
      await feed(encodeOffer(id, 1, BigInt(size), 't'));
      await tick();
      await feed(manifestBatch(id, [{ path: 'a', file: { size, mtimeMs: 0 } }], 0).frame);
      for (let at = 0; at < size; at += 65_000) await feed({ ...range(0, at, new Uint8Array(Math.min(65_000, size - at))), transfer: id });
      await s.cancel(link);
    }
    const grants = sent.filter((f) => f.kind === FrameType.Credit).map((f) => Number(decodeCredit(f.body)));
    expect(grants).toEqual([...grants].sort((x, y) => x - y));
    expect(grants.at(-1)).toBeGreaterThanOrEqual(3 * size + 6 * LEAF_SIZE);
  });

  it('lets a bad first leaf come again when the window is full behind it', async () => {
    const { s, sent, feed, link } = session();
    const full = 8 * LEAF_SIZE;
    await feed(encodeOffer(ID, 1, BigInt(full), 't'));
    await tick();
    await feed(manifestBatch(ID, [{ path: 'a', file: { size: full, mtimeMs: 0 } }], 0).frame);
    const leaf = data(LEAF_SIZE);
    const digest = await blake3Hash(leaf);
    s.setPaused(link, true);
    for (let i = 0; i < 8; i++) {
      await feed(range(0, i * LEAF_SIZE, i === 0 ? new Uint8Array(LEAF_SIZE) : leaf));
      await feed(encodeDone(ID, 0, BigInt(i * LEAF_SIZE), DONE_SCOPE.LEAF, digest));
    }
    await tick(80);
    const at = sent.findIndex((f) => f.kind === FrameType.Ack && decodeAck(f.body).status === ACK_STATUS.RESEND);
    expect(at).toBeGreaterThan(0);
    const credit = () => sent.slice(at).filter((f) => f.kind === FrameType.Credit).map((f) => Number(decodeCredit(f.body)));
    expect(credit()).toEqual([]);
    s.setPaused(link, false);
    expect(credit()).toEqual([9 * LEAF_SIZE]);
  });

  it('still answers PING while the disk is stuck', async () => {
    let free = (): void => {};
    gate.hold = new Promise((r) => { free = r; });
    const { feed, sent } = session();
    const a = data(LEAF_SIZE + 1);
    await feed(encodeOffer(ID, 1, BigInt(a.length), 't'));
    await tick();
    await feed(manifestBatch(ID, [{ path: 'a', file: { size: a.length, mtimeMs: 0 } }], 0).frame);
    await feed(range(0, 0, a));
    await feed(encodeDone(ID, 0, 0n, DONE_SCOPE.LEAF, await blake3Hash(a.slice(0, LEAF_SIZE))));
    await tick();
    await feed({ kind: FrameType.Ping, transfer: 0, file: 0, offset: 0n, body: new Uint8Array(8) });
    expect(sent.at(-1)!.kind).toBe(FrameType.Pong);
    free();
  });

  it('counts a file once when the sender gives it up while it is being written', async () => {
    let free = (): void => {};
    gate.hold = new Promise((r) => { free = r; });
    const { feed, acks } = session();
    const a = data(LEAF_SIZE + 1);
    await feed(encodeOffer(ID, 2, BigInt(a.length), 't'));
    await tick();
    await feed(manifestBatch(ID, [{ path: 'a', file: { size: a.length, mtimeMs: 0 } }, { path: 'b', file: { size: 0, mtimeMs: 0 } }], 0).frame);
    await feed(range(0, 0, a));
    await feed(encodeDone(ID, 0, 0n, DONE_SCOPE.LEAF, await blake3Hash(a.slice(0, LEAF_SIZE))));
    await tick(40);
    await feed(errorFrame(ID, 0, 8));
    free();
    await feed(encodeDone(ID, 0, 0n, DONE_SCOPE.MANIFEST, new Uint8Array([0, 0, 0, 2])));
    await feed(encodeDone(ID, 0, 0n, DONE_SCOPE.TRANSFER));
    await tick();
    expect(acks(ACK_STATUS.FILE_SKIPPED)).toHaveLength(1);
    expect(acks(ACK_STATUS.TRANSFER_DONE)).toHaveLength(0);
    await feed(encodeDone(ID, 1, 0n, DONE_SCOPE.FILE, await fileRootFromLeaves([])));
    await tick();
    expect(acks(ACK_STATUS.TRANSFER_DONE)).toHaveLength(1);
    expect(store.phase).toBe('failed');
  });

  it('marks the offerer in bit 31 and closes on a broken rule', async () => {
    for (const [local, peer, bit] of [[BIG, SMALL, 1], [SMALL, BIG, 0]] as const) {
      const { s, sent, link, feed } = session(local, peer);
      void s.sendFiles(link, 'PC', [{ file: new File(['x'], 'x'), relPath: 'x' }]);
      await tick();
      const offer = sent.find((f) => f.kind === FrameType.Offer)!;
      expect(offer.transfer >>> 31).toBe(bit);
      await expect(feed(encodeOffer(offer.transfer, 1, 1n, 't'))).rejects.toThrow();
      expect(sent.some((f) => f.kind === FrameType.Error && bodyView(f.body).getUint16(0) === 12)).toBe(true);
      s.onPeerClosed();
    }
  });

  it('ends a send that the other side stops while it waits for credit', async () => {
    const { s, sent, link, feed } = session();
    const run = s.sendFiles(link, 'PC', [{ file: new File([data(100)], 'x'), relPath: 'x' }]);
    await tick();
    const id = sent.find((f) => f.kind === FrameType.Offer)!.transfer;
    await feed({ kind: FrameType.Accept, transfer: id, file: 0, offset: 0n, body: new Uint8Array([1]) });
    const ack = new Uint8Array(9); ack[7] = 1; ack[8] = ACK_STATUS.MANIFEST_RX;
    await tick();
    await feed({ kind: FrameType.Ack, transfer: id, file: 0, offset: 0n, body: ack });
    await tick();
    expect(sent.some((f) => f.kind === FrameType.Range)).toBe(false);
    await feed(errorFrame(id, 0xffffffff, 4));
    await run;
    expect(store.phase).toBe('failed');
  });

  it('sends only names that native accepts', () => {
    const taken = new Set<string>();
    expect(['image.jpg', 'IMAGE.jpg', 'x/image.jpg'].map((n) => uniquePath(n, taken))).toEqual(['image.jpg', 'IMAGE (2).jpg', 'x/image.jpg']);
    expect(cleanPath('a:b?/../con.txt/ملف\u200f. ')).toBe('a_b_/_/_con.txt/ملف');
    expect(new TextEncoder().encode(cleanPath(`${'م'.repeat(300)}.pdf`)).length).toBeLessThanOrEqual(255);
    const hello = decodeHello(encodeHello(new Uint8Array(16), CHANNEL_WEBRTC, BIG.slice(0, 16), CAPS.PICTURE, `a${'م'.repeat(60)}`).body);
    expect(hello.name).toBe(`a${'م'.repeat(31)}`);
    expect(decodeOffer(encodeOffer(1, 1, 1n, 'x\u202ey').body).title).toBe('xy');
    expect(() => decodeManifest(new Uint8Array([1, 0, 9, 65]))).toThrow();
  });
});
