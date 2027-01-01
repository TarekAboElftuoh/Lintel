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

/** Normalize IPv6 to its /64 network prefix so devices on the same Wi-Fi share a Radar shard. */
export function normalizeLanIp(raw: string): string {
  const ip = raw.trim().toLowerCase();
  if (ip.startsWith('::ffff:')) return ip.slice(7);
  if (!ip.includes(':')) return ip;
  const zoneIdx = ip.indexOf('%');
  const clean = zoneIdx >= 0 ? ip.slice(0, zoneIdx) : ip;
  const [head, tail] = clean.split('::');
  const left = head ? head.split(':').filter(Boolean) : [];
  const right = tail ? tail.split(':').filter(Boolean) : [];
  const missing = tail !== undefined ? Math.max(0, 8 - left.length - right.length) : 0;
  const groups = [...left, ...Array<string>(missing).fill('0'), ...right]
    .slice(0, 4)
    .map((g) => g.padStart(4, '0'));
  while (groups.length < 4) groups.push('0000');
  return `${groups.join(':')}::/64`;
}

/** Ephemeral hourly HMAC of client IP so same-LAN peers group without storing raw IPs. */
export async function hashLanGroup(ip: string, secret: string, nowMs = Date.now()): Promise<string> {
  // With a salt that everybody can read, the group of an address could be guessed.
  if (!secret) throw new Error('RADAR_SECRET is missing');
  const hourBucket = Math.floor(nowMs / 3_600_000);
  const enc = new TextEncoder();
  const key = await crypto.subtle.importKey(
    'raw',
    enc.encode(secret),
    { name: 'HMAC', hash: 'SHA-256' },
    false,
    ['sign'],
  );
  const norm = normalizeLanIp(ip);
  const sig = await crypto.subtle.sign('HMAC', key, enc.encode(`${hourBucket}:${norm}`));
  return Array.from(new Uint8Array(sig).slice(0, 12))
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('');
}
