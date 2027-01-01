/** Runs Lintel-v2 preface + Noise XX + Vaudenay SAS + encrypted records over an RtcPeer stream. */
import {
  buildPrologue,
  CHANNEL_WEBRTC,
  decodeFrames,
  decodePreface,
  encodeFrame,
  encodePreface,
  FrameType,
  Pattern,
  PREFACE_LEN,
  type RawFrame,
  Suite,
} from '../proto/frame';
import { concatBytes, ctEqual } from '../proto/blake3';
import { type KeyPair, NoiseXX, type TransportPair } from '../proto/noise';
import { random32, SAS_MATCH_MSG, sasCode, sasCommit, verifySasCommit } from '../proto/sas';
import type { RtcPeer } from './peer';
import type { StrictSession } from './v2/session';

/** Keeps what arrived as it arrived: each byte is copied once, however much is waiting. */
class ByteReader {
  private parts: Uint8Array[] = [];
  private head = 0;
  private size = 0;
  private waiter: { need: number; resolve: (data: Uint8Array) => void; reject: (err: Error) => void } | null = null;
  private closedErr: Error | null = null;

  push(chunk: Uint8Array): void {
    if (chunk.length === 0) return;
    this.parts.push(chunk);
    this.size += chunk.length;
    const w = this.waiter;
    if (!w || this.size < w.need) return;
    this.waiter = null;
    w.resolve(this.take(w.need));
  }

  fail(err: Error): void {
    this.closedErr = err;
    if (this.waiter) {
      const w = this.waiter;
      this.waiter = null;
      w.reject(err);
    }
  }

  readExact(n: number): Promise<Uint8Array> {
    if (this.size >= n) return Promise.resolve(this.take(n));
    if (this.closedErr) return Promise.reject(this.closedErr);
    return new Promise((resolve, reject) => {
      this.waiter = { need: n, resolve, reject };
    });
  }

  private take(n: number): Uint8Array {
    const out = new Uint8Array(n);
    let at = 0;
    let used = 0;
    while (at < n) {
      const part = this.parts[used]!;
      const some = part.subarray(this.head, this.head + n - at);
      out.set(some, at);
      at += some.length;
      this.head += some.length;
      if (this.head === part.length) { used += 1; this.head = 0; }
    }
    if (used > 0) this.parts.splice(0, used);
    this.size -= n;
    return out;
  }
}

export class LintelLink {
  private readonly reader = new ByteReader();
  private transport: TransportPair | null = null;
  public sessionId: Uint8Array = new Uint8Array(16);
  private localSasResolve: ((ok: boolean) => void) | null = null;

  /** Set when the other side is native Lintel: it speaks docs/protocol.md to the letter. */
  strict: StrictSession | null = null;

  constructor(
    public readonly peer: RtcPeer,
    private readonly localStatic: KeyPair,
  ) {}

  get localKey(): Uint8Array { return this.localStatic.pub; }
  get peerKey(): Uint8Array { return this.transport!.remoteStatic; }

  feedBytes(chunk: Uint8Array): void {
    this.reader.push(chunk);
  }

  fail(reason: string): void {
    this.reader.fail(new Error(reason));
  }

  private async writeLenPrefixed(msg: Uint8Array): Promise<void> {
    const out = new Uint8Array(2 + msg.length);
    new DataView(out.buffer).setUint16(0, msg.length, false);
    out.set(msg, 2);
    await this.peer.writeBytes(out);
  }

  private async readLenPrefixed(): Promise<Uint8Array> {
    const hdr = await this.reader.readExact(2);
    const len = new DataView(hdr.buffer).getUint16(0, false);
    if (len > 4096) throw new Error('Handshake message too large');
    return this.reader.readExact(len);
  }

  private async readRecordPlain(): Promise<Uint8Array> {
    const hdr = await this.reader.readExact(2);
    const len = new DataView(hdr.buffer).getUint16(0, false);
    const body = await this.reader.readExact(len);
    const full = concatBytes(hdr, body);
    return this.transport!.recv.openRecord(full);
  }

  async writeRecordPlain(plain: Uint8Array): Promise<void> {
    const rec = this.transport!.send.sealRecord(plain);
    await this.peer.writeBytes(rec);
  }

  /** Performs Noise XX + Vaudenay commit-reveal SAS, returning true when mutually matched. */
  async handshakeAndSas(onSasReady: (code: number) => void): Promise<boolean> {
    let prefaceBytes: Uint8Array;
    if (this.peer.initiator) {
      crypto.getRandomValues(this.sessionId);
      prefaceBytes = encodePreface({
        pattern: Pattern.Xx,
        offeredSuites: 0b11,
        suite: Suite.ChaChaPoly,
        channelType: CHANNEL_WEBRTC,
        sessionId: this.sessionId,
      });
      await this.peer.writeBytes(prefaceBytes);
    } else {
      prefaceBytes = await this.reader.readExact(PREFACE_LEN);
      const parsed = decodePreface(prefaceBytes);
      this.sessionId = parsed.sessionId;
    }

    const noise = new NoiseXX(this.peer.initiator, this.localStatic);
    await noise.init(buildPrologue(prefaceBytes));

    if (this.peer.initiator) {
      await this.writeLenPrefixed(await noise.writeMsg1());
      await noise.readMsg2(await this.readLenPrefixed());
      await this.writeLenPrefixed(await noise.writeMsg3());
    } else {
      await noise.readMsg1(await this.readLenPrefixed());
      await this.writeLenPrefixed(await noise.writeMsg2());
      await noise.readMsg3(await this.readLenPrefixed());
    }

    this.transport = await noise.split();
    const { handshakeHash, remoteStatic } = this.transport;
    const [sInit, sResp] = this.peer.initiator
      ? [this.localStatic.pub, remoteStatic]
      : [remoteStatic, this.localStatic.pub];

    let rInit: Uint8Array;
    let rResp: Uint8Array;
    if (this.peer.initiator) {
      rInit = random32();
      await this.writeRecordPlain(await sasCommit(handshakeHash, sInit, sResp, rInit));
      rResp = await this.readRecordPlain();
      await this.writeRecordPlain(rInit);
    } else {
      const commit = await this.readRecordPlain();
      rResp = random32();
      await this.writeRecordPlain(rResp);
      rInit = await this.readRecordPlain();
      if (!(await verifySasCommit(commit, handshakeHash, sInit, sResp, rInit))) {
        throw new Error('SAS commit mismatch');
      }
    }

    const code = await sasCode(handshakeHash, sInit, sResp, rInit, rResp);
    const localDecision = new Promise<boolean>((resolve) => {
      this.localSasResolve = resolve;
    });
    const remoteMatchPromise = this.readRecordPlain().then((msg) => ctEqual(msg, SAS_MATCH_MSG)).catch(() => false);
    onSasReady(code);

    const userMatched = await localDecision;
    if (!userMatched) return false;
    await this.writeRecordPlain(SAS_MATCH_MSG);
    return await remoteMatchPromise;
  }

  confirmSas(ok: boolean): void {
    this.localSasResolve?.(ok);
    this.localSasResolve = null;
  }

  async sendFrame(frame: RawFrame): Promise<void> {
    await this.writeRecordPlain(encodeFrame(frame));
  }

  sendLane(body: Uint8Array): Promise<void> {
    return this.sendFrame({ kind: FrameType.Lanes, transfer: 0, file: 0, offset: 0n, body });
  }

  async recvFrames(): Promise<RawFrame[]> {
    const plain = await this.readRecordPlain();
    return decodeFrames(plain);
  }
}
