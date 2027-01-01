/**
 * A phone that shows another app may freeze the browser: the link goes silent, the browser calls it
 * `disconnected` and then `failed`, and it comes back by itself when the page runs again. Nothing is
 * lost meanwhile, because the DataChannel sends again what was not confirmed. So a paired link waits.
 */
const STEP_MS = 1000;
/** Before the link is paired. */
const SHORT_MS = 6000;
/** Another browser. The PC program waits as long for a page (`AWAY` in `scheduler/state.rs`). */
export const AWAY_MS = 300_000;
/** The PC program: nothing freezes it, so a long silence means that it is gone. */
export const NATIVE_MS = 30_000;
/** After this page itself was frozen: a link that is still there is back within a second or so. */
export const WOKE_MS = 30_000;
/** A short gap in the network is not shown. */
const SHOW_MS = 1500;
/** The extra connections may come back a little later than the first. */
const SETTLE_MS = 10_000;

/** A transfer in which nothing has come in for this long is shown as waiting. */
const QUIET_MS = 6500; // The PC says something every 5 s, also while it pauses.

/**
 * During a transfer something comes in all the time, data or answers. After a silence the sender's
 * browser may take as long again to try once more (SCTP doubles its pauses), although the link is back.
 */
export class Quiet {
  private last = performance.now();
  heard(): void { this.last = performance.now(); }
  /** Once a second. `moving` is false when there is nothing to expect. Returns how long it has been quiet, or 0. */
  check(moving: boolean): number {
    if (!moving) this.heard();
    const ms = performance.now() - this.last;
    return ms > QUIET_MS ? ms : 0;
  }
}

/** A timeout that counts only time in which this page could run, so none is due the moment it wakes. */
export function awakeTimeout(ms: number, fn: () => void): () => void {
  let left = ms; let at = performance.now(); let id = 0;
  const arm = () => { id = window.setTimeout(tick, Math.max(1, Math.min(STEP_MS, left))); };
  const tick = () => {
    const now = performance.now();
    left -= Math.min(now - at, STEP_MS * 2); at = now;
    if (left <= 0) fn(); else arm();
  };
  arm();
  return () => window.clearTimeout(id);
}

export interface AwayHooks {
  /** The other side went silent, or is back. */
  onAway: (away: boolean) => void;
  onGone: (reason: string) => void;
}

export class Away {
  private patience = 0;
  private backAt = -Infinity;
  private shown = false;
  private beat = 0; private beatId = 0; private wokeAt = -Infinity;
  private stops: Array<() => void> = [];

  constructor(private readonly hooks: AwayHooks) {}

  /** From now on silence is waited out. */
  wait(ms = AWAY_MS): void {
    this.patience = ms; this.beat = performance.now();
    this.beatId = window.setInterval(() => {
      const now = performance.now();
      if (now - this.beat > STEP_MS * 4) {
        this.wokeAt = now;
        if (this.stops.length > 0) this.giveUpIn(WOKE_MS);
      }
      this.beat = now;
    }, STEP_MS);
  }

  private giveUpIn(ms: number): void {
    this.stops.push(awakeTimeout(ms, () => { this.stop(); this.hooks.onGone('disconnected'); }));
  }

  trouble(failed: boolean): void {
    if (failed && !this.patience) { this.stop(); this.hooks.onGone('ice-failed'); return; }
    if (this.stops.length > 0) return;
    this.giveUpIn(!this.patience ? SHORT_MS : performance.now() - this.wokeAt < SETTLE_MS ? WOKE_MS : this.patience);
    if (this.patience) this.stops.push(awakeTimeout(SHOW_MS, () => { this.shown = true; this.hooks.onAway(true); }));
  }

  well(): void {
    if (this.stops.length === 0) return;
    this.stop(); this.backAt = performance.now();
    if (this.shown) { this.shown = false; this.hooks.onAway(false); }
  }

  /** Silent now, or back only just. */
  get settling(): boolean { return this.stops.length > 0 || performance.now() - this.backAt < SETTLE_MS; }

  end(): void { this.stop(); if (this.beatId) window.clearInterval(this.beatId); }
  private stop(): void { for (const s of this.stops.splice(0)) s(); }
}
