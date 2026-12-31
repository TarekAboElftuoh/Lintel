/** Mirrors crates/lintel-app/src/fibre/state.rs + scene.rs + StageFibres.kt (1:1 uniforms & animation). */
import { BUNDLES } from './shader-vert';
import { advanceFlow, approach, BeatSmoother, flowFromBps, stepSpring } from './pace';
import { CANCEL_GAP, CANCEL_SECS, heldInk, looseInk } from './tone';
import { defaultUniforms, type FibreSceneInput, type FibreUniforms } from './uniforms';

export type { FibreSceneInput, FibreUniforms };

const CATCH_SECS = 2.8;
const RELEASE_SECS = 2.6;
const ROUND_SECS = 600.0;
const WAVE_RATE = 1.35;
const WAVE_END = 1.6;
const MAX_DT = 0.05;

export class FibreLight {
  readonly u: FibreUniforms = defaultUniforms();
  private readonly pull = new Float32Array(4);
  private readonly seenWaves = new Uint32Array(4);
  private seenCancels = 0;
  private cancelLeft = 0;
  private initialized = false;
  private reducedMotion = false;
  private beat = new BeatSmoother();
  private lastMs = 0;

  setReducedMotion(reduced: boolean): void { this.reducedMotion = reduced; }
  rest(): void { this.lastMs = 0; this.beat.reset(); }

  step(scene: FibreSceneInput, nowMs: number, viewHeight: number): boolean {
    const rawDt = this.lastMs === 0 ? 0.016 : Math.max(0, (nowMs - this.lastMs) / 1000);
    this.lastMs = nowMs;
    const dt = Math.min(MAX_DT, this.beat.even(rawDt));
    const still = this.reducedMotion;
    const snap = still || !this.initialized;
    this.initialized = true;

    this.place(scene, Math.max(1, viewHeight));
    if (this.seenCancels !== scene.cancels) {
      this.seenCancels = scene.cancels;
      this.cancelLeft = CANCEL_SECS;
    }
    this.cancelLeft = Math.max(0, this.cancelLeft - dt);
    const cancelled = this.cancelLeft > 0;
    let busy = cancelled;

    if (!still) this.u.tau = (this.u.tau + (dt * Math.PI * 2) / ROUND_SECS) % (Math.PI * 2);
    if (this.u.rail > scene.progress) this.u.rail = scene.progress;
    if (snap) this.u.rail = scene.progress;
    else {
      const r = approach(this.u.rail, scene.progress, 6.0, dt);
      this.u.rail = r.value;
      busy = r.moving || busy;
    }

    const tiedNodes = scene.nodes.filter((n) => n.tied);
    const live = scene.phase !== 'idle' && scene.phase !== 'held' && scene.phase !== 'pairing';

    for (let i = 0; i < BUNDLES; i++) {
      const holderIdx = tiedNodes.length === 0 ? -1
        : live ? Math.min(Math.max(scene.peerSlot, 0), tiedNodes.length - 1) : i % tiedNodes.length;
      const node = holderIdx >= 0 ? tiedNodes[holderIdx] : undefined;
      if (node) { this.u.ends[i * 2] = node.x; this.u.ends[i * 2 + 1] = node.y; }

      const targetFree = node ? 0 : 1;
      this.u.leave[i] = targetFree;
      if (snap) this.u.free[i] = targetFree;
      else if (this.u.free[i] !== targetFree) {
        const next = Math.max(0, Math.min(1, this.u.free[i]! + (node ? -dt / CATCH_SECS : dt / RELEASE_SECS)));
        this.u.free[i] = next;
        busy = true;
        if (next === 0) this.u.wave[i] = 0;
      }

      const severed = Boolean(node) && (scene.phase === 'failed' || scene.broken[i]!);
      const flowing = !severed && !cancelled && (scene.phase === 'active' || scene.phase === 'degraded');
      const flowTarget = flowing && !still ? flowFromBps(scene.speed[i]!) : 0;
      const adv = advanceFlow(this.u.flow[i]!, this.u.phase[i]!, flowTarget, dt, snap);
      this.u.flow[i] = adv.flow; this.u.rush[i] = adv.rush; this.u.phase[i] = adv.phase;
      busy = adv.moving || busy;

      const slackTarget = scene.phase === 'idle' || scene.phase === 'held' || scene.phase === 'pairing'
        ? (cancelled ? 0.9 : 1.0)
        : severed || cancelled ? 0.9 : flowing && flowTarget > 0 ? 0.34 - 0.29 * this.u.rush[i]! : 0.6;
      if (snap) { this.u.slack[i] = slackTarget; this.pull[i] = 0; }
      else {
        const sp = stepSpring(this.u.slack[i]!, this.pull[i]!, slackTarget, dt);
        this.u.slack[i] = sp.value; this.pull[i] = sp.speed; busy = sp.moving || busy;
      }

      const litTarget = !node ? 1.0
        : !live ? (holderIdx === scene.litSlot || scene.litSlot < 0 ? 1.0 : 0.3)
        : scene.phase === 'waiting' || scene.phase === 'verifying' ? 0.7
        : scene.phase === 'done' ? 0.9
        : severed || cancelled || flowTarget > 0 || scene.phase === 'stalled' || scene.phase === 'failed' ? 1.0 : 0.3;

      const cutTarget = severed ? 0.5 : cancelled ? CANCEL_GAP : 0;
      busy = this.moveFloat(this.u.cut, i, cutTarget, severed || cancelled ? 5 : 3, dt, snap) || busy;
      busy = this.moveFloat(this.u.lit, i, litTarget, 5, dt, snap) || busy;
      busy = this.moveFloat(this.u.hot, i, flowTarget > 0 ? 0.35 + 0.65 * flowTarget : 0, 4, dt, snap) || busy;

      const inkTarget = heldInk(scene.phase, scene.speed[i]!, severed || cancelled);
      for (let c = 0; c < 3; c++) {
        busy = this.moveFloat(this.u.ink, i * 3 + c, inkTarget[c]!, severed || cancelled ? 11 : 5, dt, snap) || busy;
      }

      if (scene.waves[i] !== this.seenWaves[i]) { this.seenWaves[i] = scene.waves[i]!; this.u.wave[i] = 0; }
      if (still || severed) this.u.wave[i] = -1;
      else if (this.u.wave[i]! >= 0) {
        this.u.wave[i] = this.u.wave[i]! + dt * WAVE_RATE;
        if (this.u.wave[i]! > WAVE_END) this.u.wave[i] = -1;
        busy = true;
      }
    }

    const looseTarget = looseInk(scene.phase);
    for (let c = 0; c < 3; c++) busy = this.moveFloat(this.u.loose, c, looseTarget[c]!, 5, dt, snap) || busy;
    return busy || !still;
  }

