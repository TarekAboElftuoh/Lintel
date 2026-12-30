<script lang="ts">
  import { onMount } from 'svelte';
  import { store } from '../state/app.svelte';
  import { fill, tr } from '../i18n/strings';
  import { formatSpeed, own } from '../i18n/bidi';
  import { cssInk } from '../fibre/tone';
  import { FibreRenderer } from '../fibre/gl';
  import DeviceNode from './DeviceNode.svelte';
  import DevicePill from './DevicePill.svelte';

  let { onRenameSelf }: { onRenameSelf: (name: string) => void } = $props();

  let stageEl: HTMLElement | null = null;
  let wordsEl: HTMLElement | null = null;
  let canvasEl: HTMLCanvasElement | null = null;
  let width = $state(900);
  let height = $state(500);
  let renderer: FibreRenderer | null = null;

  let ended = $derived(store.phase === 'done' || store.phase === 'failed');
  let live = $derived(!ended && store.phase !== 'idle' && store.phase !== 'held' && store.phase !== 'pairing');
  let fast = $derived(live && store.phase !== 'waiting' && store.phase !== 'verifying');
  let gathered = $derived(live || (ended && store.peers.length > 0));
  let shownPeers = $derived(store.peers.slice(0, 3));
  let tone = $derived(cssInk(store.phase));
  let speed = $derived(formatSpeed(store.paused ? 0 : store.speedBps));
  let pct = $derived(`${Math.round(store.progress * 100)}%`);

  let statusPill = $derived.by(() => {
    const l = store.lang;
    const lane = store.selectedPeer?.lane ?? store.activeLane;
    if (store.selectedPeer?.connected && lane) {
      if (lane === 'lan') return { text: tr(l, 'web.lane.lan'), live: true };
      if (lane === 'relay') return { text: tr(l, 'web.lane.relay'), live: true };
      return { text: tr(l, 'web.lane.wan'), live: true };
    }
    if (store.signalOnline) return { text: tr(l, 'web.status.radar'), live: true };
    return { text: tr(l, 'web.status.offline'), live: false };
  });

  let headline = $derived.by(() => {
    const l = store.lang;
    const pName = own(store.activePeerName || store.selectedPeer?.name || '');
    switch (store.phase) {
      case 'held': return tr(l, 'state.held');
      case 'pairing': return tr(l, 'state.pairing.sas');
      case 'waiting': return fill(l, 'state.waiting', { name: pName });
      case 'active': return fill(l, store.receiving ? 'state.active.receive' : 'state.active.send', { name: pName });
      case 'degraded': return tr(l, 'state.degraded');
      case 'stalled': return tr(l, 'state.stalled');
      case 'verifying': return tr(l, 'state.verifying');
      case 'done': return tr(l, 'state.done');
      case 'failed': return tr(l, 'state.failed');
      default: return tr(l, 'state.idle');
    }
  });

  let subline = $derived.by(() => {
    const l = store.lang;
    if (store.phase === 'idle') {
      if (store.nearby.length > 0) return tr(l, 'sub.nearby');
      return store.peers.length > 0 ? tr(l, 'web.dock.pasteHint') : tr(l, 'web.radar.empty');
    }
    if (store.phase === 'stalled') return tr(l, 'sub.stalled');
    if (store.phase === 'done') {
      const pName = own(store.activePeerName || store.selectedPeer?.name || '');
      return fill(l, store.receiving ? 'sub.done.from' : 'sub.done.to', { name: pName });
    }
    if ((store.phase === 'active' || store.phase === 'degraded') && store.etaSec > 0) {
      const s = Math.ceil(store.etaSec);
      if (s < 60) return fill(l, 'eta.secs', { n: String(s) });
      if (s < 3600) return fill(l, 'eta.mins', { n: String(Math.ceil(s / 60)) });
      return fill(l, 'eta.hours', { n: String(Math.ceil(s / 3600)) });
    }
    return '';
  });

  function nodePos(slot: number, count: number): { x: number; y: number } {
    const open = height - (fast ? 190 : 88);
    const axis = Math.max(open * 0.52, 56);
    const step = count > 2 ? Math.min(width * 0.26, 300) : Math.min(width * 0.32, 380);
    const off = slot - (Math.max(count, slot + 1) - 1) / 2;
    const x = width / 2 + (gathered ? 0 : off * step * (store.rtl ? -1 : 1));
    const y = axis + (!gathered && count > 2 ? (slot === 1 ? 24 : -14) : 0);
    return { x, y };
  }

  onMount(() => {
    const ro = new ResizeObserver(() => {
      if (!stageEl) return;
      width = stageEl.clientWidth;
      height = stageEl.clientHeight;
    });
    if (stageEl) ro.observe(stageEl);

    if (canvasEl) {
      renderer = new FibreRenderer(
        canvasEl,
        () => {
          const rect = stageEl?.getBoundingClientRect();
          const wRect = wordsEl?.getBoundingClientRect();
          const top = rect?.top ?? 52;
          const nodes = shownPeers.map((_, i) => {
            const pos = nodePos(i, shownPeers.length);
            return { x: pos.x, y: top + pos.y, nameWidth: 120, tied: true };
          });
          const peerIdx = Math.max(0, shownPeers.findIndex((p) => p.id === store.selectedPeer?.id));
          return {
            phase: store.phase, rtl: store.rtl, receiving: store.receiving, progress: store.progress,
            speed: [store.speedBps, 0, 0, 0], broken: [false, false, false, false],
            waves: store.waves, cancels: store.cancels, stageTop: top, stageHeight: rect?.height ?? height,
            nodes, peerSlot: peerIdx, litSlot: peerIdx,
            calm: {
              x: wRect?.left ?? width * 0.25, y: wRect?.top ?? height - 90,
              w: wRect?.width ?? width * 0.5, h: (wRect?.height ?? 64) + (fast ? 110 : 0),
            },
          };
        },
        (rail) => { store.rail = rail; },
      );
    }

    return () => { ro.disconnect(); renderer?.destroy(); };
  });

  function handleNodeClick(id: string) {
    if (store.selectedPeerId === id) store.sheet = 'device';
    else store.selectedPeerId = id;
  }
