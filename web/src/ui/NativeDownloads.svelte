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
      class="dl-pill"
      href={winUrl}
      download={release.windows?.name || undefined}
      title={winTitle}
      aria-label={winTitle}
    >
      <Icon name="windows" size={14} color="var(--main)" />
      <span class="plat">Windows</span>
      <span class="ext numeric">.exe</span>
      {#if winMeta}<span class="meta numeric">{winMeta}</span>{/if}
    </a>
    <a
      class="dl-pill"
      href={apkUrl}
      download={release.android?.name || undefined}
      title={apkTitle}
      aria-label={apkTitle}
    >
      <Icon name="android" size={14} color="var(--main)" />
      <span class="plat">Android</span>
      <span class="ext numeric">.apk</span>
      {#if apkMeta}<span class="meta numeric">{apkMeta}</span>{/if}
    </a>
    <a
      class="src-pill"
      href={repoUrl}
      target="_blank"
      rel="noopener noreferrer"
      title={repoTitle}
      aria-label={repoTitle}
    >
      <Icon name="github" size={14} />
      <span class="src-label">{tr(store.lang, 'web.apps.sourceShort')}</span>
    </a>
  </div>
{:else}
  <div class="dl-group">
    <a class="dl-btn" href={winUrl} download={release.windows?.name || undefined}>
      <Icon name="windows" size={18} color="var(--main)" />
      <span class="dl-text">
        <span class="dl-label">{tr(store.lang, 'web.apps.win')}</span>
        {#if winMeta}
          <span class="dl-meta numeric" dir="ltr">{ltr(winMeta)}</span>
        {/if}
      </span>
      <Icon name="download" size={15} color="var(--main)" />
    </a>
    <a class="dl-btn" href={apkUrl} download={release.android?.name || undefined}>
      <Icon name="android" size={18} color="var(--main)" />
      <span class="dl-text">
        <span class="dl-label">{tr(store.lang, 'web.apps.android')}</span>
        {#if apkMeta}
          <span class="dl-meta numeric" dir="ltr">{ltr(apkMeta)}</span>
        {/if}
      </span>
      <Icon name="download" size={15} color="var(--main)" />
    </a>
    <a class="dl-btn src-btn" href={repoUrl} target="_blank" rel="noopener noreferrer">
      <Icon name="github" size={18} color="var(--text-dim)" />
      <span class="dl-text">
        <span class="dl-label">{repoTitle}</span>
        <span class="dl-meta numeric" dir="ltr">TarekAboElftuoh/Lintel</span>
      </span>
    </a>
  </div>
{/if}

<style>
  .mini-dl {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    min-width: 0;
  }
  .dl-pill, .src-pill {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-width: var(--target);
    min-height: var(--target);
    padding: 0 11px;
    border-radius: var(--radius-chip);
    font-size: 12px;
    text-decoration: none;
    white-space: nowrap;
    transition: border-color var(--press-ms) var(--ease), background var(--press-ms) var(--ease), color var(--press-ms) var(--ease);
  }
  .dl-pill {
    background: var(--pick);
    border: 1px solid var(--edge-quiet);
    color: var(--text);
  }
  .dl-pill:hover, .dl-pill:focus-visible {
    border-color: var(--main);
    background: var(--aim);
  }
  .plat { font-weight: 700; color: var(--text); }
  .ext { font-weight: 700; color: var(--main); }
  .meta { font-size: 11px; color: var(--text-dim); padding-inline-start: 2px; }
  .src-pill {
    background: var(--well);
    border: 1px solid var(--edge);
    color: var(--text-dim);
    font-weight: 600;
  }
  .src-pill:hover, .src-pill:focus-visible {
    border-color: var(--main);
    color: var(--text);
    background: var(--pick);
  }
  @media (max-width: 960px) {
    .meta { display: none; }
  }
  @media (max-width: 640px) {
    .plat, .src-label { display: none; }
    .mini-dl { gap: 4px; }
    .dl-pill, .src-pill { padding: 0 8px; }
  }
  .dl-group {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .dl-btn {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    min-height: 48px;
    padding: 8px 14px;
    border-radius: var(--radius-control);
    border: 1px solid var(--edge-quiet);
    background: var(--pick);
    color: var(--text);
    text-decoration: none;
    transition: border-color var(--press-ms) var(--ease), background var(--press-ms) var(--ease);
  }
  .dl-btn:hover, .dl-btn:focus-visible {
    border-color: var(--main);
    background: var(--aim);
  }
  .src-btn {
    border-color: var(--edge);
    background: var(--well);
  }
  .dl-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .dl-label { font-size: 13px; font-weight: 700; line-height: 1.2; white-space: nowrap; }
  .dl-meta { font-size: 11px; color: var(--text-dim); line-height: 1.1; white-space: nowrap; }
</style>
