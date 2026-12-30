import { describe, expect, it } from 'vitest';
import { hashLanGroup, isOriginAllowed, ROOM_RE } from './auth';
import { FALLBACK_URL, parseLatestRelease } from './release';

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

  it('parses latest GitHub release for .exe and .apk while ignoring signatures and hashes', () => {
    const parsed = parseLatestRelease({
      tag_name: 'v2.1.0',
      published_at: '2026-12-30T00:00:00Z',
      html_url: 'https://github.com/TarekAboElftuoh/Lintel/releases/tag/v2.1.0',
      assets: [
        { name: 'Lintel-2.1.0.exe.sha256', browser_download_url: 'https://github.com/a/b.sha256', size: 64 },
        { name: 'Lintel-2.1.0-x64.exe', browser_download_url: 'https://github.com/a/Lintel.exe', size: 5_200_000 },
        { name: 'Lintel-2.1.0.apk.idsig', browser_download_url: 'https://github.com/a/b.idsig', size: 120 },
        { name: 'Lintel-2.1.0-arm64.apk', browser_download_url: 'https://github.com/a/Lintel.apk', size: 11_400_000 },
      ],
    });

    expect(parsed.tag).toBe('v2.1.0');
    expect(parsed.windows).toEqual({
      name: 'Lintel-2.1.0-x64.exe',
      url: 'https://github.com/a/Lintel.exe',
      size: 5_200_000,
    });
    expect(parsed.android).toEqual({
      name: 'Lintel-2.1.0-arm64.apk',
      url: 'https://github.com/a/Lintel.apk',
      size: 11_400_000,
    });
    expect(parsed.fallbackUrl).toBe('https://github.com/TarekAboElftuoh/Lintel/releases/tag/v2.1.0');
  });

  it('falls back safely on invalid or empty release payloads', () => {
    const parsed = parseLatestRelease(null);
    expect(parsed.tag).toBeNull();
    expect(parsed.windows).toBeNull();
    expect(parsed.android).toBeNull();
    expect(parsed.fallbackUrl).toBe(FALLBACK_URL);
    expect(parsed.stale).toBe(true);
  });
});
