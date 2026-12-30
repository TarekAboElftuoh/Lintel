import { describe, expect, it } from 'vitest';
import { decodeOfflineSdp, encodeOfflineSdp, isOfflineSdpToken } from './offline-sdp';

const SAMPLE_SDP = [
  'v=0',
  'o=- 12345 2 IN IP4 127.0.0.1',
  's=-',
  't=0 0',
  'a=group:BUNDLE 0',
  'm=application 9 UDP/DTLS/SCTP webrtc-datachannel',
  'c=IN IP4 0.0.0.0',
  'a=ice-ufrag:abCD',
  'a=ice-pwd:supersecretpassword12345',
  'a=fingerprint:sha-256 AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99',
  'a=setup:actpass',
  'a=mid:0',
  'a=sctp-port:5000',
  'a=candidate:1 1 udp 2122260223 192.168.43.10 51234 typ host',
  'a=candidate:2 1 udp 1686052607 203.0.113.5 51234 typ srflx raddr 192.168.43.10 rport 51234',
  '',
].join('\r\n');

describe('offline-sdp codec', () => {
  it('encodes host-only candidates into a compact QR-safe offer token and decodes cleanly', () => {
    const token = encodeOfflineSdp({ type: 'offer', sdp: SAMPLE_SDP });
    expect(token.startsWith('L1O:')).toBe(true);
    expect(token.length).toBeLessThan(260);
    expect(isOfflineSdpToken(token)).toBe('offer');

    const decoded = decodeOfflineSdp(token);
    expect(decoded.type).toBe('offer');
    expect(decoded.sdp).toContain('a=ice-ufrag:abCD');
    expect(decoded.sdp).toContain('a=ice-pwd:supersecretpassword12345');
    expect(decoded.sdp).toContain('192.168.43.10 51234 typ host');
    expect(decoded.sdp).not.toContain('srflx');
    expect(decoded.sdp).not.toContain('203.0.113.5');
  });

  it('round-trips answer tokens and rejects garbage', () => {
    const token = encodeOfflineSdp({ type: 'answer', sdp: SAMPLE_SDP.replace('actpass', 'active') });
    expect(isOfflineSdpToken(token)).toBe('answer');
    const decoded = decodeOfflineSdp(token);
    expect(decoded.type).toBe('answer');
    expect(decoded.sdp).toContain('a=setup:active');
    expect(isOfflineSdpToken('not-a-token')).toBeNull();
    expect(() => decodeOfflineSdp('bad')).toThrow();
  });
});
