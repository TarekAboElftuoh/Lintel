<script lang="ts">
  /** Mirrors v2.1.0 ui/sheets/sas.slint: NEVER show peer name pre-match; Enter NEVER confirms Match. */
  import { store } from '../../state/app.svelte';
  import { tr } from '../../i18n/strings';
  import { ltr, own } from '../../i18n/bidi';
  import { LOCK_MS, reducedMotion } from '../motion';
  import ArmButton from '../ArmButton.svelte';
  import SheetFrame from './SheetFrame.svelte';

  let {
    onAnswer,
    onRename,
    onUnpair,
  }: {
    onAnswer: (match: boolean) => void;
    onRename: (peerId: string, name: string) => void;
    onUnpair: (peerId: string) => void;
  } = $props();

  let renameVal = $state('');
  let secs = $state(120);

  $effect(() => {
    if (store.sas?.phase === 'matched') {
      renameVal = store.sas.matchedName;
    }
  });

  $effect(() => {
    const exp = store.sas?.expiresAt ?? 0;
    if (!exp) return;
    const tick = () => {
      secs = Math.max(0, Math.ceil((exp - Date.now()) / 1000));
    };
    tick();
    const id = window.setInterval(tick, 1000);
    return () => window.clearInterval(id);
  });

  /** Both sides matched: the digits turn mint one by one, rest, and only then the name appears. */
  let named = $state(false);
  let matched = $derived(store.sas?.phase === 'matched');
  let clock = $derived(ltr(`${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, '0')}`));

  $effect(() => {
    if (!matched) { named = false; return; }
    store.sasLocking = true;
    const id = window.setTimeout(() => { named = true; store.sasLocking = false; }, reducedMotion() ? 0 : LOCK_MS);
    return () => { window.clearTimeout(id); store.sasLocking = false; };
  });

  function blockEnter(e: KeyboardEvent) {
    if (e.key === 'Enter') e.preventDefault();
  }
</script>

{#if store.sas}
  {@const sas = store.sas}
  <SheetFrame
    title={tr(store.lang, matched ? 'sas.done' : 'sas.title')}
    width={520}
    closable={sas.phase !== 'compare' && (!matched || named)}
    backdropCloses={false}
  >
    {#if sas.phase === 'compare' || sas.phase === 'waiting' || (matched && !named)}
      <div class="code numeric" class:lock={matched} dir="ltr" role="img" aria-label={sas.code}>
        {#each sas.code.split('') as digit, i (i)}<span style="--i: {i > 3 ? i - 1 : i};">{digit}</span>{/each}
      </div>
      <div class="meta">
        <span>{sas.transport}</span>
        <span class="time">{clock}</span>
      </div>

      {#if sas.phase === 'compare'}
        <div class="row">
          <button
            type="button"
            class="btn"
            onkeydown={blockEnter}
            onclick={() => onAnswer(true)}
          >
            {tr(store.lang, 'sas.match')}
          </button>
          <button
            type="button"
            class="btn"
            onkeydown={blockEnter}
            onclick={() => onAnswer(false)}
          >
            {tr(store.lang, 'sas.nomatch')}
          </button>
        </div>
      {:else}
        <p class="wait">{matched ? '' : tr(store.lang, 'sas.waiting')}</p>
      {/if}
    {:else if matched}
      <div class="known">
      <div class="matched">{own(sas.matchedName)}</div>
      <div class="hairline"></div>
      <div class="row">
        <input type="text" class="input" bind:value={renameVal} aria-label={tr(store.lang, 'peer.rename')} />
        <button
          type="button"
          class="btn"
          disabled={!renameVal.trim()}
          onclick={() => onRename(sas.peerId, renameVal.trim())}
        >
          {tr(store.lang, 'peer.rename')}
        </button>
        <ArmButton
          label={tr(store.lang, 'peer.unpair')}
          sure={tr(store.lang, 'sure')}
          onConfirm={() => {
            onUnpair(sas.peerId);
            store.sheet = 'none';
          }}
        />
      </div>
      <button type="button" class="primary" onclick={() => (store.sheet = 'none')}>
        {tr(store.lang, 'web.sas.done')}
      </button>
      </div>
    {:else}
      <p class="bad">{tr(store.lang, 'sas.rejected')}</p>
    {/if}
  </SheetFrame>
{/if}

<style>
  .code {
    text-align: center;
    font-size: 40px;
    letter-spacing: 3px;
    color: var(--text);
    white-space: pre;
  }
  .code span { transition: color var(--lock-ms) var(--ease) calc(var(--i) * 40ms); }
  .code.lock span { color: var(--main); }
  .known { display: flex; flex-direction: column; gap: var(--space-m); animation: known 140ms ease-out; }
  @keyframes known { from { opacity: 0; } }
  .meta {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    color: var(--text-dim);
    font-size: 14px;
  }
  .time { font-size: 13px; }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }
  .btn {
    flex: 1;
    min-height: var(--primary-h);
    padding: 0 16px;
    border-radius: var(--radius-control);
    border: 1px solid var(--edge-quiet);
    background: var(--well);
    font-weight: 700;
  }
  .btn:hover:not(:disabled) {
    border-color: var(--main);
  }
  .primary {
    width: 100%;
    min-height: var(--primary-h);
    padding: 0 16px;
    border-radius: var(--radius-control);
    background: var(--main);
    color: var(--on-main);
    font-weight: 700;
  }
  .primary:hover { background: var(--main-hover); }
  .wait { text-align: center; color: var(--main); margin: 0; min-height: var(--target); display: grid; place-items: center; }
  .matched { font-size: 20px; font-weight: 700; color: var(--ok); }
  .bad { color: var(--danger); margin: 0; }
  .input {
    flex: 1 1 140px;
    min-height: var(--target);
    padding: 0 12px;
    border-radius: var(--radius-chip);
    border: 1px solid var(--edge);
    background: var(--well);
  }
  /* On a phone the name has its own row, then the two buttons share one. */
  @media (max-width: 600px) {
    .input { flex-basis: 100%; }
    .row > :global(.arm) { flex: 1; }
  }
</style>
