<script lang="ts">
  import type { PeerInfo } from '../state/app.svelte';
  import { own } from '../i18n/bidi';
  import { tr, type Lang } from '../i18n/strings';
  import Icon from './Icon.svelte';
  import type { IconName } from './icons';

  let {
    peer,
    selected,
    gathered,
    tone,
    lang,
    x,
    y,
    onSelect,
  }: {
    peer: PeerInfo;
    selected: boolean;
    gathered: boolean;
    tone: string;
    lang: Lang;
    x: number;
    y: number;
    onSelect: () => void;
  } = $props();

  let laneLabel = $derived(
    peer.lane === 'lan'
      ? tr(lang, 'web.lane.lan')
      : peer.lane === 'wan'
        ? tr(lang, 'web.lane.wan')
        : peer.lane === 'relay'
          ? tr(lang, 'web.lane.relay')
          : tr(lang, 'connect.nearby'),
  );
  let iconName = $derived<IconName>(peer.kind === 'phone' ? 'phone' : peer.kind === 'laptop' ? 'laptop' : 'nearby');
</script>

<button
  type="button"
  class="node"
  class:selected
  class:gathered
  data-peer={peer.id}
  style="transform: translate({x}px, {y}px) translate(-50%, -22px); --tone: {tone};"
  disabled={gathered}
  aria-label={`${peer.name}. ${laneLabel}`}
  onclick={onSelect}
>
  <span class="ring" aria-hidden="true"></span>
  <span class="circle">
    <Icon name={iconName} size={20} color={selected ? 'var(--on-main)' : 'var(--text-dim)'} />
  </span>
  <span class="words">
    <span class="name">{own(peer.name)}</span>
    <span class="hint">{laneLabel}</span>
  </span>
</button>

<style>
  .node {
    position: absolute;
    left: 0;
    top: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    width: 156px;
    transition: transform 760ms var(--ease);
    animation: node-birth var(--emerge-ms) var(--ease) both;
  }
  .circle {
    width: var(--node);
    height: var(--node);
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: var(--canvas);
    border: 1px solid var(--edge);
    transition: background var(--aim-ms) var(--ease), border-color var(--aim-ms) var(--ease),
      transform var(--press-ms) var(--ease);
  }
  .node.selected .circle {
    background: var(--tone);
    border-color: var(--tone);
  }
  .node:hover:not(:disabled) .circle {
    border-color: var(--tone);
  }
  .node:active:not(:disabled) .circle {
    transform: scale(0.93);
  }
  .ring {
    position: absolute;
    top: 0;
    width: var(--node);
    height: var(--node);
    border-radius: 50%;
    border: 1px solid var(--main);
    pointer-events: none;
    animation: ring-out 930ms var(--ease) forwards;
  }
  .words {
    display: flex;
    flex-direction: column;
    align-items: center;
    width: 100%;
  }
  .name {
    font-weight: 700;
    font-size: 14px;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .hint {
    font-size: 12px;
    color: var(--text-dim);
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* On a very small screen the dock names the route while sending. */
  @media (max-width: 380px) {
    .node.gathered .hint { visibility: hidden; }
  }
  @keyframes node-birth {
    from { opacity: 0; }
    to { opacity: 1; }
  }
  @keyframes ring-out {
    from { transform: scale(1); opacity: 0.7; }
    to { transform: scale(2.5); opacity: 0; }
  }
</style>
