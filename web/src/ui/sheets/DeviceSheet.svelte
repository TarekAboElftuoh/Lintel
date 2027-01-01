<script lang="ts">
  /** Mirrors v2.1.0 ui/sheets/device.slint (440px, lane indicators, Send, Clipboard, Rename/Unpair). */
  import { store } from '../../state/app.svelte';
  import { fill, tr } from '../../i18n/strings';
  import { formatBytes, own } from '../../i18n/bidi';
  import Icon from '../Icon.svelte';
  import ArmButton from '../ArmButton.svelte';
  import SheetFrame from './SheetFrame.svelte';

  let {
    onSend,
    onPick,
    onSendClipboard,
    onRename,
    onUnpair,
  }: {
    onSend: () => void;
    onPick: () => void;
    onSendClipboard: () => void;
    onRename: (peerId: string, name: string) => void;
    onUnpair: (peerId: string) => void;
  } = $props();

  let peer = $derived(store.selectedPeer);
  let editing = $state(false);
  let typed = $state('');

  $effect(() => {
    if (!peer) store.sheet = 'none';
  });

  function startEdit() {
    if (!peer) return;
    typed = peer.name;
    editing = true;
  }

  function saveEdit() {
    if (peer && typed.trim()) onRename(peer.id, typed.trim());
    editing = false;
  }
</script>

{#if peer}
  <SheetFrame title={own(peer.name)} width={440}>
    <div class="lanes">
      {#each [['lan', 'wifi', 'web.lane.lan'], ['wan', 'direct', 'web.lane.wan'], ['relay', 'browser', 'web.lane.relay']] as [kind, icon, key]}
        {@const up = peer.lane === kind}
        <div class="lane">
          <Icon name={icon as 'wifi' | 'direct' | 'browser'} size={24} color={up ? 'var(--main)' : 'var(--edge)'} />
          <span class:up>{tr(store.lang, key as string)}</span>
        </div>
      {/each}
    </div>

    <button
      type="button"
      class="primary"
      onclick={() => {
        store.sheet = 'none';
        if (store.tray.length > 0) onSend();
        else onPick();
      }}
    >
      <Icon name="send" size={18} color="var(--on-main)" />
      <span>
        {store.tray.length > 0
          ? fill(store.lang, 'dock.send', { size: formatBytes(store.trayBytes) })
          : tr(store.lang, 'device.send')}
      </span>
    </button>

    <div class="hairline"></div>
    <div class="row">
      <Icon name="clipboard" size={20} color="var(--main)" />
      <span class="grow">{tr(store.lang, 'receive.clipboard')}</span>
      <button type="button" class="btn" onclick={onSendClipboard}>{tr(store.lang, 'web.clip.send')}</button>
    </div>

    <div class="hairline"></div>
    <div class="row">
      <Icon name={peer.kind === 'phone' ? 'phone' : 'laptop'} size={20} color="var(--main)" />
      {#if editing}
        <input type="text" class="input" bind:value={typed} onkeydown={(e) => e.key === 'Enter' && saveEdit()} />
        <button type="button" class="btn" onclick={saveEdit}>{tr(store.lang, 'peer.rename')}</button>
      {:else}
        <span class="grow">{own(peer.name)}</span>
        <button type="button" class="icon-btn" aria-label={tr(store.lang, 'peer.rename')} onclick={startEdit}>
          <Icon name="pencil" size={18} />
        </button>
        <ArmButton
          label={tr(store.lang, 'peer.unpair')}
          sure={tr(store.lang, 'sure')}
          compact
          onConfirm={() => {
            onUnpair(peer.id);
            store.sheet = 'none';
          }}
        />
      {/if}
    </div>
  </SheetFrame>
{/if}

<style>
  .lanes { display: flex; justify-content: space-around; padding: 6px 0; }
  .lane { display: flex; flex-direction: column; align-items: center; gap: 4px; font-size: 12px; color: var(--unlit); }
  .lane span.up { color: var(--text); font-weight: 700; }
  .primary {
    width: 100%; min-height: var(--primary-h); border-radius: var(--radius-control);
    background: var(--main); color: var(--on-main); font-weight: 700;
    display: inline-flex; align-items: center; justify-content: center; gap: 8px;
  }
  .primary:hover { background: var(--main-hover); }
  .row { display: flex; align-items: center; gap: 10px; min-height: 48px; }
  .grow { flex: 1; font-weight: 700; }
  .btn { min-height: var(--target); padding: 0 12px; border-radius: var(--radius-control); border: 1px solid var(--edge-quiet); background: var(--well); font-size: 13px; font-weight: 700; }
  .btn:hover { border-color: var(--main); }
  .icon-btn { width: var(--target); height: var(--target); display: grid; place-items: center; color: var(--text-dim); flex: none; }
  .icon-btn:hover { color: var(--text); }
  .input { flex: 1; min-height: var(--target); padding: 0 10px; border-radius: var(--radius-chip); border: 1px solid var(--main); background: var(--well); }
</style>
