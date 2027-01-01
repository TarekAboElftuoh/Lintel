import { FrameType, type RawFrame } from './frame';

const enc = new TextEncoder();
const dec = new TextDecoder();

/** At most `max` bytes of UTF-8, never half a character: native closes the link over one. */
function utf8Cut(text: string, max: number): Uint8Array {
  const bytes = enc.encode(text);
  let end = Math.min(max, bytes.length);
  while (end < bytes.length && (bytes[end]! & 0xc0) === 0x80) end -= 1;
  return bytes.slice(0, end);
}
/** Without what native refuses in a name or title: control characters and direction marks. */
const plain = (text: string): string => text.replace(/[\u0000-\u001f\u007f-\u009f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, '');

export const ACK_STATUS = {
  STORED: 1,
  VERIFIED: 2,
  RESEND: 3,
  MANIFEST_RX: 4,
  FILE_COMMITTED: 5,
  TRANSFER_DONE: 6,
  MANIFEST_DONE: 7,
  FILE_SKIPPED: 8,
} as const;

export const DONE_SCOPE = { LEAF: 1, FILE: 2, TRANSFER: 3, MANIFEST: 4 } as const;
export const CLIP_KIND = { TEXT: 1, PNG: 2 } as const;

export function encodeHello(sessionId: Uint8Array, channelType: number, groupId: Uint8Array, caps: number, name: string): RawFrame {
  const nameBytes = utf8Cut(plain(name), 64);
  const body = new Uint8Array(16 + 1 + 16 + 4 + 1 + nameBytes.length);
  const v = new DataView(body.buffer);
  body.set(sessionId, 0);
  body[16] = channelType;
  body.set(groupId, 17);
  v.setUint32(33, caps >>> 0, false);
  body[37] = nameBytes.length;
  body.set(nameBytes, 38);
  return { kind: FrameType.Hello, transfer: 0, file: 0, offset: 0n, body };
}

export function decodeHello(body: Uint8Array): { sessionId: Uint8Array; channelType: number; groupId: Uint8Array; caps: number; name: string } {
  if (body.length < 38) throw new Error('Short HELLO');
  const v = new DataView(body.buffer, body.byteOffset, body.byteLength);
  const nameLen = body[37]!;
  if (body.length < 38 + nameLen) throw new Error('Truncated HELLO name');
  return {
    sessionId: body.slice(0, 16),
    channelType: body[16]!,
    groupId: body.slice(17, 33),
    caps: v.getUint32(33, false),
    name: dec.decode(body.subarray(38, 38 + nameLen)),
  };
}

export function encodeOffer(transfer: number, entries: number, bytes: bigint, title: string): RawFrame {
  const titleBytes = utf8Cut(plain(title), 255);
  const body = new Uint8Array(4 + 8 + 2 + titleBytes.length);
  const v = new DataView(body.buffer);
  v.setUint32(0, entries >>> 0, false);
  v.setBigUint64(4, bytes, false);
  v.setUint16(12, titleBytes.length, false);
  body.set(titleBytes, 14);
  return { kind: FrameType.Offer, transfer, file: 0, offset: 0n, body };
}

export function decodeOffer(body: Uint8Array): { entries: number; bytes: bigint; title: string } {
  if (body.length < 14) throw new Error('Short OFFER');
  const v = new DataView(body.buffer, body.byteOffset, body.byteLength);
  const len = v.getUint16(12, false);
  return {
    entries: v.getUint32(0, false),
    bytes: v.getBigUint64(4, false),
    title: dec.decode(body.subarray(14, 14 + len)),
  };
}

export function encodeAccept(transfer: number, conflict: number): RawFrame {
  return { kind: FrameType.Accept, transfer, file: 0, offset: 0n, body: new Uint8Array([conflict]) };
}

export function encodeDecline(transfer: number, code: number): RawFrame {
  const body = new Uint8Array(2);
  new DataView(body.buffer).setUint16(0, code, false);
  return { kind: FrameType.Decline, transfer, file: 0, offset: 0n, body };
}

export function encodeManifestEntry(transfer: number, fileIdx: number, path: string, size: bigint, mtimeMs: bigint): RawFrame {
  const pathBytes = enc.encode(path);
  const body = new Uint8Array(1 + 2 + pathBytes.length + 8 + 8);
  const v = new DataView(body.buffer);
  body[0] = 1; // kind = file
  v.setUint16(1, pathBytes.length, false);
  body.set(pathBytes, 3);
  v.setBigUint64(3 + pathBytes.length, size, false);
  v.setBigInt64(11 + pathBytes.length, mtimeMs, false);
  return { kind: FrameType.Manifest, transfer, file: fileIdx, offset: 0n, body };
}

export function decodeManifestEntry(body: Uint8Array): { kind: number; path: string; size: bigint; mtimeMs: bigint } {
  const v = new DataView(body.buffer, body.byteOffset, body.byteLength);
  const kind = body[0]!;
  const len = v.getUint16(1, false);
  const path = dec.decode(body.subarray(3, 3 + len));
  if (kind === 1) {
    return { kind, path, size: v.getBigUint64(3 + len, false), mtimeMs: v.getBigInt64(11 + len, false) };
  }
  return { kind, path, size: 0n, mtimeMs: 0n };
}

export function encodeAck(transfer: number, file: number, offset: bigint, len: bigint, status: number): RawFrame {
  const body = new Uint8Array(9);
  new DataView(body.buffer).setBigUint64(0, len, false);
  body[8] = status;
  return { kind: FrameType.Ack, transfer, file, offset, body };
}

export function decodeAck(body: Uint8Array): { len: bigint; status: number } {
  const v = new DataView(body.buffer, body.byteOffset, body.byteLength);
  return { len: v.getBigUint64(0, false), status: body[8]! };
}

export function encodeCredit(granted: bigint): RawFrame {
  const body = new Uint8Array(8);
  new DataView(body.buffer).setBigUint64(0, granted, false);
  return { kind: FrameType.Credit, transfer: 0, file: 0, offset: 0n, body };
}

export function decodeCredit(body: Uint8Array): bigint {
  return new DataView(body.buffer, body.byteOffset, body.byteLength).getBigUint64(0, false);
}

export function encodeDone(transfer: number, file: number, offset: bigint, scope: number, payload?: Uint8Array): RawFrame {
  const body = new Uint8Array(1 + (payload?.length ?? 0));
  body[0] = scope;
  if (payload) body.set(payload, 1);
  return { kind: FrameType.Done, transfer, file, offset, body };
}

export function encodeAbort(transfer: number, code: number): RawFrame {
  const body = new Uint8Array(2);
  new DataView(body.buffer).setUint16(0, code, false);
  return { kind: FrameType.Abort, transfer, file: 0, offset: 0n, body };
}

export function encodeClip(clipId: number, offset: bigint, total: number, kind: number, chunk: Uint8Array): RawFrame {
  const body = new Uint8Array(5 + chunk.length);
  new DataView(body.buffer).setUint32(0, total >>> 0, false);
  body[4] = kind;
  body.set(chunk, 5);
  return { kind: FrameType.Clip, transfer: clipId, file: 0, offset, body };
}

export function decodeClip(body: Uint8Array): { total: number; kind: number; chunk: Uint8Array } {
  const v = new DataView(body.buffer, body.byteOffset, body.byteLength);
  return { total: v.getUint32(0, false), kind: body[4]!, chunk: body.subarray(5) };
}

export function encodePause(transfer: number, paused: boolean): RawFrame {
  return { kind: FrameType.Cadence, transfer, file: 0, offset: 0n, body: new Uint8Array([paused ? 1 : 0]) };
}

export function decodePause(body: Uint8Array): boolean | null {
  if (body.length !== 1 || (body[0] !== 0 && body[0] !== 1)) return null;
  return body[0] === 1;
}
