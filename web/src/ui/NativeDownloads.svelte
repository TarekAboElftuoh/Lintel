<script lang="ts">
  import { release } from '../state/release.svelte';
  import { store } from '../state/app.svelte';
  import { tr } from '../i18n/strings';
  import { formatBytes, ltr } from '../i18n/bidi';
  import Icon from './Icon.svelte';

  let { compact = false }: { compact?: boolean } = $props();

  let winUrl = $derived(release.windowsDownloadUrl);
  let apkUrl = $derived(release.androidDownloadUrl);
  let repoUrl = $derived(release.repoUrl);
  let winMeta = $derived.by(() => {
    const parts: string[] = [];
    if (release.tag) parts.push(release.tag);
    if (release.windows?.size) parts.push(formatBytes(release.windows.size));
    return parts.join(' · ');
  });
  let apkMeta = $derived.by(() => {
    const parts: string[] = [];
    if (release.tag) parts.push(release.tag);
    if (release.android?.size) parts.push(formatBytes(release.android.size));
    return parts.join(' · ');
  });
  let winTitle = $derived(winMeta ? `${tr(store.lang, 'web.apps.win')} · ${winMeta}` : tr(store.lang, 'web.apps.win'));
  let apkTitle = $derived(apkMeta ? `${tr(store.lang, 'web.apps.android')} · ${apkMeta}` : tr(store.lang, 'web.apps.android'));
  let repoTitle = $derived(tr(store.lang, 'web.apps.source'));
</script>

{#if compact}
  <div class="mini-dl" dir="ltr">
    <a
      class="dl-hit"
      href={winUrl}
      download={release.windows?.name || undefined}
      title={winTitle}
      aria-label={winTitle}
      data-version={release.tag ?? ''}
    >
      <span class="dl-chip">
        <Icon name="windows" size={13} color="var(--main)" />
        <span class="ext numeric">.exe</span>
      </span>
    </a>
    <a
      class="dl-hit"
      href={apkUrl}
      download={release.android?.name || undefined}
      title={apkTitle}
      aria-label={apkTitle}
      data-version={release.tag ?? ''}
    >
      <span class="dl-chip">
        <Icon name="android" size={13} color="var(--main)" />
        <span class="ext numeric">.apk</span>
      </span>
    </a>
    <a
      class="dl-hit src-hit"
      href={repoUrl}
      target="_blank"
      rel="noopener noreferrer"
      title={repoTitle}
      aria-label={repoTitle}
    >
      <span class="src-chip">
        <Icon name="github" size={16} />
      </span>
    </a>
  </div>
{:else}
  <div class="dl-group" dir="ltr">
    <a class="dl-btn" href={winUrl} download={release.windows?.name || undefined} title={winTitle} aria-label={winTitle}>
      <Icon name="windows" size={16} color="var(--main)" />
      <span class="ext numeric">.exe</span>
      {#if release.tag}<span class="ver numeric">{ltr(release.tag)}</span>{/if}
      <Icon name="download" size={13} color="var(--text-dim)" />
    </a>
    <a class="dl-btn" href={apkUrl} download={release.android?.name || undefined} title={apkTitle} aria-label={apkTitle}>
      <Icon name="android" size={16} color="var(--main)" />
      <span class="ext numeric">.apk</span>
      {#if release.tag}<span class="ver numeric">{ltr(release.tag)}</span>{/if}
      <Icon name="download" size={13} color="var(--text-dim)" />
    </a>
    <a
      class="dl-btn src-btn"
      href={repoUrl}
      target="_blank"
      rel="noopener noreferrer"
      title={repoTitle}
      aria-label={repoTitle}
    >
      <Icon name="github" size={18} />
    </a>
  </div>
{/if}

<style>
  .mini-dl {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-wrap: nowrap;
    min-width: 0;
  }
  .dl-hit {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: var(--target);
    min-height: var(--target);
    padding: 0 2px;
    text-decoration: none;
    flex: none;
  }
  .dl-chip, .src-chip {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: 28px;
    border-radius: var(--radius-chip);
    font-size: 12px;
    white-space: nowrap;
    transition: scale var(--press-ms) var(--ease), border-color var(--press-ms) var(--ease), background var(--press-ms) var(--ease), color var(--press-ms) var(--ease);
  }
  .dl-chip {
    gap: 4px;
    padding: 0 8px;
    background: var(--pick);
    border: 1px solid var(--edge-quiet);
    color: var(--text);
  }
  .dl-hit:hover .dl-chip, .dl-hit:focus-visible .dl-chip {
    border-color: var(--main);
    background: var(--aim);
  }
  .src-chip {
    width: 30px;
    padding: 0;
    background: transparent;
    border: 1px solid transparent;
    color: var(--text-dim);
  }
  .src-hit:hover .src-chip, .src-hit:focus-visible .src-chip {
    border-color: var(--edge);
    color: var(--text);
    background: var(--well);
  }
  .ext { color: var(--main); letter-spacing: 0.01em; }
  .ver { font-size: 12px; color: var(--text-dim); }
  .dl-hit:active > span, .dl-btn:active { scale: var(--press-scale); }
  .dl-group {
    align-self: flex-start;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .dl-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-width: var(--target);
    min-height: var(--target);
    padding: 0 11px;
    border-radius: var(--radius-chip);
    border: 1px solid var(--edge-quiet);
    background: var(--pick);
    color: var(--text);
    font-size: 12px;
    text-decoration: none;
    transition: scale var(--press-ms) var(--ease), border-color var(--press-ms) var(--ease), background var(--press-ms) var(--ease), color var(--press-ms) var(--ease);
  }
  .dl-btn:hover, .dl-btn:focus-visible {
    border-color: var(--main);
    background: var(--aim);
  }
  .src-btn {
    width: var(--target);
    padding: 0;
    border-color: var(--edge);
    background: var(--well);
    color: var(--text-dim);
  }
  .src-btn:hover, .src-btn:focus-visible {
    color: var(--text);
  }
</style>
