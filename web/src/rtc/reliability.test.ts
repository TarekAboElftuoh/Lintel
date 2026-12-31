import { describe, expect, it, vi, beforeEach, afterEach } from 'vitest';
import { formatRoomCode, parseRoomInput } from './room-parse';
import { SignalSocket, type SignalEvent } from './signal';
import { RtcPeer } from './peer';
import { LintelLink } from './link';
import { generateKeyPair } from '../proto/noise';
import { LintelStore } from '../state/app.svelte';

describe('parseRoomInput & formatRoomCode', () => {
  it('extracts 6-digit code from full ta13.online #r= and ?r= URLs without scraping domain digits', () => {
    expect(parseRoomInput('https://ta13.online/Lintel#r=482910')).toBe('482910');
    expect(parseRoomInput('https://ta13.online/Lintel/#r=004219')).toBe('004219');
    expect(parseRoomInput('https://ta13.online/Lintel?r=771234')).toBe('771234');
    expect(parseRoomInput('https://ta13.online/Lintel/?foo=1&r=998877')).toBe('998877');
    expect(parseRoomInput('#r=123456')).toBe('123456');
  });

  it('parses plain 6-digit codes with optional space or dash and rejects invalid input', () => {
    expect(parseRoomInput('123456')).toBe('123456');
    expect(parseRoomInput('123 456')).toBe('123456');
    expect(parseRoomInput('123-456')).toBe('123456');
    expect(parseRoomInput('https://ta13.online/Lintel')).toBeNull();
    expect(parseRoomInput('12345')).toBeNull();
    expect(parseRoomInput('1234567')).toBeNull();
    expect(parseRoomInput('abcdef')).toBeNull();
    expect(formatRoomCode('482910')).toBe('482 910');
  });
});

