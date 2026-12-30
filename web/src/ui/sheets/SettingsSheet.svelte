<script lang="ts">
  /** Mirrors v2.1.0 ui/sheets/settings.slint + centered TA13 Signature + Native Apps & Web Explainer. */
  import { RELEASES_URL, store } from '../../state/app.svelte';
  import { tr } from '../../i18n/strings';
  import { own } from '../../i18n/bidi';
  import Icon from '../Icon.svelte';
  import ArmButton from '../ArmButton.svelte';
  import Signature from '../Signature.svelte';
  import SheetFrame from './SheetFrame.svelte';

  let {
    onUnpair,
  }: {
    onUnpair: (peerId: string) => void;
  } = $props();

  const hasFsAccess = typeof window !== 'undefined' && 'showSaveFilePicker' in window;

  function flip(key: 'autoAccept' | 'skipExisting' | 'clipboardSync' | 'turnFallback') {
    store[key] = !store[key];
    store.saveSettings();
  }
</script>

<SheetFrame title={tr(store.lang, 'settings.title')} width={560}>
  <div class="rows">
    <div class="row">
      <Icon name="shield" size={20} color="var(--main)" />
      <div class="txt"><strong>{tr(store.lang, 'receive.trusted')}</strong></div>
      <button type="button" class="switch" class:on={store.autoAccept} role="switch" aria-checked={store.autoAccept} aria-label={tr(store.lang, 'receive.trusted')} onclick={() => flip('autoAccept')}>
        <span class="knob"></span>
      </button>
    </div>

    <div class="hairline"></div>
    <div class="row">
      <Icon name="copyCheck" size={20} color="var(--main)" />
      <div class="txt"><strong>{tr(store.lang, 'receive.skip')}</strong></div>
      <button type="button" class="switch" class:on={store.skipExisting} role="switch" aria-checked={store.skipExisting} aria-label={tr(store.lang, 'receive.skip')} onclick={() => flip('skipExisting')}>
        <span class="knob"></span>
      </button>
    </div>

    <div class="hairline"></div>
    <div class="row">
      <Icon name="folder" size={20} color="var(--main)" />
      <div class="txt">
        <strong>{tr(store.lang, 'settings.folder')}</strong>
        <span>{tr(store.lang, hasFsAccess ? 'web.save.direct' : 'web.save.opfs')}</span>
      </div>
    </div>

    <div class="hairline"></div>
    <div class="row">
      <Icon name="clipboard" size={20} color="var(--main)" />
      <div class="txt"><strong>{tr(store.lang, 'receive.clipboard')}</strong></div>
      <button type="button" class="switch" class:on={store.clipboardSync} role="switch" aria-checked={store.clipboardSync} aria-label={tr(store.lang, 'receive.clipboard')} onclick={() => flip('clipboardSync')}>
        <span class="knob"></span>
      </button>
    </div>

    <div class="hairline"></div>
    <div class="row">
      <Icon name="direct" size={20} color="var(--main)" />
      <div class="txt">
        <strong>{tr(store.lang, 'web.turn.label')}</strong>
        <span>{tr(store.lang, 'web.turn.hint')}</span>
      </div>
      <button type="button" class="switch" class:on={store.turnFallback} role="switch" aria-checked={store.turnFallback} aria-label={tr(store.lang, 'web.turn.label')} onclick={() => flip('turnFallback')}>
        <span class="knob"></span>
      </button>
    </div>

    <div class="hairline"></div>
    <div class="row">
      <Icon name="language" size={20} color="var(--main)" />
      <div class="txt"><strong>{tr(store.lang, 'lang.title')}</strong></div>
      <div class="lang-pick" dir="ltr" role="radiogroup" aria-label={tr(store.lang, 'lang.title')}>
        <button type="button" role="radio" aria-checked={store.lang === 'en'} class:on={store.lang === 'en'} onclick={() => store.setLang('en')}>English</button>
        <button type="button" role="radio" aria-checked={store.lang === 'ar'} class:on={store.lang === 'ar'} onclick={() => store.setLang('ar')}>العربية</button>
      </div>
    </div>

    <div class="hairline"></div>
    <div class="row">
      <Icon name="download" size={20} color="var(--main)" />
      <div class="txt">
        <strong>{tr(store.lang, 'web.apps.title')}</strong>
        <span>{tr(store.lang, 'web.apps.hint')}</span>
      </div>
      <a class="action-btn" href={RELEASES_URL} target="_blank" rel="noopener noreferrer">{tr(store.lang, 'web.apps.get')}</a>
    </div>

    <div class="hairline"></div>
    <div class="row">
      <Icon name="info" size={20} color="var(--main)" />
      <div class="txt"><strong>{tr(store.lang, 'web.about.title')}</strong></div>
      <button type="button" class="action-btn" onclick={() => (store.sheet = 'about')}>{tr(store.lang, 'web.about.open')}</button>
    </div>

    {#if store.peers.some((p) => p.paired)}
      <div class="sec">{tr(store.lang, 'settings.devices')}</div>
      {#each store.peers.filter((p) => p.paired) as dev (dev.id)}
        <div class="hairline"></div>
        <div class="row">
          <Icon name={dev.kind === 'phone' ? 'phone' : 'laptop'} size={20} color="var(--main)" />
          <div class="txt"><strong>{own(dev.name)}</strong></div>
          <ArmButton label={tr(store.lang, 'peer.unpair')} sure={tr(store.lang, 'sure')} compact onConfirm={() => onUnpair(dev.id)} />
        </div>
      {/each}
    {/if}

    <div class="hairline"></div>
    <div class="sig-row">
      <Signature />
    </div>
  </div>
</SheetFrame>

<style>
  .rows { display: flex; flex-direction: column; }
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 10px 12px; min-height: 52px; padding: 8px 0; }
  .txt { flex: 1 1 140px; display: flex; flex-direction: column; gap: 2px; }
  .txt strong { font-size: 14px; font-weight: 700; }
  .txt span { font-size: 12px; color: var(--text-dim); }
  .sec { margin-top: 12px; font-size: 12px; color: var(--text-dim); }
  .switch {
    width: var(--target); height: var(--target); padding: 9px 0; background: transparent;
    position: relative; flex: none; display: inline-flex; align-items: center;
  }
  .switch::before {
    content: ''; width: 44px; height: 26px; border-radius: 13px; background: var(--track);
    transition: background var(--press-ms) var(--ease);
  }
  .switch.on::before { background: var(--main); }
  .knob {
    position: absolute; top: 13px; inset-inline-start: 4px; width: 18px; height: 18px;
    border-radius: 50%; background: var(--knob); transition: transform var(--press-ms) var(--ease), background var(--press-ms);
  }
  .switch.on .knob { transform: translateX(18px); background: var(--on-main); }
  :global([dir='rtl']) .switch.on .knob { transform: translateX(-18px); }
  .lang-pick { display: flex; gap: 4px; flex: none; }
  .lang-pick button {
    min-width: 72px; min-height: var(--target); padding: 0 10px; border-radius: 8px;
    font-size: 13px; color: var(--text-dim);
  }
  .lang-pick button.on { background: var(--track); color: var(--main); font-weight: 700; }
  .action-btn {
    display: inline-flex; align-items: center; justify-content: center;
    min-height: var(--target); padding: 0 14px; border-radius: var(--radius-control);
    border: 1px solid var(--edge); color: var(--text); text-decoration: none;
    font-size: 13px; font-weight: 600; flex: none;
  }
  .action-btn:hover { border-color: var(--main); background: var(--well); }
  .sig-row { display: flex; justify-content: center; padding-top: 8px; }
</style>
