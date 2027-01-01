/** What the strict dialect (docs/protocol.md) needs beyond proto/messages.ts: batches, ids and clean names. */
import { FrameType, LEAF_SIZE, MAX_BODY, type RawFrame } from '../../proto/frame';

export const WHOLE_TRANSFER = 0xffffffff;
export const CODE = { CANCELLED: 1, DECLINED: 2, BUSY: 3, NO_SPACE: 4, DISK: 7, SOURCE_CHANGED: 8, DIGEST: 9, PROTOCOL: 12, LIMIT: 13 } as const;
const MAX_COMPONENT_BYTES = 255;

/** The peer broke the protocol: answer ERROR(12) and close. */
export class Violation extends Error {}

export interface Entry {
  path: string;
  /** Null for a folder. */
  file: { size: number; mtimeMs: number } | null;
}

const enc = new TextEncoder();
const dec = new TextDecoder('utf-8', { fatal: true });

export function bodyView(body: Uint8Array): DataView {
  return new DataView(body.buffer, body.byteOffset, body.byteLength);
}

export function errorFrame(transfer: number, file: number, code: number): RawFrame {
  const body = new Uint8Array(2);
  bodyView(body).setUint16(0, code, false);
  return { kind: FrameType.Error, transfer, file, offset: 0n, body };
}

/** "I stay silent at most this long." */
export function cadenceFrame(ms: number): RawFrame {
  const body = new Uint8Array(4);
  bodyView(body).setUint32(0, ms, false);
  return { kind: FrameType.Cadence, transfer: 0, file: 0, offset: 0n, body };
}

export function pongFrame(token: Uint8Array): RawFrame {
  return { kind: FrameType.Pong, transfer: 0, file: 0, offset: 0n, body: token };
}

export function manifestCount(count: number): Uint8Array {
  const out = new Uint8Array(4);
  bodyView(out).setUint32(0, count, false);
  return out;
}

/** As many entries from `first` as one frame holds. */
export function manifestBatch(transfer: number, entries: Entry[], first: number): { frame: RawFrame; count: number } {
  const parts: Uint8Array[] = [];
  let size = 0;
  for (let i = first; i < entries.length; i++) {
    const { path, file } = entries[i]!;
    const name = enc.encode(path);
    const part = new Uint8Array(3 + name.length + (file ? 16 : 0));
    if (size + part.length > MAX_BODY) break;
    const v = bodyView(part);
    part[0] = file ? 1 : 2;
    v.setUint16(1, name.length, false);
    part.set(name, 3);
    if (file) {
      v.setBigUint64(3 + name.length, BigInt(file.size), false);
      v.setBigInt64(11 + name.length, BigInt(Math.trunc(file.mtimeMs)), false);
    }
    parts.push(part);
    size += part.length;
  }
  const body = new Uint8Array(size);
  let at = 0;
  for (const part of parts) { body.set(part, at); at += part.length; }
  return { frame: { kind: FrameType.Manifest, transfer, file: first, offset: 0n, body }, count: parts.length };
}

export function decodeManifest(body: Uint8Array): Entry[] {
  const v = bodyView(body);
  const out: Entry[] = [];
  let at = 0;
  try {
    while (at < body.length) {
      const kind = v.getUint8(at);
      const end = at + 3 + v.getUint16(at + 1, false);
      if ((kind !== 1 && kind !== 2) || end > body.length) throw new Violation('manifest entry');
      const path = dec.decode(body.subarray(at + 3, end));
      at = end;
      let file: Entry['file'] = null;
      if (kind === 1) {
        file = { size: Number(v.getBigUint64(at, false)), mtimeMs: Number(v.getBigInt64(at + 8, false)) };
        at += 16;
      }
      out.push({ path, file });
    }
  } catch {
    throw new Violation('manifest');
  }
  if (out.length === 0) throw new Violation('empty manifest');
  return out;
}

export function leafCount(size: number): number { return Math.ceil(size / LEAF_SIZE); }
export function leafLen(size: number, leaf: number): number { return Math.min(LEAF_SIZE, size - leaf * LEAF_SIZE); }

/** Bit 31 of a transfer id says that its offerer has the larger key. */
export function keyIsLarger(a: Uint8Array, b: Uint8Array): boolean {
  for (let i = 0; i < 32; i++) if (a[i] !== b[i]) return a[i]! > b[i]!;
  return false;
}
export function newTransferId(larger: boolean): number {
  const low = (crypto.getRandomValues(new Uint32Array(1))[0]! & 0x7fffffff) || 1;
  return (larger ? low | 0x80000000 : low) >>> 0;
}

/** A path that every device can store: what docs/protocol.md section 7 refuses is replaced. */
export function cleanPath(raw: string): string {
  const parts = raw.normalize('NFC').split(/[/\\]/).filter((p) => p !== '' && p !== '.').map((part) => {
    let name = part
      .replace(/[\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, '')
      .replace(/[<>:"|?*\u0000-\u001f\u007f-\u009f]/g, '_');
    name = cutName(name).replace(/[. ]+$/, '');
    if (/^(con|prn|aux|nul|conin\$|conout\$|(com|lpt)[1-9¹²³]) *(\.|$)/i.test(name)) name = `_${name}`;
    return name || '_';
  });
  return parts.slice(-64).join('/') || '_';
}

/** Room is left for the number that `uniquePath` may add; the extension is kept. */
function cutName(name: string): string {
  const max = MAX_COMPONENT_BYTES - 16;
  if (enc.encode(name).length <= max) return name;
  const dot = name.lastIndexOf('.');
  const ext = dot > 0 && name.length - dot <= 12 ? name.slice(dot) : '';
  const room = max - enc.encode(ext).length;
  let stem = '';
  let used = 0;
  for (const c of ext ? name.slice(0, dot) : name) {
    used += enc.encode(c).length;
    if (used > room) break;
    stem += c;
  }
  return stem + ext;
}

/** A phone can hand over several files called `image.jpg`; the other side keeps one file per name. */
export function uniquePath(raw: string, taken: Set<string>): string {
  const path = cleanPath(raw);
  const slash = path.lastIndexOf('/') + 1;
  const dot = path.lastIndexOf('.');
  const at = dot > slash ? dot : path.length;
  let out = path;
  for (let n = 2; taken.has(fold(out)); n++) out = `${path.slice(0, at)} (${n})${path.slice(at)}`;
  taken.add(fold(out));
  return out;
}
function fold(path: string): string { return path.toUpperCase().toLowerCase().normalize('NFC'); }
