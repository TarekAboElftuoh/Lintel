<script lang="ts">
  /** Centered TA13 signature (v2.1.0 brand.slint / Brand.kt): always LTR. */
  import Doorway from './Doorway.svelte';
</script>

<a
  class="sig"
  href="https://ta13.online"
  target="_blank"
  rel="noopener noreferrer"
  dir="ltr"
  aria-label="Tarek AboElftouh. ta13.online"
>
  <Doorway size={14} />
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
    transition: color var(--press-ms) var(--ease);
  }
  .sig:hover, .sig:focus-visible {
    color: var(--text);
  }
</style>
