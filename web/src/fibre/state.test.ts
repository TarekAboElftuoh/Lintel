import { describe, expect, it } from 'vitest';
import tokens from '@design/tokens.json';
import {
  cssInk, effectivePhase, heldInk, INK_ARRIVED, INK_LINKED, INK_LOOSE, INK_MOVING,
  INK_SEVERED, INK_WAITING, looseInk,
} from './tone';
import { FibreLight, type FibreSceneInput } from './state';

function makeScene(overrides: Partial<FibreSceneInput> = {}): FibreSceneInput {
  return {
    phase: 'idle',
    rtl: false,
    receiving: false,
    progress: 0,
    speed: [0, 0, 0, 0],
    broken: [false, false, false, false],
    waves: [0, 0, 0, 0],
    cancels: 0,
    stageTop: 56,
    stageHeight: 600,
    nodes: [{ x: 400, y: 260, nameWidth: 120, tied: true }],
    peerSlot: 0,
    litSlot: 0,
    calm: { x: 200, y: 400, w: 300, h: 80 },
    ...overrides,
  };
}

function expectInkClose(actual: ArrayLike<number>, expected: readonly [number, number, number]): void {
  expect(actual[0]).toBeCloseTo(expected[0], 2);
  expect(actual[1]).toBeCloseTo(expected[1], 2);
  expect(actual[2]).toBeCloseTo(expected[2], 2);
}

function settle(light: FibreLight, scene: FibreSceneInput, startMs: number, steps = 80): number {
  let t = startMs;
  for (let i = 0; i < steps; i++) {
    t += 30;
    light.step(scene, t, 600);
  }
  return t;
}

describe('Native Lintel visual state palette & WebGL2 uniforms parity', () => {
  it('maps every native state to exact design/tokens.json ink colors', () => {
    expect(looseInk('idle')).toEqual(INK_LOOSE);
    expect(looseInk('pairing')).toEqual(INK_WAITING);
    expect(heldInk('idle', 0, false)).toEqual(INK_LINKED);
    expect(heldInk('active', 25_000_000, false)).toEqual(INK_MOVING);
    expect(heldInk('stalled', 0, false)).toEqual(INK_WAITING);
    expect(heldInk('done', 0, false)).toEqual(INK_ARRIVED);
    expect(heldInk('failed', 0, false)).toEqual(INK_SEVERED);
    expect(heldInk('idle', 0, true)).toEqual(INK_SEVERED);

    expect(effectivePhase('active', true)).toBe('stalled');
    expect(effectivePhase('idle', true)).toBe('idle');

    expect(cssInk('idle')).toBe(tokens.color.main);
    expect(cssInk('active')).toBe(tokens.color['main-hover']);
    expect(cssInk('stalled')).toBe(tokens.color.warn);
    expect(cssInk('done')).toBe(tokens.color.ok);
    expect(cssInk('failed')).toBe(tokens.color.danger);
    expect(cssInk('idle', true)).toBe(tokens.color.danger);
  });

  it('transitions FibreLight uniforms across idle, connected, transferring, paused, cancelled, completed', () => {
    const light = new FibreLight();
    let t = 0;

    // 1. Idle (no peers)
    t = settle(light, makeScene({ phase: 'idle', nodes: [] }), t, 5);
    expect(light.u.free[0]).toBe(1);
    expectInkClose(light.u.loose, INK_LOOSE);

    // 2. Connected (linked peer)
    t = settle(light, makeScene({ phase: 'idle' }), t, 120);
    expect(light.u.free[0]).toBe(0);
    expectInkClose(light.u.ink.slice(0, 3), INK_LINKED);
    expect(light.u.flow[0]).toBe(0);

    // 3. Transferring (active, high speed across all 4 bundles)
    t = settle(light, makeScene({ phase: 'active', speed: [50_000_000, 50_000_000, 50_000_000, 50_000_000] }), t, 80);
    expectInkClose(light.u.ink.slice(0, 3), INK_MOVING);
    expect(light.u.flow[0]).toBeGreaterThan(0.5);
    expect(light.u.hot[0]).toBeGreaterThan(0.5);
    expect(light.u.slack[0]).toBeLessThan(0.4);

    // 4. Paused (stalled): warn amber, zero flow/hot, relaxed slack 0.6
    t = settle(light, makeScene({ phase: 'stalled', speed: [0, 0, 0, 0] }), t, 80);
    expectInkClose(light.u.ink.slice(0, 3), INK_WAITING);
    expect(light.u.flow[0]).toBe(0);
    expect(light.u.hot[0]).toBe(0);
    expect(light.u.slack[0]).toBeCloseTo(0.6, 1);

    // 5. Cancelled: danger red + cancel gap 0.4
    t = settle(light, makeScene({ phase: 'idle', cancels: 1 }), t, 20);
    expectInkClose(light.u.ink.slice(0, 3), INK_SEVERED);
    expect(light.u.cut[0]).toBeGreaterThan(0.25);

    // 6. Completed: ok green + opacity-done 0.9 after cancel window expires
    t = settle(light, makeScene({ phase: 'done', cancels: 1 }), t, 90);
    expectInkClose(light.u.ink.slice(0, 3), INK_ARRIVED);
    expect(light.u.lit[0]).toBeCloseTo(0.9, 1);
    expect(light.u.cut[0]).toBe(0);

    // 7. Reduced motion halts flow cleanly
    light.setReducedMotion(true);
    light.step(makeScene({ phase: 'active', speed: [50_000_000, 50_000_000, 50_000_000, 50_000_000] }), t + 30, 600);
    expect(light.u.flow[0]).toBe(0);
  });
});
