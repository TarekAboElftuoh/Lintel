import { DurableObject } from 'cloudflare:workers';
import type { PeerMeta } from './radar-do';

const MAX_MSG_BYTES = 16_384;
const ROOM_TTL_MS = 600_000; // 10 minutes, refreshed on activity
const MAX_BUFFERED_ICE = 64;
const BUF_KEY = 'pending_offer';
const RESERVED_CLOSE = new Set([1004, 1005, 1006, 1015]);

export interface BufferedOffer {
  from: string;
  fromName: string;
  fromKind: PeerMeta['kind'];
  sdp: unknown;
  ice: unknown[];
}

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

/** Ephemeral 2-peer 6-digit/QR pairing room with 10-min sliding TTL and SDP/ICE replay. */
export class RoomDO extends DurableObject {
  private async touchAlarm(): Promise<void> {
    await this.ctx.storage.setAlarm(Date.now() + ROOM_TTL_MS);
  }

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    const id = (url.searchParams.get('id') ?? crypto.randomUUID()).slice(0, 40);
    const name = sanitizeName(url.searchParams.get('name'));
    const kindParam = url.searchParams.get('kind');
    const kind: PeerMeta['kind'] = kindParam === 'phone' || kindParam === 'laptop' ? kindParam : 'nearby';

    // Replace stale socket for the same peer ID (e.g. returning from WhatsApp).
    for (const stale of this.ctx.getWebSockets(id)) {
      safeClose(stale, 1000, 'Replaced by reconnect');
    }

    const active = this.ctx.getWebSockets().filter((s) => {
      const m = s.deserializeAttachment() as PeerMeta | null;
      return m !== null && m.id !== id;
    });
    if (active.length >= 2) {
      return new Response('Room full', { status: 409 });
    }

    const pair = new WebSocketPair();
    const [client, server] = [pair[0], pair[1]];
    this.ctx.acceptWebSocket(server, [id]);
    const meta: PeerMeta = { id, name, kind };
    server.serializeAttachment(meta);
    await this.touchAlarm();

    const others = active
      .map((s) => s.deserializeAttachment() as PeerMeta | null)
      .filter((m): m is PeerMeta => m !== null);

    const buf = await this.ctx.storage.get<BufferedOffer>(BUF_KEY);
    const hasReplay = Boolean(buf && buf.from !== id && others.some((o) => o.id === buf.from));

    // If the other peer already buffered an offer, replay it and make newcomer the answerer.
    // Otherwise, the second peer to join is deterministically the initiator.
    server.send(
      JSON.stringify({
        type: 'room-joined',
        selfId: id,
        peers: others,
        initiator: !hasReplay && others.length === 1,
      }),
    );

    if (hasReplay && buf) {
      server.send(
        JSON.stringify({
          type: 'sdp',
          from: buf.from,
          fromName: buf.fromName,
          fromKind: buf.fromKind,
          sdp: buf.sdp,
        }),
      );
      for (const candidate of buf.ice) {
        server.send(JSON.stringify({ type: 'ice', from: buf.from, candidate }));
      }
    }

    for (const sock of active) {
      try {
        sock.send(JSON.stringify({ type: 'peer-joined', peer: meta }));
      } catch {
        // Ignore broken sockets.
      }
    }

    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer): Promise<void> {
    if (typeof message !== 'string' || message.length > MAX_MSG_BYTES) {
      safeClose(ws, 1009, 'Payload too large');
      return;
    }
    let parsed: { type?: string; sdp?: { type?: string }; candidate?: unknown; name?: unknown };
    try {
      parsed = JSON.parse(message) as { type?: string; sdp?: { type?: string }; candidate?: unknown; name?: unknown };
    } catch {
      return;
    }
    await this.touchAlarm();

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

    if (parsed.type === 'sdp') {
      if (parsed.sdp?.type === 'offer') {
        const entry: BufferedOffer = {
          from: sender.id,
          fromName: sender.name,
          fromKind: sender.kind,
          sdp: parsed.sdp,
          ice: [],
        };
        await this.ctx.storage.put(BUF_KEY, entry);
      } else if (parsed.sdp?.type === 'answer') {
        await this.ctx.storage.delete(BUF_KEY);
      }
    } else if (parsed.type === 'ice' && parsed.candidate) {
      const buf = await this.ctx.storage.get<BufferedOffer>(BUF_KEY);
      if (buf && buf.from === sender.id && buf.ice.length < MAX_BUFFERED_ICE) {
        buf.ice.push(parsed.candidate);
        await this.ctx.storage.put(BUF_KEY, buf);
      }
    }

    const out = JSON.stringify({
      type: parsed.type,
      from: sender.id,
      fromName: sender.name,
      fromKind: sender.kind,
      sdp: parsed.type === 'sdp' ? parsed.sdp : undefined,
      candidate: parsed.type === 'ice' ? parsed.candidate : undefined,
    });
    for (const sock of this.ctx.getWebSockets()) {
      if (sock !== ws) {
        try {
          sock.send(out);
        } catch {
          // Ignore broken sockets; buffered offer/ICE will replay on reconnect.
        }
      }
    }
  }

  async webSocketClose(ws: WebSocket, code: number, reason: string): Promise<void> {
    const meta = ws.deserializeAttachment() as PeerMeta | null;
    safeClose(ws, code, reason);
    if (!meta) return;
    const stillHere = this.ctx.getWebSockets(meta.id).some((s) => s !== ws);
    if (stillHere) return;
    const buf = await this.ctx.storage.get<BufferedOffer>(BUF_KEY);
    if (buf?.from === meta.id) await this.ctx.storage.delete(BUF_KEY);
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

  async alarm(): Promise<void> {
    await this.ctx.storage.delete(BUF_KEY);
    for (const sock of this.ctx.getWebSockets()) {
      safeClose(sock, 1000, 'Room expired');
    }
  }
}
