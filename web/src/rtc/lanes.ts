import { awakeTimeout } from './away';

/** Opens the extra connections of a paired link. Their offers travel inside the encrypted link itself. */
export const EXTRA_LANES = 5;
const GATHER_MS = 2500;
const LOST_MS = 6000;

interface LaneSignal { i: number; type: 'offer' | 'answer'; sdp: string }

export interface LaneHooks {
  iceServers: () => Promise<RTCIceServer[]>;
  onLane: (dc: RTCDataChannel, pc: RTCPeerConnection) => void;
  /** The whole link is silent, or only just back: a lane is not given up then. */
  settling: () => boolean;
  /** A lane that had joined is gone: what it still carried is lost. */
  onLost: () => void;
}

function gathered(pc: RTCPeerConnection): Promise<void> {
  if (pc.iceGatheringState === 'complete') return Promise.resolve();
  return new Promise((resolve) => {
    const done = () => { window.clearTimeout(timer); resolve(); };
    const timer = window.setTimeout(done, GATHER_MS);
    pc.addEventListener('icegatheringstatechange', () => { if (pc.iceGatheringState === 'complete') done(); });
  });
}

export function encodeLane(s: LaneSignal): Uint8Array {
  return new TextEncoder().encode(JSON.stringify(s));
}

export function decodeLane(body: Uint8Array): LaneSignal | null {
  try {
    const s = JSON.parse(new TextDecoder().decode(body)) as Partial<LaneSignal>;
    const ok = Number.isInteger(s.i) && s.i! >= 0 && s.i! < EXTRA_LANES
      && (s.type === 'offer' || s.type === 'answer') && typeof s.sdp === 'string';
    return ok ? (s as LaneSignal) : null;
  } catch {
    return null;
  }
}

export class Lanes {
  private readonly pcs = new Map<number, RTCPeerConnection>();
  private closed = false;

  constructor(private readonly hooks: LaneHooks) {}

  private async make(i: number): Promise<RTCPeerConnection | null> {
    if (this.closed || this.pcs.has(i)) return null;
    const pc = new RTCPeerConnection({ iceServers: await this.hooks.iceServers() });
    if (this.closed) { pc.close(); return null; }
    this.pcs.set(i, pc);
    return pc;
  }

  private attach(dc: RTCDataChannel, pc: RTCPeerConnection): void {
    dc.binaryType = 'arraybuffer';
    let joined = false;
    let stop: (() => void) | null = null;
    const lost = () => { if (joined && !this.closed) this.hooks.onLost(); };
    const watch = () => {
      stop = awakeTimeout(LOST_MS, () => { stop = null; if (this.hooks.settling()) watch(); else lost(); });
    };
    const join = () => {
      if (joined || this.closed) return;
      joined = true;
      this.hooks.onLane(dc, pc);
    };
    dc.onopen = join;
    dc.onclose = lost;
    pc.onconnectionstatechange = () => {
      const bad = pc.connectionState === 'failed' || pc.connectionState === 'disconnected';
      if (bad && !this.closed) { if (!stop) watch(); } else { stop?.(); stop = null; }
    };
    if (dc.readyState === 'open') join();
  }

  /** The side that made the first connection makes these as well. A lane that cannot open is simply not used. */
  async open(send: (body: Uint8Array) => Promise<void>): Promise<void> {
    await Promise.all(Array.from({ length: EXTRA_LANES }, async (_, i) => {
      try {
        const pc = await this.make(i);
        if (!pc) return;
        this.attach(pc.createDataChannel('lintel-lane', { ordered: true }), pc);
        await pc.setLocalDescription(await pc.createOffer());
        await gathered(pc);
        if (!this.closed) await send(encodeLane({ i, type: 'offer', sdp: pc.localDescription!.sdp }));
      } catch { /* the link works without it */ }
    }));
  }

  async signal(body: Uint8Array, send: (body: Uint8Array) => Promise<void>): Promise<void> {
    const s = decodeLane(body);
    if (!s || this.closed) return;
    try {
      if (s.type === 'answer') {
        const pc = this.pcs.get(s.i);
        if (pc?.signalingState === 'have-local-offer') await pc.setRemoteDescription({ type: 'answer', sdp: s.sdp });
        return;
      }
      const pc = await this.make(s.i);
      if (!pc) return;
      pc.ondatachannel = (e) => this.attach(e.channel, pc);
      await pc.setRemoteDescription({ type: 'offer', sdp: s.sdp });
      await pc.setLocalDescription(await pc.createAnswer());
      await gathered(pc);
      if (!this.closed) await send(encodeLane({ i: s.i, type: 'answer', sdp: pc.localDescription!.sdp }));
    } catch { /* the link works without it */ }
  }

  close(): void {
    this.closed = true;
    for (const pc of this.pcs.values()) pc.close();
    this.pcs.clear();
  }
}
