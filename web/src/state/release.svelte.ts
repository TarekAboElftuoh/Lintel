/** Fetches edge-cached latest GitHub release (.exe & .apk) from Worker with direct-download redirect fallback. */
import { defaultSignalBase } from '../rtc/signal';
import { RELEASES_URL, REPO_URL } from './app.svelte';

export interface ReleaseAsset {
  name: string;
  url: string;
  size: number;
}

export interface LatestRelease {
  tag: string | null;
  windows: ReleaseAsset | null;
  android: ReleaseAsset | null;
  repoUrl: string;
  fallbackUrl: string;
  loaded: boolean;
}

function signalHttpBase(): string {
  return defaultSignalBase().replace(/^ws/, 'http');
}

class ReleaseStore {
  tag = $state<string | null>(null);
  windows = $state<ReleaseAsset | null>(null);
  android = $state<ReleaseAsset | null>(null);
  repoUrl = $state<string>(REPO_URL);
  fallbackUrl = $state<string>(RELEASES_URL);
  loaded = $state(false);
  private fetching = false;

  get windowsDownloadUrl(): string {
    return this.windows?.url ?? `${signalHttpBase()}/api/download/windows`;
  }

  get androidDownloadUrl(): string {
    return this.android?.url ?? `${signalHttpBase()}/api/download/android`;
  }

  async load(): Promise<void> {
    if (this.loaded || this.fetching) return;
    this.fetching = true;
    try {
      const res = await fetch(`${signalHttpBase()}/api/latest-release`, { method: 'GET' });
      if (!res.ok) return;
      const data = (await res.json()) as Partial<LatestRelease>;
      this.tag = typeof data.tag === 'string' ? data.tag : null;
      this.windows = data.windows?.url ? data.windows : null;
      this.android = data.android?.url ? data.android : null;
      if (typeof data.repoUrl === 'string' && data.repoUrl.startsWith('https://github.com/')) {
        this.repoUrl = data.repoUrl;
      }
      if (typeof data.fallbackUrl === 'string' && data.fallbackUrl.startsWith('https://')) {
        this.fallbackUrl = data.fallbackUrl;
      }
      this.loaded = true;
    } catch {
      // Offline or unreachable; direct Worker download redirect still works when online.
    } finally {
      this.fetching = false;
    }
  }
}

export const release = new ReleaseStore();
