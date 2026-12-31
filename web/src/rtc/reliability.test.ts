import { describe, expect, it, vi, beforeEach, afterEach } from 'vitest';
import { formatRoomCode, parseRoomInput } from './room-parse';
import { SignalSocket, type SignalEvent } from './signal';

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
  static OPEN = 1;
  static CLOSING = 2;
  static CLOSED = 3;
  static instances: MockWS[] = [];
  readyState = MockWS.OPEN;
  sent: string[] = [];
  onopen: (() => void) | null = null;
  onmessage: ((ev: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;

  constructor(public readonly url: string) {
    MockWS.instances.push(this);
  }
  send(data: string): void { this.sent.push(data); }
  close(): void {
    this.readyState = MockWS.CLOSED;
    this.onclose?.();
  }
  triggerOpen(): void {
    this.readyState = MockWS.OPEN;
    this.onopen?.();
  }
  triggerMessage(obj: unknown): void {
    this.onmessage?.({ data: JSON.stringify(obj) });
  }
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
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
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
    expect(MockWS.instances.length).toBe(1);

    const first = MockWS.instances[0]!;
    first.triggerOpen();
    expect(statuses).toEqual([true]);

    // Simulate silent network drop
    first.close();
    expect(statuses).toEqual([true, false]);

    // Exponential backoff starts at 500ms
    vi.advanceTimersByTime(500);
    expect(MockWS.instances.length).toBe(2);

    const second = MockWS.instances[1]!;
    second.triggerOpen();
    second.triggerMessage({ type: 'room-joined', selfId: 'b', peers: [{ id: 'a', name: 'A', kind: 'phone' }], initiator: false });
    second.triggerMessage({ type: 'sdp', from: 'a', fromName: 'A', fromKind: 'phone', sdp: { type: 'offer', sdp: 'v=0' } });
    second.triggerMessage({ type: 'ice', from: 'a', candidate: { candidate: 'candidate:1' } });

    expect(events.map((e) => e.type)).toEqual(['room-joined', 'sdp', 'ice']);
    sock.close();
  });

  it('detects frozen socket on ensureAlive ping timeout and reconnects', () => {
    const sock = new SignalSocket('wss://signal.ta13.online/ws/radar', () => {});
    sock.connect();
    const first = MockWS.instances[0]!;
    first.triggerOpen();

    // App resumes from background; sends ping with 3s deadline
    sock.ensureAlive();
    expect(first.sent).toContain(JSON.stringify({ type: 'ping' }));

    // No pong arrives -> forces reconnect after 3000ms
    vi.advanceTimersByTime(3000);
    expect(MockWS.instances.length).toBe(2);
    sock.close();
  });
});
