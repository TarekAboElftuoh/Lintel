<script lang="ts">
  /** Mirrors v2.1.0 ui/sheets/settings.slint + Editable Device Name + Save Folder + Direct Native Downloads + TA13 Signature. */
  import { store } from '../../state/app.svelte';
  import { fill, tr } from '../../i18n/strings';
  import { own } from '../../i18n/bidi';
  import { hasDirectoryPicker, pickSaveDirectory } from '../../storage/sink';
  import Icon from '../Icon.svelte';
  import ArmButton from '../ArmButton.svelte';
  import NativeDownloads from '../NativeDownloads.svelte';
  import Signature from '../Signature.svelte';
  import SheetFrame from './SheetFrame.svelte';

  let {
    onUnpair,
    onRenameSelf,
  }: {
    onUnpair: (peerId: string) => void;
    onRenameSelf: (name: string) => void;
  } = $props();

  let nameDraft = $state(store.deviceName);
  const canPickDir = hasDirectoryPicker();
  const hasFsAccess = typeof window !== 'undefined' && 'showSaveFilePicker' in window;

  function flip(key: 'autoAccept' | 'skipExisting' | 'clipboardSync' | 'turnFallback') {
    store[key] = !store[key];
    store.saveSettings();
  }

  function saveName(e: Event) {
    e.preventDefault();
    if (nameDraft.trim()) onRenameSelf(nameDraft.trim());
  }

  async function chooseFolder() {
    const picked = await pickSaveDirectory();
    if (picked) store.saveDirName = picked;
  }
</script>

<SheetFrame title={tr(store.lang, 'settings.title')} width={580}>
  <div class="rows">
    <form class="row" onsubmit={saveName}>
      <Icon name="laptop" size={20} color="var(--main)" />
      <div class="txt">
        <strong>{tr(store.lang, 'web.device.you')}</strong>
        <input type="text" maxlength="40" class="name-in" aria-label={tr(store.lang, 'web.device.edit')} bind:value={nameDraft} />
      </div>
      <button type="submit" class="action-btn" disabled={!nameDraft.trim() || nameDraft.trim() === store.deviceName}>
        {tr(store.lang, 'peer.rename')}
      </button>
    </form>

    <div class="hairline"></div>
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
        <span>
          {store.saveDirName
            ? fill(store.lang, 'web.save.picked', { name: own(store.saveDirName) })
            : tr(store.lang, hasFsAccess ? 'web.save.direct' : 'web.save.opfs')}
        </span>
      </div>
      {#if canPickDir}
        <button type="button" class="action-btn" onclick={chooseFolder}>{tr(store.lang, 'web.save.pick')}</button>
      {/if}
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
    <div class="apps-block">
      <div class="txt">
        <strong>{tr(store.lang, 'web.apps.title')}</strong>
        <span>{tr(store.lang, 'web.apps.hint')}</span>
      </div>
      <NativeDownloads />
    </div>

    <div class="hairline"></div>
    <div class="row">
      <Icon name="help" size={20} color="var(--main)" />
      <div class="txt"><strong>{tr(store.lang, 'web.about.title')}</strong></div>
      <button type="button" class="action-btn" onclick={() => (store.sheet = 'onboarding')}>{tr(store.lang, 'web.about.open')}</button>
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
    <div class="sig-row"><Signature /></div>
  </div>
</SheetFrame>

<style>
  .rows { display: flex; flex-direction: column; }
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 10px 12px; min-height: 52px; padding: 8px 0; }
  .apps-block { display: flex; flex-direction: column; gap: 10px; padding: 10px 0; }
  .apps-block .txt { flex: none; }
  .txt { flex: 1 1 140px; display: flex; flex-direction: column; gap: 4px; }
  .txt strong { font-size: 14px; font-weight: 700; }
  .txt span { font-size: 12px; color: var(--text-dim); }
  .name-in { width: 100%; min-height: var(--target); padding: 0 12px; border-radius: var(--radius-chip); border: 1px solid var(--edge); background: var(--well); font-size: 13px; }
  .name-in:focus { border-color: var(--main); }
  form.row { align-items: flex-end; }
  form.row > :global(svg) { margin-bottom: calc((var(--target) - 20px) / 2); }
  .sec { margin-top: 12px; font-size: 12px; color: var(--text-dim); }
  .switch { width: var(--target); height: var(--target); padding: 9px 0; background: transparent; position: relative; flex: none; display: inline-flex; align-items: center; }
  .switch::before { content: ''; width: 44px; height: 26px; border-radius: 13px; background: var(--track); transition: background var(--press-ms) var(--ease); }
  .switch.on::before { background: var(--main); }
  .knob { position: absolute; top: 13px; inset-inline-start: 4px; width: 18px; height: 18px; border-radius: 50%; background: var(--knob); transition: transform var(--press-ms) var(--ease), background var(--press-ms); }
  .switch.on .knob { transform: translateX(18px); background: var(--on-main); }
  :global([dir='rtl']) .switch.on .knob { transform: translateX(-18px); }
  .lang-pick { display: flex; gap: 4px; flex: none; }
  .lang-pick button { min-width: 72px; min-height: var(--target); padding: 0 10px; border-radius: var(--radius-chip); font-size: 13px; color: var(--text-dim); }
  .lang-pick button.on { background: var(--track); color: var(--main); font-weight: 700; }
  .action-btn { display: inline-flex; align-items: center; justify-content: center; min-height: var(--target); padding: 0 14px; border-radius: var(--radius-control); border: 1px solid var(--edge-quiet); background: var(--well); color: var(--text); text-decoration: none; font-size: 13px; font-weight: 700; flex: none; }
  .action-btn:hover:not(:disabled) { border-color: var(--main); background: var(--well); }
  .action-btn:disabled { opacity: 0.45; cursor: not-allowed; }
  .sig-row { display: flex; justify-content: center; padding-top: 8px; }
</style>
