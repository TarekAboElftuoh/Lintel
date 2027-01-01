/**
 * One connection or all of them? One is best on a clean network, all are best where packets get lost,
 * and only trying tells which. Starts with one, tries all when that is slow, keeps what was faster,
 * and looks again now and then, less often each time the answer stays the same.
 */
export const SLOW_BYTES_PER_SEC = 3_000_000;
const TRY_WATCHES = 4;
const BETTER = 1.2;
const GAP_MIN = 10;
const GAP_MAX = 80;

export class LaneChoice {
  wide = false;
  private usual = 0;
  private slowRuns = 0;
  private rest = 0;
  private gap = GAP_MIN;
  private trial: number[] | null = null;

  /** One watch has passed at this pace, in bytes per second. */
  told(pace: number): void {
    if (this.trial) {
      this.trial.push(pace);
      if (this.trial.length < TRY_WATCHES) return;
      // The first watch still carries the old way in its buffers.
      const tried = this.trial.slice(1).reduce((a, b) => a + b, 0) / (TRY_WATCHES - 1);
      this.trial = null;
      if (tried > this.usual * BETTER) {
        this.usual = tried;
        this.gap = GAP_MIN;
      } else {
        this.wide = !this.wide;
        this.gap = Math.min(GAP_MAX, this.gap * 2);
      }
      this.rest = this.gap;
      return;
    }
    this.usual = this.usual === 0 ? pace : this.usual * 0.6 + pace * 0.4;
    if (this.rest > 0) { this.rest -= 1; return; }
    if (!this.wide) {
      this.slowRuns = pace < SLOW_BYTES_PER_SEC ? this.slowRuns + 1 : 0;
      if (this.slowRuns < 2) return;
      this.slowRuns = 0;
    }
    this.wide = !this.wide;
    this.trial = [];
  }
}