  private moveFloat(arr: Float32Array, idx: number, target: number, rate: number, dt: number, snap: boolean): boolean {
    if (snap) { arr[idx] = target; return false; }
    const r = approach(arr[idx]!, target, rate, dt);
    arr[idx] = r.value;
    return r.moving;
  }

  private place(scene: FibreSceneInput, height: number): void {
    this.u.flip = scene.rtl ? 1 : -1;
    this.u.rev = scene.receiving ? 1 : 0;
    const top = scene.stageHeight > 0 ? scene.stageTop : 0;
    const h = scene.stageHeight > 0 ? scene.stageHeight : height;
    this.u.stage[0] = top; this.u.stage[1] = top + h;
    const hw = scene.calm.w * 0.5, hh = scene.calm.h * 0.5;
    this.u.calm[0] = scene.calm.x + hw; this.u.calm[1] = scene.calm.y + hh;
    this.u.calm[2] = hw; this.u.calm[3] = hh;
    this.u.tag.fill(0);
    for (let i = 0; i < Math.min(3, scene.nodes.length); i++) {
      const n = scene.nodes[i]!;
      if (n.tied && n.nameWidth > 0) {
        this.u.tag[i * 4] = n.x; this.u.tag[i * 4 + 1] = n.y + 48;
        this.u.tag[i * 4 + 2] = n.nameWidth * 0.5; this.u.tag[i * 4 + 3] = 18;
      }
    }
  }
}