class MockWS {
  static OPEN = 1; static CLOSING = 2; static CLOSED = 3;
  static instances: MockWS[] = [];
  readyState = MockWS.OPEN;
  sent: string[] = [];
  onopen: (() => void) | null = null;
  onmessage: ((ev: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor(public readonly url: string) { MockWS.instances.push(this); }
  send(data: string): void { this.sent.push(data); }
  close(): void { this.readyState = MockWS.CLOSED; this.onclose?.(); }
  triggerOpen(): void { this.readyState = MockWS.OPEN; this.onopen?.(); }
  triggerMessage(obj: unknown): void { this.onmessage?.({ data: JSON.stringify(obj) }); }
}

describe('SignalSocket reconnect & room replay delivery', () => {
  const origWs = globalThis.WebSocket;
  const origWin = globalThis.window;

  beforeEach(() => {
    vi.useFakeTimers();
    MockWS.instances = [];
    (globalThis as unknown as { WebSocket: unknown }).WebSocket = MockWS;
    (globalThis as unknown as { window: unknown }).window = {
      setTimeout: globalThis.setTimeout.bind(globalThis),
      clearTimeout: globalThis.clearTimeout.bind(globalThis),
      setInterval: globalThis.setInterval.bind(globalThis),
      clearInterval: globalThis.clearInterval.bind(globalThis),
      addEventListener: vi.fn(), removeEventListener: vi.fn(),
    };
  });

  afterEach(() => {
    vi.useRealTimers();
    (globalThis as unknown as { WebSocket: unknown }).WebSocket = origWs;
    (globalThis as unknown as { window: unknown }).window = origWin;
  });

  it('reconnects automatically on unexpected close and delivers replayed room SDP/ICE events', () => {
    const events: SignalEvent[] = [];
    const statuses: boolean[] = [];
    const sock = new SignalSocket('wss://signal.ta13.online/ws/room/123456', (ev) => events.push(ev), (on) => statuses.push(on));
    sock.connect();
    MockWS.instances[0]!.triggerOpen();
    MockWS.instances[0]!.close();
    vi.advanceTimersByTime(500);
    const second = MockWS.instances[1]!;
    second.triggerOpen();
    second.triggerMessage({ type: 'room-joined', selfId: 'b', peers: [{ id: 'a', name: 'A', kind: 'phone' }], initiator: false });
    second.triggerMessage({ type: 'sdp', from: 'a', fromName: 'A', fromKind: 'phone', epoch: 1, sdp: { type: 'offer', sdp: 'v=0' } });
    second.triggerMessage({ type: 'ice', from: 'a', epoch: 1, candidate: { candidate: 'candidate:1' } });
    expect(events.map((e) => e.type)).toEqual(['room-joined', 'sdp', 'ice']);
    sock.close();
  });

  it('detects frozen socket on ensureAlive ping timeout and reconnects', () => {
    const sock = new SignalSocket('wss://signal.ta13.online/ws/radar', () => {});
    sock.connect();
    MockWS.instances[0]!.triggerOpen();
    sock.ensureAlive();
    vi.advanceTimersByTime(3000);
    expect(MockWS.instances.length).toBe(2);
    sock.close();
  });
});

describe('RtcPeer early ICE queuing & already-open DataChannel', () => {
  const origPC = globalThis.RTCPeerConnection;
  const origDesc = globalThis.RTCSessionDescription;
  const origCand = globalThis.RTCIceCandidate;

  afterEach(() => {
    (globalThis as unknown as { RTCPeerConnection: unknown }).RTCPeerConnection = origPC;
    (globalThis as unknown as { RTCSessionDescription: unknown }).RTCSessionDescription = origDesc;
    (globalThis as unknown as { RTCIceCandidate: unknown }).RTCIceCandidate = origCand;
  });

  it('buffers remote ICE until setRemoteDescription and fires onOpen when ondatachannel arrives already open', async () => {
    const addedIce: RTCIceCandidateInit[] = [];
    let dcHandler = null as ((e: { channel: Partial<RTCDataChannel> }) => void) | null;
    class FakePC {
      ondatachannel: typeof dcHandler = null;
      async setRemoteDescription(): Promise<void> {
        // Deliver already-open DataChannel during SDP negotiation
        dcHandler = this.ondatachannel;
      }
      async addIceCandidate(c: RTCIceCandidateInit): Promise<void> { addedIce.push(c); }
      async createAnswer(): Promise<RTCSessionDescriptionInit> { return { type: 'answer', sdp: 'v=0' }; }
      async setLocalDescription(): Promise<void> {}
      close(): void {}
    }
    (globalThis as unknown as { RTCPeerConnection: unknown }).RTCPeerConnection = FakePC;
    (globalThis as unknown as { RTCSessionDescription: unknown }).RTCSessionDescription = class { constructor(public init: unknown) { Object.assign(this, init); } };
    (globalThis as unknown as { RTCIceCandidate: unknown }).RTCIceCandidate = class { constructor(public init: unknown) { Object.assign(this, init); } };

    let opened = 0;
    const answers: RTCSessionDescriptionInit[] = [];
    const peer = new RtcPeer('p1', false, false, {
      onSignalSdp: (s) => answers.push(s),
      onSignalIce: () => {},
      onOpen: () => { opened += 1; },
      onBytes: () => {},
      onLane: () => {},
      onClose: () => {},
    }, true);

    // Early ICE arrives BEFORE remote SDP
    await peer.handleRemoteIce({ candidate: 'cand-early-1' });
    await peer.handleRemoteIce({ candidate: 'cand-early-2' });
    expect(addedIce.length).toBe(0);

    await peer.handleRemoteSdp({ type: 'offer', sdp: 'v=0' });
    expect(addedIce.map((c) => c.candidate)).toEqual(['cand-early-1', 'cand-early-2']);
    expect(answers.length).toBe(1);

    // Simulate mobile browser firing ondatachannel with readyState already 'open'
    dcHandler?.({ channel: { label: 'lintel-v2', readyState: 'open' as RTCDataChannelState, close: () => {} } });
    expect(opened).toBe(1);
    peer.close();
  });
});

describe('Noise XX + SAS with early chunk arrival & connectedCount separation', () => {
  it('completes Noise XX + Vaudenay SAS even when initiator bytes arrive before responder starts', async () => {
    let linkA!: LintelLink;
    let linkB!: LintelLink;
    const fakePeer = (initiator: boolean, sendTo: () => LintelLink) => ({
      peerId: initiator ? 'b' : 'a',
      initiator,
      writeBytes: async (data: Uint8Array) => { sendTo().feedBytes(data.slice()); },
    }) as unknown as RtcPeer;

    linkA = new LintelLink(fakePeer(true, () => linkB), generateKeyPair());
    linkB = new LintelLink(fakePeer(false, () => linkA), generateKeyPair());

    let codeA = -1;
    let codeB = -2;
    // Start initiator first so preface + Noise msg1 arrive in linkB's ByteReader BEFORE linkB starts!
    const pA = linkA.handshakeAndSas((c) => { codeA = c; linkA.confirmSas(true); });
    await new Promise((r) => setTimeout(r, 20));
    const pB = linkB.handshakeAndSas((c) => { codeB = c; linkB.confirmSas(true); });

    const [okA, okB] = await Promise.all([pA, pB]);
    expect(okA).toBe(true);
    expect(okB).toBe(true);
    expect(codeA).toBe(codeB);
    expect(codeA).toBeGreaterThanOrEqual(0);
  });

  it('keeps connectedCount strictly 0 on empty room / nearby radar and 1 only after paired match', () => {
    const s = new LintelStore();
    s.roomCode = '482910';
    s.nearby = [
      { id: 'n1', name: 'Phone', kind: 'phone', paired: false, lane: null, connected: false },
      { id: 'n2', name: 'Laptop', kind: 'laptop', paired: false, lane: null, connected: false },
    ];
    expect(s.connectedCount).toBe(0);

    s.peers = [{ id: 'n1', name: 'Phone', kind: 'phone', paired: true, lane: 'lan', connected: true }];
    expect(s.connectedCount).toBe(1);
  });
});
