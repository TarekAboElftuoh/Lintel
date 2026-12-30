<script lang="ts">
  import { store } from '../state/app.svelte';
  import { tr } from '../i18n/strings';
  import { own } from '../i18n/bidi';
  import Icon from './Icon.svelte';

  let {
    onRename,
    compact = false,
  }: {
    onRename: (name: string) => void;
    compact?: boolean;
  } = $props();

  let editing = $state(false);
  let draft = $state('');
  let inputEl = $state<HTMLInputElement | null>(null);
  const isMobile = typeof navigator !== 'undefined' && /Android|iPhone|iPad/i.test(navigator.userAgent);

  function begin() {
    draft = store.deviceName;
    editing = true;
    queueMicrotask(() => {
      inputEl?.focus();
      inputEl?.select();
    });
  }

  function commit() {
    const clean = draft.trim();
    editing = false;
    if (clean && clean !== store.deviceName) onRename(clean);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      e.preventDefault();
      commit();
    } else if (e.key === 'Escape') {
      editing = false;
    }
  }
</script>

{#if editing}
  <form class="edit-box" class:compact onsubmit={(e) => { e.preventDefault(); commit(); }}>
    <input
      bind:this={inputEl}
      type="text"
      maxlength="40"
      class="input"
      aria-label={tr(store.lang, 'web.device.edit')}
      bind:value={draft}
      onkeydown={onKey}
      onblur={commit}
    />
    <button type="submit" class="save-btn" aria-label={tr(store.lang, 'peer.rename')}>
      <Icon name="check" size={16} color="var(--on-main)" />
    </button>
  </form>
{:else}
  <button
    type="button"
    class="pill"
    class:compact
    title={tr(store.lang, 'web.device.edit')}
    aria-label={`${tr(store.lang, 'web.device.edit')}: ${store.deviceName}`}
    onclick={begin}
  >
    <Icon name={isMobile ? 'phone' : 'laptop'} size={15} color="var(--main)" />
    <span class="name">{own(store.deviceName)}</span>
    <Icon name="pencil" size={13} color="var(--text-dim)" />
  </button>
{/if}

<style>
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: var(--target);
    max-width: 210px;
    padding: 0 12px;
    border-radius: var(--radius-chip);
    border: 1px solid var(--hairline);
    background: var(--well);
    color: var(--text);
    font-size: 13px;
    font-weight: 600;
    transition: border-color var(--press-ms) var(--ease), background var(--press-ms) var(--ease);
  }
  .pill:hover {
    border-color: var(--edge);
    background: var(--pick);
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .edit-box {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 230px;
  }
  .input {
    width: 164px;
    min-height: var(--target);
    padding: 0 10px;
    border-radius: var(--radius-chip);
    border: 1px solid var(--main);
    background: var(--well);
    font-size: 13px;
  }
  .save-btn {
    width: var(--target);
    height: var(--target);
    border-radius: var(--radius-chip);
    background: var(--main);
    display: grid;
    place-items: center;
    flex: none;
  }
  .compact {
    max-width: 196px;
  }
</style>
