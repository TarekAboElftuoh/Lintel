/** Edge-cached (15 min) GitHub latest release resolver & direct binary download redirector. */

export const REPO_SLUG = 'TarekAboElftuoh/Lintel';
export const REPO_URL = `https://github.com/${REPO_SLUG}`;
export const FALLBACK_URL = `${REPO_URL}/releases/latest`;
const GITHUB_API = `https://api.github.com/repos/${REPO_SLUG}/releases/latest`;
const CACHE_KEY = 'https://signal.ta13.online/api/latest-release?v=2';
const CACHE_TTL_SEC = 900;

export type DownloadPlatform = 'windows' | 'android';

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
  repoUrl: string;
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

function isStandardApk(name: string): boolean {
  return /\.apk$/i.test(name) && !/-full\.apk$/i.test(name);
}

function pickAsset(assets: GitHubAsset[], ext: '.exe' | '.apk'): ReleaseAsset | null {
  for (const a of assets) {
    if (
      typeof a.name === 'string' &&
      (ext === '.exe' ? /\.exe$/i.test(a.name) : isStandardApk(a.name)) &&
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
    return { tag: null, publishedAt: null, windows: null, android: null, repoUrl: REPO_URL, fallbackUrl: FALLBACK_URL, stale: true };
  }
  const rel = raw as GitHubRelease;
  const tag = typeof rel.tag_name === 'string' && rel.tag_name.trim() ? rel.tag_name.trim() : null;
  const publishedAt = typeof rel.published_at === 'string' ? rel.published_at : null;
  const htmlUrl = typeof rel.html_url === 'string' && rel.html_url.startsWith('https://github.com/') ? rel.html_url : FALLBACK_URL;
  const assets = Array.isArray(rel.assets) ? (rel.assets as GitHubAsset[]) : [];
  return {
    tag,
    publishedAt,
    windows: pickAsset(assets, '.exe'),
    android: pickAsset(assets, '.apk'),
    repoUrl: REPO_URL,
    fallbackUrl: htmlUrl,
  };
}

/** Parses GitHub's rate-limit-free expanded_assets HTML fragment when api.github.com is throttled. */
export function parseExpandedAssetsHtml(tag: string, html: string): LatestReleasePayload {
  const re = new RegExp(`/${REPO_SLUG}/releases/download/[^"'<>\\s]+\\.(?:exe|apk)`, 'gi');
  const matches = Array.from(new Set(html.match(re) ?? []));
  let windows: ReleaseAsset | null = null;
  let android: ReleaseAsset | null = null;
  for (const path of matches) {
    const name = path.split('/').pop() ?? '';
    const url = `https://github.com${path}`;
    if (!windows && /\.exe$/i.test(name)) windows = { name, url, size: 0 };
    if (!android && isStandardApk(name)) android = { name, url, size: 0 };
  }
  return {
    tag,
    publishedAt: null,
    windows,
    android,
    repoUrl: REPO_URL,
    fallbackUrl: `${REPO_URL}/releases/tag/${encodeURIComponent(tag)}`,
  };
}

export function resolveDirectDownloadTarget(payload: LatestReleasePayload, platform: DownloadPlatform): string {
  const asset = platform === 'windows' ? payload.windows : payload.android;
  return asset?.url ?? payload.fallbackUrl ?? FALLBACK_URL;
}

async function fetchFromWebFallback(): Promise<LatestReleasePayload | null> {
  const head = await fetch(FALLBACK_URL, { redirect: 'manual', headers: { 'User-Agent': 'lintel-signal/2.1' } });
  const loc = head.headers.get('Location') ?? '';
  const tagMatch = /\/releases\/tag\/([^/?#]+)/.exec(loc);
  const tag = tagMatch?.[1] ? decodeURIComponent(tagMatch[1]) : null;
  if (!tag) return null;
  const assetsRes = await fetch(`${REPO_URL}/releases/expanded_assets/${encodeURIComponent(tag)}`, {
    headers: { 'User-Agent': 'lintel-signal/2.1' },
  });
  if (!assetsRes.ok) return null;
  return parseExpandedAssetsHtml(tag, await assetsRes.text());
}

async function getLatestReleasePayload(ctx?: ExecutionContext): Promise<{ payload: LatestReleasePayload; ttl: number }> {
  const cache = caches.default;
  const cacheReq = new Request(CACHE_KEY, { method: 'GET' });
  const cached = await cache.match(cacheReq);
  if (cached) {
    try {
      const parsed = (await cached.json()) as LatestReleasePayload;
      if (parsed && typeof parsed === 'object' && !parsed.stale) {
        return { payload: { ...parsed, repoUrl: parsed.repoUrl ?? REPO_URL }, ttl: CACHE_TTL_SEC };
      }
    } catch { /* fall through */ }
  }

  let payload: LatestReleasePayload | null = null;
  try {
    const res = await fetch(GITHUB_API, {
      headers: { 'User-Agent': 'lintel-signal/2.1', Accept: 'application/vnd.github+json' },
    });
    if (res.ok) payload = parseLatestRelease(await res.json());
  } catch { /* fall through to web fallback */ }

  if (!payload || (!payload.windows && !payload.android)) {
    try {
      payload = (await fetchFromWebFallback()) ?? payload;
    } catch { /* keep fallback */ }
  }

  const finalPayload: LatestReleasePayload = payload ?? {
    tag: null, publishedAt: null, windows: null, android: null, repoUrl: REPO_URL, fallbackUrl: FALLBACK_URL, stale: true,
  };
  const ttl = finalPayload.stale ? 30 : CACHE_TTL_SEC;

  if (!finalPayload.stale) {
    const toCache = new Response(JSON.stringify(finalPayload), {
      status: 200,
      headers: { 'Content-Type': 'application/json; charset=utf-8', 'Cache-Control': `public, max-age=${ttl}, s-maxage=${ttl}` },
    });
    if (ctx) ctx.waitUntil(cache.put(cacheReq, toCache));
    else await cache.put(cacheReq, toCache);
  }

  return { payload: finalPayload, ttl };
}

export async function handleLatestRelease(cors: HeadersInit, ctx?: ExecutionContext): Promise<Response> {
  const { payload, ttl } = await getLatestReleasePayload(ctx);
  return new Response(JSON.stringify(payload), {
    status: 200,
    headers: { ...cors, 'Content-Type': 'application/json; charset=utf-8', 'Cache-Control': `public, max-age=${ttl}` },
  });
}

export async function handleDirectDownload(
  platform: DownloadPlatform,
  cors: HeadersInit,
  ctx?: ExecutionContext,
): Promise<Response> {
  const { payload, ttl } = await getLatestReleasePayload(ctx);
  const location = resolveDirectDownloadTarget(payload, platform);
  return new Response(null, {
    status: 302,
    headers: { ...cors, Location: location, 'Cache-Control': `public, max-age=${ttl}` },
  });
}
