<script lang="ts">
  /** Mirrors v2.1.0 ui/brand.slint & Brand.kt: 14x14 stone doorway, never mirrored. */
  let { size = 196, across = 1, fall = 1 }: { size?: number; across?: number; fall?: number } = $props();
  let half = $derived(7 * Math.max(0, Math.min(1, across)));
  let down = $derived(14 * Math.max(0, Math.min(1, fall)));
  const clipId = `ta13-lintel-${Math.random().toString(36).slice(2, 8)}`;
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 14 14"
  role="img"
  aria-label="TA13"
  style="display: block; flex: none;"
>
  <defs>
    <clipPath id={clipId}>
      <rect x={7 - half} y="0" width={half * 2} height="3" />
    </clipPath>
  </defs>
  <rect x="0" y="0" width="3" height="14" style="fill: var(--stone-day)" />
  <rect x="0" y="0" width="3" height={down} style="fill: var(--stone-shade)" />
  <rect x="11" y="0" width="3" height="14" style="fill: var(--stone-day)" />
  <rect x="11" y="0" width="3" height={down} style="fill: var(--stone-shade)" />
  {#if down > 0}
    <rect x="5" y="0" width="4" height={down} style="fill: var(--stone-light)" />
  {/if}
  <path d="M0 0H14L11 3H3Z" style="fill: var(--stone-shade)" />
  <path d="M0 0H14L11 3H3Z" style="fill: var(--stone-light)" clip-path={`url(#${clipId})`} />
</svg>
