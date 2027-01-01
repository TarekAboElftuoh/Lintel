<script lang="ts">
  import QrCreator from 'qr-creator';
  import { store } from '../../state/app.svelte';
  import { fill, tr } from '../../i18n/strings';
  import { formatBytes, ltr, own } from '../../i18n/bidi';
  import { formatRoomCode, parseRoomInput } from '../../rtc/room-parse';
  import Icon from '../Icon.svelte';
  import QrScanner from './QrScanner.svelte';
  import OfflineConnect from './OfflineConnect.svelte';
  import SheetFrame from './SheetFrame.svelte';

  let {
    onPairNearby, onCreateRoom, onJoinRoom, onRetry,
    onCreateOfflineOffer, onAcceptOfflineOffer, onApplyOfflineAnswer,
  }: {
    onPairNearby: (peerId: string) => void;
    onCreateRoom: () => void;
    onJoinRoom: (code: string) => void;
    onRetry: (enableTurn?: boolean) => void;
    onCreateOfflineOffer: () => Promise<string>;
    onAcceptOfflineOffer: (token: string) => Promise<string>;
    onApplyOfflineAnswer: (token: string) => Promise<void>;
  } = $props();

  let scanning = $state(false);
  let showOffline = $state(false);
  let joinInput = $state('');
  let joinBad = $state(false);
  let joinValid = $derived(Boolean(parseRoomInput(joinInput)));
  let qrCanvas = $state<HTMLCanvasElement | null>(null);
  let secsLeft = $state(600);
  const canWebShare = typeof navigator !== 'undefined' && typeof navigator.share === 'function';

  let shareUrl = $derived(
    store.roomCode ? `${window.location.origin}${import.meta.env.BASE_URL}#r=${store.roomCode}` : '',
  );
  let timeLabel = $derived(secsLeft >= 60 ? `${Math.ceil(secsLeft / 60)}m` : `${secsLeft}s`);
  let statusLine = $derived.by(() => {
    const l = store.lang;
    if (store.connectStep === 'securing') return tr(l, 'web.step.securing');
    if (store.connectStep === 'connecting' || store.roomRole === 'connecting') return tr(l, 'web.step.connecting');
    if (store.roomRole === 'joining' && store.roomCode) {
      return fill(l, 'web.room.joining', { code: ltr(formatRoomCode(store.roomCode)) });
    }
    return `${tr(l, 'web.step.waiting')} · ${ltr(timeLabel)}`;
  });

  $effect(() => {
    if (!showOffline && !store.roomCode) onCreateRoom();
  });

  $effect(() => {
    if (showOffline || scanning || !qrCanvas || !shareUrl) return;
    QrCreator.render(
      { text: shareUrl, radius: 0, ecLevel: 'M', fill: '#000000', background: '#7fffd4', size: 290 },
      qrCanvas,
    );
  });

  $effect(() => {
    if (!store.roomExpiresAt) return;
    const tick = () => { secsLeft = Math.max(0, Math.ceil((store.roomExpiresAt - Date.now()) / 1000)); };
    tick();
    const id = window.setInterval(tick, 1000);
    return () => window.clearInterval(id);
  });

  function tryJoin(raw: string): boolean {
    const code = parseRoomInput(raw);
    if (!code) { joinBad = raw.trim().length > 0; return false; }
    joinBad = false;
    joinInput = '';
    scanning = false;
    onJoinRoom(code);
    return true;
  }

  function submitJoin(e: Event) { e.preventDefault(); tryJoin(joinInput); }

  function onJoinPaste(e: ClipboardEvent) {
    const code = parseRoomInput(e.clipboardData?.getData('text/plain') ?? '');
    if (code) { e.preventDefault(); tryJoin(code); }
  }

  async function copyShareLink() {
    if (!shareUrl) return;
    await navigator.clipboard?.writeText(shareUrl).catch(() => {});
    store.showToast(tr(store.lang, 'web.link.copied'));
  }

  async function nativeShareLink() {
    if (shareUrl && canWebShare) await navigator.share({ title: 'Lintel', url: shareUrl }).catch(() => {});
  }
</script>

