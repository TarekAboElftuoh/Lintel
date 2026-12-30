<script lang="ts">
  import { RELEASES_URL, store } from '../../state/app.svelte';
  import { tr } from '../../i18n/strings';
  import Icon from '../Icon.svelte';
  import Signature from '../Signature.svelte';
  import SheetFrame from './SheetFrame.svelte';
</script>

<SheetFrame title={tr(store.lang, 'web.about.title')} width={520}>
  <p class="lead">{tr(store.lang, 'web.about.lead')}</p>

  <ul class="points">
    <li>
      <Icon name="wifi" size={18} color="var(--main)" />
      <span>{tr(store.lang, 'web.about.lan')}</span>
    </li>
    <li>
      <Icon name="shield" size={18} color="var(--main)" />
      <span>{tr(store.lang, 'web.about.e2e')}</span>
    </li>
    <li>
      <Icon name="folder" size={18} color="var(--main)" />
      <span>{tr(store.lang, 'web.about.stream')}</span>
    </li>
  </ul>

  <div class="hairline"></div>

  <div class="row">
    <div class="row-text">
      <strong>{tr(store.lang, 'web.apps.title')}</strong>
      <span>{tr(store.lang, 'web.apps.hint')}</span>
    </div>
    <a class="dl" href={RELEASES_URL} target="_blank" rel="noopener noreferrer">
      <Icon name="download" size={16} color="var(--on-main)" />
      <span>{tr(store.lang, 'web.apps.get')}</span>
    </a>
  </div>

  <div class="hairline"></div>
  <div class="foot">
    <Signature />
  </div>
</SheetFrame>

<style>
  .lead { margin: 0; color: var(--text-dim); font-size: 14px; }
  .points { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 12px; }
  .points li { display: flex; align-items: flex-start; gap: 12px; font-size: 14px; }
  .row { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px; }
  .row-text { flex: 1 1 180px; display: flex; flex-direction: column; gap: 2px; }
  .row-text span { font-size: 12px; color: var(--text-dim); }
  .dl {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: var(--target);
    padding: 0 16px;
    border-radius: var(--radius-control);
    background: var(--main);
    color: var(--on-main);
    font-weight: 700;
    font-size: 13px;
    text-decoration: none;
    flex: none;
  }
  .dl:hover { background: var(--main-hover); }
  .foot { display: flex; justify-content: center; }
</style>
