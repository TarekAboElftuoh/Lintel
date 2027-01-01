/** Event-driven synchronous PauseGate for zero-bleed transfer pausing & accurate elapsed timing. */
export class PauseGate {
  private paused = false;
  private pausedAtMs = 0;
  private pausedTotalMs = 0;
  private waiters: Array<() => void> = [];

  get isPaused(): boolean {
    return this.paused;
  }

  /** Synchronously toggles paused state; returns true if state changed. */
  set(next: boolean, nowMs = performance.now()): boolean {
    if (this.paused === next) return false;
    this.paused = next;
    if (next) {
      this.pausedAtMs = nowMs;
    } else {
      if (this.pausedAtMs > 0) this.pausedTotalMs += Math.max(0, nowMs - this.pausedAtMs);
      this.pausedAtMs = 0;
      this.wakeAll();
    }
    return true;
  }

  /** Resolves immediately when unpaused, or suspends until resumed/aborted. */
  async wait(isCancelled: () => boolean): Promise<void> {
    while (this.paused && !isCancelled()) {
      await new Promise<void>((r) => this.waiters.push(r));
    }
  }

  /** Time in which the other side was silent is not transfer time. */
  leaveOut(ms: number): void { if (!this.paused) this.pausedTotalMs += ms; }

  wakeAll(): void {
    for (const w of this.waiters.splice(0)) w();
  }

  reset(): void {
    this.paused = false;
    this.pausedAtMs = 0;
    this.pausedTotalMs = 0;
    this.wakeAll();
  }

  activeElapsedSec(startMs: number, nowMs = performance.now()): number {
    return Math.max(0.05, (nowMs - startMs - this.pausedTotalMs) / 1000);
  }
}
