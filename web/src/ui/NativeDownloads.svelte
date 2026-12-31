<script lang="ts">
  import { release } from '../state/release.svelte';
  import { store } from '../state/app.svelte';
  import { tr } from '../i18n/strings';
  import { formatBytes, ltr } from '../i18n/bidi';
  import Icon from './Icon.svelte';

  let { compact = false }: { compact?: boolean } = $props();

  let winUrl = $derived(release.windows?.url ?? release.fallbackUrl);
  let apkUrl = $derived(release.android?.url ?? release.fallbackUrl);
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
</script>

{#if compact}
  <div class="mini-dl" dir="ltr">
    <a
      class="mini-link"
      href={winUrl}
      target="_blank"
      rel="noopener noreferrer"
      download={release.windows?.name || undefined}
      title={winTitle}
      aria-label={winTitle}
    >
      <Icon name="download" size={13} />
      <span class="plat">Windows</span>
      <span class="numeric">.exe</span>
    </a>
    <span class="sep" aria-hidden="true">·</span>
    <a
      class="mini-link"
      href={apkUrl}
      target="_blank"
      rel="noopener noreferrer"
      download={release.android?.name || undefined}
      title={apkTitle}
      aria-label={apkTitle}
    >
      <span class="plat">Android</span>
      <span class="numeric">.apk</span>
    </a>
  </div>
{:else}
  <div class="dl-group">
    <a class="dl-btn" href={winUrl} target="_blank" rel="noopener noreferrer" download={release.windows?.name || undefined}>
      <Icon name="download" size={16} color="var(--main)" />
      <span class="dl-text">
        <span class="dl-label">{tr(store.lang, 'web.apps.win')}</span>
        {#if winMeta}
          <span class="dl-meta numeric" dir="ltr">{ltr(winMeta)}</span>
        {/if}
      </span>
    </a>
    <a class="dl-btn" href={apkUrl} target="_blank" rel="noopener noreferrer" download={release.android?.name || undefined}>
      <Icon name="phone" size={16} color="var(--main)" />
      <span class="dl-text">
        <span class="dl-label">{tr(store.lang, 'web.apps.android')}</span>
        {#if apkMeta}
          <span class="dl-meta numeric" dir="ltr">{ltr(apkMeta)}</span>
        {/if}
      </span>
    </a>
  </div>
{/if}

<style>
  .mini-dl {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex: none;
  }
  .mini-link {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    min-width: var(--target);
    min-height: var(--target);
    padding: 0 8px;
    border-radius: var(--radius-chip);
    color: var(--unlit);
    font-size: 12px;
    text-decoration: none;
    transition: color var(--press-ms) var(--ease), background var(--press-ms) var(--ease);
  }
  .mini-link:hover, .mini-link:focus-visible {
    color: var(--main);
    background: var(--well);
  }
  .sep {
    color: var(--edge);
    font-size: 12px;
    user-select: none;
  }
  .plat {
    font-weight: 500;
  }
  @media (max-width: 600px) {
    .plat { display: none; }
  }
  .dl-group {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .dl-btn {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-height: var(--target);
    padding: 6px 14px;
    border-radius: var(--radius-control);
    border: 1px solid var(--edge);
    background: var(--well);
    color: var(--text);
    text-decoration: none;
    transition: border-color var(--press-ms) var(--ease), background var(--press-ms) var(--ease);
  }
  .dl-btn:hover {
    border-color: var(--main);
    background: var(--pick);
  }
  .dl-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }
  .dl-label {
    font-size: 13px;
    font-weight: 700;
    line-height: 1.2;
    white-space: nowrap;
  }
  .dl-meta {
    font-size: 11px;
    color: var(--text-dim);
    line-height: 1.1;
    white-space: nowrap;
  }
</style>
