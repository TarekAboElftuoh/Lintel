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
  | { type: 'sdp'; from: string; fromName: string; fromKind: RemotePeerMeta['kind']; epoch?: number; sdp: RTCSessionDescriptionInit }
  | { type: 'ice'; from: string; epoch?: number; candidate: RTCIceCandidateInit };

export function defaultSignalBase(): string {
  const envUrl = import.meta.env.VITE_SIGNAL_URL as string | undefined;
  if (envUrl) return envUrl.replace(/\/$/, '');
  if (typeof location !== 'undefined' && (location.hostname === 'localhost' || location.hostname === '127.0.0.1')) {
    return 'ws://127.0.0.1:8787';
  }
  return 'wss://signal.ta13.online';
}

const BASE_STUN: RTCIceServer[] = [
  { urls: 'stun:stun.cloudflare.com:3478' },
  { urls: 'stun:stun.l.google.com:19302' },
  { urls: 'stun:stun1.l.google.com:19302' },
];

export async function fetchIceServers(turnEnabled: boolean): Promise<RTCIceServer[]> {
  if (!turnEnabled) return BASE_STUN;
  try {
    const httpBase = defaultSignalBase().replace(/^ws/, 'http');
    const resp = await fetch(`${httpBase}/api/turn`, { method: 'POST' });
    if (!resp.ok) return BASE_STUN;
    const data = (await resp.json()) as { iceServers?: RTCIceServer[] };
    return Array.isArray(data.iceServers) && data.iceServers.length > 0 ? data.iceServers : BASE_STUN;
  } catch {
    return BASE_STUN;
  }
}

export class SignalSocket {
  private ws: WebSocket | null = null;
  private closed = false;
  private pingTimer = 0;
  private pongTimer = 0;
  private retryTimer = 0;
  private retryMs = 500;
  private readonly getUrl: () => string;

  private readonly onResume = () => {
    if (this.closed) return;
    if (typeof document !== 'undefined' && document.visibilityState === 'hidden') return;
    this.ensureAlive();
  };

  constructor(
    urlOrFn: string | (() => string),
    private readonly onEvent: (ev: SignalEvent) => void,
    private readonly onStatus?: (online: boolean) => void,
    private readonly onOpen?: () => void,
  ) {
    this.getUrl = typeof urlOrFn === 'function' ? urlOrFn : () => urlOrFn;
  }

  connect(): void {
    this.closed = false;
    this.bindLifecycle();
    this.openNow();
  }

  /** Immediately verifies socket liveness on tab resume / network online; reconnects if dead. */
  ensureAlive(): void {
    if (this.closed) return;
    const ws = this.ws;
    if (!ws || ws.readyState === WebSocket.CLOSED || ws.readyState === WebSocket.CLOSING) {
      window.clearTimeout(this.retryTimer);
      this.retryMs = 500;
      this.openNow();
      return;
    }
    if (ws.readyState === WebSocket.OPEN) {
      this.sendPing(3000);
    }
  }

  private openNow(): void {
    if (this.closed) return;
    this.clearTimers();
    try {
      this.ws?.close(1000, 'reconnect');
    } catch {
      // Ignore close errors on stale socket.
    }
    const ws = new WebSocket(this.getUrl());
    this.ws = ws;

    ws.onopen = () => {
      if (this.ws !== ws) return;
      this.retryMs = 500;
      this.onStatus?.(true);
      this.onOpen?.();
      this.pingTimer = window.setInterval(() => this.sendPing(8000), 20_000);
    };

    ws.onmessage = (ev) => {
      if (this.ws !== ws || typeof ev.data !== 'string') return;
      try {
        const msg = JSON.parse(ev.data) as SignalEvent | { type: 'pong' };
        if (msg.type === 'pong') {
          window.clearTimeout(this.pongTimer);
          this.pongTimer = 0;
          return;
        }
        this.onEvent(msg);
      } catch {
        // Ignore malformed signaling messages.
      }
    };

    ws.onclose = () => {
      if (this.ws !== ws) return;
      this.clearTimers();
      this.onStatus?.(false);
      if (!this.closed) {
        const wait = this.retryMs;
        this.retryMs = Math.min(this.retryMs * 2, 5000);
        this.retryTimer = window.setTimeout(() => {
          if (!this.closed) this.openNow();
        }, wait);
      }
    };
  }

  private sendPing(timeoutMs: number): void {
    const ws = this.ws;
    if (!ws || ws.readyState !== WebSocket.OPEN) return;
    try {
      ws.send(JSON.stringify({ type: 'ping' }));
    } catch {
      this.openNow();
      return;
    }
    if (!this.pongTimer) {
      this.pongTimer = window.setTimeout(() => {
        this.pongTimer = 0;
        if (!this.closed && this.ws === ws) {
          this.openNow();
        }
      }, timeoutMs);
    }
  }

  private bindLifecycle(): void {
    if (typeof document !== 'undefined') {
      document.addEventListener('visibilitychange', this.onResume);
    }
    if (typeof window !== 'undefined') {
      window.addEventListener('online', this.onResume);
      window.addEventListener('pageshow', this.onResume);
    }
  }

  private unbindLifecycle(): void {
    if (typeof document !== 'undefined') {
      document.removeEventListener('visibilitychange', this.onResume);
    }
    if (typeof window !== 'undefined') {
      window.removeEventListener('online', this.onResume);
      window.removeEventListener('pageshow', this.onResume);
    }
  }

  private clearTimers(): void {
    window.clearInterval(this.pingTimer);
    window.clearTimeout(this.pongTimer);
    window.clearTimeout(this.retryTimer);
    this.pingTimer = 0;
    this.pongTimer = 0;
    this.retryTimer = 0;
  }

  send(payload: Record<string, unknown>): void {
    if (this.ws?.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify(payload));
    }
  }

  close(): void {
    this.closed = true;
    this.unbindLifecycle();
    this.clearTimers();
    try {
      this.ws?.close(1000, 'done');
    } catch {
      // Ignore.
    }
    this.ws = null;
  }
}
