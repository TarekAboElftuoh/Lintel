import { corsHeaders, hashLanGroup, isOriginAllowed, normalizeLanIp, ROOM_RE } from './auth';
import { RadarDO } from './radar-do';
import { handleDirectDownload, handleLatestRelease } from './release';
import { RoomDO } from './room-do';
import { mintTurnCredentials } from './turn';

export { RadarDO, RoomDO };

export interface Env {
  RADAR: DurableObjectNamespace<RadarDO>;
  ROOMS: DurableObjectNamespace<RoomDO>;
  /** Room joins of one address: a six-digit code must not be found by trying. */
  JOINS: RateLimit;
  ALLOWED_ORIGINS?: string;
  RADAR_SECRET?: string;
  TURN_KEY_ID?: string;
  TURN_API_TOKEN?: string;
}

export default {
  async fetch(request: Request, env: Env, ctx: ExecutionContext): Promise<Response> {
    const origin = request.headers.get('Origin');
    if (!isOriginAllowed(origin, env.ALLOWED_ORIGINS)) {
      return new Response('Forbidden origin', { status: 403 });
    }
    if (request.method === 'OPTIONS') {
      return new Response(null, { status: 204, headers: corsHeaders(origin) });
    }

    const url = new URL(request.url);
    if (url.pathname === '/health') {
      return Response.json({ ok: true, service: 'lintel-signal' }, { headers: corsHeaders(origin) });
    }

    if (url.pathname === '/api/latest-release' && request.method === 'GET') {
      return handleLatestRelease(corsHeaders(origin), ctx);
    }

    if (
      (url.pathname === '/api/download/windows' || url.pathname === '/api/download/android') &&
      (request.method === 'GET' || request.method === 'HEAD')
    ) {
      const platform = url.pathname.endsWith('/windows') ? 'windows' : 'android';
      return handleDirectDownload(platform, corsHeaders(origin), ctx);
    }

    if (url.pathname === '/api/turn' && request.method === 'POST') {
      return mintTurnCredentials(env, corsHeaders(origin));
    }

    if (request.headers.get('Upgrade')?.toLowerCase() !== 'websocket') {
      return new Response('Expected WebSocket upgrade', { status: 426, headers: corsHeaders(origin) });
    }

    const ip = request.headers.get('CF-Connecting-IP') ?? '127.0.0.1';
    if (url.pathname === '/ws/radar') {
      if (!env.RADAR_SECRET) return new Response('Not configured', { status: 503, headers: corsHeaders(origin) });
      const groupKey = await hashLanGroup(ip, env.RADAR_SECRET);
      const stub = env.RADAR.get(env.RADAR.idFromName(groupKey));
      return stub.fetch(request);
    }

    const roomMatch = ROOM_RE.exec(url.pathname);
    if (roomMatch) {
      const { success } = await env.JOINS.limit({ key: normalizeLanIp(ip) });
      if (!success) return new Response('Too many tries', { status: 429, headers: corsHeaders(origin) });
      const code = roomMatch[1]!;
      const stub = env.ROOMS.get(env.ROOMS.idFromName(code));
      return stub.fetch(request);
    }

    return new Response('Not found', { status: 404, headers: corsHeaders(origin) });
  },
};
