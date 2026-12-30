/** Fetches edge-cached latest GitHub release (.exe & .apk) from Worker with safe fallback. */
import { defaultSignalBase } from '../rtc/signal';
import { RELEASES_URL } from './app.svelte';

export interface ReleaseAsset {
  name: string;
  url: string;
  size: number;
}

export interface LatestRelease {
  tag: string | null;
  windows: ReleaseAsset | null;
  android: ReleaseAsset | null;
  fallbackUrl: string;
  loaded: boolean;
}

class ReleaseStore {
  tag = $state<string | null>(null);
  windows = $state<ReleaseAsset | null>(null);
  android = $state<ReleaseAsset | null>(null);
  fallbackUrl = $state<string>(RELEASES_URL);
  loaded = $state(false);
  private fetching = false;

  async load(): Promise<void> {
    if (this.loaded || this.fetching) return;
    this.fetching = true;
    try {
      const httpBase = defaultSignalBase().replace(/^ws/, 'http');
      const res = await fetch(`${httpBase}/api/latest-release`, { method: 'GET' });
      if (!res.ok) return;
      const data = (await res.json()) as Partial<LatestRelease>;
      this.tag = typeof data.tag === 'string' ? data.tag : null;
      this.windows = data.windows?.url ? data.windows : null;
      this.android = data.android?.url ? data.android : null;
      if (typeof data.fallbackUrl === 'string' && data.fallbackUrl.startsWith('https://')) {
        this.fallbackUrl = data.fallbackUrl;
      }
      this.loaded = true;
    } catch {
      // Offline or unreachable; keep safe RELEASES_URL fallback.
    } finally {
      this.fetching = false;
    }
  }
}

export const release = new ReleaseStore();
