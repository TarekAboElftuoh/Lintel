<script lang="ts">
  import { store } from '../state/app.svelte';
  import { fill, tr } from '../i18n/strings';
  import { ellipsizeMiddle, formatBytes, formatSpeed, ltr, own } from '../i18n/bidi';
  import { cssInk } from '../fibre/tone';
  import Icon from './Icon.svelte';
  import ArmButton from './ArmButton.svelte';
  import NativeDownloads from './NativeDownloads.svelte';
  import Signature from './Signature.svelte';

  let {
    onPick,
    onPickFolder,
    onSend,
    onPause,
    onCancel,
    onReset,
  }: {
    onPick: () => void;
    onPickFolder: () => void;
    onSend: () => void;
    onPause: () => void;
    onCancel: () => void;
    onReset: () => void;
  } = $props();

  let phase = $derived(store.shownPhase);
  let ready = $derived(phase === 'idle' || phase === 'held' || phase === 'pairing');
  let ended = $derived(phase === 'done' || phase === 'failed');
  let live = $derived(!ready && !ended);
  let ink = $derived(cssInk(phase, store.cancelPulse));
  let isConnected = $derived(store.connectedCount > 0 && Boolean(store.selectedPeer?.connected));
  let sendLabel = $derived(
    store.tray.length > 0
      ? fill(store.lang, 'dock.send', { size: formatBytes(store.trayBytes) })
      : tr(store.lang, 'dock.send.empty'),
  );
  let laneLabel = $derived(
    store.activeLane === 'lan'
      ? tr(store.lang, 'web.lane.lan')
      : store.activeLane === 'wan'
        ? tr(store.lang, 'web.lane.wan')
        : tr(store.lang, 'web.lane.relay'),
  );
  let liveSpeed = $derived.by(() => {
    const sp = formatSpeed(store.paused ? 0 : store.speedBps);
    return ltr(`${sp.value} ${sp.unit}`);
  });
</script>

