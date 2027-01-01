<script lang="ts">
  /** TA13 signature (v2.1.0 brand.slint / Brand.kt): always LTR. */
  import Doorway from './Doorway.svelte';

  let { compact = false }: { compact?: boolean } = $props();
</script>

<a
  class="sig"
  class:compact
  href="https://ta13.online"
  target="_blank"
  rel="noopener noreferrer"
  dir="ltr"
  aria-label="Tarek AboElftouh. ta13.online"
>
  <Doorway size={compact ? 11 : 14} />
  <span class="numeric">Tarek AboElftouh</span>
</a>

<style>
  .sig {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    min-height: var(--target);
    padding: 0 12px;
    color: var(--text-dim);
    text-decoration: none;
    font-size: 13px;
    transition: color var(--press-ms) var(--ease), scale var(--press-ms) var(--ease);
    flex: none;
  }
  .sig.compact {
    gap: 6px;
    padding: 0 6px;
    font-size: 12px;
    color: var(--unlit);
  }
  .sig:active { scale: var(--press-scale); }
  .sig:hover, .sig:focus-visible {
    color: var(--text);
  }
</style>
