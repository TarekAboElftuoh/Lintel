/** Noise_XX_25519_ChaChaPoly_SHA256 + Lintel-v2 record layer (len u16 | nonce u64 | ct+tag). */
import { x25519 } from '@noble/curves/ed25519';
import { chacha20poly1305 } from '@noble/ciphers/chacha';
import { concatBytes } from './blake3';
import { AEAD_TAG_LEN, MAX_RECORD_LEN, RECORD_NONCE_LEN } from './frame';

const PROTO_NAME = new TextEncoder().encode('Noise_XX_25519_ChaChaPoly_SHA256');

export interface KeyPair {
  priv: Uint8Array;
  pub: Uint8Array;
}

export function generateKeyPair(): KeyPair {
  const priv = x25519.utils.randomPrivateKey();
  return { priv, pub: x25519.getPublicKey(priv) };
}

async function sha256(data: Uint8Array): Promise<Uint8Array> {
  const copy = new Uint8Array(data.byteLength);
  copy.set(data);
  return new Uint8Array(await crypto.subtle.digest('SHA-256', copy));
}

async function hmacSha256(key: Uint8Array, data: Uint8Array): Promise<Uint8Array> {
  const kCopy = new Uint8Array(key.byteLength);
  kCopy.set(key);
  const dCopy = new Uint8Array(data.byteLength);
  dCopy.set(data);
  const k = await crypto.subtle.importKey('raw', kCopy, { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  return new Uint8Array(await crypto.subtle.sign('HMAC', k, dCopy));
}

async function hkdf2(ck: Uint8Array, ikm: Uint8Array): Promise<[Uint8Array, Uint8Array]> {
  const temp = await hmacSha256(ck, ikm);
  const out1 = await hmacSha256(temp, new Uint8Array([1]));
  const out2 = await hmacSha256(temp, concatBytes(out1, new Uint8Array([2])));
  return [out1, out2];
}

function noiseNonce(n: bigint): Uint8Array {
  const iv = new Uint8Array(12);
  new DataView(iv.buffer).setBigUint64(4, n, true); // Noise ChaChaPoly nonce is 4 zero bytes + u64 LE
  return iv;
}

export class NoiseCipher {
  private readonly key: Uint8Array;
  private nonce = 0n;
  private maxSeen = -1n;

  constructor(key: Uint8Array) {
    this.key = key;
  }

  sealRecord(plaintext: Uint8Array): Uint8Array {
    const n = this.nonce;
    this.nonce += 1n;
    const ct = chacha20poly1305(this.key, noiseNonce(n)).encrypt(plaintext);
    const bodyLen = RECORD_NONCE_LEN + ct.length;
    if (bodyLen > MAX_RECORD_LEN) throw new Error('Record exceeds MAX_RECORD_LEN');
    const out = new Uint8Array(2 + bodyLen);
    const v = new DataView(out.buffer);
    v.setUint16(0, bodyLen, false);
    v.setBigUint64(2, n, false);
    out.set(ct, 10);
    return out;
  }

  openRecord(record: Uint8Array): Uint8Array {
    if (record.length < 2 + RECORD_NONCE_LEN + AEAD_TAG_LEN) throw new Error('Short record');
    const v = new DataView(record.buffer, record.byteOffset, 10);
    const len = v.getUint16(0, false);
    if (len !== record.length - 2 || len > MAX_RECORD_LEN) throw new Error('Bad record length');
    const n = v.getBigUint64(2, false);
    if (n <= this.maxSeen) throw new Error('Replay nonce');
    const ct = record.subarray(10);
    const plain = chacha20poly1305(this.key, noiseNonce(n)).decrypt(ct);
    this.maxSeen = n;
    return plain;
  }
}

export interface TransportPair {
  send: NoiseCipher;
  recv: NoiseCipher;
  handshakeHash: Uint8Array;
  remoteStatic: Uint8Array;
}

/** Noise_XX_25519_ChaChaPoly_SHA256 handshake state machine (3 messages). */
export class NoiseXX {
  private readonly initiator: boolean;
  private readonly s: KeyPair;
  private e: KeyPair | null = null;
  private re: Uint8Array | null = null;
  private rs: Uint8Array | null = null;
  private ck: Uint8Array = new Uint8Array(32);
  private h: Uint8Array = new Uint8Array(32);
  private k: Uint8Array | null = null;
  private n = 0n;

  constructor(initiator: boolean, localStatic: KeyPair) {
    this.initiator = initiator;
    this.s = localStatic;
  }

  async init(prologue: Uint8Array): Promise<void> {
    this.h = PROTO_NAME.length <= 32
      ? concatBytes(PROTO_NAME, new Uint8Array(32 - PROTO_NAME.length))
      : await sha256(PROTO_NAME);
    this.ck = this.h.slice();
    await this.mixHash(prologue);
  }

  private async mixHash(data: Uint8Array): Promise<void> {
    this.h = await sha256(concatBytes(this.h, data));
  }

  private async mixKey(dh: Uint8Array): Promise<void> {
    const [ck, k] = await hkdf2(this.ck, dh);
    this.ck = ck;
    this.k = k;
    this.n = 0n;
  }

  private async encryptAndHash(plain: Uint8Array): Promise<Uint8Array> {
    const ct = this.k ? chacha20poly1305(this.k, noiseNonce(this.n++), this.h).encrypt(plain) : plain;
    await this.mixHash(ct);
    return ct;
  }

  private async decryptAndHash(ct: Uint8Array): Promise<Uint8Array> {
    const plain = this.k ? chacha20poly1305(this.k, noiseNonce(this.n++), this.h).decrypt(ct) : ct;
    await this.mixHash(ct);
    return plain;
  }

  async writeMsg1(): Promise<Uint8Array> {
    this.e = generateKeyPair();
    await this.mixHash(this.e.pub);
    const tail = await this.encryptAndHash(new Uint8Array(0));
    return concatBytes(this.e.pub, tail);
  }

  async readMsg1(msg: Uint8Array): Promise<void> {
    this.re = msg.slice(0, 32);
    await this.mixHash(this.re);
    await this.decryptAndHash(msg.subarray(32));
  }

  async writeMsg2(): Promise<Uint8Array> {
    this.e = generateKeyPair();
    await this.mixHash(this.e.pub);
    await this.mixKey(x25519.getSharedSecret(this.e.priv, this.re!));
    const encS = await this.encryptAndHash(this.s.pub);
    await this.mixKey(x25519.getSharedSecret(this.s.priv, this.re!));
    const tail = await this.encryptAndHash(new Uint8Array(0));
    return concatBytes(this.e.pub, encS, tail);
  }

  async readMsg2(msg: Uint8Array): Promise<void> {
    this.re = msg.slice(0, 32);
    await this.mixHash(this.re);
    await this.mixKey(x25519.getSharedSecret(this.e!.priv, this.re));
    this.rs = await this.decryptAndHash(msg.subarray(32, 32 + 48));
    await this.mixKey(x25519.getSharedSecret(this.e!.priv, this.rs));
    await this.decryptAndHash(msg.subarray(80));
  }

  async writeMsg3(): Promise<Uint8Array> {
    const encS = await this.encryptAndHash(this.s.pub);
    await this.mixKey(x25519.getSharedSecret(this.s.priv, this.re!));
    const tail = await this.encryptAndHash(new Uint8Array(0));
    return concatBytes(encS, tail);
  }

  async readMsg3(msg: Uint8Array): Promise<void> {
    this.rs = await this.decryptAndHash(msg.subarray(0, 48));
    await this.mixKey(x25519.getSharedSecret(this.e!.priv, this.rs));
    await this.decryptAndHash(msg.subarray(48));
  }

  async split(): Promise<TransportPair> {
    const [k1, k2] = await hkdf2(this.ck, new Uint8Array(0));
    const [sendKey, recvKey] = this.initiator ? [k1, k2] : [k2, k1];
    return {
      send: new NoiseCipher(sendKey),
      recv: new NoiseCipher(recvKey),
      handshakeHash: this.h.slice(),
      remoteStatic: this.rs!.slice(),
    };
  }
}
