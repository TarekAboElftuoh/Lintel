<script lang="ts">
  import { onDestroy } from 'svelte';
  import { store } from '../../state/app.svelte';
  import { tr } from '../../i18n/strings';
  import { formatBytes, ltr } from '../../i18n/bidi';
  import { normalizeClipboardImageToPng, readClipboardContent } from '../../rtc/clip-image';
  import Icon from '../Icon.svelte';
  import SheetFrame from './SheetFrame.svelte';

  let {
    onSendText,
    onSendImage,
  }: {
    onSendText: (text: string) => void | Promise<void>;
    onSendImage: (pngBytes: Uint8Array) => void | Promise<void>;
  } = $props();

  let text = $state('');
  let pendingImage = $state<{ bytes: Uint8Array; url: string; size: number } | null>(null);
  let busy = $state(false);
  let hint = $state('');

  function clearImage() {
    if (pendingImage?.url) URL.revokeObjectURL(pendingImage.url);
    pendingImage = null;
  }

  onDestroy(() => clearImage());

  async function stageImageBlob(blob: Blob) {
    hint = '';
    busy = true;
    try {
      const bytes = await normalizeClipboardImageToPng(blob);
      clearImage();
      const copy = new Uint8Array(bytes.byteLength);
      copy.set(bytes);
      pendingImage = {
        bytes,
        url: URL.createObjectURL(new Blob([copy], { type: 'image/png' })),
        size: bytes.length,
      };
    } catch (err) {
      const msg = err instanceof Error ? err.message : '';
      hint = tr(store.lang, msg === 'CLIP_IMAGE_TOO_LARGE' ? 'web.clip.tooLarge' : 'web.clip.readError');
    } finally {
      busy = false;
    }
  }

  function handlePaste(e: ClipboardEvent) {
    const items = Array.from(e.clipboardData?.items ?? []);
    const imgItem = items.find((it) => it.type.startsWith('image/'));
    if (imgItem) {
      const file = imgItem.getAsFile();
      if (file) {
        e.preventDefault();
        void stageImageBlob(file);
        return;
      }
    }
    const imgFile = Array.from(e.clipboardData?.files ?? []).find((f) => f.type.startsWith('image/'));
    if (imgFile) {
      e.preventDefault();
      void stageImageBlob(imgFile);
    }
  }

  async function pasteFromClipboard() {
    hint = '';
    busy = true;
    try {
      const content = await readClipboardContent();
      if (!content) {
        hint = tr(store.lang, 'web.clip.empty');
      } else if (content.kind === 'image') {
        await stageImageBlob(content.blob);
      } else {
        text = text ? `${text}\n${content.text}` : content.text;
      }
    } catch {
      hint = tr(store.lang, 'web.clip.permissionHint');
    } finally {
      busy = false;
    }
  }

  async function submit(e: Event) {
    e.preventDefault();
    const clean = text.trim();
    const img = pendingImage;
    if ((!clean && !img) || busy) return;
    busy = true;
    try {
      if (clean) await onSendText(clean);
      if (img) await onSendImage(img.bytes);
      text = '';
      clearImage();
      store.sheet = 'none';
    } catch (err) {
      const msg = err instanceof Error ? err.message : '';
      hint = tr(store.lang, msg === 'CLIP_IMAGE_TOO_LARGE' ? 'web.clip.tooLarge' : 'web.clip.readError');
    } finally {
      busy = false;
    }
  }

  let sendLabel = $derived(
    pendingImage && !text.trim() ? tr(store.lang, 'web.clip.sendImage') : tr(store.lang, 'web.text.send'),
  );
</script>

<SheetFrame title={tr(store.lang, 'web.text.title')} width={480}>
  <form class="form" onsubmit={submit} onpaste={handlePaste}>
    <textarea
      class="area"
      rows="4"
      placeholder={tr(store.lang, 'web.text.placeholder')}
      bind:value={text}
    ></textarea>

    {#if pendingImage}
      <div class="preview-box">
        <div class="preview-head">
          <span class="badge numeric" dir="ltr">{ltr(`PNG · ${formatBytes(pendingImage.size)}`)}</span>
          <button type="button" class="clear-btn" aria-label={tr(store.lang, 'close')} onclick={clearImage}>
            <Icon name="close" size={16} />
          </button>
        </div>
        <img src={pendingImage.url} alt={tr(store.lang, 'web.clip.screenshot')} class="preview-img" />
      </div>
    {/if}

    {#if hint}
      <p class="hint" role="alert">{hint}</p>
    {/if}

    <div class="bar">
      <button type="button" class="secondary" onclick={pasteFromClipboard} disabled={busy}>
        <Icon name="clipboard" size={16} color="var(--main)" />
        <span>{tr(store.lang, 'web.clip.pasteBtn')}</span>
      </button>
      <button type="submit" class="primary" disabled={(!text.trim() && !pendingImage) || busy}>
        <Icon name="send" size={16} color="var(--on-main)" />
        <span>{sendLabel}</span>
      </button>
    </div>
  </form>
</SheetFrame>

<style>
  .form { display: flex; flex-direction: column; gap: 12px; }
  .area {
    width: 100%;
    padding: 12px;
    border-radius: var(--radius-control);
    border: 1px solid var(--edge);
    background: var(--well);
    color: var(--text);
    font: inherit;
    resize: vertical;
  }
  .area:focus { border-color: var(--main); outline: none; }
  .preview-box {
    border: 1px solid var(--edge-quiet);
    border-radius: var(--radius-control);
    background: var(--canvas);
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }
  .preview-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-inline-start: 12px;
    border-bottom: 1px solid var(--hairline);
    background: var(--well);
  }
  .badge { font-size: 12px; font-weight: 700; color: var(--main); }
  .clear-btn {
    width: var(--target);
    height: var(--target);
    display: grid;
    place-items: center;
    color: var(--text-dim);
  }
  .clear-btn:hover { color: var(--danger); }
  .preview-img {
    display: block;
    width: 100%;
    max-height: 180px;
    object-fit: contain;
    background: var(--canvas);
  }
  .hint { margin: 0; font-size: 12px; color: var(--warn); }
  .bar { display: flex; flex-wrap: wrap; gap: 8px; }
  .secondary, .primary {
    min-height: var(--primary-h);
    padding: 0 14px;
    border-radius: var(--radius-control);
    font-weight: 700;
    font-size: 13px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }
  .secondary {
    flex: 1 1 148px;
    background: var(--well);
    color: var(--text);
    border: 1px solid var(--edge-quiet);
  }
  .secondary:hover:not(:disabled) { border-color: var(--main); background: var(--pick); }
  .primary {
    flex: 1 1 148px;
    background: var(--main);
    color: var(--on-main);
  }
  .primary:hover:not(:disabled) { background: var(--main-hover); }
  .primary:disabled, .secondary:disabled { opacity: 0.45; cursor: not-allowed; }
</style>