</script>

<canvas bind:this={canvasEl} class="fibre-canvas" aria-hidden="true"></canvas>

<main bind:this={stageEl} class="stage">
  <div class="status-strip">
    <div class="route-pill" role="status">
      <span class="dot-live" class:on={statusPill.live} aria-hidden="true"></span>
      <span class="route-txt">{statusPill.text}</span>
    </div>
    <div class="mob-pill">
      <DevicePill compact onRename={onRenameSelf} />
    </div>
  </div>

  {#each shownPeers as peer, idx (peer.id)}
    {@const pos = nodePos(idx, shownPeers.length)}
    {@const isSelected = store.selectedPeer?.id === peer.id}
    {#if !gathered || isSelected}
      <DeviceNode {peer} selected={isSelected} {gathered} {tone} lang={store.lang} x={pos.x} y={pos.y} onSelect={() => handleNodeClick(peer.id)} />
    {/if}
  {/each}

  {#if fast}
    <div class="speed" dir="ltr" aria-label={`${speed.value} ${speed.unit}, ${pct}`}>
      <div class="digits numeric">{speed.value}</div>
      <div class="meta numeric">
        <span class="unit">{speed.unit}</span>
        <span class="dot" aria-hidden="true"></span>
        <span>{pct}</span>
      </div>
    </div>
  {/if}

  <section bind:this={wordsEl} class="words" aria-live="polite">
    <h1 class:live>{headline}</h1>
    <p class="sub">{subline}</p>
  </section>

  {#if store.phase === 'held'}
    <div class="drop-veil" aria-hidden="true">
      <div class="drop-frame">
        <strong>{tr(store.lang, 'web.drop.title')}</strong>
        <span>{tr(store.lang, 'web.drop.sub')}</span>
      </div>
    </div>
  {/if}
</main>

<style>
  .fibre-canvas { position: fixed; inset: 0; width: 100%; height: 100%; z-index: 0; pointer-events: none; }
  .stage { position: relative; z-index: 1; flex: 1; width: 100%; overflow: hidden; }
  .status-strip {
    position: absolute; top: 6px; inset-inline: 12px; z-index: 3;
    display: flex; flex-wrap: wrap; align-items: center; justify-content: center; gap: 8px;
    pointer-events: none;
  }
  .status-strip > * { pointer-events: auto; }
  .route-pill {
    display: inline-flex; align-items: center; gap: 8px; max-width: 100%;
    padding: 5px 12px; border-radius: 999px; border: 1px solid var(--hairline);
    background: var(--well); color: var(--text-dim); font-size: 12px; font-weight: 600;
  }
  .route-txt { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dot-live { width: 7px; height: 7px; border-radius: 50%; background: var(--unlit); flex: none; }
  .dot-live.on { background: var(--main); }
  .mob-pill { display: none; }
  .speed { position: absolute; left: 0; right: 0; bottom: 78px; display: flex; flex-direction: column; align-items: center; pointer-events: none; }
  .digits { font-size: clamp(64px, min(11vw, 23vh), 120px); line-height: 0.82; letter-spacing: -0.045em; color: var(--text); }
  .meta { display: flex; align-items: center; gap: 10px; margin-top: 8px; font-size: 16px; }
  .unit { color: var(--main); }
  .dot { width: 3px; height: 3px; border-radius: 50%; background: var(--unlit); }
  .words {
    position: absolute; left: 50%; bottom: 6px; transform: translateX(-50%);
    width: min(calc(100% - 32px), 620px); text-align: center; pointer-events: none;
  }
  h1 { margin: 0; font-size: clamp(20px, 2.4vw, 24px); font-weight: 700; line-height: 1.22; }
  h1.live { font-size: clamp(18px, 2vw, 22px); }
  .sub { margin: 4px 0 0; min-height: 22px; color: var(--text-dim); font-size: 14px; }
  .drop-veil {
    position: fixed; inset: 16px; z-index: 50; display: grid; place-items: center;
    background: rgba(0, 0, 0, 0.82); border: 1px solid var(--main); border-radius: var(--radius-sheet);
    pointer-events: none;
  }
  .drop-frame { display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 24px; text-align: center; }
  .drop-frame strong { font-size: 20px; color: var(--main); }
  .drop-frame span { font-size: 14px; color: var(--text-dim); }
  @media (max-width: 720px) {
    .mob-pill { display: inline-flex; }
  }
</style>
