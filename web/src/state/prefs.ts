/** Resilient localStorage persistence & synchronous boot hydration for all Lintel Web preferences. */
import type { Lang } from '../i18n/strings';

export const PREF_KEYS = {
  lang: 'lintel.lang',
  name: 'lintel.name',
  autoAccept: 'lintel.autoAccept',
  skipExisting: 'lintel.skipExisting',
  clipboardSync: 'lintel.clipboardSync',
  turnFallback: 'lintel.turnFallback',
  history: 'lintel.history',
  onboarding: 'lintel_onboarding_v1',
} as const;

export interface StoredPrefs {
  lang: Lang;
  deviceName: string;
  autoAccept: boolean;
  skipExisting: boolean;
  clipboardSync: boolean;
  turnFallback: boolean;
  onboardingSeen: boolean;
}

function getStorage(): Storage | null {
  try {
    return typeof localStorage !== 'undefined' ? localStorage : null;
  } catch {
    return null;
  }
}

export function readPref<T>(key: string, validate: (v: unknown) => v is T, fallback: T): T {
  const storage = getStorage();
  if (!storage) return fallback;
  try {
    const raw = storage.getItem(key);
    if (raw === null) return fallback;
    try {
      const parsed: unknown = JSON.parse(raw);
      if (validate(parsed)) return parsed;
    } catch {
      if (validate(raw)) return raw;
    }
    return fallback;
  } catch {
    return fallback;
  }
}

export function writePref(key: string, value: unknown): boolean {
  const storage = getStorage();
  if (!storage) return false;
  try {
    storage.setItem(key, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}

export function readFlag(key: string): boolean {
  const storage = getStorage();
  if (!storage) return false;
  try {
    const raw = storage.getItem(key);
    return raw === '1' || raw === 'true';
  } catch {
    return false;
  }
}

export function writeFlag(key: string, on: boolean): boolean {
  const storage = getStorage();
  if (!storage) return false;
  try {
    storage.setItem(key, on ? '1' : '0');
    return true;
  } catch {
    return false;
  }
}

const isLang = (v: unknown): v is Lang => v === 'en' || v === 'ar';
const isBool = (v: unknown): v is boolean => typeof v === 'boolean';
const isNonEmptyStr = (v: unknown): v is string => typeof v === 'string' && v.trim().length > 0;

export function loadAllPrefs(defaultDeviceName: string): StoredPrefs {
  return {
    lang: readPref(PREF_KEYS.lang, isLang, 'en'),
    deviceName: readPref(PREF_KEYS.name, isNonEmptyStr, defaultDeviceName),
    autoAccept: readPref(PREF_KEYS.autoAccept, isBool, false),
    skipExisting: readPref(PREF_KEYS.skipExisting, isBool, false),
    clipboardSync: readPref(PREF_KEYS.clipboardSync, isBool, false),
    turnFallback: readPref(PREF_KEYS.turnFallback, isBool, false),
    onboardingSeen: readFlag(PREF_KEYS.onboarding),
  };
}

export function applyDocumentLang(lang: Lang): void {
  if (typeof document === 'undefined' || !document.documentElement) return;
  document.documentElement.lang = lang;
  document.documentElement.dir = lang === 'ar' ? 'rtl' : 'ltr';
}
