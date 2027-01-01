<script lang="ts">
  import { store } from '../state/app.svelte';
  import { tr } from '../i18n/strings';
  import { formatBytes, ltr, own } from '../i18n/bidi';
  import { copyPngToClipboard, savePngBytes } from '../rtc/clip-image';
  import Icon from './Icon.svelte';

  let copying = $state(false);
  let clip = $derived(store.receivedClip);

  async function onCopy() {
    const clip = store.receivedClip;
    if (!clip || copying) return;
    copying = true;
    try {
      const ok = await copyPngToClipboard(clip.bytes);
      store.showToast(tr(store.lang, ok ? 'web.clip.imageCopied' : 'web.clip.copyUnsupported'));
    } finally {
      copying = false;
    }
  }

  function onSave() {
    const clip = store.receivedClip;
    if (!clip) return;
    savePngBytes(clip.bytes);
    store.showToast(tr(store.lang, 'web.clip.imageSaved'));
  }
</script>

{#if clip}
  <aside class="clip-card" role="region" aria-label={tr(store.lang, 'web.clip.receivedTitle')}>
    <div class="head">
      <div class="meta">
        <Icon name="photo" size={16} color="var(--main)" />
        <div class="titles">
          <strong class="title">{tr(store.lang, 'web.clip.receivedTitle')}</strong>
          <span class="sub">
            {own(clip.peerName)} · <span class="numeric" dir="ltr">{ltr(`PNG · ${formatBytes(clip.size)}`)}</span>
          </span>
        </div>
      </div>
      <button
        type="button"
        class="close-btn"
        aria-label={tr(store.lang, 'close')}
        onclick={() => store.dismissReceivedClip()}
      >
        <Icon name="close" size={16} />
      </button>
    </div>

    <div class="preview-well">
      <img src={clip.url} alt={tr(store.lang, 'web.clip.screenshot')} class="preview-img" />
    </div>

    <div class="actions">
      <button type="button" class="primary-btn" onclick={onCopy} disabled={copying}>
        <Icon name="copy" size={15} color="var(--on-main)" />
        <span>{tr(store.lang, 'web.clip.copyImage')}</span>
      </button>
      <button type="button" class="secondary-btn" onclick={onSave}>
        <Icon name="download" size={15} color="var(--main)" />
        <span>{tr(store.lang, 'web.clip.savePng')}</span>
      </button>
    </div>
  </aside>
{/if}

<style>
  .clip-card {
    position: fixed;
    bottom: 132px;
    inset-inline-end: clamp(12px, 2.5vw, 24px);
    z-index: 45;
    width: min(360px, calc(100vw - 24px));
    padding: 12px;
    border-radius: var(--radius-sheet);
    border: 1px solid var(--edge-quiet);
    background: var(--well);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .meta {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .titles {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .title {
    font-size: 13px;
    font-weight: 700;
    color: var(--text);
    line-height: 1.25;
  }
  .sub {
    font-size: 12px;
    color: var(--text-dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .close-btn {
    width: var(--target);
    height: var(--target);
    display: grid;
    place-items: center;
    border-radius: var(--radius-chip);
    color: var(--text-dim);
    flex: none;
  }
  .close-btn:hover { color: var(--text); background: var(--pick); }
  .preview-well {
    background: var(--canvas);
    border: 1px solid var(--hairline);
    border-radius: var(--radius-control);
    overflow: hidden;
    display: flex;
    align-items: center;
    justify-content: center;
    max-height: 180px;
  }
  .preview-img {
    display: block;
    max-width: 100%;
    max-height: 180px;
    object-fit: contain;
  }
  .actions {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }
  .primary-btn, .secondary-btn {
    min-height: var(--target);
    padding: 0 12px;
    border-radius: var(--radius-control);
    font-size: 13px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
  }
  .primary-btn {
    background: var(--main);
    color: var(--on-main);
  }
  .primary-btn:hover:not(:disabled) { background: var(--main-hover); }
  .secondary-btn {
    background: var(--pick);
    color: var(--text);
    border: 1px solid var(--edge-quiet);
  }
  .secondary-btn:hover { border-color: var(--main); }
  @media (max-width: 480px) {
    .clip-card {
      inset-inline: 12px;
      width: auto;
      bottom: 120px;
    }
  }
</style>
