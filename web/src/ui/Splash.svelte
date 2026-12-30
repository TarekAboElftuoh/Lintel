<script lang="ts">
  /** Mirrors v2.1.0 Splash (brand.slint / Brand.kt): exact 3220ms / 1420ms reduced pacing. */
  import { onMount } from 'svelte';
  import Doorway from './Doorway.svelte';

  let { onDone }: { onDone: () => void } = $props();
  let stone = $state(0);
  let across = $state(0);
  let fall = $state(0);
  let veil = $state(1);
  let size = $state(196);

  function cubic(p1x: number, p1y: number, p2x: number, p2y: number, t: number): number {
    if (t <= 0) return 0;
    if (t >= 1) return 1;
    let u = t;
    for (let i = 0; i < 6; i++) {
      const inv = 1 - u;
      const x = 3 * inv * inv * u * p1x + 3 * inv * u * u * p2x + u * u * u;
      const dx = 3 * inv * inv * p1x + 6 * inv * u * (p2x - p1x) + 3 * u * u * (1 - p2x);
      if (Math.abs(dx) < 1e-5) break;
      u = Math.max(0, Math.min(1, u - (x - t) / dx));
    }
    const inv = 1 - u;
    return 3 * inv * inv * u * p1y + 3 * inv * u * u * p2y + u * u * u;
  }

  onMount(() => {
    size = window.innerWidth <= 640 ? 168 : 196;
    const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    if (still) {
      stone = 1;
      across = 1;
      fall = 1;
    }
    const totalMs = still ? 1420 : 3220;
    const veilStart = still ? 900 : 2700;
    const t0 = performance.now();
    let raf = 0;
    const step = (now: number) => {
      const ms = now - t0;
      if (!still) {
        stone = cubic(0.23, 1, 0.32, 1, ms / 700);
        across = cubic(0.5, 0, 0.75, 0.85, (ms - 380) / 760);
        fall = cubic(0.25, 0.2, 0.4, 1, (ms - 980) / 1300);
      }
      if (ms >= veilStart) {
        const k = Math.min(1, (ms - veilStart) / 500);
        veil = 1 - (k < 0.5 ? 2 * k * k : 1 - Math.pow(-2 * k + 2, 2) / 2);
      }
      if (ms >= totalMs) {
        onDone();
        return;
      }
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  });
</script>

<button
  type="button"
  class="splash"
  style="opacity: {veil};"
  aria-label="Skip intro"
  onclick={onDone}
>
  <div style="opacity: {stone};">
    <Doorway {size} {across} {fall} />
  </div>
</button>

<style>
  .splash {
    position: fixed;
    inset: 0;
    z-index: 100;
    display: grid;
    place-items: center;
    background: var(--stone-obsidian);
    cursor: pointer;
  }
</style>
