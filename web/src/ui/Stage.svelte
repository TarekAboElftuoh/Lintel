<script lang="ts">
  import { onMount } from 'svelte';
  import { store } from '../state/app.svelte';
  import { fill, tr } from '../i18n/strings';
  import { formatSpeed, own } from '../i18n/bidi';
  import { cssInk } from '../fibre/tone';
  import { FibreRenderer } from '../fibre/gl';
  import { reducedMotion } from './motion';
  import DeviceNode from './DeviceNode.svelte';
  import DevicePill from './DevicePill.svelte';

  let { onRenameSelf }: { onRenameSelf: (name: string) => void } = $props();

  let stageEl: HTMLElement | null = null;
  let wordsEl: HTMLElement | null = null;
  let canvasEl: HTMLCanvasElement | null = null;
  let width = $state(900);
  let height = $state(500);
  let renderer: FibreRenderer | null = null;
  const still = reducedMotion();

  let phase = $derived(store.shownPhase);
  let ended = $derived(phase === 'done' || phase === 'failed');
  let live = $derived(!ended && phase !== 'idle' && phase !== 'held' && phase !== 'pairing');
  let fast = $derived(live && phase !== 'waiting' && phase !== 'verifying');
  let gathered = $derived(live || (ended && store.peers.length > 0));
  let showWords = $derived(phase !== 'idle' && store.sheet !== 'sas');
  let shownPeers = $derived(store.peers.slice(0, 3));
  let tone = $derived(cssInk(phase, store.cancelPulse));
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
    switch (phase) {
      case 'held': return tr(l, 'state.held');
      case 'pairing': return tr(l, 'state.pairing.sas');
      case 'waiting': return fill(l, 'state.waiting', { name: pName });
      case 'active': return fill(l, store.receiving ? 'state.active.receive' : 'state.active.send', { name: pName });
      case 'degraded': return tr(l, 'state.degraded');
      case 'stalled': return tr(l, store.paused ? 'state.paused' : 'state.stalled');
      case 'verifying': return tr(l, 'state.verifying');
      case 'done': return tr(l, 'state.done');
      case 'failed': return tr(l, 'state.failed');
      default: return '';
    }
  });

  let subline = $derived.by(() => {
    const l = store.lang;
    if (phase === 'stalled') return store.paused ? '' : tr(l, 'sub.stalled');
    if (phase === 'done') {
      const pName = own(store.activePeerName || store.selectedPeer?.name || '');
      return fill(l, store.receiving ? 'sub.done.from' : 'sub.done.to', { name: pName });
    }
    if ((phase === 'active' || phase === 'degraded') && store.etaSec > 0) {
      const s = Math.ceil(store.etaSec);
      if (s < 60) return fill(l, 'eta.secs', { n: String(s) });
      if (s < 3600) return fill(l, 'eta.mins', { n: String(Math.ceil(s / 60)) });
      return fill(l, 'eta.hours', { n: String(Math.ceil(s / 3600)) });
    }
    return '';
  });

  function nodePos(slot: number, count: number): { x: number; y: number } {
    const open = height - (fast ? 180 : 64);
    const axis = Math.max(open * 0.5, 56);
    const step = count > 2 ? Math.min(width * 0.26, 300) : Math.min(width * 0.32, 380);
    const off = slot - (Math.max(count, slot + 1) - 1) / 2;
    const x = width / 2 + (gathered ? 0 : off * step * (store.rtl ? -1 : 1));
    const y = axis + (!gathered && count > 2 ? (slot === 1 ? 24 : -14) : 0);
    return { x, y };
  }

  // With Reduce Motion the light rests, so the line follows the transfer directly.
  $effect(() => {
    if (still) store.rail = store.progress;
  });

  $effect(() => {
    void phase; void store.paused; void store.cancels; void store.waves; void store.peers.length;
    renderer?.wake();
  });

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
          const wRect = showWords ? wordsEl?.getBoundingClientRect() : null;
          const top = rect?.top ?? 56;
          // Where each device is right now: the light stays tied to it while it moves.
          const nodes = shownPeers.map((p, i) => {
            const at = stageEl?.querySelector(`[data-peer="${CSS.escape(p.id)}"] .circle`)?.getBoundingClientRect();
            const pos = at ? { x: at.left + at.width / 2, y: at.top + at.height / 2 - top } : nodePos(i, shownPeers.length);
            return { x: pos.x, y: top + pos.y, nameWidth: 120, tied: true };
          });
          const peerIdx = Math.max(0, shownPeers.findIndex((p) => p.id === store.selectedPeer?.id));
          const spd = store.paused ? 0 : store.speedBps;
          return {
            phase: store.shownPhase, rtl: store.rtl, receiving: store.receiving, progress: store.progress,
            speed: [spd, spd, spd, spd], broken: [false, false, false, false],
            waves: store.waves, cancels: store.cancels, stageTop: top, stageHeight: rect?.height ?? height,
            nodes, peerSlot: peerIdx, litSlot: peerIdx,
            calm: wRect
              ? { x: wRect.left, y: wRect.top - (fast ? 110 : 0), w: wRect.width, h: wRect.height + (fast ? 110 : 0) }
              : { x: 0, y: 0, w: 0, h: 0 },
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

<main
  bind:this={stageEl}
  class="stage"
  style="--tone: {tone};"
  data-phase={phase}
  data-paused={store.paused ? '1' : '0'}
  data-cancelled={store.cancelPulse ? '1' : '0'}
  data-transferred-bytes={store.transferredBytes}
  data-tone={tone}
>
  {#each shownPeers as peer, idx (peer.id)}
    {@const pos = nodePos(idx, shownPeers.length)}
    {@const isSelected = store.selectedPeer?.id === peer.id}
    {#if (!gathered || isSelected) && !store.sasLocking}
      <DeviceNode {peer} selected={isSelected} {gathered} {tone} lang={store.lang} x={pos.x} y={pos.y} onSelect={() => handleNodeClick(peer.id)} />
    {/if}
  {/each}

  {#if fast}
    <div class="speed" dir="ltr" aria-label={`${speed.value} ${speed.unit}, ${pct}`}>
      <div class="digits numeric" class:held-digits={store.paused}>{speed.value}</div>
      <div class="meta numeric">
        <span class="unit">{speed.unit}</span>
        <span class="dot" aria-hidden="true"></span>
        <span>{pct}</span>
      </div>
    </div>
  {/if}

  {#if showWords}
    <section bind:this={wordsEl} class="words" aria-live="polite">
      <h2>{headline}</h2>
      {#if subline}<p class="sub">{subline}</p>{/if}
    </section>
  {:else}
    <div class="self-anchor">
      <DevicePill onRename={onRenameSelf} statusText={statusPill.text} live={statusPill.live} />
    </div>
  {/if}

  {#if phase === 'held'}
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
  .self-anchor {
    position: absolute; left: 50%; bottom: 4px; transform: translateX(-50%); z-index: 3;
    display: flex; justify-content: center; width: max-content; max-width: calc(100% - 24px);
  }
  .speed { position: absolute; left: 0; right: 0; bottom: 72px; display: flex; flex-direction: column; align-items: center; pointer-events: none; }
  .digits { transform: translateX(-0.026em); font-size: clamp(64px, min(11vw, 23vh), 120px); line-height: 0.82; letter-spacing: -0.045em; color: var(--text); transition: color var(--fade-ms) var(--ease); }
  .digits.held-digits { color: var(--tone); }
  .meta { display: flex; align-items: center; gap: 10px; margin-top: 8px; font-size: 15px; }
  .unit { color: var(--tone); transition: color var(--fade-ms) var(--ease); }
  .dot { width: 3px; height: 3px; border-radius: 50%; background: var(--unlit); }
  .words {
    position: absolute; left: 50%; bottom: 6px; transform: translateX(-50%);
    width: min(calc(100% - 32px), var(--column)); text-align: center; pointer-events: none;
    /* The room stays when the second line is empty, so nothing jumps. */
    min-height: 50px;
  }
  h2 { margin: 0; font-size: 20px; font-weight: 700; line-height: 1.22; }
  .sub { margin: 4px 0 0; color: var(--text-dim); font-size: 14px; }
  .drop-veil {
    position: fixed; inset: 16px; z-index: 50; display: grid; place-items: center;
    background: rgba(0, 0, 0, 0.82); border: 1px solid var(--main); border-radius: var(--radius-sheet);
    pointer-events: none;
  }
  .drop-frame { display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 24px; text-align: center; }
  .drop-frame strong { font-size: 20px; color: var(--main); }
  .drop-frame span { font-size: 14px; color: var(--text-dim); }
</style>
