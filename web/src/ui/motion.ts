import { quintOut } from 'svelte/easing';
import type { TransitionConfig } from 'svelte/transition';
import tokens from '@design/tokens.json';

export function reducedMotion(): boolean {
  return typeof window !== 'undefined' && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

const motion = tokens.motion;
const IN_MS = motion['sheet-ms'];
const OUT_MS = motion['sheet-exit-ms'];
const IN_PX = motion['sheet-travel'];
const OUT_PX = motion['sheet-exit-travel'];
/** The last of six digits, then the rest before the name. */
export const LOCK_MS = 5 * motion['lock-step-ms'] + motion['lock-ms'] + motion['lock-hold-ms'];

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
