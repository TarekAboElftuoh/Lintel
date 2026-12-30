/** Display-only BiDi helpers following C:\Lintel\design\bidi.md. */

const LRI = '\u2066';
const FSI = '\u2068';
const PDI = '\u2069';

/** Wrap numbers with units, IPs, codes, fingerprints, or times. */
export function ltr(value: string): string {
  return `${LRI}${value}${PDI}`;
}

/** Wrap device or file names so their own direction never leaks. */
export function own(value: string): string {
  return `${FSI}${value}${PDI}`;
}

/** Decimal units (1 GB = 10^9 bytes), Western digits, wrapped in LRI/PDI. */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return ltr('0 B');
  if (bytes >= 1e9) return ltr(`${(bytes / 1e9).toFixed(1)} GB`);
  if (bytes >= 1e6) return ltr(`${(bytes / 1e6).toFixed(bytes >= 1e7 ? 0 : 1)} MB`);
  if (bytes >= 1e3) return ltr(`${Math.round(bytes / 1e3)} KB`);
  return ltr(`${Math.round(bytes)} B`);
}

/** Speed display parts: always Western digits, left-to-right. */
export function formatSpeed(bytesPerSec: number): { value: string; unit: string } {
  const mbps = Math.max(0, bytesPerSec) / 1e6;
  if (mbps >= 10) return { value: String(Math.round(mbps)), unit: 'MB/s' };
  if (mbps >= 0.05) return { value: mbps.toFixed(1), unit: 'MB/s' };
  return { value: '0', unit: 'MB/s' };
}

/** Ellipsize long names in the middle while keeping the extension. */
export function ellipsizeMiddle(name: string, max = 36): string {
  if (name.length <= max) return name;
  const dot = name.lastIndexOf('.');
  const ext = dot > 0 && name.length - dot <= 8 ? name.slice(dot) : '';
  const stem = ext ? name.slice(0, dot) : name;
  const keep = Math.max(6, max - ext.length - 1);
  const head = Math.ceil(keep * 0.65);
  const tail = Math.max(2, keep - head);
  return `${stem.slice(0, head)}\u2026${stem.slice(-tail)}${ext}`;
}

/** Format 6-digit SAS code as `XXX XXX` (never mirrored). */
export function formatSas(code: number): string {
  const raw = String(Math.abs(Math.floor(code)) % 1_000_000).padStart(6, '0');
  return `${raw.slice(0, 3)} ${raw.slice(3)}`;
}
