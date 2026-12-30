<script lang="ts">
  /** Mirrors v2.1.0 ui/sheets/frame.slint: flat black, 1px hairline, 1px top mint highlight, top ending ArmButton. */
  import type { Snippet } from 'svelte';
  import { onMount } from 'svelte';
  import { store } from '../../state/app.svelte';
  import { tr } from '../../i18n/strings';
  import Icon from '../Icon.svelte';
  import ArmButton from '../ArmButton.svelte';

  let {
    title,
    width = 560,
    closable = true,
    backdropCloses = true,
    endingLabel = '',
    onEnding,
    onClose,
    children,
  }: {
    title: string;
    width?: number;
    closable?: boolean;
    backdropCloses?: boolean;
    endingLabel?: string;
    onEnding?: () => void;
    onClose?: () => void;
    children: Snippet;
  } = $props();

  function close() {
    if (!closable) return;
    if (onClose) onClose();
    else store.sheet = 'none';
  }

  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && closable) close();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });
</script>

<div class="overlay" role="dialog" aria-modal="true" aria-label={title}>
  <button
    type="button"
    class="backdrop"
    aria-label={tr(store.lang, 'close')}
    tabindex="-1"
    onclick={() => {
      if (closable && backdropCloses) close();
    }}
  ></button>

  <div class="card" style="max-width: {width}px;">
    <div class="top-light" aria-hidden="true"></div>
    <header class="head">
      <h2>{title}</h2>
      <div class="head-end">
        {#if endingLabel && onEnding}
          <ArmButton label={endingLabel} sure={tr(store.lang, 'sure')} compact onConfirm={onEnding} />
        {/if}
        {#if closable}
          <button type="button" class="xbtn" aria-label={tr(store.lang, 'close')} onclick={close}>
            <Icon name="close" size={20} />
          </button>
        {/if}
      </div>
    </header>
    <div class="body">
      {@render children()}
    </div>
  </div>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 30;
    display: grid;
    place-items: center;
    padding: 48px 16px 16px;
  }
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.72);
    animation: fade-in var(--sheet-ms) ease-out;
  }
  .card {
    position: relative;
    z-index: 1;
    width: 100%;
    max-height: calc(100dvh - 68px);
    display: flex;
    flex-direction: column;
    background: var(--canvas);
    border: 1px solid var(--hairline);
    border-radius: var(--radius-sheet);
    overflow: hidden;
    animation: card-in var(--sheet-ms) var(--ease);
  }
  .top-light {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 1px;
    background: linear-gradient(90deg, transparent 4%, rgba(127, 255, 212, 0.2) 30%, #e0fff6 62%, transparent 96%);
    pointer-events: none;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-s);
    min-height: var(--target);
    padding: var(--space-m) var(--space-xl) var(--space-s);
    flex: none;
  }
  h2 {
    margin: 0;
    font-size: 20px;
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .head-end {
    display: flex;
    align-items: center;
    gap: var(--space-s);
  }
  .xbtn {
    width: var(--target);
    height: var(--target);
    display: grid;
    place-items: center;
    border-radius: var(--radius-chip);
    color: var(--text-dim);
  }
  .xbtn:hover {
    color: var(--text);
    background: var(--well);
  }
  .body {
    overflow-y: auto;
    padding: 0 var(--space-xl) var(--space-xl);
    display: flex;
    flex-direction: column;
    gap: var(--space-m);
  }
  @keyframes fade-in {
    from { opacity: 0; }
    to { opacity: 1; }
  }
  @keyframes card-in {
    from { opacity: 0; transform: translateY(12px); }
    to { opacity: 1; transform: translateY(0); }
  }
  @media (max-width: 420px) {
    .overlay {
      padding: 36px 12px 12px;
    }
    .head {
      padding: var(--space-m) var(--space-l) var(--space-s);
    }
    .body {
      padding: 0 var(--space-l) var(--space-l);
    }
  }
</style>
