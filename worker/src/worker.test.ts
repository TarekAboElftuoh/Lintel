import { describe, expect, it } from 'vitest';
import { hashLanGroup, isOriginAllowed, normalizeLanIp, ROOM_RE } from './auth';
import { FALLBACK_URL, parseExpandedAssetsHtml, parseLatestRelease, REPO_URL, resolveDirectDownloadTarget } from './release';
import { dedupeOtherRoomSockets, pickRoomInitiator } from './room-logic';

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

  it('never groups addresses without a secret', async () => {
    await expect(hashLanGroup('203.0.113.5', '')).rejects.toThrow();
  });

  it('normalizes IPv6 /128 addresses to /64 prefix so same-Wi-Fi IPv6 peers share a Radar shard', async () => {
    const t0 = 1_700_000_000_000;
    expect(normalizeLanIp('2001:db8:abcd:12::1001')).toBe('2001:0db8:abcd:0012::/64');
    expect(normalizeLanIp('2001:0db8:abcd:0012:9999:aaaa:bbbb:cccc')).toBe('2001:0db8:abcd:0012::/64');
    expect(normalizeLanIp('::ffff:203.0.113.5')).toBe('203.0.113.5');

    const devA = await hashLanGroup('2001:db8:abcd:12::1001', 'secret-1', t0);
    const devB = await hashLanGroup('2001:db8:abcd:12:4444:5555:6666:7777', 'secret-1', t0);
    const otherWifi = await hashLanGroup('2001:db8:abcd:13::1001', 'secret-1', t0);
    expect(devA).toBe(devB);
    expect(devA).not.toBe(otherWifi);
  });

  it('picks deterministic room initiator with zero glare and respects replayed offers', () => {
    const pc = { id: 'client-aaa', name: 'PC', kind: 'laptop' as const };
    const mobile = { id: 'client-zzz', name: 'Phone', kind: 'phone' as const };

    expect(pickRoomInitiator(pc.id, [], false)).toBe(false);
    expect(pickRoomInitiator(pc.id, [mobile], false)).toBe(true);
    expect(pickRoomInitiator(mobile.id, [pc], false)).toBe(false);
    // If an offer is already buffered for replay, newcomer is always answerer
    expect(pickRoomInitiator(pc.id, [mobile], true)).toBe(false);
  });

  it('deduplicates same-clientId room sockets on reconnect so peer count never becomes 2', () => {
    const closed: string[] = [];
    const entries = [
      { socket: 'ws-pc-1', meta: { id: 'pc-1', name: 'PC', kind: 'laptop' as const } },
      { socket: 'ws-mob-old', meta: { id: 'mob-1', name: 'Phone', kind: 'phone' as const } },
      { socket: 'ws-mob-new', meta: { id: 'mob-1', name: 'Phone', kind: 'phone' as const } },
    ];
    // When mob-1 reconnects, excludeId = 'mob-1' -> only pc-1 remains (count 1, never 2)
    const fromMobView = dedupeOtherRoomSockets(entries, 'mob-1', (s) => closed.push(s));
    expect(fromMobView.peers.map((p) => p.id)).toEqual(['pc-1']);

    // When pc-1 inspects others, duplicate mob-1 sockets collapse to 1 and older socket is closed
    const fromPcView = dedupeOtherRoomSockets(entries, 'pc-1', (s) => closed.push(s));
    expect(fromPcView.peers.map((p) => p.id)).toEqual(['mob-1']);
    expect(fromPcView.sockets).toEqual(['ws-mob-new']);
    expect(closed).toEqual(['ws-mob-old']);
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
        { name: 'Lintel-2.1.0-arm64-full.apk', browser_download_url: 'https://github.com/a/Lintel-full.apk', size: 11_500_000 },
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
    expect(parsed.repoUrl).toBe(REPO_URL);
    expect(parsed.fallbackUrl).toBe('https://github.com/TarekAboElftuoh/Lintel/releases/tag/v2.1.0');
    expect(resolveDirectDownloadTarget(parsed, 'windows')).toBe('https://github.com/a/Lintel.exe');
    expect(resolveDirectDownloadTarget(parsed, 'android')).toBe('https://github.com/a/Lintel.apk');
  });

  it('falls back safely on invalid or empty release payloads and direct download targets', () => {
    const parsed = parseLatestRelease(null);
    expect(parsed.tag).toBeNull();
    expect(parsed.windows).toBeNull();
    expect(parsed.android).toBeNull();
    expect(parsed.repoUrl).toBe(REPO_URL);
    expect(parsed.fallbackUrl).toBe(FALLBACK_URL);
    expect(parsed.stale).toBe(true);
    expect(resolveDirectDownloadTarget(parsed, 'windows')).toBe(FALLBACK_URL);
    expect(resolveDirectDownloadTarget(parsed, 'android')).toBe(FALLBACK_URL);
  });

  it('parses expanded_assets HTML fallback cleanly when api.github.com is rate-limited', () => {
    const html = `
      <a href="/TarekAboElftuoh/Lintel/releases/download/v2.1.0/Lintel-v2.1.0-windows-x64.exe">win</a>
      <a href="/TarekAboElftuoh/Lintel/releases/download/v2.1.0/Lintel-v2.1.0-android-arm64-full.apk">full</a>
      <a href="/TarekAboElftuoh/Lintel/releases/download/v2.1.0/Lintel-v2.1.0-android-arm64.apk">apk</a>
    `;
    const parsed = parseExpandedAssetsHtml('v2.1.0', html);
    expect(parsed.tag).toBe('v2.1.0');
    expect(parsed.windows?.url).toBe('https://github.com/TarekAboElftuoh/Lintel/releases/download/v2.1.0/Lintel-v2.1.0-windows-x64.exe');
    expect(parsed.android?.url).toBe('https://github.com/TarekAboElftuoh/Lintel/releases/download/v2.1.0/Lintel-v2.1.0-android-arm64.apk');
    expect(resolveDirectDownloadTarget(parsed, 'windows')).toMatch(/\.exe$/);
    expect(resolveDirectDownloadTarget(parsed, 'android')).toMatch(/\.apk$/);
  });
});
