import { INK_LOOSE, type ScreenPhase } from './tone';

export interface FibreSceneInput {
  phase: ScreenPhase;
  rtl: boolean;
  receiving: boolean;
  progress: number;
  speed: [number, number, number, number];
  broken: [boolean, boolean, boolean, boolean];
  waves: [number, number, number, number];
  cancels: number;
  stageTop: number;
  stageHeight: number;
  nodes: Array<{ x: number; y: number; nameWidth: number; tied: boolean }>;
  peerSlot: number;
  litSlot: number;
  calm: { x: number; y: number; w: number; h: number };
}

export interface FibreUniforms {
  ends: Float32Array;
  phase: Float32Array;
  cut: Float32Array;
  lit: Float32Array;
  hot: Float32Array;
  wave: Float32Array;
  ink: Float32Array;
  free: Float32Array;
  rush: Float32Array;
  slack: Float32Array;
  leave: Float32Array;
  flow: Float32Array;
  loose: Float32Array;
  calm: Float32Array;
  tag: Float32Array;
  stage: Float32Array;
  tau: number;
  rev: number;
  flip: number;
  rail: number;
}

export function defaultUniforms(): FibreUniforms {
  const ink = new Float32Array(12);
  for (let i = 0; i < 4; i++) ink.set(INK_LOOSE, i * 3);
  return {
    ends: new Float32Array(8),
    phase: new Float32Array([0.2, 0.6, 1.1, 1.7]),
    cut: new Float32Array(4),
    lit: new Float32Array(4),
    hot: new Float32Array(4),
    wave: new Float32Array([-1, -1, -1, -1]),
    ink,
    free: new Float32Array([1, 1, 1, 1]),
    rush: new Float32Array(4),
    slack: new Float32Array([1, 1, 1, 1]),
    leave: new Float32Array(4),
    flow: new Float32Array(4),
    loose: new Float32Array(INK_LOOSE),
    calm: new Float32Array(4),
    tag: new Float32Array(12),
    stage: new Float32Array([0, 600]),
    tau: 0,
    rev: 0,
    flip: 1,
    rail: 0,
  };
}
