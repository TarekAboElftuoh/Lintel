import { describe, expect, it } from 'vitest';
import {
  buildPrologue,
  CHANNEL_WEBRTC,
  decodeFrames,
  decodePreface,
  encodeFrame,
  encodePreface,
  FrameType,
  Pattern,
  Suite,
} from './frame';
import { blake3Hash, fileRootFromLeaves } from './blake3';
import { generateKeyPair, NoiseXX } from './noise';
import { random32, sasCode, sasCommit, verifySasCommit } from './sas';

describe('Lintel-v2 wire codec, Noise XX, Vaudenay SAS, and BLAKE3', () => {
  it('round-trips 27-byte preface and 22-byte big-endian frames', () => {
    const sid = new Uint8Array(16).fill(7);
    const raw = encodePreface({
      pattern: Pattern.Xx,
      offeredSuites: 0b11,
      suite: Suite.ChaChaPoly,
      channelType: CHANNEL_WEBRTC,
      sessionId: sid,
    });
    expect(raw.length).toBe(27);
    const decoded = decodePreface(raw);
    expect(decoded.channelType).toBe(CHANNEL_WEBRTC);
    expect(decoded.sessionId).toEqual(sid);

    const frame = encodeFrame({
      kind: FrameType.Range,
      transfer: 42,
      file: 3,
      offset: 1048576n,
      body: new Uint8Array([1, 2, 3, 4]),
    });
    expect(frame.length).toBe(26);
    const [out] = decodeFrames(frame);
    expect(out?.transfer).toBe(42);
    expect(out?.file).toBe(3);
    expect(out?.offset).toBe(1048576n);
    expect(Array.from(out?.body ?? [])).toEqual([1, 2, 3, 4]);
  });

  it('completes Noise XX + Vaudenay SAS + encrypted record round-trip and rejects replay', async () => {
    const sInit = generateKeyPair();
    const sResp = generateKeyPair();
    const prologue = buildPrologue(
      encodePreface({
        pattern: Pattern.Xx,
        offeredSuites: 0b11,
        suite: Suite.ChaChaPoly,
        channelType: CHANNEL_WEBRTC,
        sessionId: new Uint8Array(16).fill(1),
      }),
    );

    const init = new NoiseXX(true, sInit);
    const resp = new NoiseXX(false, sResp);
    await init.init(prologue);
    await resp.init(prologue);

    await resp.readMsg1(await init.writeMsg1());
    await init.readMsg2(await resp.writeMsg2());
    await resp.readMsg3(await init.writeMsg3());

    const tInit = await init.split();
    const tResp = await resp.split();
    expect(tInit.handshakeHash).toEqual(tResp.handshakeHash);

    const rI = random32();
    const rR = random32();
    const commit = await sasCommit(tInit.handshakeHash, sInit.pub, sResp.pub, rI);
    expect(await verifySasCommit(commit, tResp.handshakeHash, sInit.pub, sResp.pub, rI)).toBe(true);
    const c1 = await sasCode(tInit.handshakeHash, sInit.pub, sResp.pub, rI, rR);
    const c2 = await sasCode(tResp.handshakeHash, sInit.pub, sResp.pub, rI, rR);
    expect(c1).toBe(c2);

    const payload = new TextEncoder().encode('hello lintel');
    const rec = tInit.send.sealRecord(payload);
    expect(tResp.recv.openRecord(rec)).toEqual(payload);
    expect(() => tResp.recv.openRecord(rec)).toThrow('Replay nonce');
  });

  it('computes Lintel-FileRoot-v2 matching Rust integrity.rs', async () => {
    const emptyRoot = await fileRootFromLeaves([]);
    const expectedEmpty = await blake3Hash(new TextEncoder().encode('Lintel-FileRoot-v2'));
    expect(emptyRoot).toEqual(expectedEmpty);
  });
});
