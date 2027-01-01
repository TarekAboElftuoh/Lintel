/** WebRTC PeerConnection with striped, tight-backpressure writes, early ICE queuing, and lane detection. */
import type { LaneKind } from '../state/app.svelte';
import { Lanes } from './lanes';
import { fetchIceServers } from './signal';
import { Stripe } from './stripe';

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
  private startPromise: Promise<void> | null = null;
  private pendingIce: RTCIceCandidateInit[] = [];
  private remoteSet = false;
  private openFired = false;
  private closed = false;
  private disconnectTimer = 0;
  private blobQueue: Promise<void> = Promise.resolve();
  private readonly stripe = new Stripe(
    (chunk) => { if (!this.closed) this.cb.onBytes(chunk); },
    (reason) => this.failPeer(reason),
  );
  private readonly lanes = new Lanes({
    iceServers: async () => (this.offlineOnly ? [] : fetchIceServers(this.turnEnabled)),
    onLane: (dc) => {
      dc.onmessage = (e) => { if (!this.closed && e.data instanceof ArrayBuffer) this.stripe.receive(new Uint8Array(e.data), false); };
      this.stripe.add(dc);
    },
    onLost: () => this.failPeer('lane-lost'),
  });

  constructor(
    public readonly peerId: string,
    public readonly initiator: boolean,
    private readonly turnEnabled: boolean,
    private readonly cb: RtcPeerCallbacks,
    private readonly offlineOnly = false,
  ) {}

  start(skipAutoOffer = false): Promise<void> {
    if (!this.startPromise) this.startPromise = this.initPc(skipAutoOffer);
    return this.startPromise;
  }

  private async initPc(skipAutoOffer: boolean): Promise<void> {
    const iceServers = this.offlineOnly ? [] : await fetchIceServers(this.turnEnabled);
    if (this.closed) return;
    const pc = new RTCPeerConnection({ iceServers });
    this.pc = pc;
    pc.onicecandidate = (e) => {
      if (!this.closed && e.candidate && !this.offlineOnly) this.cb.onSignalIce(e.candidate.toJSON());
    };
    pc.oniceconnectionstatechange = () => {
      if (this.closed) return;
      if (pc.iceConnectionState === 'connected' || pc.iceConnectionState === 'completed') {
        this.clearDisconnectTimer();
        void this.detectLane();
      } else if (pc.iceConnectionState === 'failed') this.failPeer('ice-failed');
    };
    pc.onconnectionstatechange = () => {
      if (this.closed) return;
      if (pc.connectionState === 'connected') {
        this.clearDisconnectTimer();
        void this.detectLane();
      } else if (pc.connectionState === 'disconnected') {
        if (!this.disconnectTimer) {
          this.disconnectTimer = window.setTimeout(() => {
            this.disconnectTimer = 0;
            if (!this.closed && this.pc && this.pc.connectionState !== 'connected') this.failPeer('disconnected');
          }, 6000);
        }
      } else if (pc.connectionState === 'failed') this.failPeer('ice-failed');
      else if (pc.connectionState === 'closed') this.notifyClose();
    };
    if (this.initiator) {
      const dc = pc.createDataChannel('lintel-v2', { ordered: true });
      this.attachChannel(dc);
      if (!skipAutoOffer) {
        const offer = await pc.createOffer();
        if (this.closed) return;
        await pc.setLocalDescription(offer);
        this.cb.onSignalSdp(offer);
      }
    } else {
      pc.ondatachannel = (e) => {
        if (!this.closed && e.channel.label === 'lintel-v2') this.attachChannel(e.channel);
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
      const onChange = () => { if (pc.iceGatheringState === 'complete') done(); };
      const timer = window.setTimeout(done, timeoutMs);
      pc.addEventListener('icegatheringstatechange', onChange);
    });
  }

  async createGatheredOffer(): Promise<RTCSessionDescriptionInit> {
    await this.start(true);
    const pc = this.pc!;
    const offer = await pc.createOffer();
    await pc.setLocalDescription(offer);
    await this.waitIceGathering(pc);
    return pc.localDescription!.toJSON();
  }

  async acceptGatheredOffer(offer: RTCSessionDescriptionInit): Promise<RTCSessionDescriptionInit> {
    await this.start(true);
    const pc = this.pc!;
    await pc.setRemoteDescription(new RTCSessionDescription(offer));
    this.remoteSet = true;
    const answer = await pc.createAnswer();
    await pc.setLocalDescription(answer);
    await this.waitIceGathering(pc);
    return pc.localDescription!.toJSON();
  }

  private fireOpen(): void {
    if (this.closed || this.openFired) return;
    this.openFired = true;
    void this.detectLane();
    this.cb.onOpen();
  }

  private attachChannel(dc: RTCDataChannel): void {
    this.dc = dc;
    dc.binaryType = 'arraybuffer';
    this.stripe.add(dc);
    dc.onopen = () => this.fireOpen();
    dc.onmessage = (e) => {
      if (this.closed) return;
      if (typeof e.data === 'string') {
        const text = e.data;
        this.blobQueue = this.blobQueue.then(() => this.stripe.receiveText(text));
      } else if (e.data instanceof ArrayBuffer) {
        const bytes = new Uint8Array(e.data);
        this.blobQueue = this.blobQueue.then(() => { if (!this.closed) this.stripe.receive(bytes, true); });
      } else if (typeof Blob !== 'undefined' && e.data instanceof Blob) {
        const blob = e.data;
        this.blobQueue = this.blobQueue.then(async () => {
          const buf = await blob.arrayBuffer();
          if (!this.closed) this.stripe.receive(new Uint8Array(buf), true);
        });
      }
    };
    dc.onclose = () => this.notifyClose();
    if (dc.readyState === 'open') this.fireOpen();
  }

  async handleRemoteSdp(sdp: RTCSessionDescriptionInit): Promise<void> {
    if (this.closed) return;
    await this.start(true);
    const pc = this.pc;
    if (!pc || this.closed) return;
    await pc.setRemoteDescription(new RTCSessionDescription(sdp));
    this.remoteSet = true;
    for (const cand of this.pendingIce.splice(0)) {
      await pc.addIceCandidate(new RTCIceCandidate(cand)).catch(() => {});
    }
    if (sdp.type === 'offer') {
      const answer = await pc.createAnswer();
      if (this.closed) return;
      await pc.setLocalDescription(answer);
      this.cb.onSignalSdp(answer);
    }
  }

  async handleRemoteIce(candidate: RTCIceCandidateInit): Promise<void> {
    if (this.closed) return;
    if (!this.pc || !this.remoteSet) { this.pendingIce.push(candidate); return; }
    await this.pc.addIceCandidate(new RTCIceCandidate(candidate)).catch(() => {});
  }

  writeBytes(data: Uint8Array): Promise<void> {
    if (this.closed) return Promise.reject(new Error('Peer closed'));
    return this.stripe.write(data);
  }

  /** Called on the side that made the first connection, once both have said they take lanes. */
  openLanes(send: (body: Uint8Array) => Promise<void>): Promise<void> { return this.lanes.open(send); }
  laneSignal(body: Uint8Array, send: (body: Uint8Array) => Promise<void>): Promise<void> { return this.lanes.signal(body, send); }

  async detectLane(): Promise<void> {
    if (this.offlineOnly) { this.cb.onLane('lan'); return; }
    if (!this.pc || this.closed) return;
    try {
      const stats = await this.pc.getStats();
      let localId = '';
      stats.forEach((r) => {
        if (r.type === 'candidate-pair' && (r.state === 'succeeded' || r.nominated)) localId = r.localCandidateId as string;
      });
      if (!localId) return;
      const cand = stats.get(localId) as { candidateType?: string } | undefined;
      if (!cand?.candidateType) return;
      this.cb.onLane(cand.candidateType === 'host' ? 'lan' : cand.candidateType === 'relay' ? 'relay' : 'wan');
    } catch { /* ignore older browsers */ }
  }

  private clearDisconnectTimer(): void {
    if (this.disconnectTimer) { window.clearTimeout(this.disconnectTimer); this.disconnectTimer = 0; }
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
    this.stripe.fail('Peer closed');
    this.lanes.close();
    this.cb.onClose();
  }

  close(): void {
    this.closed = true;
    this.clearDisconnectTimer();
    this.stripe.fail('Peer closed');
    this.lanes.close();
    this.dc?.close();
    this.pc?.close();
    this.dc = null;
    this.pc = null;
  }
}
