<script lang="ts">
  import markUrl from '@design/logo/lintel-mark-small.svg';
  import { store } from '../state/app.svelte';
  import { tr } from '../i18n/strings';
  import { ltr } from '../i18n/bidi';
  import Icon from './Icon.svelte';

  let more = $derived(Math.max(0, store.peers.length - 3));
  let hasNearby = $derived(store.nearby.length > 0);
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
        {tr(store.lang, 'nav.connect')}{#if more > 0}{' '}{ltr(`+${more}`)}{/if}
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
    <button
      type="button"
      class="qbtn icon-only"
      title={tr(store.lang, 'web.about.title')}
      aria-label={tr(store.lang, 'web.about.title')}
      onclick={() => (store.sheet = 'about')}
    >
      <Icon name="info" size={18} />
    </button>
  </div>
</header>

<style>
  .topbar {
    position: relative;
    z-index: 2;
    height: var(--bar);
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 var(--space-xs);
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
  .qbtn.icon-only {
    padding: 0;
  }
  .qbtn:hover {
    color: var(--text);
    background: var(--well);
  }
  .qbtn.accent {
    color: var(--main);
  }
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
  @media (max-width: 560px) {
    .label {
      display: none;
    }
  }
  @media (max-width: 380px) {
    .topbar {
      padding: 0;
    }
    .nav, .end {
      gap: 0;
    }
    .lockup {
      position: static;
      transform: none;
      flex: 1;
      justify-content: center;
    }
  }
</style>
