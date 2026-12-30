import { describe, expect, it } from 'vitest';
import { hashLanGroup, isOriginAllowed, ROOM_RE } from './auth';

describe('lintel-signal worker helpers', () => {
  it('enforces strict origin allowlist while allowing native clients without Origin', () => {
    const allowed = 'https://ta13.online,http://localhost:5173';
    expect(isOriginAllowed('https://ta13.online', allowed)).toBe(true);
    expect(isOriginAllowed('http://localhost:5173', allowed)).toBe(true);
    expect(isOriginAllowed(null, allowed)).toBe(true);
    expect(isOriginAllowed('https://evil.example', allowed)).toBe(false);
    expect(isOriginAllowed('https://ta13.online.evil.com', allowed)).toBe(false);
  });

  it('matches only exact 6-digit room paths', () => {
    expect(ROOM_RE.exec('/ws/room/123456')?.[1]).toBe('123456');
    expect(ROOM_RE.exec('/ws/room/12345')).toBeNull();
    expect(ROOM_RE.exec('/ws/room/abcdef')).toBeNull();
  });

  it('hashes same-LAN IP deterministically within an hour and rotates hourly without exposing IP', async () => {
    const t0 = 1_700_000_000_000;
    const a = await hashLanGroup('203.0.113.5', 'secret-1', t0);
    const b = await hashLanGroup('203.0.113.5', 'secret-1', t0 + 10_000);
    const c = await hashLanGroup('203.0.113.6', 'secret-1', t0);
    const nextHour = await hashLanGroup('203.0.113.5', 'secret-1', t0 + 3_600_000);

    expect(a).toBe(b);
    expect(a).not.toBe(c);
    expect(a).not.toBe(nextHour);
    expect(a).not.toContain('203');
    expect(a.length).toBe(24);
  });
});
