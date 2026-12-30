import { describe, expect, it } from 'vitest';
import { ellipsizeMiddle, formatBytes, formatSas, formatSpeed, ltr, own } from './bidi';
import { fill, tr } from './strings';

describe('BiDi and i18n parity', () => {
  it('wraps numbers/units with LRI/PDI and names with FSI/PDI', () => {
    expect(formatBytes(1_500_000_000)).toBe('\u20661.5 GB\u2069');
    expect(own('report.pdf')).toBe('\u2068report.pdf\u2069');
    expect(ltr('120 MB/s')).toBe('\u2066120 MB/s\u2069');
    expect(formatSas(42)).toBe('000 042');
    expect(formatSpeed(65_000_000)).toEqual({ value: '65', unit: 'MB/s' });
  });

  it('ellipsizes long filenames in the middle while keeping extension', () => {
    const out = ellipsizeMiddle('very-long-archive-name-for-testing-purposes.tar.gz', 20);
    expect(out.endsWith('.gz')).toBe(true);
    expect(out.includes('\u2026')).toBe(true);
  });

  it('loads shared design/strings.{en,ar}.json and web overlays', () => {
    expect(tr('en', 'app.name')).toBe('Lintel');
    expect(tr('ar', 'settings.title').length).toBeGreaterThan(0);
    expect(fill('en', 'state.active.send', { name: 'Phone' })).toBe('To Phone');
  });
});
