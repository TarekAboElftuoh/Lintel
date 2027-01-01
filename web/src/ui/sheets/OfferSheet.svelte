<script lang="ts">
  import { store, type ConflictPolicy } from '../../state/app.svelte';
  import { fill, tr } from '../../i18n/strings';
  import { ellipsizeMiddle, formatBytes, own } from '../../i18n/bidi';
  import SheetFrame from './SheetFrame.svelte';

  let { onAnswer }: { onAnswer: (accept: boolean, conflict: ConflictPolicy) => void } = $props();
  let conflict = $state<ConflictPolicy>(1);

  let summary = $derived.by(() => {
    const o = store.offer;
    if (!o) return '';
    if (o.entries === 1) {
      return fill(store.lang, 'offer.one', {
        title: own(ellipsizeMiddle(o.title, 36)),
        size: formatBytes(o.bytes),
      });
    }
    return fill(store.lang, 'offer.summary', {
      title: own(ellipsizeMiddle(o.title, 36)),
      count: String(o.entries),
      size: formatBytes(o.bytes),
    });
  });
</script>

{#if store.offer}
  <SheetFrame
    title={fill(store.lang, 'offer.title', { name: own(store.offer.peerName) })}
    width={540}
    closable={false}
    backdropCloses={false}
  >
    <p class="summary">{summary}</p>
    <div class="chips">
      {#each [[1, 'offer.keepboth'], [2, 'offer.skip'], [3, 'offer.replace']] as [val, key]}
        <button
          type="button"
          class="chip"
          class:selected={conflict === val}
          onclick={() => (conflict = val as ConflictPolicy)}
        >
          {tr(store.lang, key as string)}
        </button>
      {/each}
    </div>
    <div class="actions">
      <button type="button" class="primary" onclick={() => onAnswer(true, conflict)}>
        {tr(store.lang, 'offer.accept')}
      </button>
      <button type="button" class="secondary" onclick={() => onAnswer(false, conflict)}>
        {tr(store.lang, 'offer.decline')}
      </button>
    </div>
  </SheetFrame>
{/if}

<style>
  .summary { margin: 0; color: var(--text-dim); font-size: 15px; }
  .chips, .actions { display: flex; gap: 8px; }
  .chip {
    flex: 1;
    min-height: var(--target);
    border-radius: var(--radius-chip);
    border: 1px solid var(--edge-quiet);
    background: var(--canvas);
    font-size: 13px;
    font-weight: 700;
  }
  .chip.selected {
    background: var(--pick);
    border-color: var(--main);
    color: var(--main);
  }
  .primary, .secondary {
    flex: 1;
    min-height: var(--primary-h);
    border-radius: var(--radius-control);
    font-weight: 700;
  }
  .primary { background: var(--main); color: var(--on-main); }
  .primary:hover { background: var(--main-hover); }
  .secondary { border: 1px solid var(--edge-quiet); background: var(--well); }
  .secondary:hover { border-color: var(--main); }
</style>