<footer class="dock">
  <div class="inner">
    <div
      class="rail"
      class:visible={!ready}
      role="progressbar"
      aria-label={tr(store.lang, 'dock.progress')}
      aria-valuenow={Math.round(store.progress * 100)}
      aria-valuemin="0"
      aria-valuemax="100"
    >
      <div class="fill" style="transform: scaleX({Math.max(0, Math.min(1, store.rail))}); background: {ink};"></div>
    </div>

    {#if (ready && store.tray.length > 0) || live || ended}
      <div class="strip">
        {#if ready && store.tray.length > 0}
          <div class="tray">
            {#each store.tray as item (item.id)}
              <div class="chip">
                <span class="bar"></span>
                <Icon name={item.kind} size={18} color="var(--main)" />
                <div class="chip-text">
                  <span class="chip-name">{own(ellipsizeMiddle(item.relPath, 22))}</span>
                  <span class="chip-size">{formatBytes(item.size)}</span>
                </div>
                <button
                  type="button"
                  class="rm"
                  aria-label={`${tr(store.lang, 'tray.remove.any')} ${item.name}`}
                  onclick={() => store.removeTray(item.id)}
                >
                  <Icon name="close" size={16} />
                </button>
              </div>
            {/each}
            <button type="button" class="add-more" onclick={onPick} aria-label={tr(store.lang, 'dock.add')}>
              <Icon name="plus" size={16} color="var(--main)" />
              <span>{tr(store.lang, 'dock.add')}</span>
            </button>
            <button type="button" class="add-more" onclick={onPickFolder} aria-label={tr(store.lang, 'web.dock.folder')}>
              <Icon name="folder" size={15} color="var(--main)" />
              <span>{tr(store.lang, 'web.dock.folder')}</span>
            </button>
          </div>
        {:else if live}
          <div class="route" class:rest={store.paused} style="--ink: {ink};">
            <div class="route-top">
              <Icon name={store.activeLane === 'lan' ? 'wifi' : 'direct'} size={16} />
              <span class="route-name">{laneLabel}</span>
            </div>
            <span class="route-speed numeric">{store.paused ? '' : liveSpeed}</span>
            <span class="route-bar"></span>
          </div>
        {:else if ended}
          <p class="end-note">{store.endNote}</p>
        {/if}
      </div>
    {/if}

    <div class="actions">
      {#if ready}
        <button
          type="button"
          class="primary"
          onclick={() => {
            if (store.tray.length === 0) onPick();
            else if (isConnected) onSend();
            else store.sheet = 'connect';
          }}
        >
          <Icon name="send" size={18} color="var(--on-main)" />
          <span>{sendLabel}</span>
        </button>
        {#if isConnected && store.selectedPeer?.filesOnly}
          <!-- Send is all there is to do. -->
        {:else if isConnected}
          <button type="button" class="secondary" onclick={() => (store.sheet = 'text')} aria-label={tr(store.lang, 'web.dock.text')}>
            <Icon name="text" size={17} color="var(--main)" />
            <span>{tr(store.lang, 'web.dock.text')}</span>
          </button>
        {:else}
          <button type="button" class="secondary" onclick={() => (store.sheet = 'connect')} aria-label={tr(store.lang, 'nav.connect')}>
            <Icon name="connect" size={17} color="var(--main)" />
            <span>{tr(store.lang, 'nav.connect')}</span>
          </button>
        {/if}
      {:else if live}
        <button type="button" class="secondary pair" class:paused-btn={store.paused} onclick={onPause}>
          {store.paused ? tr(store.lang, 'dock.resume') : tr(store.lang, 'dock.pause')}
        </button>
        <div class="stop"><ArmButton label={tr(store.lang, 'dock.cancel')} sure={tr(store.lang, 'dock.cancel.sure')} onConfirm={onCancel} /></div>
      {:else}
        <button type="button" class="primary" onclick={onReset}>{tr(store.lang, 'dock.again')}</button>
        <button type="button" class="secondary" onclick={() => (store.sheet = 'history')}>{tr(store.lang, 'nav.history')}</button>
      {/if}
    </div>
  </div>

  <div class="corner-bar">
    <NativeDownloads compact />
    <Signature compact />
  </div>
</footer>

<style>
  .dock {
    position: relative;
    z-index: 2;
    padding: 0 clamp(12px, 2.5vw, 24px) max(4px, env(safe-area-inset-bottom, 0px));
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .inner { max-width: var(--column); width: 100%; margin: 0 auto; display: flex; flex-direction: column; gap: 8px; }
  .rail { height: 2px; border-radius: 1px; background: var(--hairline); overflow: hidden; opacity: 0; transition: opacity var(--fade-ms) var(--ease); }
  .rail.visible { opacity: 1; }
  .fill { transform-origin: left; height: 100%; border-radius: 1px; transition: background var(--fade-ms) var(--ease); }
  :global([dir='rtl']) .fill { transform-origin: right; }
  .strip { min-height: 48px; display: flex; align-items: center; justify-content: center; overflow: hidden; }
  .tray { display: flex; align-items: center; gap: var(--space-l); overflow-x: auto; max-width: 100%; padding: 0 4px; }
  .chip { display: flex; align-items: center; gap: 8px; flex: none; }
  .bar { width: 2px; height: 30px; background: var(--main); }
  .chip-text { display: flex; flex-direction: column; max-width: 150px; }
  .chip-name { font-size: 13px; font-weight: 700; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chip-size { font-size: 12px; color: var(--text-dim); }
  .rm { width: var(--target); height: var(--target); display: grid; place-items: center; color: var(--text-dim); border-radius: var(--radius-chip); flex: none; }
  .rm:hover { color: var(--danger); }
  .add-more { display: inline-flex; align-items: center; gap: 6px; color: var(--main); font-weight: 700; font-size: 13px; flex: none; min-height: var(--target); padding: 0 8px; }
  .route { display: flex; flex-direction: column; align-items: center; }
  .route-top { display: flex; align-items: center; gap: 6px; color: var(--ink, var(--main)); font-weight: 700; font-size: 13px; transition: color var(--fade-ms) var(--ease); }
  .route.rest .route-top { color: var(--text-dim); }
  .route.rest .route-bar { visibility: hidden; }
  .route-speed { min-height: 17px; font-size: 12px; color: var(--text); }
  .route-bar { width: 96px; height: 2px; margin-top: 4px; border-radius: 1px; background: var(--ink, var(--main)); transition: background var(--fade-ms) var(--ease); }
  .end-note { margin: 0; font-size: 13px; color: var(--text-dim); }
  .actions { display: flex; flex-wrap: wrap; align-items: center; justify-content: center; gap: 8px; }
  .stop { display: grid; }
  .pair, .stop { min-width: 136px; }
  .primary, .secondary {
    display: inline-flex; align-items: center; justify-content: center; gap: 8px;
    min-height: var(--primary-h); padding: 0 20px; border-radius: var(--radius-control);
    font-weight: 700; font-size: 14px; white-space: nowrap;
  }
  .primary { background: var(--main); color: var(--on-main); min-width: clamp(120px, 32vw, 168px); }
  .primary:hover { background: var(--main-hover); }
  .secondary { background: var(--well); color: var(--text); border: 1px solid var(--edge-quiet); min-width: 88px; }
  .secondary.pair { min-width: 136px; }
  .secondary:hover { border-color: var(--main); }
  .secondary.paused-btn { border-color: var(--warn); color: var(--warn); }
  .corner-bar {
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 4px 8px;
    width: 100%; min-height: var(--target);
  }
  @media (max-width: 380px) {
    .dock { padding: 0 8px max(4px, env(safe-area-inset-bottom, 0px)); }
    .primary, .secondary { padding: 0 14px; }
    .secondary { min-width: 0; }
    .secondary.pair, .stop { min-width: 124px; }
    .tray { gap: 0; }
    .add-more { width: var(--target); justify-content: center; padding: 0; }
    .add-more span { display: none; }
  }
</style>
