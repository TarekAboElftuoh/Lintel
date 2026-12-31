<script lang="ts">
  import { store } from '../state/app.svelte';
  import { tr } from '../i18n/strings';
  import { own } from '../i18n/bidi';
  import Icon from './Icon.svelte';

  let {
    onRename,
    statusText = '',
    live = false,
  }: {
    onRename: (name: string) => void;
    statusText?: string;
    live?: boolean;
  } = $props();

  let editing = $state(false);
  let draft = $state('');
  let inputEl = $state<HTMLInputElement | null>(null);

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
  <form class="edit-row" onsubmit={(e) => { e.preventDefault(); commit(); }}>
    <span class="dot" class:on={live} aria-hidden="true"></span>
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
    class="identity"
    title={statusText ? `${tr(store.lang, 'web.device.edit')} · ${statusText}` : tr(store.lang, 'web.device.edit')}
    aria-label={`${tr(store.lang, 'web.device.edit')}: ${store.deviceName}${statusText ? `. ${statusText}` : ''}`}
    onclick={begin}
  >
    <span class="dot" class:on={live} aria-hidden="true"></span>
    <span class="name">{own(store.deviceName)}</span>
    <span class="edit-cue" aria-hidden="true">
      <Icon name="pencil" size={12} />
    </span>
  </button>
{/if}

<style>
  .identity {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-height: var(--target);
    max-width: min(280px, calc(100vw - 32px));
    padding: 0 14px;
    border-radius: 999px;
    background: transparent;
    color: var(--text-dim);
    font-size: 13px;
    font-weight: 500;
    transition: color var(--press-ms) var(--ease), background var(--press-ms) var(--ease);
  }
  .identity:hover, .identity:focus-visible {
    color: var(--text);
    background: var(--well);
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--unlit);
    flex: none;
  }
  .dot.on {
    background: var(--main);
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    border-bottom: 1px solid var(--hairline);
    padding-bottom: 2px;
    transition: border-color var(--press-ms) var(--ease);
  }
  .identity:hover .name, .identity:focus-visible .name {
    border-bottom-color: var(--main);
  }
  .edit-cue {
    display: inline-flex;
    align-items: center;
    color: var(--unlit);
    flex: none;
    transition: color var(--press-ms) var(--ease);
  }
  .identity:hover .edit-cue, .identity:focus-visible .edit-cue {
    color: var(--main);
  }
  .edit-row {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-height: var(--target);
    max-width: min(296px, calc(100vw - 32px));
    padding-inline-start: 10px;
  }
  .input {
    width: min(196px, calc(100vw - 110px));
    min-height: var(--target);
    padding: 4px 2px;
    border: 0;
    border-bottom: 1.5px solid var(--main);
    border-radius: 0;
    background: transparent;
    color: var(--text);
    font-size: 13px;
    font-weight: 600;
  }
  .input:focus-visible {
    outline: none;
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
</style>