<SheetFrame title={tr(store.lang, 'connect.title')} width={520}>
  {#if store.tray.length > 0}
    <div class="ready-bar" role="status">
      <Icon name="send" size={15} color="var(--main)" />
      <span>{fill(store.lang, 'web.tray.ready', { count: String(store.tray.length), size: formatBytes(store.trayBytes) })}</span>
    </div>
  {/if}

  {#if store.connectError}
    <div class="err-bar" role="alert">
      <p>{store.connectError}</p>
      <div class="err-actions">
        <button type="button" class="primary" onclick={() => onRetry(false)}>{tr(store.lang, 'web.ice.retry')}</button>
        {#if !store.turnFallback}
          <button type="button" class="ghost" onclick={() => onRetry(true)}>{tr(store.lang, 'web.ice.relay')}</button>
        {/if}
      </div>
    </div>
  {/if}

  {#if store.peers.length > 0 || store.nearby.length > 0}
    <div class="nearby-sec">
      <span class="sec-lbl">{tr(store.lang, 'connect.nearby')}</span>
      <div class="chips">
        {#each store.peers as dev (dev.id)}
          <button type="button" class="peer-chip paired" onclick={() => { store.selectedPeerId = dev.id; store.sheet = 'none'; }}>
            <Icon name={dev.kind === 'phone' ? 'phone' : 'laptop'} size={16} color="var(--main)" />
            <span>{own(dev.name)}</span>
          </button>
        {/each}
        {#each store.nearby as dev (dev.id)}
          <button type="button" class="peer-chip" onclick={() => onPairNearby(dev.id)}>
            <Icon name={dev.kind === 'phone' ? 'phone' : 'nearby'} size={16} color="var(--main)" />
            <span>{own(dev.name)}</span>
          </button>
        {/each}
      </div>
    </div>
  {/if}

  <div class="invite-card">
    {#if scanning}
      <QrScanner onCode={(code) => { scanning = false; onJoinRoom(code); }} onFallbackCode={() => { scanning = false; }} />
      <button type="button" class="ghost" onclick={() => (scanning = false)}>
        <Icon name="qr" size={16} />
        <span>{tr(store.lang, 'web.qr.stop')}</span>
      </button>
    {:else}
      <div class="invite-row">
        <div class="qr-plate"><canvas bind:this={qrCanvas} width="290" height="290"></canvas></div>
        <div class="invite-info">
          {#if store.roomCode}
            <div class="code-big numeric" dir="ltr">{formatRoomCode(store.roomCode)}</div>
          {/if}
          <p class="status-line" class:live={store.connectStep === 'connecting' || store.connectStep === 'securing'} role="status">{statusLine}</p>
          <div class="invite-actions">
            <button type="button" class="primary" onclick={copyShareLink}>
              <Icon name="link" size={15} color="var(--on-main)" />
              <span>{tr(store.lang, 'web.link.copy')}</span>
            </button>
            {#if canWebShare}
              <button type="button" class="ghost" onclick={nativeShareLink}>
                <Icon name="share" size={15} />
                <span>{tr(store.lang, 'web.link.share')}</span>
              </button>
            {/if}
          </div>
        </div>
      </div>
    {/if}
  </div>

  <form class="join-form" onsubmit={submitJoin}>
    <input
      type="text"
      autocomplete="off"
      spellcheck="false"
      class="input"
      class:bad={joinBad}
      placeholder={tr(store.lang, 'web.room.placeholder')}
      aria-label={tr(store.lang, 'web.room.placeholder')}
      bind:value={joinInput}
      oninput={() => { joinBad = false; }}
      onpaste={onJoinPaste}
    />
    <button type="button" class="ghost icon-sm" onclick={() => (scanning = !scanning)} title={tr(store.lang, 'web.qr.scan')} aria-label={tr(store.lang, 'web.qr.scan')}>
      <Icon name="qr" size={18} />
    </button>
    <button type="submit" class={joinValid ? 'primary' : 'ghost'}>{tr(store.lang, 'web.room.join')}</button>
  </form>

  <div class="offline-wrap">
    <button type="button" class="disclosure" aria-expanded={showOffline} onclick={() => (showOffline = !showOffline)}>
      <Icon name="wifi" size={15} color="var(--text-dim)" />
      <span>{tr(store.lang, 'web.offline.toggle')}</span>
    </button>
    {#if showOffline}
      <div class="offline-body">
        <OfflineConnect onCreateOffer={onCreateOfflineOffer} onAcceptOffer={onAcceptOfflineOffer} onApplyAnswer={onApplyOfflineAnswer} />
      </div>
    {/if}
  </div>
</SheetFrame>

<style>
  .ready-bar { display: flex; align-items: center; gap: 8px; padding: 10px 12px; border-radius: var(--radius-control); background: var(--pick); border: 1px solid var(--edge-quiet); color: var(--main); font-size: 13px; font-weight: 700; }
  .err-bar { display: flex; flex-direction: column; gap: 10px; padding: 12px; border-radius: var(--radius-control); border: 1px solid var(--danger); background: var(--well); }
  .err-bar p { margin: 0; font-size: 13px; color: var(--text); }
  .err-actions { display: flex; flex-wrap: wrap; gap: 8px; }
  .nearby-sec { display: flex; flex-direction: column; gap: 8px; }
  .sec-lbl { font-size: 12px; color: var(--text-dim); }
  .chips { display: flex; flex-wrap: wrap; gap: 8px; }
  .peer-chip { display: inline-flex; align-items: center; gap: 8px; min-height: var(--target); padding: 0 14px; border-radius: var(--radius-control); border: 1px solid var(--edge-quiet); background: var(--well); font-size: 14px; font-weight: 700; max-width: 100%; }
  .peer-chip span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .peer-chip:hover, .peer-chip.paired { border-color: var(--main); background: var(--pick); }
  .invite-card { display: flex; flex-direction: column; align-items: center; gap: 12px; padding: 16px; border-radius: var(--radius-control); border: 1px solid var(--hairline); background: var(--well); }
  .invite-row { width: 100%; display: flex; align-items: center; gap: 16px; }
  .qr-plate { background: var(--main); padding: 17px; border-radius: var(--radius-control); line-height: 0; flex: none; }
  .qr-plate canvas { width: 126px; height: 126px; }
  .invite-info { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 8px; align-items: flex-start; }
  .code-big { font-size: 24px; letter-spacing: 0.06em; line-height: 1.2; color: var(--text); }
  .status-line { margin: 0; font-size: 13px; color: var(--text-dim); }
  .status-line.live { color: var(--main); }
  .invite-actions { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .join-form { width: 100%; display: flex; gap: 8px; align-items: center; }
  .input { flex: 1; min-width: 0; min-height: var(--target); padding: 0 12px; border-radius: var(--radius-chip); border: 1px solid var(--edge); background: var(--well); font-size: 14px; }
  .input:focus { border-color: var(--main); }
  .input.bad { border-color: var(--danger); }
  .primary { display: inline-flex; align-items: center; justify-content: center; gap: 6px; min-height: var(--target); padding: 0 16px; border-radius: var(--radius-control); background: var(--main); color: var(--on-main); font-weight: 700; font-size: 13px; flex: none; }
  .primary:hover { background: var(--main-hover); }
  .ghost { display: inline-flex; align-items: center; justify-content: center; gap: 6px; min-height: var(--target); padding: 0 12px; border-radius: var(--radius-control); border: 1px solid var(--edge-quiet); background: var(--well); color: var(--text-dim); font-size: 13px; font-weight: 700; flex: none; }
  .ghost:hover { color: var(--text); border-color: var(--main); }
  .icon-sm { min-width: var(--target); padding: 0; }
  .offline-wrap { padding-top: 4px; display: flex; flex-direction: column; gap: 10px; }
  .disclosure { display: inline-flex; align-items: center; gap: 8px; min-height: var(--target); color: var(--text-dim); font-size: 13px; font-weight: 700; align-self: flex-start; }
  .disclosure:hover { color: var(--text); }
  .offline-body { display: flex; flex-direction: column; align-items: center; gap: 10px; }
  @media (max-width: 500px) {
    .invite-row { flex-direction: column; text-align: center; gap: 12px; }
    .invite-info { align-items: center; }
    .invite-actions { justify-content: center; }
  }
  @media (max-width: 360px) {
    .invite-card { padding: 12px; }
    .qr-plate { padding: 15px; }
    .qr-plate canvas { width: 106px; height: 106px; }
    .join-form { flex-wrap: wrap; }
    .join-form .input { flex-basis: 100%; }
    .join-form button:last-child { flex: 1; }
  }
</style>
