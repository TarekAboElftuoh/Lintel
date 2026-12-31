import type { Env } from './index';

const TURN_TTL_SEC = 300;
const PUBLIC_STUN = [
  { urls: 'stun:stun.cloudflare.com:3478' },
  { urls: 'stun:stun.l.google.com:19302' },
  { urls: 'stun:stun1.l.google.com:19302' },
];

/** Mints short-lived Cloudflare Realtime TURN credentials only when configured. */
export async function mintTurnCredentials(env: Env, cors: HeadersInit): Promise<Response> {
  if (!env.TURN_KEY_ID || !env.TURN_API_TOKEN) {
    return Response.json({ iceServers: PUBLIC_STUN, turnEnabled: false }, { status: 200, headers: cors });
  }

  const endpoint = `https://rtc.live.cloudflare.com/v1/turn/keys/${encodeURIComponent(env.TURN_KEY_ID)}/credentials/generate-ice-servers`;
  const resp = await fetch(endpoint, {
    method: 'POST',
    headers: {
      Authorization: `Bearer ${env.TURN_API_TOKEN}`,
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({ ttl: TURN_TTL_SEC }),
  });

  if (!resp.ok) {
    return Response.json({ iceServers: PUBLIC_STUN, turnEnabled: false }, { status: 502, headers: cors });
  }

  const body = (await resp.json()) as { iceServers?: unknown };
  return Response.json(
    { iceServers: body.iceServers ?? PUBLIC_STUN, turnEnabled: true },
    { status: 200, headers: { ...cors, 'Cache-Control': 'no-store' } },
  );
}
