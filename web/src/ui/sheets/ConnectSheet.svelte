<script lang="ts">
  import QrCreator from 'qr-creator';
  import { store } from '../../state/app.svelte';
  import { tr } from '../../i18n/strings';
  import { ltr, own } from '../../i18n/bidi';
  import Icon from '../Icon.svelte';
  import QrScanner from './QrScanner.svelte';
  import OfflineConnect from './OfflineConnect.svelte';
  import SheetFrame from './SheetFrame.svelte';

  let {
    onPairNearby,
    onCreateRoom,
    onJoinRoom,
    onCreateOfflineOffer,
    onAcceptOfflineOffer,
    onApplyOfflineAnswer,
  }: {
    onPairNearby: (peerId: string) => void;
    onCreateRoom: () => void;
    onJoinRoom: (code: string) => void;
    onCreateOfflineOffer: () => Promise<string>;
    onAcceptOfflineOffer: (token: string) => Promise<string>;
    onApplyOfflineAnswer: (token: string) => Promise<void>;
  } = $props();

  let mode = $state<'nearby' | 'qr' | 'code' | 'offline'>(store.nearby.length > 0 ? 'nearby' : 'qr');
  let scanning = $state(false);
  let joinInput = $state('');
  let qrCanvas = $state<HTMLCanvasElement | null>(null);
  let secondsLeft = $state(120);
  const canWebShare = typeof navigator !== 'undefined' && typeof navigator.share === 'function';

  let shareUrl = $derived(
    store.roomCode ? `${window.location.origin}${import.meta.env.BASE_URL}#r=${store.roomCode}` : '',
  );

  $effect(() => {
    if ((mode === 'qr' || mode === 'code') && !store.roomCode) onCreateRoom();
  });

  $effect(() => {
    if (mode !== 'qr' || scanning || !qrCanvas || !shareUrl) return;
    QrCreator.render(
      { text: shareUrl, radius: 0, ecLevel: 'M', fill: '#000000', background: '#ffffff', size: 176 },
      qrCanvas,
    );
  });

  $effect(() => {
    if (!store.roomExpiresAt) return;
    const tick = () => { secondsLeft = Math.max(0, Math.ceil((store.roomExpiresAt - Date.now()) / 1000)); };
    tick();
    const id = window.setInterval(tick, 1000);
    return () => window.clearInterval(id);
  });

  function submitJoin(e: Event) {
    e.preventDefault();
    const digits = joinInput.replace(/\D/g, '').slice(0, 6);
    if (digits.length === 6) {
      onJoinRoom(digits);
      joinInput = '';
    }
  }

  async function copyShareLink() {
    if (!shareUrl) return;
    await navigator.clipboard?.writeText(shareUrl).catch(() => {});
    store.showToast(tr(store.lang, 'web.link.copied'));
  }

  async function nativeShareLink() {
    if (!shareUrl || !canWebShare) return;
    await navigator.share({ title: 'Lintel', url: shareUrl }).catch(() => {});
  }
</script>

