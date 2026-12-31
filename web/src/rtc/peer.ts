/** WebRTC PeerConnection with 16 KiB SCTP chunking, backpressure, offline host-only mode, and lane detection. */
import type { LaneKind } from '../state/app.svelte';
import { fetchIceServers } from './signal';

const SCTP_CHUNK = 16 * 1024;
const LOW_WATER = 256 * 1024;
const HIGH_WATER = 1024 * 1024;

export interface RtcPeerCallbacks {
  onSignalSdp: (sdp: RTCSessionDescriptionInit) => void;
  onSignalIce: (candidate: RTCIceCandidateInit) => void;
  onOpen: () => void;
  onBytes: (chunk: Uint8Array) => void;
  onLane: (lane: LaneKind) => void;
  onFailed?: (reason: string) => void;
  onClose: () => void;
}

export class RtcPeer {
  private pc: RTCPeerConnection | null = null;
  private dc: RTCDataChannel | null = null;
  private pendingIce: RTCIceCandidateInit[] = [];
  private remoteSet = false;
  private closed = false;
  private disconnectTimer = 0;
  private drainWaiters: Array<{ resolve: () => void; reject: (err: Error) => void }> = [];

  constructor(
    public readonly peerId: string,
    public readonly initiator: boolean,
    private readonly turnEnabled: boolean,
    private readonly cb: RtcPeerCallbacks,
    private readonly offlineOnly = false,
  ) {}

  async start(skipAutoOffer = false): Promise<void> {
    const iceServers = this.offlineOnly ? [] : await fetchIceServers(this.turnEnabled);
    const pc = new RTCPeerConnection({ iceServers });
    this.pc = pc;

    pc.onicecandidate = (e) => {
      if (e.candidate && !this.offlineOnly) this.cb.onSignalIce(e.candidate.toJSON());
    };
    pc.oniceconnectionstatechange = () => {
      if (pc.iceConnectionState === 'connected' || pc.iceConnectionState === 'completed') {
        this.clearDisconnectTimer();
        this.detectLane();
      } else if (pc.iceConnectionState === 'failed') {
        this.failPeer('ice-failed');
      }
    };
    pc.onconnectionstatechange = () => {
      if (pc.connectionState === 'connected') {
        this.clearDisconnectTimer();
        this.detectLane();
      } else if (pc.connectionState === 'disconnected') {
        // Brief mobile network handoffs can recover within a few seconds.
        if (!this.disconnectTimer) {
          this.disconnectTimer = window.setTimeout(() => {
            this.disconnectTimer = 0;
            if (this.pc && this.pc.connectionState !== 'connected') this.failPeer('disconnected');
          }, 6000);
        }
      } else if (pc.connectionState === 'failed') {
        this.failPeer('ice-failed');
      } else if (pc.connectionState === 'closed') {
        this.notifyClose();
      }
    };

    if (this.initiator) {
      const dc = pc.createDataChannel('lintel-v2', { ordered: true });
      this.attachChannel(dc);
      if (!skipAutoOffer) {
        const offer = await pc.createOffer();
        await pc.setLocalDescription(offer);
        this.cb.onSignalSdp(offer);
      }
    } else {
      pc.ondatachannel = (e) => {
        if (e.channel.label === 'lintel-v2') this.attachChannel(e.channel);
      };
    }
  }

  private waitIceGathering(pc: RTCPeerConnection, timeoutMs = 1500): Promise<void> {
    if (pc.iceGatheringState === 'complete') return Promise.resolve();
    return new Promise((resolve) => {
      const done = () => {
        window.clearTimeout(timer);
        pc.removeEventListener('icegatheringstatechange', onChange);
        resolve();
      };
      const onChange = () => {
        if (pc.iceGatheringState === 'complete') done();
      };
      const timer = window.setTimeout(done, timeoutMs);
      pc.addEventListener('icegatheringstatechange', onChange);
    });
  }

  /** Creates a local-host-only SDP offer with gathered ICE candidates (0 KB internet). */
  async createGatheredOffer(): Promise<RTCSessionDescriptionInit> {
    if (!this.pc) await this.start(true);
    const pc = this.pc!;
    const offer = await pc.createOffer();
    await pc.setLocalDescription(offer);
    await this.waitIceGathering(pc);
    return pc.localDescription!.toJSON();
  }

