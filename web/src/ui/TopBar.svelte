<script lang="ts">
  import markUrl from '@design/logo/lintel-mark-small.svg';
  import { store } from '../state/app.svelte';
  import { tr } from '../i18n/strings';
  import { ltr } from '../i18n/bidi';
  import Icon from './Icon.svelte';
  import DevicePill from './DevicePill.svelte';

  let { onRenameSelf }: { onRenameSelf: (name: string) => void } = $props();

  let more = $derived(Math.max(0, store.peers.length - 3));
  let nearbyCount = $derived(store.nearby.length);
  let hasNearby = $derived(nearbyCount > 0);
</script>

<header class="topbar">
  <nav class="nav" aria-label="Main">
    <button
      type="button"
      class="qbtn"
      class:accent={hasNearby}
      aria-label={tr(store.lang, 'nav.connect')}
      onclick={() => (store.sheet = 'connect')}
    >
      <Icon name="connect" size={18} />
      <span class="label">
        {tr(store.lang, 'nav.connect')}{#if nearbyCount > 0}{' '}{ltr(`(${nearbyCount})`)}{:else if more > 0}{' '}{ltr(`+${more}`)}{/if}
      </span>
    </button>
    <button
      type="button"
      class="qbtn icon-only"
      title={tr(store.lang, 'nav.history')}
      aria-label={tr(store.lang, 'nav.history')}
      onclick={() => (store.sheet = 'history')}
    >
      <Icon name="history" size={18} />
    </button>
    <button
      type="button"
      class="qbtn icon-only"
      title={tr(store.lang, 'nav.settings')}
      aria-label={tr(store.lang, 'nav.settings')}
      onclick={() => (store.sheet = 'settings')}
    >
      <Icon name="settings" size={18} />
    </button>
  </nav>

  <div class="lockup" dir="ltr" aria-label={tr(store.lang, 'app.name')}>
    <img src={markUrl} alt="" width="16" height="16" />
    <span class="numeric">Lintel</span>
  </div>

  <div class="end">
    <div class="desk-pill">
      <DevicePill onRename={onRenameSelf} />
    </div>
    <button
      type="button"
      class="qbtn lang-btn"
      title={tr(store.lang, 'lang.title')}
      aria-label={tr(store.lang, 'lang.title')}
      onclick={() => store.setLang(store.lang === 'en' ? 'ar' : 'en')}
    >
      <span class="numeric" dir="ltr">{store.lang === 'en' ? 'AR' : 'EN'}</span>
    </button>
    <button
      type="button"
      class="qbtn icon-only"
      title={tr(store.lang, 'web.help.tip')}
      aria-label={tr(store.lang, 'web.help.tip')}
      onclick={() => (store.sheet = 'onboarding')}
    >
      <Icon name="help" size={18} />
    </button>
  </div>
</header>

<style>
  .topbar {
    position: relative;
    z-index: 2;
    min-height: calc(var(--bar) + 8px);
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 4px var(--space-s);
    flex: none;
  }
  .nav, .end {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .qbtn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-width: var(--target);
    height: var(--target);
    padding: 0 10px;
    border-radius: var(--radius-chip);
    color: var(--text-dim);
    font-weight: 600;
    font-size: 13px;
    transition: color var(--press-ms) var(--ease), background var(--press-ms) var(--ease);
  }
  .qbtn.icon-only { padding: 0; }
  .qbtn.lang-btn { padding: 0 8px; font-size: 12px; }
  .qbtn:hover { color: var(--text); background: var(--well); }
  .qbtn.accent { color: var(--main); }
  .desk-pill { display: inline-flex; margin-inline-end: 4px; }
  .lockup {
    position: absolute;
    left: 50%;
    transform: translateX(-50%);
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 15px;
    color: var(--text);
    pointer-events: none;
  }
  @media (max-width: 720px) {
    .desk-pill { display: none; }
  }
  @media (max-width: 560px) {
    .label { display: none; }
  }
  @media (max-width: 400px) {
    .topbar { padding: 2px 0; }
    .nav, .end { gap: 0; }
    .lockup {
      position: static;
      transform: none;
      flex: 1;
      justify-content: center;
      font-size: 14px;
    }
  }
</style>
