<script lang="ts">
  import { store } from '../../state/app.svelte';
  import { tr } from '../../i18n/strings';
  import Icon from '../Icon.svelte';
  import NativeDownloads from '../NativeDownloads.svelte';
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

  <div class="apps">
    <div class="row-text">
      <strong>{tr(store.lang, 'web.apps.title')}</strong>
      <span>{tr(store.lang, 'web.apps.hint')}</span>
    </div>
    <NativeDownloads />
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
  .apps { display: flex; flex-direction: column; gap: 10px; }
  .row-text { display: flex; flex-direction: column; gap: 2px; }
  .row-text span { font-size: 12px; color: var(--text-dim); }
  .foot { display: flex; justify-content: center; }
</style>
