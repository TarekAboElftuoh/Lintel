/** Exact Lintel-v2 wire preface (27 B) and frame header (22 B) codec (docs/protocol.md). */

export const MAGIC = new Uint8Array([0x89, 0x58, 0x46, 0x32]);
export const VERSION = 2;
export const PROLOGUE_DOMAIN = new TextEncoder().encode('Lintel-v2');
export const PREFACE_LEN = 27;
export const HEADER_LEN = 22;
export const RECORD_NONCE_LEN = 8;
export const AEAD_TAG_LEN = 16;
export const MAX_RECORD_LEN = 65535;
export const MAX_PLAINTEXT = MAX_RECORD_LEN - RECORD_NONCE_LEN - AEAD_TAG_LEN; // 65511
export const MAX_BODY = MAX_PLAINTEXT - HEADER_LEN; // 65489
export const UNIT_BYTES = 64 * 1024;
export const LEAF_SIZE = 1024 * 1024;
export const CHANNEL_WEBRTC = 5;

export const CAPS = {
  AES_HW: 1 << 0,
  PATHS: 1 << 1,
  CADENCE: 1 << 2,
  PICTURE: 1 << 3,
  /** Web only: this side takes extra connections and frame 17. Native never sets it. */
  LANES: 1 << 4,
} as const;

export const enum Pattern {
  XxPsk3 = 1,
  Xx = 2,
  Ik = 3,
}

export const enum Suite {
  AesGcm = 1,
  ChaChaPoly = 2,
}

export const enum FrameType {
  Hello = 1,
  Offer = 2,
  Accept = 3,
  Decline = 4,
  Manifest = 5,
  Range = 6,
  Ack = 7,
  Credit = 8,
  Ping = 9,
  Pong = 10,
  Abort = 11,
  Done = 12,
  Clip = 13,
  Error = 14,
  Paths = 15,
  Cadence = 16,
  Lanes = 17,
}

export interface Preface {
  pattern: Pattern;
  offeredSuites: number;
  suite: Suite;
  channelType: number;
  sessionId: Uint8Array;
}

export interface RawFrame {
  kind: FrameType;
  transfer: number;
  file: number;
  offset: bigint;
  body: Uint8Array;
}

export function encodePreface(p: Preface): Uint8Array {
  if (p.sessionId.length !== 16) throw new Error('session_id must be 16 bytes');
  const out = new Uint8Array(PREFACE_LEN);
  const view = new DataView(out.buffer);
  out.set(MAGIC, 0);
  out[4] = VERSION;
  out[5] = p.pattern;
  view.setUint16(6, p.offeredSuites, false);
  out[8] = p.suite;
  out[9] = p.channelType;
  out[10] = 0;
  out.set(p.sessionId, 11);
  return out;
}

export function decodePreface(buf: Uint8Array): Preface {
  if (buf.length < PREFACE_LEN) throw new Error('Truncated preface');
  for (let i = 0; i < 4; i++) {
    if (buf[i] !== MAGIC[i]) throw new Error('Bad Lintel magic');
  }
  if (buf[4] !== VERSION) throw new Error(`Unsupported version ${buf[4]}`);
  if (buf[10] !== 0) throw new Error('Non-zero preface flags');
  const view = new DataView(buf.buffer, buf.byteOffset, PREFACE_LEN);
  const offeredSuites = view.getUint16(6, false);
  const suite = buf[8] as Suite;
  if (offeredSuites === 0 || (offeredSuites & ~3) !== 0 || (offeredSuites & (1 << (suite - 1))) === 0) {
    throw new Error('Invalid cipher suite negotiation');
  }
  return {
    pattern: buf[5] as Pattern,
    offeredSuites,
    suite,
    channelType: buf[9]!,
    sessionId: buf.slice(11, 27),
  };
}

export function buildPrologue(prefaceBytes: Uint8Array): Uint8Array {
  const out = new Uint8Array(PROLOGUE_DOMAIN.length + prefaceBytes.length);
  out.set(PROLOGUE_DOMAIN, 0);
  out.set(prefaceBytes, PROLOGUE_DOMAIN.length);
  return out;
}

export function encodeFrame(frame: RawFrame): Uint8Array {
  if (frame.body.length > MAX_BODY) throw new Error('Frame body exceeds MAX_BODY');
  const out = new Uint8Array(HEADER_LEN + frame.body.length);
  const v = new DataView(out.buffer);
  out[0] = frame.kind;
  out[1] = 0;
  v.setUint32(2, frame.transfer >>> 0, false);
  v.setUint32(6, frame.file >>> 0, false);
  v.setBigUint64(10, frame.offset, false);
  v.setUint32(18, frame.body.length >>> 0, false);
  out.set(frame.body, HEADER_LEN);
  return out;
}

export function decodeFrames(plaintext: Uint8Array): RawFrame[] {
  const frames: RawFrame[] = [];
  let pos = 0;
  while (pos < plaintext.length) {
    if (plaintext.length - pos < HEADER_LEN) throw new Error('Truncated frame header');
    const v = new DataView(plaintext.buffer, plaintext.byteOffset + pos, HEADER_LEN);
    const kind = plaintext[pos]! as FrameType;
    const flags = plaintext[pos + 1]!;
    if (flags !== 0 || kind < 1 || kind > 17) throw new Error('Invalid frame header');
    const transfer = v.getUint32(2, false);
    const file = v.getUint32(6, false);
    const offset = v.getBigUint64(10, false);
    const len = v.getUint32(18, false);
    if (len > MAX_BODY || pos + HEADER_LEN + len > plaintext.length) {
      throw new Error('Frame body out of bounds');
    }
    const body = plaintext.slice(pos + HEADER_LEN, pos + HEADER_LEN + len);
    frames.push({ kind, transfer, file, offset, body });
    pos += HEADER_LEN + len;
  }
  return frames;
}
