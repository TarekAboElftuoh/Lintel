/** Edge-cached (15 min) GitHub latest release resolver for Windows .exe and Android .apk. */

export const REPO_SLUG = 'TarekAboElftuoh/Lintel';
export const FALLBACK_URL = `https://github.com/${REPO_SLUG}/releases/latest`;
const GITHUB_API = `https://api.github.com/repos/${REPO_SLUG}/releases/latest`;
const CACHE_KEY = 'https://signal.ta13.online/api/latest-release';
const CACHE_TTL_SEC = 900;

export interface ReleaseAsset {
  name: string;
  url: string;
  size: number;
}

export interface LatestReleasePayload {
  tag: string | null;
  publishedAt: string | null;
  windows: ReleaseAsset | null;
  android: ReleaseAsset | null;
  fallbackUrl: string;
  stale?: boolean;
}

interface GitHubAsset {
  name?: unknown;
  browser_download_url?: unknown;
  size?: unknown;
}

interface GitHubRelease {
  tag_name?: unknown;
  published_at?: unknown;
  html_url?: unknown;
  assets?: unknown;
}

function pickAsset(assets: GitHubAsset[], ext: '.exe' | '.apk'): ReleaseAsset | null {
  const re = ext === '.exe' ? /\.exe$/i : /\.apk$/i;
  for (const a of assets) {
    if (
      typeof a.name === 'string' &&
      re.test(a.name) &&
      typeof a.browser_download_url === 'string' &&
      a.browser_download_url.startsWith('https://')
    ) {
      return {
        name: a.name,
        url: a.browser_download_url,
        size: typeof a.size === 'number' && a.size > 0 ? a.size : 0,
      };
    }
  }
  return null;
}

export function parseLatestRelease(raw: unknown): LatestReleasePayload {
  if (!raw || typeof raw !== 'object') {
    return { tag: null, publishedAt: null, windows: null, android: null, fallbackUrl: FALLBACK_URL, stale: true };
  }
  const rel = raw as GitHubRelease;
  const tag = typeof rel.tag_name === 'string' && rel.tag_name.trim() ? rel.tag_name.trim() : null;
  const publishedAt = typeof rel.published_at === 'string' ? rel.published_at : null;
  const htmlUrl =
    typeof rel.html_url === 'string' && rel.html_url.startsWith('https://github.com/')
      ? rel.html_url
      : FALLBACK_URL;
  const assets = Array.isArray(rel.assets) ? (rel.assets as GitHubAsset[]) : [];
  return {
    tag,
    publishedAt,
    windows: pickAsset(assets, '.exe'),
    android: pickAsset(assets, '.apk'),
    fallbackUrl: htmlUrl,
  };
}

export async function handleLatestRelease(
  cors: HeadersInit,
  ctx?: ExecutionContext,
): Promise<Response> {
  const cache = caches.default;
  const cacheReq = new Request(CACHE_KEY, { method: 'GET' });
  const cached = await cache.match(cacheReq);
  if (cached) {
    const body = await cached.text();
    return new Response(body, {
      status: 200,
      headers: {
        ...cors,
        'Content-Type': 'application/json; charset=utf-8',
        'Cache-Control': `public, max-age=${CACHE_TTL_SEC}`,
      },
    });
  }

  let payload: LatestReleasePayload;
  let ttl = CACHE_TTL_SEC;
  try {
    const res = await fetch(GITHUB_API, {
      headers: {
        'User-Agent': 'lintel-signal/2.1',
        Accept: 'application/vnd.github+json',
      },
    });
    if (!res.ok) throw new Error(`GitHub HTTP ${res.status}`);
    payload = parseLatestRelease(await res.json());
  } catch {
    payload = { tag: null, publishedAt: null, windows: null, android: null, fallbackUrl: FALLBACK_URL, stale: true };
    ttl = 60;
  }

  const json = JSON.stringify(payload);
  const toCache = new Response(json, {
    status: 200,
    headers: {
      'Content-Type': 'application/json; charset=utf-8',
      'Cache-Control': `public, max-age=${ttl}, s-maxage=${ttl}`,
    },
  });
  if (ctx) ctx.waitUntil(cache.put(cacheReq, toCache));
  else await cache.put(cacheReq, toCache);

  return new Response(json, {
    status: 200,
    headers: {
      ...cors,
      'Content-Type': 'application/json; charset=utf-8',
      'Cache-Control': `public, max-age=${ttl}`,
    },
  });
}
