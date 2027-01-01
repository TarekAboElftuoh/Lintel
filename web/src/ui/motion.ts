import { quintOut } from 'svelte/easing';
import type { TransitionConfig } from 'svelte/transition';

export function reducedMotion(): boolean {
  return typeof window !== 'undefined' && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

const IN_MS = 190;
const OUT_MS = 140;
const IN_PX = 12;
const OUT_PX = 8;

/**
 * A sheet comes up 12px and leaves over 8px. Interrupted, it turns around from where it is.
 * `swap`: another sheet takes over, so this one goes at once.
 */
export function sheet(_node: Element, { settled, swap }: { settled: () => boolean; swap: () => boolean }): () => TransitionConfig {
  // Svelte passes the direction; its published type for a deferred transition leaves it out.
  const run = (options?: { direction?: string }): TransitionConfig => {
    const out = options?.direction === 'out';
    const travel = out && settled() ? OUT_PX : IN_PX;
    return {
      duration: reducedMotion() || (out && swap()) ? 0 : out ? OUT_MS : IN_MS,
      easing: quintOut,
      css: (t: number, u: number) => `opacity: ${t}; transform: translateY(${u * travel}px);`,
    };
  };
  return run;
}
