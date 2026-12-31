import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { RawFrame } from '../proto/frame';
import { CLIP_KIND, decodeClip, encodeClip } from '../proto/messages';
import { store } from '../state/app.svelte';
import { ClipChannel } from './clip';
import { assertClipPngBound, isPngBytes, MAX_CLIP_PNG_BYTES } from './clip-image';
import type { LintelLink } from './link';

function makePngBytes(size: number): Uint8Array {
  const buf = new Uint8Array(size);
  buf.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a], 0);
  for (let i = 8; i < size; i++) buf[i] = (i * 31) & 0xff;
  return buf;
}

function makeMockLink() {
  const sent: RawFrame[] = [];
  const link = {
    peer: { peerId: 'peer-1' },
    sendFrame: vi.fn(async (f: RawFrame) => { sent.push(f); }),
  } as unknown as LintelLink;
  return { link, sent };
}

describe('ClipChannel PNG screenshot transfer (CLIP kind=2)', () => {
  beforeEach(() => {
    store.peers = [{ id: 'peer-1', name: 'Phone', kind: 'phone', paired: true, lane: 'lan', connected: true }];
    store.selectedPeerId = 'peer-1';
    store.history = [];
    store.clipboardSync = false;
    store.toast = '';
    store.receivedClip = null;
    (globalThis as unknown as { window?: unknown }).window = {
      setTimeout: globalThis.setTimeout.bind(globalThis),
      clearTimeout: globalThis.clearTimeout.bind(globalThis),
    };
    (globalThis as unknown as { document?: unknown }).document = {
      hasFocus: () => true,
    };
    vi.stubGlobal('URL', { createObjectURL: vi.fn(() => 'blob:clip-png'), revokeObjectURL: vi.fn() });
  });

  it('round-trips a multi-chunk PNG screenshot over CLIP kind=2 with exact byte integrity', async () => {
    const sender = new ClipChannel();
    const receiver = new ClipChannel();
    const { link, sent } = makeMockLink();
    const png = makePngBytes(150_000); // spans 3 encrypted CLIP frames

    await sender.sendImage(link, png, 'Phone');
    expect(sent.length).toBe(3);
    expect(decodeClip(sent[0]!.body).kind).toBe(CLIP_KIND.PNG);
    expect(decodeClip(sent[0]!.body).total).toBe(png.length);

    for (const frame of sent) {
      await receiver.handle(frame, 'Phone');
    }

    expect(store.receivedClip).not.toBeNull();
    expect(store.receivedClip!.size).toBe(png.length);
    expect(isPngBytes(store.receivedClip!.bytes)).toBe(true);
    expect(Buffer.from(store.receivedClip!.bytes).equals(Buffer.from(png))).toBe(true);
    expect(store.history.some((h) => h.received && h.bytes === png.length)).toBe(true);
  });

  it('enforces the 16 MiB PNG bound on send and receive', async () => {
    expect(() => assertClipPngBound(new Uint8Array(0))).toThrow('CLIP_IMAGE_EMPTY');
    expect(() => assertClipPngBound(new Uint8Array(MAX_CLIP_PNG_BYTES + 1))).toThrow('CLIP_IMAGE_TOO_LARGE');

    const receiver = new ClipChannel();
    const oversizedFrame = encodeClip(9, 0n, MAX_CLIP_PNG_BYTES + 1, CLIP_KIND.PNG, new Uint8Array(16));
    await receiver.handle(oversizedFrame, 'Phone');
    expect(store.receivedClip).toBeNull();
  });

  it('auto-copies received PNG only when clipboardSync is enabled and document is focused', async () => {
    const writeSpy = vi.fn(async () => {});
    vi.stubGlobal('navigator', { clipboard: { write: writeSpy } });
    vi.stubGlobal('ClipboardItem', class MockClipboardItem {
      static supports = () => true;
      constructor(public data: Record<string, Blob>) {}
    });

    const receiver = new ClipChannel();
    const png = makePngBytes(64);
    store.clipboardSync = true;

    await receiver.handle(encodeClip(2, 0n, png.length, CLIP_KIND.PNG, png), 'Phone');
    expect(writeSpy).toHaveBeenCalledTimes(1);
    expect(store.receivedClip?.autoCopied).toBe(true);
  });
});
