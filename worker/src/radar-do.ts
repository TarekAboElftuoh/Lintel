import { DurableObject } from 'cloudflare:workers';

const MAX_MSG_BYTES = 16_384;
const MAX_PEERS = 32;
const RESERVED_CLOSE = new Set([1004, 1005, 1006, 1015]);

export interface PeerMeta {
  id: string;
  name: string;
  kind: 'phone' | 'laptop' | 'nearby';
}

type SignalMessage =
  | { type: 'sdp'; to: string; sdp: unknown }
  | { type: 'ice'; to: string; candidate: unknown }
  | { type: 'rename'; name: unknown }
  | { type: 'ping' };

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

/** Same-LAN presence radar using Cloudflare WebSocket Hibernation API. */
export class RadarDO extends DurableObject {
  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    const id = (url.searchParams.get('id') ?? crypto.randomUUID()).slice(0, 40);
    const name = sanitizeName(url.searchParams.get('name'));
    const kindParam = url.searchParams.get('kind');
    const kind: PeerMeta['kind'] = kindParam === 'phone' || kindParam === 'laptop' ? kindParam : 'nearby';

    // Replace any stale socket from the same peer ID (e.g. mobile background resume).
    for (const stale of this.ctx.getWebSockets(id)) {
      safeClose(stale, 1000, 'Replaced by reconnect');
    }

    const active = this.ctx.getWebSockets().filter((s) => {
      const m = s.deserializeAttachment() as PeerMeta | null;
      return m !== null && m.id !== id;
    });
    if (active.length >= MAX_PEERS) {
      return new Response('LAN radar full', { status: 429 });
    }

    const pair = new WebSocketPair();
    const [client, server] = [pair[0], pair[1]];
    this.ctx.acceptWebSocket(server, [id]);
    const meta: PeerMeta = { id, name, kind };
    server.serializeAttachment(meta);

    // Notify existing LAN peers of arrival and send current roster to newcomer.
    const existing: PeerMeta[] = [];
    const seen = new Set<string>();
    for (const sock of active) {
      const other = sock.deserializeAttachment() as PeerMeta | null;
      if (!other || seen.has(other.id)) continue;
      seen.add(other.id);
      existing.push(other);
      try {
        sock.send(JSON.stringify({ type: 'peer-joined', peer: meta }));
      } catch {
        // Ignore broken sockets; close handler cleans up.
      }
    }
    server.send(JSON.stringify({ type: 'roster', selfId: id, peers: existing }));

    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer): Promise<void> {
    if (typeof message !== 'string' || message.length > MAX_MSG_BYTES) {
      safeClose(ws, 1009, 'Payload too large');
      return;
    }
    let parsed: SignalMessage;
    try {
      parsed = JSON.parse(message) as SignalMessage;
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
        if (sock !== ws) {
          try {
            sock.send(notice);
          } catch {
            // Ignore broken sockets.
          }
        }
      }
      return;
    }

    if ((parsed.type === 'sdp' || parsed.type === 'ice') && typeof parsed.to === 'string') {
      const targets = this.ctx.getWebSockets(parsed.to);
      const out = JSON.stringify({
        type: parsed.type,
        from: sender.id,
        fromName: sender.name,
        fromKind: sender.kind,
        sdp: parsed.type === 'sdp' ? parsed.sdp : undefined,
        candidate: parsed.type === 'ice' ? parsed.candidate : undefined,
      });
      for (const target of targets) {
        if (target !== ws) target.send(out);
      }
    }
  }

  async webSocketClose(ws: WebSocket, code: number, reason: string): Promise<void> {
    const meta = ws.deserializeAttachment() as PeerMeta | null;
    safeClose(ws, code, reason);
    if (!meta) return;
    // Do not broadcast peer-left if a newer socket for the same peer ID replaced this one.
    const stillHere = this.ctx.getWebSockets(meta.id).some((s) => s !== ws);
    if (stillHere) return;
    const notice = JSON.stringify({ type: 'peer-left', id: meta.id });
    for (const sock of this.ctx.getWebSockets()) {
      if (sock !== ws) {
        try {
          sock.send(notice);
        } catch {
          // Ignore broken sockets.
        }
      }
    }
  }

  async webSocketError(ws: WebSocket): Promise<void> {
    await this.webSocketClose(ws, 1006, 'Socket error');
  }
}
