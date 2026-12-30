<script lang="ts">
  import { store } from '../../state/app.svelte';
  import { tr } from '../../i18n/strings';
  import Icon from '../Icon.svelte';
  import SheetFrame from './SheetFrame.svelte';

  let { onSendText }: { onSendText: (text: string) => void } = $props();
  let text = $state('');

  function submit(e: Event) {
    e.preventDefault();
    const clean = text.trim();
    if (!clean) return;
    onSendText(clean);
    text = '';
    store.sheet = 'none';
  }
</script>

<SheetFrame title={tr(store.lang, 'web.text.title')} width={480}>
  <form class="form" onsubmit={submit}>
    <textarea
      class="area"
      rows="4"
      placeholder={tr(store.lang, 'web.text.placeholder')}
      bind:value={text}
    ></textarea>
    <button type="submit" class="primary" disabled={!text.trim()}>
      <Icon name="send" size={16} color="var(--on-main)" />
      <span>{tr(store.lang, 'web.text.send')}</span>
    </button>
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
  .area:focus {
    border-color: var(--main);
    outline: none;
  }
  .primary {
    min-height: var(--primary-h);
    border-radius: var(--radius-control);
    background: var(--main);
    color: var(--on-main);
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }
  .primary:hover:not(:disabled) { background: var(--main-hover); }
  .primary:disabled { opacity: 0.45; cursor: not-allowed; }
</style>
