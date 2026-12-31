<script lang="ts">
  import markUrl from '@design/logo/lintel-mark-40.svg';
  import { store } from '../state/app.svelte';
  import { tr } from '../i18n/strings';
  import Icon from './Icon.svelte';
</script>

<header class="topbar">
  <div class="brand" dir="ltr">
    <img src={markUrl} alt="" width="26" height="26" class="mark" />
    <h1 class="wordmark numeric">{tr(store.lang, 'app.name')}</h1>
  </div>

  <nav class="utils" aria-label="Utilities">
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
  </nav>
</header>

<style>
  .topbar {
    position: relative;
    z-index: 2;
    min-height: 56px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-s);
    padding: 8px clamp(12px, 2.5vw, 24px) 4px;
    flex: none;
  }
  .brand {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    flex: none;
  }
  .mark {
    display: block;
    width: 28px;
    height: 28px;
    flex: none;
  }
  .wordmark {
    margin: 0;
    font-size: clamp(20px, 2.2vw, 24px);
    font-weight: 600;
    letter-spacing: -0.02em;
    line-height: 1;
    color: var(--text);
  }
  .utils {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: none;
  }
  .qbtn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: var(--target);
    height: var(--target);
    border-radius: var(--radius-chip);
    color: var(--text-dim);
    font-weight: 600;
    font-size: 12px;
    transition: color var(--press-ms) var(--ease), background var(--press-ms) var(--ease);
  }
  .qbtn.icon-only { padding: 0; }
  .qbtn.lang-btn { padding: 0 8px; }
  .qbtn:hover { color: var(--text); background: var(--well); }
  @media (max-width: 400px) {
    .topbar { padding: 6px 8px 2px; }
    .brand { gap: 8px; }
    .mark { width: 24px; height: 24px; }
    .wordmark { font-size: 19px; }
    .utils { gap: 0; }
  }
</style>
