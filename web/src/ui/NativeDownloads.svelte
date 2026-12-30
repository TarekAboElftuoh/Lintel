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
</script>

<div class="dl-group" class:compact>
  <a class="dl-btn" href={winUrl} target="_blank" rel="noopener noreferrer" download={release.windows?.name || undefined}>
    <Icon name="download" size={compact ? 15 : 16} color="var(--main)" />
    <span class="dl-text">
      <span class="dl-label">{tr(store.lang, 'web.apps.win')}</span>
      {#if winMeta}
        <span class="dl-meta numeric" dir="ltr">{ltr(winMeta)}</span>
      {/if}
    </span>
  </a>
  <a class="dl-btn" href={apkUrl} target="_blank" rel="noopener noreferrer" download={release.android?.name || undefined}>
    <Icon name="phone" size={compact ? 15 : 16} color="var(--main)" />
    <span class="dl-text">
      <span class="dl-label">{tr(store.lang, 'web.apps.android')}</span>
      {#if apkMeta}
        <span class="dl-meta numeric" dir="ltr">{ltr(apkMeta)}</span>
      {/if}
    </span>
  </a>
</div>

<style>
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
  .compact {
    justify-content: center;
    gap: 6px;
  }
  .compact .dl-btn {
    padding: 0 12px;
    border-color: var(--hairline);
    background: var(--canvas);
  }
  .compact .dl-text {
    flex-direction: row;
    align-items: baseline;
    gap: 6px;
  }
  .compact .dl-label {
    font-size: 12px;
  }
  @media (max-width: 480px) {
    .compact .dl-meta {
      display: none;
    }
  }
</style>
