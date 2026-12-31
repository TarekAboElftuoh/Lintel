import { beforeEach, describe, expect, it, vi } from 'vitest';
import { applyDocumentLang, loadAllPrefs, PREF_KEYS, writeFlag, writePref } from './prefs';
import { LintelStore } from './app.svelte';
import { buildPeerQuery } from '../rtc/session-helpers';

class MemoryStorage implements Storage {
  private map = new Map<string, string>();
  get length(): number { return this.map.size; }
  clear(): void { this.map.clear(); }
  getItem(key: string): string | null { return this.map.get(key) ?? null; }
  key(index: number): string | null { return Array.from(this.map.keys())[index] ?? null; }
  removeItem(key: string): void { this.map.delete(key); }
  setItem(key: string, value: string): void { this.map.set(key, value); }
}

describe('localStorage preferences hydration & persistence', () => {
  let mem: MemoryStorage;

  beforeEach(() => {
    mem = new MemoryStorage();
    vi.stubGlobal('localStorage', mem);
  });

  it('persists and hydrates language and all settings across reloads', () => {
    writePref(PREF_KEYS.lang, 'ar');
    writePref(PREF_KEYS.name, 'Tarek PC');
    writePref(PREF_KEYS.autoAccept, true);
    writePref(PREF_KEYS.skipExisting, true);
    writePref(PREF_KEYS.clipboardSync, true);
    writePref(PREF_KEYS.turnFallback, true);
    writeFlag(PREF_KEYS.onboarding, true);

    const hydrated = loadAllPrefs('Fallback Device');
    expect(hydrated).toEqual({
      lang: 'ar',
      deviceName: 'Tarek PC',
      autoAccept: true,
      skipExisting: true,
      clipboardSync: true,
      turnFallback: true,
      onboardingSeen: true,
    });
  });

  it('handles corrupt JSON, plain string lang, and private-browsing storage errors safely', () => {
    mem.setItem(PREF_KEYS.lang, 'ar'); // plain unquoted string
    mem.setItem(PREF_KEYS.autoAccept, '{corrupt');
    mem.setItem(PREF_KEYS.name, '""'); // empty string falls back to default

    const hydrated = loadAllPrefs('Windows · Chrome');
    expect(hydrated.lang).toBe('ar');
    expect(hydrated.autoAccept).toBe(false);
    expect(hydrated.deviceName).toBe('Windows · Chrome');

    vi.stubGlobal('localStorage', {
      getItem: () => { throw new Error('SecurityError'); },
      setItem: () => { throw new Error('QuotaExceededError'); },
    });
    expect(writePref(PREF_KEYS.lang, 'en')).toBe(false);
    expect(loadAllPrefs('Default').lang).toBe('en');
  });

  it('synchronously updates document.documentElement lang and dir attributes', () => {
    const docEl = { lang: 'en', dir: 'ltr' };
    vi.stubGlobal('document', { documentElement: docEl });

    applyDocumentLang('ar');
    expect(docEl).toEqual({ lang: 'ar', dir: 'rtl' });

    applyDocumentLang('en');
    expect(docEl).toEqual({ lang: 'en', dir: 'ltr' });
  });

  it('hydrates custom deviceName synchronously across fresh LintelStore re-init before Radar/Room connect', () => {
    writePref(PREF_KEYS.name, 'Tarek Studio');
    const freshStore = new LintelStore();
    expect(freshStore.deviceName).toBe('Tarek Studio');

    const query = buildPeerQuery('peer-abc12345', freshStore.deviceName);
    expect(query).toContain('name=Tarek%20Studio');
  });
});
