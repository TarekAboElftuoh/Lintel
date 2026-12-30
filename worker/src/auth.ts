/** Pure security & LAN-grouping helpers (no cloudflare:workers runtime import). */

export const ROOM_RE = /^\/ws\/room\/(\d{6})$/;

export function isOriginAllowed(origin: string | null, allowedRaw?: string): boolean {
  if (!origin) return true; // Non-browser native clients (str0m) send no Origin.
  const allowed = (allowedRaw ?? 'https://ta13.online')
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean);
  return allowed.includes(origin);
}

export function corsHeaders(origin: string | null): HeadersInit {
  return {
    'Access-Control-Allow-Origin': origin ?? 'https://ta13.online',
    'Access-Control-Allow-Methods': 'GET, POST, OPTIONS',
    'Access-Control-Allow-Headers': 'Content-Type',
    Vary: 'Origin',
  };
}

/** Ephemeral hourly HMAC of client IP so same-LAN peers group without storing raw IPs. */
export async function hashLanGroup(ip: string, secret: string, nowMs = Date.now()): Promise<string> {
  const hourBucket = Math.floor(nowMs / 3_600_000);
  const enc = new TextEncoder();
  const key = await crypto.subtle.importKey(
    'raw',
    enc.encode(secret || 'lintel-ephemeral-salt'),
    { name: 'HMAC', hash: 'SHA-256' },
    false,
    ['sign'],
  );
  const sig = await crypto.subtle.sign('HMAC', key, enc.encode(`${hourBucket}:${ip}`));
  return Array.from(new Uint8Array(sig).slice(0, 12))
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('');
}
