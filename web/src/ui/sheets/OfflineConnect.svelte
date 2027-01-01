<script lang="ts">
  /** 0-KB Offline Hotspot QR Handshake UI (WebRTC iceServers: [] host-only Offer/Answer). */
  import QrCreator from 'qr-creator';
  import { store } from '../../state/app.svelte';
  import { tr } from '../../i18n/strings';
  import Icon from '../Icon.svelte';
  import QrScanner from './QrScanner.svelte';

  let {
    onCreateOffer,
    onAcceptOffer,
    onApplyAnswer,
  }: {
    onCreateOffer: () => Promise<string>;
    onAcceptOffer: (token: string) => Promise<string>;
    onApplyAnswer: (token: string) => Promise<void>;
  } = $props();

  let role = $state<'pick' | 'host' | 'join'>('pick');
  let tokenOut = $state('');
  let pasteIn = $state('');
  let scanning = $state(false);
  let busy = $state(false);
  let err = $state('');
  let qrCanvas = $state<HTMLCanvasElement | null>(null);

  $effect(() => {
    if (!tokenOut || scanning || !qrCanvas) return;
    QrCreator.render(
      { text: tokenOut, radius: 0, ecLevel: 'L', fill: '#000000', background: '#7fffd4', size: 184 },
      qrCanvas,
    );
  });

  async function startHost() {
    busy = true;
    err = '';
    role = 'host';
    try {
      tokenOut = await onCreateOffer();
    } catch {
      err = tr(store.lang, 'web.offline.bad');
    } finally {
      busy = false;
    }
  }

  async function submitToken(raw: string) {
    const clean = raw.trim();
    if (!clean) return;
    busy = true;
    err = '';
    try {
      if (role === 'host') {
        await onApplyAnswer(clean);
      } else {
        tokenOut = await onAcceptOffer(clean);
      }
      pasteIn = '';
      scanning = false;
    } catch {
      err = tr(store.lang, 'web.offline.bad');
    } finally {
      busy = false;
    }
  }

  async function copyOut() {
    if (!tokenOut) return;
    await navigator.clipboard?.writeText(tokenOut).catch(() => {});
    store.showToast(tr(store.lang, 'web.offline.copied'));
  }
</script>

<div class="wrap">
  <span class="badge">{tr(store.lang, 'web.offline.badge')}</span>

  {#if role === 'pick'}
    <p class="note">{tr(store.lang, 'web.offline.lead')}</p>
    <div class="role-row">
      <button type="button" class="primary" onclick={startHost}>{tr(store.lang, 'web.offline.start')}</button>
      <button type="button" class="secondary" onclick={() => { role = 'join'; err = ''; tokenOut = ''; }}>
        {tr(store.lang, 'web.offline.join')}
      </button>
    </div>
  {:else if role === 'host'}
    <p class="note">{tr(store.lang, 'web.offline.step1')}</p>
    {#if tokenOut && !scanning}
      <div class="qr-plate"><canvas bind:this={qrCanvas} width="184" height="184"></canvas></div>
      <div class="btn-row">
        <button type="button" class="ghost" onclick={copyOut}>
          <Icon name="copy" size={15} />
          <span>{tr(store.lang, 'web.offline.copy')}</span>
        </button>
        <button type="button" class="ghost" onclick={() => (scanning = true)}>
          <Icon name="qr" size={15} />
          <span>{tr(store.lang, 'web.qr.scan')}</span>
        </button>
      </div>
    {:else if scanning}
      <QrScanner acceptRaw onCode={(v) => submitToken(v)} onFallbackCode={() => (scanning = false)} />
      <button type="button" class="ghost" onclick={() => (scanning = false)}>{tr(store.lang, 'web.qr.stop')}</button>
    {/if}
    <p class="note">{tr(store.lang, 'web.offline.step2')}</p>
    <form class="paste-form" onsubmit={(e) => { e.preventDefault(); submitToken(pasteIn); }}>
      <input type="text" class="input" placeholder={tr(store.lang, 'web.offline.paste')} bind:value={pasteIn} />
      <button type="submit" class="primary sm" disabled={busy || !pasteIn.trim()}>{tr(store.lang, 'web.offline.apply')}</button>
    </form>
  {:else}
    {#if !tokenOut}
      <p class="note">{tr(store.lang, 'web.offline.joinStep1')}</p>
      {#if scanning}
        <QrScanner acceptRaw onCode={(v) => submitToken(v)} onFallbackCode={() => (scanning = false)} />
      {/if}
      <div class="btn-row">
        <button type="button" class="ghost" onclick={() => (scanning = !scanning)}>
          <Icon name="qr" size={15} />
          <span>{tr(store.lang, scanning ? 'web.qr.stop' : 'web.qr.scan')}</span>
        </button>
      </div>
      <form class="paste-form" onsubmit={(e) => { e.preventDefault(); submitToken(pasteIn); }}>
        <input type="text" class="input" placeholder={tr(store.lang, 'web.offline.paste')} bind:value={pasteIn} />
        <button type="submit" class="primary sm" disabled={busy || !pasteIn.trim()}>{tr(store.lang, 'web.offline.apply')}</button>
      </form>
    {:else}
      <p class="note">{tr(store.lang, 'web.offline.joinStep2')}</p>
      <div class="qr-plate"><canvas bind:this={qrCanvas} width="184" height="184"></canvas></div>
      <button type="button" class="ghost" onclick={copyOut}>
        <Icon name="copy" size={15} />
        <span>{tr(store.lang, 'web.offline.copy')}</span>
      </button>
    {/if}
  {/if}

  {#if err}<p class="err" role="alert">{err}</p>{/if}
</div>

<style>
  .wrap { width: 100%; display: flex; flex-direction: column; align-items: center; gap: 10px; }
  .badge {
    padding: 4px 10px; border-radius: var(--radius-chip); border: 1px solid var(--edge-quiet);
    background: var(--pick); color: var(--main); font-size: 12px; font-weight: 700;
  }
  .note { margin: 0; color: var(--text-dim); font-size: 12px; text-align: center; }
  .role-row, .btn-row { display: flex; flex-wrap: wrap; justify-content: center; gap: 8px; width: 100%; }
  .qr-plate { background: var(--main); padding: 16px; border-radius: var(--radius-control); line-height: 0; }
  .paste-form { width: 100%; display: flex; gap: 8px; }
  .input {
    flex: 1; min-height: var(--target); padding: 0 10px; border-radius: var(--radius-chip);
    border: 1px solid var(--edge); background: var(--well); font-size: 13px;
  }
  .input:focus { border-color: var(--main); }
  .primary, .secondary {
    min-height: var(--target); padding: 0 16px; border-radius: var(--radius-control);
    font-weight: 700; font-size: 13px; flex: 1 1 120px;
  }
  .primary.sm { flex: none; }
  .primary { background: var(--main); color: var(--on-main); }
  .primary:hover:not(:disabled) { background: var(--main-hover); }
  .secondary { background: var(--well); color: var(--text); border: 1px solid var(--edge-quiet); }
  .secondary:hover { border-color: var(--main); }
  .ghost {
    display: inline-flex; align-items: center; gap: 6px; min-height: var(--target);
    padding: 0 12px; border-radius: var(--radius-chip); color: var(--text-dim); font-size: 13px;
  }
  .ghost:hover { color: var(--text); background: var(--well); }
  .err { margin: 0; color: var(--danger); font-size: 12px; text-align: center; }
</style>
