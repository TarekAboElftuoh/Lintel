import enBase from '@design/strings.en.json';
import arBase from '@design/strings.ar.json';
import enWeb from './web-strings.en.json';
import arWeb from './web-strings.ar.json';

export type Lang = 'en' | 'ar';

const tables: Record<Lang, Record<string, string>> = {
  en: { ...enBase, ...enWeb },
  ar: { ...arBase, ...arWeb },
};

export function tr(lang: Lang, key: string): string {
  return tables[lang][key] ?? key;
}

export function fill(lang: Lang, key: string, values: Record<string, string>): string {
  const tpl = tr(lang, key);
  return tpl.replace(/\{([a-zA-Z0-9_]+)\}/g, (match, name: string) =>
    Object.prototype.hasOwnProperty.call(values, name) ? values[name]! : match,
  );
}

export function formatAgo(lang: Lang, tsMs: number, nowMs = Date.now()): string {
  const diffSec = Math.max(0, Math.floor((nowMs - tsMs) / 1000));
  if (diffSec < 60) return tr(lang, 'ago.now');
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return fill(lang, 'ago.mins', { n: String(mins) });
  const hours = Math.floor(mins / 60);
  if (hours < 24) return fill(lang, 'ago.hours', { n: String(hours) });
  return fill(lang, 'ago.days', { n: String(Math.floor(hours / 24)) });
}
