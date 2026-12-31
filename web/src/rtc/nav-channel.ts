/** Same-origin BroadcastChannel handoff to prevent duplicate-tab room WS collisions. */
type NavMsg =
  | { type: 'join-room'; code: string; senderId: string }
  | { type: 'join-ack'; code: string; to: string };

export class NavChannel {
  private readonly ch: BroadcastChannel | null;
  private readonly waiters = new Map<string, (acked: boolean) => void>();

  constructor(
    private readonly selfId: string,
    private readonly canTakeOver: () => boolean,
    private readonly onTakeOver: (code: string) => void,
  ) {
    this.ch = typeof BroadcastChannel !== 'undefined' ? new BroadcastChannel('lintel-nav') : null;
    if (this.ch) {
      this.ch.onmessage = (ev: MessageEvent<NavMsg>) => {
        const msg = ev.data;
        if (!msg || typeof msg !== 'object') return;
        if (msg.type === 'join-room' && msg.senderId !== this.selfId && this.canTakeOver()) {
          this.ch?.postMessage({ type: 'join-ack', code: msg.code, to: msg.senderId } satisfies NavMsg);
          this.onTakeOver(msg.code);
        } else if (msg.type === 'join-ack' && msg.to === this.selfId) {
          const resolve = this.waiters.get(msg.code);
          if (resolve) {
            this.waiters.delete(msg.code);
            resolve(true);
          }
        }
      };
    }
  }

  /** Asks if another open Lintel tab can handle this deep-link room join in-place. */
  handoffRoom(code: string, timeoutMs = 150): Promise<boolean> {
    if (!this.ch) return Promise.resolve(false);
    return new Promise((resolve) => {
      const timer = window.setTimeout(() => {
        this.waiters.delete(code);
        resolve(false);
      }, timeoutMs);
      this.waiters.set(code, (acked) => {
        window.clearTimeout(timer);
        resolve(acked);
      });
      this.ch!.postMessage({ type: 'join-room', code, senderId: this.selfId } satisfies NavMsg);
    });
  }

  close(): void {
    for (const resolve of this.waiters.values()) resolve(false);
    this.waiters.clear();
    this.ch?.close();
  }
}
