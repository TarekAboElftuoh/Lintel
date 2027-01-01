<script lang="ts">
  import { store } from '../../state/app.svelte';
  import { tr } from '../../i18n/strings';
  import Icon from '../Icon.svelte';
  import SheetFrame from './SheetFrame.svelte';

  function dismiss() {
    store.markOnboardingSeen();
    store.sheet = 'none';
  }

  function startConnect() {
    store.markOnboardingSeen();
    store.sheet = 'connect';
  }
</script>

<SheetFrame title={tr(store.lang, 'web.guide.title')} width={620} onClose={dismiss}>
  <p class="lead">{tr(store.lang, 'web.guide.lead')}</p>

  <div class="steps">
    <div class="step">
      <div class="step-head">
        <span class="ico"><Icon name="connect" size={18} color="var(--main)" /></span>
        <strong>{tr(store.lang, 'web.guide.s1.t')}</strong>
      </div>
      <p>{tr(store.lang, 'web.guide.s1.d')}</p>
    </div>

    <div class="step">
      <div class="step-head">
        <span class="ico"><Icon name="shield" size={18} color="var(--main)" /></span>
        <strong>{tr(store.lang, 'web.guide.s2.t')}</strong>
      </div>
      <p>{tr(store.lang, 'web.guide.s2.d')}</p>
    </div>

    <div class="step">
      <div class="step-head">
        <span class="ico"><Icon name="send" size={18} color="var(--main)" /></span>
        <strong>{tr(store.lang, 'web.guide.s3.t')}</strong>
      </div>
      <p>{tr(store.lang, 'web.guide.s3.d')}</p>
    </div>
  </div>

  <div class="actions">
    <button type="button" class="primary" onclick={startConnect}>
      <Icon name="connect" size={17} color="var(--on-main)" />
      <span>{tr(store.lang, 'web.guide.connect')}</span>
    </button>
    <button type="button" class="secondary" onclick={dismiss}>
      {tr(store.lang, 'web.guide.start')}
    </button>
  </div>
</SheetFrame>

<style>
  .lead {
    margin: 0;
    color: var(--text-dim);
    font-size: 14px;
    line-height: 1.5;
  }
  .steps {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 12px;
  }
  .step {
    padding: 14px;
    border-radius: var(--radius-control);
    border: 1px solid var(--hairline);
    background: var(--well);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .step-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .ico {
    width: 30px;
    height: 30px;
    border-radius: var(--radius-chip);
    border: 1px solid var(--edge-quiet);
    background: var(--pick);
    display: grid;
    place-items: center;
    flex: none;
  }
  .step strong {
    font-size: 14px;
    font-weight: 700;
  }
  .step p {
    margin: 0;
    font-size: 13px;
    color: var(--text-dim);
    line-height: 1.45;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    padding-top: 4px;
  }
  .primary, .secondary {
    flex: 1 1 160px;
    min-height: var(--primary-h);
    padding: 0 18px;
    border-radius: var(--radius-control);
    font-weight: 700;
    font-size: 14px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }
  .primary {
    background: var(--main);
    color: var(--on-main);
  }
  .primary:hover {
    background: var(--main-hover);
  }
  .secondary {
    background: var(--well);
    color: var(--text);
    border: 1px solid var(--edge-quiet);
  }
  .secondary:hover {
    border-color: var(--main);
  }
  @media (max-width: 600px) {
    .steps {
      grid-template-columns: 1fr;
    }
  }
</style>
