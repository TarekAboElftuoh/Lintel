/** Mirrors crates/lintel-app/src/fibre/clock.rs & quality.rs (120/90/60/30 + 0 hidden). */
import { QUALITY_DESKTOP, QUALITY_MOBILE } from './shader-vert';

export const CEILINGS = [120, 90, 60, 30] as const;
const SLOW_LIMIT = 30;
const CALM_MS = 20_000;
const CALM_MOST_MS = 320_000;

export function refreshesPerFrame(hz: number, ceiling: number): number {
  return Math.max(1, Math.ceil(hz / (ceiling * 1.02)));
}

export function ceilingsFor(hz: number): number[] {
  const out: number[] = [];
  for (const c of CEILINGS) {
    const prev = out[out.length - 1];
    if (prev === undefined || refreshesPerFrame(hz, prev) !== refreshesPerFrame(hz, c)) {
      out.push(c);
    }
  }
  return out;
}

export class AdaptiveQuality {
  private readonly steps: readonly number[];
  private level = 0;
  private rates: number[] = [120];
  private hz = 60;
  private battery = false;
  private slow = 0;
  private calmSince = 0;
  private calmMs = CALM_MS;
  private climbed = false;

  constructor(mobile: boolean) {
    this.steps = mobile ? QUALITY_MOBILE : QUALITY_DESKTOP;
  }

  updateDisplay(hz: number, battery: boolean): void {
    this.battery = battery;
    const clamped = hz >= 20 && hz <= 360 ? hz : 60;
    if (Math.abs(clamped - this.hz) > 2) {
      this.hz = clamped;
      this.rates = ceilingsFor(clamped);
      this.level = Math.min(this.level, this.lowest());
    }
  }

  private lowest(): number {
    return this.steps.length - 1 + this.rates.length - 1;
  }

  strands(): number {
    return this.steps[Math.min(this.level, this.steps.length - 1)]!;
  }

  gain(): number {
    return Math.sqrt(this.steps[0]! / this.strands());
  }

  ceiling(): number {
    const down = Math.max(0, this.level - (this.steps.length - 1));
    const load = this.rates[down] ?? 120;
    return this.battery ? Math.min(load, 60) : load;
  }

  minStepMs(): number {
    const n = refreshesPerFrame(this.hz, this.ceiling());
    return (1000 / this.hz) * n;
  }

  note(nowMs: number, workMs: number, gapMs: number): void {
    const step = this.minStepMs();
    if (workMs * 4 > step * 3 || gapMs * 2 > step * 3) {
      this.slow += 1;
      this.calmSince = 0;
      if (this.slow >= SLOW_LIMIT) {
        this.slow = 0;
        if (this.level < this.lowest()) {
          this.level += 1;
          if (this.climbed) {
            this.calmMs = Math.min(this.calmMs * 2, CALM_MOST_MS);
            this.climbed = false;
          }
        }
      }
      return;
    }
    this.slow = 0;
    if (this.level === 0) return;
    if (this.calmSince === 0) this.calmSince = nowMs;
    if (nowMs - this.calmSince >= this.calmMs) {
      this.level -= 1;
      this.climbed = true;
      this.calmSince = 0;
    }
  }

  rest(): void {
    this.slow = 0;
    this.calmSince = 0;
  }
}
