<script lang="ts">
  import { onMount } from 'svelte';
  import { store, type ConflictPolicy } from './state/app.svelte';
  import { release } from './state/release.svelte';
  import { tr } from './i18n/strings';
  import { collectDroppedFiles, fromFileList, type QueuedFile } from './storage/files';
  import { parseRoomInput } from './rtc/room-parse';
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
  import OnboardingSheet from './ui/sheets/OnboardingSheet.svelte';
  import TextSheet from './ui/sheets/TextSheet.svelte';
  import ReceivedClipCard from './ui/ReceivedClipCard.svelte';
  import { WebSessionController } from './rtc/controller';

  let fileInput: HTMLInputElement | null = null;
  let folderInput: HTMLInputElement | null = null;
  let controller: WebSessionController | null = null;
  const joinedByDeepLink = typeof window !== 'undefined' && Boolean(parseRoomInput(window.location.href));
  if (joinedByDeepLink) store.splash = false;

  onMount(() => {
    controller = new WebSessionController();
    controller.start();
    release.load();
    return () => controller?.destroy();
  });

  function onSplashDone() {
    store.splash = false;
    if (!joinedByDeepLink && store.sheet === 'none' && !store.sas && store.shouldShowOnboarding()) {
      store.sheet = 'onboarding';
    }
  }

  function queueAndPrompt(items: QueuedFile[]) {
    if (!items.length) return;
    store.addQueuedFiles(items);
    if (!store.selectedPeer?.connected && store.sheet === 'none') {
      store.sheet = 'connect';
    }
  }

  async function onDrop(e: DragEvent) {
    e.preventDefault();
    if (store.phase === 'held') store.phase = 'idle';
    if (e.dataTransfer) queueAndPrompt(await collectDroppedFiles(e.dataTransfer));
  }

  function onDragOver(e: DragEvent) {
    e.preventDefault();
    if (store.phase === 'idle') store.phase = 'held';
  }

  function onDragLeave(e: DragEvent) {
    if (e.relatedTarget === null && store.phase === 'held') store.phase = 'idle';
  }

  function onPaste(e: ClipboardEvent) {
    const tag = (e.target as HTMLElement | null)?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA') return;
    const files = Array.from(e.clipboardData?.files ?? []);
    if (files.length > 0) {
      e.preventDefault();
      queueAndPrompt(fromFileList(files));
      store.showToast(tr(store.lang, 'web.clip.pasted'));
      return;
    }
    const text = e.clipboardData?.getData('text/plain')?.trim();
    if (text && store.selectedPeer?.connected) {
      e.preventDefault();
      controller?.sendText(text);
    }
  }
</script>

<svelte:window ondragover={onDragOver} ondragleave={onDragLeave} ondrop={onDrop} onpaste={onPaste} />

<div class="shell" data-connected-count={store.connectedCount}>
  <TopBar />
  <Stage onRenameSelf={(n) => controller?.renameSelf(n)} />
  <Dock
    onPick={() => fileInput?.click()}
    onPickFolder={() => folderInput?.click()}
    onSend={() => controller?.sendTray()}
    onPause={() => controller?.togglePause()}
    onCancel={() => controller?.cancelTransfer()}
    onReset={() => controller?.resetDone()}
  />
</div>

<input bind:this={fileInput} type="file" multiple hidden onchange={(e) => {
  const el = e.currentTarget;
  if (el.files?.length) queueAndPrompt(fromFileList(el.files));
  el.value = '';
}} />
<input bind:this={folderInput} type="file" webkitdirectory multiple hidden onchange={(e) => {
  const el = e.currentTarget;
  if (el.files?.length) queueAndPrompt(fromFileList(el.files));
  el.value = '';
}} />

<div class="veil" class:on={store.sheet !== 'none'} aria-hidden="true"></div>

{#if store.sheet === 'connect'}
  <ConnectSheet
    onPairNearby={(id) => controller?.connectToPeer(id)}
    onCreateRoom={() => controller?.createRoom()}
    onJoinRoom={(code) => controller?.joinRoom(code)}
    onRetry={(turn) => controller?.retryConnection(turn)}
    onCreateOfflineOffer={() => controller!.createOfflineOffer()}
    onAcceptOfflineOffer={(t) => controller!.acceptOfflineOffer(t)}
    onApplyOfflineAnswer={(t) => controller!.applyOfflineAnswer(t)}
  />
{:else if store.sheet === 'sas'}
  <SasSheet onAnswer={(ok) => controller?.answerSas(ok)} onRename={(id, name) => controller?.renamePeer(id, name)} onUnpair={(id) => controller?.unpairPeer(id)} />
{:else if store.sheet === 'offer'}
  <OfferSheet onAnswer={(ok, conflict: ConflictPolicy) => controller?.answerOffer(ok, conflict)} />
{:else if store.sheet === 'settings'}
  <SettingsSheet onUnpair={(id) => controller?.unpairPeer(id)} onRenameSelf={(n) => controller?.renameSelf(n)} />
{:else if store.sheet === 'history'}
  <HistorySheet />
{:else if store.sheet === 'device'}
  <DeviceSheet onSend={() => controller?.sendTray()} onPick={() => fileInput?.click()} onSendClipboard={() => controller?.sendClipboard()} onRename={(id, name) => controller?.renamePeer(id, name)} onUnpair={(id) => controller?.unpairPeer(id)} />
{:else if store.sheet === 'about'}
  <AboutSheet />
{:else if store.sheet === 'onboarding'}
  <OnboardingSheet />
{:else if store.sheet === 'text'}
  <TextSheet onSendText={(t) => controller?.sendText(t)} onSendImage={(b) => controller?.sendImage(b)} />
{/if}

<ReceivedClipCard />

{#if store.toast}
  <div class="toast" role="status">{store.toast}</div>
{/if}

{#if store.splash}
  <Splash onDone={onSplashDone} />
{/if}

<style>
  .shell { position: relative; width: 100%; height: 100%; display: flex; flex-direction: column; }
  /* One dimming for all sheets, so it stays while one follows another. */
  .veil {
    position: fixed; inset: 0; z-index: 29; background: rgba(0, 0, 0, 0.72);
    opacity: 0; pointer-events: none; transition: opacity 140ms ease-out;
  }
  .veil.on { opacity: 1; transition-duration: var(--sheet-ms); }
  .toast {
    position: fixed; bottom: 156px; left: 50%; transform: translateX(-50%); z-index: 40;
    padding: 8px 16px; border-radius: var(--radius-chip); border: 1px solid var(--edge-quiet);
    background: var(--well); color: var(--main); font-size: 13px; font-weight: 700;
    max-width: calc(100vw - 32px); text-align: center;
  }
</style>
