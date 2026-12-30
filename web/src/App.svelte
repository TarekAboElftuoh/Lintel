<script lang="ts">
  import { onMount } from 'svelte';
  import { store, type ConflictPolicy } from './state/app.svelte';
  import Splash from './ui/Splash.svelte';
  import TopBar from './ui/TopBar.svelte';
  import Stage from './ui/Stage.svelte';
  import Dock from './ui/Dock.svelte';
  import ConnectSheet from './ui/sheets/ConnectSheet.svelte';
  import SasSheet from './ui/sheets/SasSheet.svelte';
  import OfferSheet from './ui/sheets/OfferSheet.svelte';
  import SettingsSheet from './ui/sheets/SettingsSheet.svelte';
  import HistorySheet from './ui/sheets/HistorySheet.svelte';
  import DeviceSheet from './ui/sheets/DeviceSheet.svelte';
  import AboutSheet from './ui/sheets/AboutSheet.svelte';
  import { WebSessionController } from './rtc/controller';

  let fileInput: HTMLInputElement | null = null;
  let controller: WebSessionController | null = null;

  onMount(() => {
    store.setLang(store.lang);
    controller = new WebSessionController();
    controller.start();
    return () => controller?.destroy();
  });

  function onDrop(e: DragEvent) {
    e.preventDefault();
    if (store.phase === 'held') store.phase = 'idle';
    if (e.dataTransfer?.files?.length) store.addFiles(e.dataTransfer.files);
  }

  function onDragOver(e: DragEvent) {
    e.preventDefault();
    if (store.phase === 'idle') store.phase = 'held';
  }

  function onDragLeave(e: DragEvent) {
    if (e.relatedTarget === null && store.phase === 'held') store.phase = 'idle';
  }
</script>

<svelte:window ondragover={onDragOver} ondragleave={onDragLeave} ondrop={onDrop} />

<div class="shell">
  <TopBar />
  <Stage />
  <Dock
    onPick={() => fileInput?.click()}
    onSend={() => controller?.sendTray()}
    onPause={() => controller?.togglePause()}
    onCancel={() => controller?.cancelTransfer()}
    onReset={() => controller?.resetDone()}
  />
</div>

<input
  bind:this={fileInput}
  type="file"
  multiple
  hidden
  onchange={(e) => {
    const el = e.currentTarget;
    if (el.files?.length) store.addFiles(el.files);
    el.value = '';
  }}
/>

{#if store.sheet === 'connect'}
  <ConnectSheet
    onPairNearby={(id) => controller?.connectToPeer(id)}
    onCreateRoom={() => controller?.createRoom()}
    onJoinRoom={(code) => controller?.joinRoom(code)}
  />
{:else if store.sheet === 'sas'}
  <SasSheet
    onAnswer={(ok) => controller?.answerSas(ok)}
    onRename={(id, name) => controller?.renamePeer(id, name)}
    onUnpair={(id) => controller?.unpairPeer(id)}
  />
{:else if store.sheet === 'offer'}
  <OfferSheet onAnswer={(ok, conflict: ConflictPolicy) => controller?.answerOffer(ok, conflict)} />
{:else if store.sheet === 'settings'}
  <SettingsSheet onUnpair={(id) => controller?.unpairPeer(id)} />
{:else if store.sheet === 'history'}
  <HistorySheet />
{:else if store.sheet === 'device'}
  <DeviceSheet
    onSend={() => controller?.sendTray()}
    onPick={() => fileInput?.click()}
    onSendClipboard={() => controller?.sendClipboard()}
    onRename={(id, name) => controller?.renamePeer(id, name)}
    onUnpair={(id) => controller?.unpairPeer(id)}
  />
{:else if store.sheet === 'about'}
  <AboutSheet />
{/if}

{#if store.toast}
  <div class="toast" role="status">{store.toast}</div>
{/if}

{#if store.splash}
  <Splash onDone={() => (store.splash = false)} />
{/if}

<style>
  .shell {
    position: relative;
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  .toast {
    position: fixed;
    bottom: 148px;
    left: 50%;
    transform: translateX(-50%);
    z-index: 40;
    padding: 8px 16px;
    border-radius: var(--radius-chip);
    border: 1px solid var(--edge-quiet);
    background: var(--well);
    color: var(--main);
    font-size: 13px;
    font-weight: 600;
  }
</style>
