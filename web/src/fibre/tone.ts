import tokens from '@design/tokens.json';

export type Ink = readonly [number, number, number];
export type ScreenPhase =
  | 'idle'
  | 'held'
  | 'pairing'
  | 'waiting'
  | 'active'
  | 'degraded'
  | 'stalled'
  | 'verifying'
  | 'done'
  | 'failed';

function hexToRgb(hex: string): Ink {
  const n = Number.parseInt(hex.replace('#', ''), 16);
  return [((n >> 16) & 0xff) / 255, ((n >> 8) & 0xff) / 255, (n & 0xff) / 255];
}

export const INK_LOOSE: Ink = hexToRgb(tokens.color.unlit);
export const INK_LINKED: Ink = hexToRgb(tokens.color.main);
export const INK_WAITING: Ink = hexToRgb(tokens.color.warn);
export const INK_MOVING: Ink = hexToRgb(tokens.color['main-hover']);
export const INK_ARRIVED: Ink = hexToRgb(tokens.color.ok);
export const INK_SEVERED: Ink = hexToRgb(tokens.color.danger);

export const CANCEL_SECS = tokens.fibre['cancel-ms'] / 1000;
export const CANCEL_GAP = tokens.fibre['cancel-gap'];

/** Blueprint 1.4 / crates/lintel-app/src/port/model.rs: a paused transfer is `stalled`. */
export function effectivePhase(phase: ScreenPhase, paused: boolean): ScreenPhase {
  if (paused && (phase === 'active' || phase === 'degraded' || phase === 'stalled')) {
    return 'stalled';
  }
  return phase;
}

export function looseInk(phase: ScreenPhase): Ink {
  return phase === 'pairing' ? INK_WAITING : INK_LOOSE;
}

export function heldInk(phase: ScreenPhase, speedBps: number, cut: boolean): Ink {
  if (cut) return INK_SEVERED;
  switch (phase) {
    case 'idle':
    case 'held':
    case 'verifying':
      return INK_LINKED;
    case 'pairing':
    case 'waiting':
    case 'stalled':
      return INK_WAITING;
    case 'active':
    case 'degraded':
      return speedBps > 0 ? INK_MOVING : INK_LINKED;
    case 'done':
      return INK_ARRIVED;
    case 'failed':
      return INK_SEVERED;
  }
}

export function cssInk(phase: ScreenPhase, cancelled = false): string {
  if (cancelled || phase === 'failed') return tokens.color.danger;
  switch (phase) {
    case 'pairing':
    case 'waiting':
    case 'stalled':
      return tokens.color.warn;
    case 'active':
    case 'degraded':
      return tokens.color['main-hover'];
    case 'done':
      return tokens.color.ok;
    default:
      return tokens.color.main;
  }
}
