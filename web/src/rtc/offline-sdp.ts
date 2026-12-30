/** Compact local-host-only WebRTC SDP codec for 0-KB offline hotspot QR / copy-paste pairing. */

const OFFER_PREFIX = 'L1O:';
const ANSWER_PREFIX = 'L1A:';

interface CompactSdp {
  u: string; // ice-ufrag
  p: string; // ice-pwd
  f: string; // sha-256 fingerprint hex (no colons)
  s: 'a' | 'p' | 'c'; // setup: actpass | passive | active
  c: string[]; // host candidates: [ip, port, proto]
}

function toBase64Url(str: string): string {
  const bytes = new TextEncoder().encode(str);
  let bin = '';
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

function fromBase64Url(b64: string): string {
  const norm = b64.replace(/-/g, '+').replace(/_/g, '/');
  const pad = norm.length % 4 === 0 ? '' : '='.repeat(4 - (norm.length % 4));
  const bin = atob(norm + pad);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return new TextDecoder().decode(bytes);
}

/** Extracts minimal host-only DataChannel SDP fields and encodes into a compact QR-safe token. */
export function encodeOfflineSdp(desc: RTCSessionDescriptionInit): string {
  const sdp = desc.sdp ?? '';
  const type = desc.type === 'answer' ? 'answer' : 'offer';
  let u = '';
  let p = '';
  let f = '';
  let s: CompactSdp['s'] = type === 'offer' ? 'a' : 'p';
  const cands: string[] = [];
  const seen = new Set<string>();

  for (const raw of sdp.split(/\r?\n/)) {
    const line = raw.trim();
    if (line.startsWith('a=ice-ufrag:')) u = line.slice(12);
    else if (line.startsWith('a=ice-pwd:')) p = line.slice(10);
    else if (line.startsWith('a=fingerprint:sha-256 ')) f = line.slice(22).replace(/:/g, '').toUpperCase();
    else if (line.startsWith('a=setup:')) {
      const v = line.slice(8);
      s = v === 'active' ? 'c' : v === 'passive' ? 'p' : 'a';
    } else if (line.startsWith('a=candidate:')) {
      const parts = line.slice(12).split(' ');
      const proto = parts[2]?.toLowerCase();
      const ip = parts[4];
      const port = parts[5];
      const typIdx = parts.indexOf('typ');
      const typ = typIdx >= 0 ? parts[typIdx + 1] : '';
      if (typ === 'host' && proto === 'udp' && ip && port) {
        const key = `${ip}|${port}`;
        if (!seen.has(key) && cands.length < 4) {
          seen.add(key);
          cands.push(key);
        }
      }
    }
  }

  if (!u || !p || !f) throw new Error('Incomplete WebRTC SDP');
  const payload: CompactSdp = { u, p, f, s, c: cands };
  return (type === 'offer' ? OFFER_PREFIX : ANSWER_PREFIX) + toBase64Url(JSON.stringify(payload));
}

export function isOfflineSdpToken(raw: string): 'offer' | 'answer' | null {
  const s = raw.trim();
  if (s.startsWith(OFFER_PREFIX)) return 'offer';
  if (s.startsWith(ANSWER_PREFIX)) return 'answer';
  return null;
}

/** Reconstructs a valid WebRTC DataChannel SDP from a compact L1O:/L1A: token. */
export function decodeOfflineSdp(raw: string): RTCSessionDescriptionInit {
  const trimmed = raw.trim();
  const kind = isOfflineSdpToken(trimmed);
  if (!kind) throw new Error('Invalid offline Lintel code');
  const body = trimmed.slice(4);
  const parsed = JSON.parse(fromBase64Url(body)) as Partial<CompactSdp>;
  if (!parsed.u || !parsed.p || !parsed.f || !Array.isArray(parsed.c)) {
    throw new Error('Corrupted offline Lintel code');
  }
  const fp = parsed.f.match(/.{1,2}/g)?.join(':') ?? '';
  const setup = parsed.s === 'c' ? 'active' : parsed.s === 'p' ? 'passive' : 'actpass';
  const lines = [
    'v=0',
    'o=- 4611731400430051336 2 IN IP4 127.0.0.1',
    's=-',
    't=0 0',
    'a=group:BUNDLE 0',
    'a=msid-semantic: WMS',
    'm=application 9 UDP/DTLS/SCTP webrtc-datachannel',
    'c=IN IP4 0.0.0.0',
    `a=ice-ufrag:${parsed.u}`,
    `a=ice-pwd:${parsed.p}`,
    'a=ice-options:trickle',
    `a=fingerprint:sha-256 ${fp}`,
    `a=setup:${setup}`,
    'a=mid:0',
    'a=sctp-port:5000',
    'a=max-message-size:262144',
  ];
  parsed.c.forEach((entry, idx) => {
    const [ip, port] = entry.split('|');
    if (ip && port) {
      lines.push(`a=candidate:${idx + 1} 1 udp ${2122260223 - idx} ${ip} ${port} typ host`);
    }
  });
  lines.push('a=end-of-candidates', '');
  return { type: kind, sdp: lines.join('\r\n') };
}
