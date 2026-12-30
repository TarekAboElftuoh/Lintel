<script lang="ts">
  /** Mirrors v2.1.0 ui/sheets/history.slint with top-header ArmButton Clear. */
  import { store } from '../../state/app.svelte';
  import { formatAgo, tr } from '../../i18n/strings';
  import { ellipsizeMiddle, formatBytes, ltr, own } from '../../i18n/bidi';
  import Icon from '../Icon.svelte';
  import SheetFrame from './SheetFrame.svelte';
</script>

<SheetFrame
  title={tr(store.lang, 'history.title')}
  width={560}
  endingLabel={store.history.length > 0 ? tr(store.lang, 'history.clear') : ''}
  onEnding={() => store.clearHistory()}
>
  {#if store.history.length === 0}
    <p class="empty">{tr(store.lang, 'history.empty')}</p>
  {:else}
    <div class="list">
      {#each store.history as row (row.id)}
        {@const more = row.more > 0 ? ` ${ltr(`+${row.more}`)}` : ''}
        <div class="entry">
          <Icon
            name={row.received ? 'down' : 'up'}
            size={18}
            color={row.received ? 'var(--main)' : 'var(--text-dim)'}
          />
          <div class="info">
            <span class="title">{own(ellipsizeMiddle(row.title, 36))}{more}</span>
            <span class="detail">
              {own(row.peerName)} · {formatBytes(row.bytes)} · {formatAgo(store.lang, row.at)}
            </span>
          </div>
        </div>
      {/each}
    </div>
  {/if}
</SheetFrame>

<style>
  .empty { text-align: center; color: var(--text-dim); padding: 32px 0; margin: 0; }
  .list { display: flex; flex-direction: column; }
  .entry {
    display: flex; align-items: center; gap: 12px; min-height: 56px;
    padding: 0 8px; border-radius: var(--radius-chip);
  }
  .entry:hover { background: var(--well); }
  .info { flex: 1; display: flex; flex-direction: column; }
  .title { font-weight: 700; font-size: 14px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .detail { font-size: 12px; color: var(--text-dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
