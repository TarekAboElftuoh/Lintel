import { DurableObject } from 'cloudflare:workers';
import type { PeerMeta } from './radar-do';

const MAX_MSG_BYTES = 16_384;
const ROOM_TTL_MS = 120_000;
const RESERVED_CLOSE = new Set([1004, 1005, 1006, 1015]);

function safeClose(ws: WebSocket, code = 1000, reason = ''): void {
  if (code >= 1000 && code < 5000 && !RESERVED_CLOSE.has(code)) {
    ws.close(code, reason);
  } else {
    ws.close();
  }
}

function sanitizeName(raw: string | null): string {
  return (raw ?? 'Device').replace(/[\u0000-\u001f\u202a-\u202e\u2066-\u2069]/g, '').slice(0, 48) || 'Device';
}

/** Ephemeral 2-peer 6-digit/QR pairing room with 120s alarm TTL. */
export class RoomDO extends DurableObject {
  async fetch(request: Request): Promise<Response> {
    const active = this.ctx.getWebSockets();
    if (active.length >= 2) {
      return new Response('Room full', { status: 409 });
    }
    const url = new URL(request.url);
    const id = (url.searchParams.get('id') ?? crypto.randomUUID()).slice(0, 40);
    const name = sanitizeName(url.searchParams.get('name'));
    const kindParam = url.searchParams.get('kind');
    const kind: PeerMeta['kind'] = kindParam === 'phone' || kindParam === 'laptop' ? kindParam : 'nearby';

    const pair = new WebSocketPair();
    const [client, server] = [pair[0], pair[1]];
    this.ctx.acceptWebSocket(server, [id]);
    const meta: PeerMeta = { id, name, kind };
    server.serializeAttachment(meta);

    // Schedule 120s room expiry cleanup alarm.
    await this.ctx.storage.setAlarm(Date.now() + ROOM_TTL_MS);

    const others = active
      .map((s) => s.deserializeAttachment() as PeerMeta | null)
      .filter((m): m is PeerMeta => m !== null);

    server.send(JSON.stringify({ type: 'room-joined', selfId: id, peers: others, initiator: others.length === 1 }));
    for (const sock of active) {
      sock.send(JSON.stringify({ type: 'peer-joined', peer: meta }));
    }

    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer): Promise<void> {
    if (typeof message !== 'string' || message.length > MAX_MSG_BYTES) {
      safeClose(ws, 1009, 'Payload too large');
      return;
    }
    let parsed: { type?: string; sdp?: unknown; candidate?: unknown; name?: unknown };
    try {
      parsed = JSON.parse(message) as { type?: string; sdp?: unknown; candidate?: unknown; name?: unknown };
    } catch {
      return;
    }
    if (parsed.type === 'ping') {
      ws.send(JSON.stringify({ type: 'pong' }));
      return;
    }
    const sender = ws.deserializeAttachment() as PeerMeta | null;
    if (!sender) return;
    if (parsed.type === 'rename' && typeof parsed.name === 'string') {
      const updated: PeerMeta = { ...sender, name: sanitizeName(parsed.name) };
      ws.serializeAttachment(updated);
      const notice = JSON.stringify({ type: 'peer-updated', peer: updated });
      for (const sock of this.ctx.getWebSockets()) {
        if (sock !== ws) sock.send(notice);
      }
      return;
    }
    if (parsed.type !== 'sdp' && parsed.type !== 'ice') return;

    const out = JSON.stringify({
      type: parsed.type,
      from: sender.id,
      fromName: sender.name,
      fromKind: sender.kind,
      sdp: parsed.type === 'sdp' ? parsed.sdp : undefined,
      candidate: parsed.type === 'ice' ? parsed.candidate : undefined,
    });
    for (const sock of this.ctx.getWebSockets()) {
      if (sock !== ws) sock.send(out);
    }
  }

  async webSocketClose(ws: WebSocket, code: number, reason: string): Promise<void> {
    safeClose(ws, code, reason);
  }

  async alarm(): Promise<void> {
    for (const sock of this.ctx.getWebSockets()) {
      safeClose(sock, 1000, 'Room expired');
    }
  }
}
