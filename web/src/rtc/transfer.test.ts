import { beforeEach, describe, expect, it, vi } from 'vitest';
import { FrameType, type RawFrame } from '../proto/frame';
import {
  CLIP_KIND, decodeCredit, decodePause, encodeAccept, encodeClip, encodeCredit, encodeDone,
  encodeHello, encodeManifestEntry, encodeOffer, encodePause, DONE_SCOPE,
} from '../proto/messages';
import { CAPS, CHANNEL_WEBRTC } from '../proto/frame';
import { blake3Hash, fileRootFromLeaves } from '../proto/blake3';
import { store } from '../state/app.svelte';
import { openReceiveSink, prepareSaveSink } from '../storage/sink';
import { sweepTemp } from '../storage/download';
import { TransferEngine } from './transfer';
import type { LintelLink } from './link';

function makeMockLink(peerId = 'peer-1') {
  const sent: RawFrame[] = [];
  const link = {
    peer: { peerId },
    sendFrame: vi.fn(async (f: RawFrame) => { sent.push(f); }),
  } as unknown as LintelLink;
  return { link, sent };
}

describe('TransferEngine & Sink regression tests', () => {
  beforeEach(() => {
    store.peers = [{ id: 'peer-1', name: 'Phone', kind: 'phone', paired: true, lane: 'lan', connected: true }];
    store.history = [];
    store.phase = 'idle';
    store.clipboardSync = false;
    store.autoAccept = false;
    store.toast = '';
    store.offer = null;
    (globalThis as unknown as { window?: unknown }).window = {
      setTimeout: globalThis.setTimeout.bind(globalThis),
      clearTimeout: globalThis.clearTimeout.bind(globalThis),
    };
    (globalThis as unknown as { document?: unknown }).document = {
      createElement: () => ({ click: vi.fn(), remove: vi.fn() }),
      body: { appendChild: vi.fn() },
    };
    vi.stubGlobal('URL', { createObjectURL: () => 'blob:mock', revokeObjectURL: vi.fn() });
  });

  it('delivers incoming Clip text even when clipboardSync is false', async () => {
    const engine = new TransferEngine();
    const { link } = makeMockLink();
    const text = 'Hello Lintel Regression Test';
    const payload = new TextEncoder().encode(text);
    const frame = encodeClip(1, 0n, payload.length, CLIP_KIND.TEXT, payload);

    await engine.handleFrame(link, frame);

    expect(store.history.length).toBe(1);
    expect(store.history[0]!.title).toContain(text);
    expect(store.toast).toContain(text);
  });

  it('does not reset CREDIT window on second manifest and aggregates multi-file history', async () => {
    const engine = new TransferEngine();
    const { link, sent } = makeMockLink();

    const fileA = new Uint8Array(1024).fill(0xaa);
    const fileB = new Uint8Array(2048).fill(0xbb);
    const total = fileA.length + fileB.length;

    await engine.handleFrame(link, encodeOffer(7, 2, BigInt(total), 'a.bin'));
    await engine.answerOffer(link, true, 1, false);

    // File 1
    await engine.handleFrame(link, encodeManifestEntry(7, 0, 'a.bin', BigInt(fileA.length), 0n));
    const leafA = await blake3Hash(fileA);
    await engine.handleFrame(link, { kind: FrameType.Range, transfer: 7, file: 0, offset: 0n, body: fileA });
    await engine.handleFrame(link, encodeDone(7, 0, 0n, DONE_SCOPE.LEAF, leafA));
    await engine.handleFrame(link, encodeDone(7, 0, 0n, DONE_SCOPE.FILE, await fileRootFromLeaves([leafA])));

    // File 2
    await engine.handleFrame(link, encodeManifestEntry(7, 1, 'b.bin', BigInt(fileB.length), 0n));
    const leafB = await blake3Hash(fileB);
    await engine.handleFrame(link, { kind: FrameType.Range, transfer: 7, file: 1, offset: 0n, body: fileB });
    await engine.handleFrame(link, encodeDone(7, 1, 0n, DONE_SCOPE.LEAF, leafB));
    await engine.handleFrame(link, encodeDone(7, 1, 0n, DONE_SCOPE.FILE, await fileRootFromLeaves([leafB])));

    await engine.handleFrame(link, encodeDone(7, 0, 0n, DONE_SCOPE.TRANSFER));

    const credits = sent.filter((f) => f.kind === FrameType.Credit).map((f) => Number(decodeCredit(f.body)));
    expect(credits.length).toBe(1); // Sent once on first manifest, never reset on File 2
    expect(store.phase).toBe('done');
    expect(store.history[0]!.bytes).toBe(total);
    expect(store.history[0]!.more).toBe(1);
    expect(store.history[0]!.title).toBe('a.bin');
  });

  it('never calls showSaveFilePicker inside openReceiveSink (avoids SecurityError)', async () => {
    const pickerSpy = vi.fn(() => Promise.reject(new DOMException('Must be handling a user gesture', 'SecurityError')));
    (globalThis.window as unknown as Record<string, unknown>).showSaveFilePicker = pickerSpy;

    const sink = await openReceiveSink('big-movie.mp4', 50 * 1024 * 1024);
    expect(pickerSpy).not.toHaveBeenCalled();
    await sink.writeChunk(new Uint8Array([1, 2, 3]));
    await sink.commit();

    // prepareSaveSink gracefully returns null when picker rejects (or is absent on Firefox/mobile)
    const pre = await prepareSaveSink('big-movie.mp4', 50 * 1024 * 1024);
    expect(pickerSpy).toHaveBeenCalledTimes(1);
    expect(pre).toBeNull();
  });

  it('hands over at most nine downloads a second, and a commit waits for its own', async () => {
    vi.useFakeTimers();
    try {
      vi.advanceTimersByTime(5000);
      const at: number[] = [];
      (globalThis as unknown as { document: { createElement: unknown } }).document.createElement = () => ({ click: () => at.push(performance.now()), remove: vi.fn() });
      (globalThis.window as unknown as { setTimeout: unknown }).setTimeout = globalThis.setTimeout.bind(globalThis);
      let saved = 0;
      for (let i = 0; i < 25; i++) void openReceiveSink(`f${i}`, 1).then((s) => s.commit()).then(() => { saved += 1; });
      await vi.advanceTimersByTimeAsync(500);
      expect(saved).toBe(at.length);
      expect(at.length).toBeLessThanOrEqual(9);
      await vi.advanceTimersByTimeAsync(5000);
      expect(saved).toBe(25);
      for (let i = 10; i < 25; i++) expect(at[i]! - at[i - 10]!).toBeGreaterThan(1000);
    } finally { vi.useRealTimers(); }
  });

  it('clears only temporary copies older than a day', async () => {
    const gone: string[] = [];
    const now = 200_000_000;
    const names = [`lintel-${now - 90_000_000}-abc123.part`, `lintel-${now - 1000}-abc123.part`, 'photo.jpg'];
    const root = { async *keys() { yield* names; }, removeEntry: async (n: string) => { gone.push(n); } };
    await sweepTemp(root as unknown as FileSystemDirectoryHandle, now);
    expect(gone).toEqual([names[0]]);
  });

  it('unblocks pending sendFiles cleanly on peer close', async () => {
    const engine = new TransferEngine();
    const { link } = makeMockLink();
    const file = new File([new Uint8Array(64)], 'test.bin');
    const sendPromise = engine.sendFiles(link, 'Phone', [{ file, relPath: 'test.bin' }]);
    await new Promise((r) => setTimeout(r, 10));
    expect(store.phase).toBe('waiting');

    engine.onPeerClosed();
    await sendPromise;
    expect(store.phase).toBe('idle');
  });

  it('halts chunk emission instantaneously on Pause (0 bleed) and resumes to exact BLAKE3 match', async () => {
    const sender = new TransferEngine();
    const receiver = new TransferEngine();
    let rangeCount = 0;
    let pausedAtCount = -1;
    let pauseFrameSent = false;

    const rxLink = {
      peer: { peerId: 'peer-1' },
      sendFrame: vi.fn(async (f: RawFrame) => {
        await sender.handleFrame(txLink, f);
      }),
    } as unknown as LintelLink;

    const txLink = {
      peer: { peerId: 'peer-1' },
      sendFrame: vi.fn(async (f: RawFrame) => {
        if (f.kind === FrameType.Cadence && decodePause(f.body) === true) pauseFrameSent = true;
        if (f.kind === FrameType.Range) {
          rangeCount += 1;
          if (rangeCount === 3) {
            sender.setPaused(txLink, true);
            pausedAtCount = rangeCount;
          }
        }
        // Small async yield to simulate wire delivery
        await new Promise((r) => setTimeout(r, 2));
        await receiver.handleFrame(rxLink, f);
      }),
    } as unknown as LintelLink;

    store.autoAccept = true;
    const payload = new Uint8Array(600 * 1024);
    for (let i = 0; i < payload.length; i++) payload[i] = (i * 31) & 0xff;
    const file = new File([payload], 'pause-test.bin');

    const sendPromise = sender.sendFiles(txLink, 'Phone', [{ file, relPath: 'pause-test.bin' }]);
    await new Promise((r) => setTimeout(r, 120));

    expect(pausedAtCount).toBe(3);
    expect(store.paused).toBe(true);
    expect(store.shownPhase).toBe('stalled');
    expect(pauseFrameSent).toBe(true);
    // Zero additional Range chunks emitted while paused!
    expect(rangeCount).toBe(3);
    await new Promise((r) => setTimeout(r, 100));
    expect(rangeCount).toBe(3);

    // Resume and verify clean completion with exact BLAKE3 match
    sender.setPaused(txLink, false);
    await sendPromise;
    expect(store.phase).toBe('done');
    expect(store.paused).toBe(false);
    expect(store.transferredBytes).toBe(payload.length);
  });

  it('updates peer name live on encrypted HELLO frame and syncs receiver-initiated Pause', async () => {
    const engine = new TransferEngine();
    const { link } = makeMockLink('peer-1');
    store.selectedPeerId = 'peer-1';
    const sid = new Uint8Array(16).fill(1);
    const gid = new Uint8Array(16).fill(2);

    await engine.handleFrame(link, encodeHello(sid, CHANNEL_WEBRTC, gid, CAPS.PICTURE | CAPS.CADENCE, 'Tarek Studio'));
    expect(store.peers[0]!.name).toBe('Tarek Studio');
    expect(store.activePeerName).toBe('Tarek Studio');

    await engine.handleFrame(link, encodePause(1, true));
    expect(store.paused).toBe(true);
    await engine.handleFrame(link, encodePause(1, false));
    expect(store.paused).toBe(false);
  });
});