<SheetFrame title={tr(store.lang, 'connect.title')} width={700}>
  <div class="grid">
    <div class="ways">
      <button type="button" class="way" class:selected={mode === 'nearby'} onclick={() => (mode = 'nearby')}>
        <Icon name="nearby" size={20} color={mode === 'nearby' ? 'var(--main)' : 'var(--text-dim)'} />
        <div class="way-t">
          <strong>{tr(store.lang, 'connect.nearby')}</strong>
          <span>{tr(store.lang, 'connect.nearby.hint')}</span>
        </div>
      </button>
      <button type="button" class="way" class:selected={mode === 'qr'} onclick={() => (mode = 'qr')}>
        <Icon name="qr" size={20} color={mode === 'qr' ? 'var(--main)' : 'var(--text-dim)'} />
        <div class="way-t">
          <strong>{tr(store.lang, 'connect.qr')}</strong>
          <span>{tr(store.lang, 'connect.qr.hint')}</span>
        </div>
      </button>
      <button type="button" class="way" class:selected={mode === 'code'} onclick={() => (mode = 'code')}>
        <Icon name="code" size={20} color={mode === 'code' ? 'var(--main)' : 'var(--text-dim)'} />
        <div class="way-t">
          <strong>{tr(store.lang, 'web.room.title')}</strong>
          <span>{tr(store.lang, 'connect.code.hint')}</span>
        </div>
      </button>
      <button type="button" class="way" class:selected={mode === 'offline'} onclick={() => (mode = 'offline')}>
        <Icon name="wifi" size={20} color={mode === 'offline' ? 'var(--main)' : 'var(--text-dim)'} />
        <div class="way-t">
          <strong>{tr(store.lang, 'web.offline.title')}</strong>
          <span>{tr(store.lang, 'web.offline.hint')}</span>
        </div>
      </button>
    </div>

    <div class="pane">
      {#if mode === 'nearby'}
        {#if store.nearby.length === 0 && store.peers.length === 0}
          <Icon name="nearby" size={44} color="var(--main)" />
          <p class="note">{tr(store.lang, 'web.radar.empty')}</p>
        {:else}
          <div class="list">
            {#each store.peers as dev (dev.id)}
              <button type="button" class="dev-btn" onclick={() => { store.selectedPeerId = dev.id; store.sheet = 'none'; }}>
                <Icon name={dev.kind === 'phone' ? 'phone' : 'laptop'} size={18} color="var(--main)" />
                <span>{own(dev.name)}</span>
              </button>
            {/each}
            {#each store.nearby as dev (dev.id)}
              <button type="button" class="dev-btn" onclick={() => onPairNearby(dev.id)}>
                <Icon name="nearby" size={18} color="var(--main)" />
                <span>{own(dev.name)}</span>
              </button>
            {/each}
          </div>
        {/if}
      {:else if mode === 'qr'}
        {#if scanning}
          <QrScanner
            onCode={(code) => { scanning = false; onJoinRoom(code); }}
            onFallbackCode={() => { scanning = false; mode = 'code'; }}
          />
        {:else}
          <div class="qr-plate"><canvas bind:this={qrCanvas} width="176" height="176"></canvas></div>
          {#if store.roomCode}
            <div class="code-big numeric" dir="ltr">{store.roomCode.slice(0, 3)} {store.roomCode.slice(3)}</div>
            <p class="note">{tr(store.lang, 'web.room.share')} · {ltr(`${secondsLeft}s`)}</p>
          {/if}
        {/if}
        <div class="qr-actions">
          <button type="button" class="ghost" onclick={() => (scanning = !scanning)}>
            <Icon name="qr" size={16} />
            <span>{tr(store.lang, scanning ? 'web.qr.stop' : 'web.qr.scan')}</span>
          </button>
          {#if !scanning && shareUrl}
            <button type="button" class="ghost" onclick={copyShareLink}>
              <Icon name="link" size={16} />
              <span>{tr(store.lang, 'web.link.copy')}</span>
            </button>
            {#if canWebShare}
              <button type="button" class="ghost" onclick={nativeShareLink}>
                <Icon name="share" size={16} />
                <span>{tr(store.lang, 'web.link.share')}</span>
              </button>
            {/if}
            <button type="button" class="ghost" onclick={onCreateRoom}>
              <Icon name="history" size={16} />
              <span>{tr(store.lang, 'qr.new')}</span>
            </button>
          {/if}
        </div>
      {:else if mode === 'code'}
        {#if store.roomCode}
          <div class="code-big numeric" dir="ltr">{store.roomCode.slice(0, 3)} {store.roomCode.slice(3)}</div>
          <p class="note">{tr(store.lang, 'web.room.share')} · {ltr(`${secondsLeft}s`)}</p>
          <div class="qr-actions">
            <button type="button" class="ghost" onclick={copyShareLink}>
              <Icon name="link" size={16} />
              <span>{tr(store.lang, 'web.link.copy')}</span>
            </button>
            {#if canWebShare}
              <button type="button" class="ghost" onclick={nativeShareLink}>
                <Icon name="share" size={16} />
                <span>{tr(store.lang, 'web.link.share')}</span>
              </button>
            {/if}
          </div>
        {/if}
        <form class="join-form" onsubmit={submitJoin}>
          <input type="text" inputmode="numeric" maxlength="7" dir="ltr" class="input numeric" placeholder={tr(store.lang, 'web.room.placeholder')} bind:value={joinInput} />
          <button type="submit" class="primary">{tr(store.lang, 'web.room.join')}</button>
        </form>
      {:else}
        <OfflineConnect
          onCreateOffer={onCreateOfflineOffer}
          onAcceptOffer={onAcceptOfflineOffer}
          onApplyAnswer={onApplyOfflineAnswer}
        />
      {/if}
    </div>
  </div>
</SheetFrame>

<style>
  .grid { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1.15fr); gap: var(--space-l); }
  .ways { display: flex; flex-direction: column; gap: 6px; }
  .way { display: flex; align-items: center; gap: 12px; min-height: 52px; padding: 8px 12px; border-radius: var(--radius-control); border: 1px solid transparent; text-align: start; }
  .way:hover { background: var(--well); }
  .way.selected { background: var(--pick); border-color: var(--edge-quiet); }
  .way-t { display: flex; flex-direction: column; }
  .way-t strong { font-size: 14px; font-weight: 700; }
  .way-t span { font-size: 12px; color: var(--text-dim); }
  .pane { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; min-height: 240px; }
  .qr-plate { background: #fff; padding: 10px; border-radius: 12px; line-height: 0; }
  .code-big { font-size: 32px; letter-spacing: 3px; color: var(--text); }
  .note { margin: 0; color: var(--text-dim); font-size: 13px; text-align: center; }
  .list { width: 100%; display: flex; flex-direction: column; gap: 8px; }
  .dev-btn { width: 100%; min-height: 44px; padding: 0 14px; border-radius: var(--radius-control); border: 1px solid var(--edge); display: flex; align-items: center; gap: 10px; font-weight: 600; }
  .dev-btn:hover { border-color: var(--main); background: var(--well); }
  .qr-actions { display: flex; flex-wrap: wrap; justify-content: center; gap: 4px; }
  .ghost { display: inline-flex; align-items: center; gap: 6px; color: var(--text-dim); min-height: var(--target); padding: 0 10px; border-radius: var(--radius-chip); font-size: 13px; }
  .ghost:hover { color: var(--text); background: var(--well); }
  .join-form { width: 100%; display: flex; gap: 8px; }
  .input { flex: 1; min-height: 44px; padding: 0 12px; border-radius: var(--radius-chip); border: 1px solid var(--edge); background: var(--well); text-align: center; font-size: 18px; letter-spacing: 2px; }
  .input:focus { border-color: var(--main); }
  .primary { min-height: 44px; padding: 0 16px; border-radius: var(--radius-control); background: var(--main); color: var(--on-main); font-weight: 700; }
  @media (max-width: 620px) {
    .grid { grid-template-columns: 1fr; gap: var(--space-m); }
    .ways { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 6px; }
    .way { min-height: var(--target); padding: 8px 10px; gap: 8px; border-color: var(--hairline); }
    .way-t span { display: none; }
    .way-t strong { font-size: 13px; }
    .pane { min-height: 200px; }
  }
</style>
