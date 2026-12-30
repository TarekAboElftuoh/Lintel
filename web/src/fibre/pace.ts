/** Mirrors crates/lintel-app/src/fibre/pace.rs (1:1). */

const FLOW_BASE = 0.1;
const FLOW_GAIN = 1.15;
const FASTER = 2.2;
const SLOWER = 3.0;
const PHASE_WRAP = 4096.0;
const STIFF = 22.0;
const DAMP = 5.6;
const REST = 0.004;

export function approach(cur: number, target: number, rate: number, dt: number): { value: number; moving: boolean } {
  const diff = target - cur;
  if (Math.abs(diff) <= 0.003) return { value: target, moving: false };
  const next = cur + diff * (1 - Math.exp(-rate * dt));
  return { value: next, moving: true };
}

export function flowFromBps(bytesPerSec: number): number {
  if (bytesPerSec <= 0) return 0;
  const mbps = bytesPerSec / 1_000_000;
  const raw = Math.log10(1 + mbps) / Math.log10(121);
  return Math.max(0.12, Math.min(1.0, raw));
}

export function rushFromFlow(flow: number): number {
  const k = Math.max(0, Math.min(1, (flow - 0.38) / 0.62));
  return k * k * (3 - 2 * k);
}

export function velocityFromFlow(flow: number): number {
  return FLOW_BASE * Math.min(1, flow / 0.12) + FLOW_GAIN * flow * flow;
}

export function advanceFlow(
  curFlow: number,
  curPhase: number,
  target: number,
  dt: number,
  snap: boolean,
): { flow: number; rush: number; phase: number; moving: boolean } {
  let flow = target;
  if (!snap) {
    const rate = target > curFlow ? FASTER : SLOWER;
    flow = approach(curFlow, target, rate, dt).value;
  }
  const rush = rushFromFlow(flow);
  const phase = (curPhase + velocityFromFlow(flow) * dt) % PHASE_WRAP;
  return { flow, rush, phase, moving: flow > 0 };
}

export function stepSpring(
  value: number,
  speed: number,
  target: number,
  dt: number,
): { value: number; speed: number; moving: boolean } {
  const nextSpeed = speed + ((target - value) * STIFF - speed * DAMP) * dt;
  const nextValue = value + nextSpeed * dt;
  if (Math.abs(target - nextValue) < REST && Math.abs(nextSpeed) < REST * 4) {
    return { value: target, speed: 0, moving: false };
  }
  return { value: nextValue, speed: nextSpeed, moving: true };
}

export class BeatSmoother {
  private mean = 0;
  private owed = 0;

  even(dt: number): number {
    if (this.mean === 0 || Math.abs(dt - this.mean) > this.mean * 0.4) {
      this.mean = dt;
      this.owed = 0;
      return dt;
    }
    this.mean += (dt - this.mean) * 0.1;
    this.owed += dt - this.mean;
    const paid = this.owed * 0.1;
    this.owed -= paid;
    return this.mean + paid;
  }

  reset(): void {
    this.mean = 0;
    this.owed = 0;
  }
}