  /** Accepts an offline offer and returns a gathered host-only SDP answer. */
  async acceptGatheredOffer(offer: RTCSessionDescriptionInit): Promise<RTCSessionDescriptionInit> {
    if (!this.pc) await this.start(true);
    const pc = this.pc!;
    await pc.setRemoteDescription(new RTCSessionDescription(offer));
    this.remoteSet = true;
    const answer = await pc.createAnswer();
    await pc.setLocalDescription(answer);
    await this.waitIceGathering(pc);
    return pc.localDescription!.toJSON();
  }

  private attachChannel(dc: RTCDataChannel): void {
    this.dc = dc;
    dc.binaryType = 'arraybuffer';
    dc.bufferedAmountLowThreshold = LOW_WATER;
    dc.onopen = () => {
      this.detectLane();
      this.cb.onOpen();
    };
    dc.onbufferedamountlow = () => {
      for (const w of this.drainWaiters.splice(0)) w.resolve();
    };
    dc.onmessage = (e) => {
      if (e.data instanceof ArrayBuffer) {
        this.cb.onBytes(new Uint8Array(e.data));
      }
    };
    dc.onclose = () => {
      this.rejectDrainWaiters('DataChannel closed');
      this.cb.onClose();
    };
  }

  async handleRemoteSdp(sdp: RTCSessionDescriptionInit): Promise<void> {
    if (!this.pc) await this.start();
    const pc = this.pc!;
    await pc.setRemoteDescription(new RTCSessionDescription(sdp));
    this.remoteSet = true;
    for (const cand of this.pendingIce.splice(0)) {
      await pc.addIceCandidate(new RTCIceCandidate(cand)).catch(() => {});
    }
    if (sdp.type === 'offer') {
      const answer = await pc.createAnswer();
      await pc.setLocalDescription(answer);
      this.cb.onSignalSdp(answer);
    }
  }

  async handleRemoteIce(candidate: RTCIceCandidateInit): Promise<void> {
    if (!this.pc || !this.remoteSet) {
      this.pendingIce.push(candidate);
      return;
    }
    await this.pc.addIceCandidate(new RTCIceCandidate(candidate)).catch(() => {});
  }

  private rejectDrainWaiters(reason: string): void {
    const err = new Error(reason);
    for (const w of this.drainWaiters.splice(0)) w.reject(err);
  }

  /** Sends raw bytes in <=16 KiB SCTP chunks with bounded bufferedAmount backpressure. */
  async writeBytes(data: Uint8Array): Promise<void> {
    const dc = this.dc;
    if (!dc || dc.readyState !== 'open') throw new Error('DataChannel not open');
    for (let off = 0; off < data.length; off += SCTP_CHUNK) {
      if (dc.bufferedAmount >= HIGH_WATER) {
        await new Promise<void>((resolve, reject) => this.drainWaiters.push({ resolve, reject }));
        if (dc.readyState !== 'open') throw new Error('DataChannel closed');
      }
      const slice = data.subarray(off, Math.min(off + SCTP_CHUNK, data.length));
      dc.send(slice as Uint8Array<ArrayBuffer>);
    }
  }

  async detectLane(): Promise<void> {
    if (this.offlineOnly) {
      this.cb.onLane('lan');
      return;
    }
    if (!this.pc) return;
    try {
      const stats = await this.pc.getStats();
      let localId = '';
      stats.forEach((r) => {
        if (r.type === 'candidate-pair' && (r.state === 'succeeded' || r.nominated)) {
          localId = r.localCandidateId as string;
        }
      });
      if (!localId) return;
      const cand = stats.get(localId) as { candidateType?: string } | undefined;
      if (!cand?.candidateType) return;
      const lane: LaneKind = cand.candidateType === 'host' ? 'lan' : cand.candidateType === 'relay' ? 'relay' : 'wan';
      this.cb.onLane(lane);
    } catch {
      // Ignore stats errors on older browsers.
    }
  }

  private clearDisconnectTimer(): void {
    if (this.disconnectTimer) {
      window.clearTimeout(this.disconnectTimer);
      this.disconnectTimer = 0;
    }
  }

  private failPeer(reason: string): void {
    if (this.closed) return;
    this.cb.onFailed?.(reason);
    this.notifyClose();
  }

  private notifyClose(): void {
    if (this.closed) return;
    this.closed = true;
    this.clearDisconnectTimer();
    this.rejectDrainWaiters('Peer closed');
    this.cb.onClose();
  }

  close(): void {
    this.closed = true;
    this.clearDisconnectTimer();
    this.rejectDrainWaiters('Peer closed');
    this.dc?.close();
    this.pc?.close();
    this.dc = null;
    this.pc = null;
  }
}
