/** Signaling WebSocket client for Cloudflare Worker (RadarDO + RoomDO + optional TURN). */
export interface RemotePeerMeta {
  id: string;
  name: string;
  kind: 'phone' | 'laptop' | 'nearby';
}

export type SignalEvent =
  | { type: 'roster'; selfId: string; peers: RemotePeerMeta[] }
  | { type: 'room-joined'; selfId: string; peers: RemotePeerMeta[]; initiator: boolean }
  | { type: 'peer-joined'; peer: RemotePeerMeta }
  | { type: 'peer-updated'; peer: RemotePeerMeta }
  | { type: 'peer-left'; id: string }
  | { type: 'sdp'; from: string; fromName: string; fromKind: RemotePeerMeta['kind']; sdp: RTCSessionDescriptionInit }
  | { type: 'ice'; from: string; candidate: RTCIceCandidateInit };

export function defaultSignalBase(): string {
  const envUrl = import.meta.env.VITE_SIGNAL_URL as string | undefined;
  if (envUrl) return envUrl.replace(/\/$/, '');
  if (typeof location !== 'undefined' && (location.hostname === 'localhost' || location.hostname === '127.0.0.1')) {
    return 'ws://127.0.0.1:8787';
  }
  return 'wss://signal.ta13.online';
}

export async function fetchIceServers(turnEnabled: boolean): Promise<RTCIceServer[]> {
  const base: RTCIceServer[] = [{ urls: 'stun:stun.cloudflare.com:3478' }];
  if (!turnEnabled) return base;
  try {
    const httpBase = defaultSignalBase().replace(/^ws/, 'http');
    const resp = await fetch(`${httpBase}/api/turn`, { method: 'POST' });
    if (!resp.ok) return base;
    const data = (await resp.json()) as { iceServers?: RTCIceServer[] };
    return Array.isArray(data.iceServers) && data.iceServers.length > 0 ? data.iceServers : base;
  } catch {
    return base;
  }
}

export class SignalSocket {
  private ws: WebSocket | null = null;
  private closed = false;
  private pingTimer = 0;

  constructor(
    private readonly url: string,
    private readonly onEvent: (ev: SignalEvent) => void,
    private readonly onStatus?: (online: boolean) => void,
  ) {}

  connect(): void {
    this.closed = false;
    const ws = new WebSocket(this.url);
    this.ws = ws;
    ws.onopen = () => {
      this.onStatus?.(true);
      this.pingTimer = window.setInterval(() => {
        if (ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify({ type: 'ping' }));
      }, 25_000);
    };
    ws.onmessage = (ev) => {
      if (typeof ev.data !== 'string') return;
      try {
        const msg = JSON.parse(ev.data) as SignalEvent | { type: 'pong' };
        if (msg.type !== 'pong') this.onEvent(msg);
      } catch {
        // Ignore malformed signaling messages.
      }
    };
    ws.onclose = () => {
      window.clearInterval(this.pingTimer);
      this.onStatus?.(false);
      if (!this.closed) {
        window.setTimeout(() => {
          if (!this.closed) this.connect();
        }, 3000);
      }
    };
  }

  send(payload: Record<string, unknown>): void {
    if (this.ws?.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify(payload));
    }
  }

  close(): void {
    this.closed = true;
    window.clearInterval(this.pingTimer);
    this.ws?.close(1000, 'done');
    this.ws = null;
  }
}
