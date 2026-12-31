/** Coordinates signaling (RadarDO/RoomDO), offline host-only SDP, WebRTC peers, Noise/SAS, and TransferEngine. */
import { store, type ConflictPolicy, type LaneKind } from '../state/app.svelte';
import { formatSas } from '../i18n/bidi';
import { tr } from '../i18n/strings';
import { CAPS, CHANNEL_WEBRTC, FrameType } from '../proto/frame';
import { decodeHello, encodeHello } from '../proto/messages';
import { generateKeyPair } from '../proto/noise';
import { defaultSignalBase, type RemotePeerMeta, type SignalEvent, SignalSocket } from './signal';
import { decodeOfflineSdp, encodeOfflineSdp } from './offline-sdp';
import { RtcPeer } from './peer';
import { LintelLink } from './link';
import { TransferEngine } from './transfer';

export class WebSessionController {
  private readonly selfId = crypto.randomUUID().slice(0, 16);
  private readonly localStatic = generateKeyPair();
  private readonly groupId = crypto.getRandomValues(new Uint8Array(16));
  private readonly engine = new TransferEngine();
  private radar: SignalSocket | null = null;
  private room: SignalSocket | null = null;
  private links = new Map<string, LintelLink>();
  private offlinePeerId: string | null = null;
  private onHash = () => this.checkRoomHash();

  start(): void {
    const kind = /Android|iPhone|iPad/i.test(navigator.userAgent) ? 'phone' : 'laptop';
    const qs = `id=${encodeURIComponent(this.selfId)}&name=${encodeURIComponent(store.deviceName)}&kind=${kind}`;
    this.radar = new SignalSocket(
      `${defaultSignalBase()}/ws/radar?${qs}`,
      (ev) => this.onSignal(ev, this.radar!),
      (online) => (store.signalOnline = online),
    );
    this.radar.connect();
    this.checkRoomHash();
    window.addEventListener('hashchange', this.onHash);
  }

  private checkRoomHash(): void {
    const m = /r=(\d{6})/.exec(window.location.hash);
    if (!m) return;
    history.replaceState(null, '', window.location.pathname);
    this.joinRoom(m[1]!);
  }

  renameSelf(raw: string): void {
    const clean = raw.replace(/[\u0000-\u001f\u202a-\u202e\u2066-\u2069]/g, '').trim().slice(0, 40);
    if (!clean) return;
    store.deviceName = clean;
    store.saveSettings();
    this.radar?.send({ type: 'rename', name: clean });
    this.room?.send({ type: 'rename', name: clean });
    store.showToast(tr(store.lang, 'web.device.saved'));
  }

  createRoom(): void {
    const digits = String(crypto.getRandomValues(new Uint32Array(1))[0]! % 1_000_000).padStart(6, '0');
    this.joinRoom(digits);
  }

  joinRoom(code: string): void {
    store.roomCode = code;
    store.roomExpiresAt = Date.now() + 120_000;
    this.room?.close();
    const kind = /Android|iPhone|iPad/i.test(navigator.userAgent) ? 'phone' : 'laptop';
    const qs = `id=${encodeURIComponent(this.selfId)}&name=${encodeURIComponent(store.deviceName)}&kind=${kind}`;
    this.room = new SignalSocket(`${defaultSignalBase()}/ws/room/${code}?${qs}`, (ev) => this.onSignal(ev, this.room!));
    this.room.connect();
  }

  connectToPeer(peerId: string): void {
    this.startLink(peerId, true, this.radar!);
    store.sheet = 'none';
    store.phase = 'pairing';
  }

  /** Starts a 0-KB offline hotspot pairing as initiator and returns compact L1O: offer token. */
  async createOfflineOffer(): Promise<string> {
    if (this.offlinePeerId) this.unpairPeer(this.offlinePeerId);
    const peerId = `offline-${crypto.randomUUID().slice(0, 8)}`;
    this.offlinePeerId = peerId;
    const link = this.startLink(peerId, true, null, true);
    const desc = await link.peer.createGatheredOffer();
    return encodeOfflineSdp(desc);
  }

  /** Joins a 0-KB offline hotspot pairing from an L1O: offer token and returns L1A: answer token. */
  async acceptOfflineOffer(token: string): Promise<string> {
    if (this.offlinePeerId) this.unpairPeer(this.offlinePeerId);
    const offer = decodeOfflineSdp(token);
    if (offer.type !== 'offer') throw new Error('Expected offer');
    const peerId = `offline-${crypto.randomUUID().slice(0, 8)}`;
    this.offlinePeerId = peerId;
    const link = this.startLink(peerId, false, null, true);
    const answer = await link.peer.acceptGatheredOffer(offer);
    return encodeOfflineSdp(answer);
  }

  /** Completes a 0-KB offline hotspot pairing on the initiator with the L1A: answer token. */
  async applyOfflineAnswer(token: string): Promise<void> {
    const answer = decodeOfflineSdp(token);
    if (answer.type !== 'answer' || !this.offlinePeerId) throw new Error('Expected answer');
    const link = this.links.get(this.offlinePeerId);
    if (!link) throw new Error('No pending offline session');
    await link.peer.handleRemoteSdp(answer);
  }

  private onSignal(ev: SignalEvent, via: SignalSocket): void {
    if (ev.type === 'roster') {
      store.nearby = ev.peers.map((p) => ({ ...p, paired: false, lane: null, connected: false }));
    } else if (ev.type === 'peer-joined') {
      if (!store.nearby.some((p) => p.id === ev.peer.id) && !store.peers.some((p) => p.id === ev.peer.id)) {
        store.nearby = [...store.nearby, { ...ev.peer, paired: false, lane: null, connected: false }];
      }
    } else if (ev.type === 'peer-updated') {
      store.nearby = store.nearby.map((p) => (p.id === ev.peer.id ? { ...p, name: ev.peer.name } : p));
      store.peers = store.peers.map((p) => (p.id === ev.peer.id ? { ...p, name: ev.peer.name } : p));
    } else if (ev.type === 'peer-left') {
      store.nearby = store.nearby.filter((p) => p.id !== ev.id);
    } else if (ev.type === 'room-joined' && ev.initiator && ev.peers[0]) {
      this.startLink(ev.peers[0].id, true, via);
    } else if (ev.type === 'sdp') {
      let link = this.links.get(ev.from);
      if (!link) link = this.startLink(ev.from, false, via);
      link.peer.handleRemoteSdp(ev.sdp).catch(() => {});
    } else if (ev.type === 'ice') {
      this.links.get(ev.from)?.peer.handleRemoteIce(ev.candidate).catch(() => {});
    }
  }

  private startLink(peerId: string, initiator: boolean, via: SignalSocket | null, offlineOnly = false): LintelLink {
    const peer = new RtcPeer(peerId, initiator, store.turnFallback, {
      onSignalSdp: (sdp) => via?.send({ type: 'sdp', to: peerId, sdp }),
      onSignalIce: (candidate) => via?.send({ type: 'ice', to: peerId, candidate }),
      onOpen: () => this.runHandshake(link),
      onBytes: (chunk) => link.feedBytes(chunk),
      onLane: (lane: LaneKind) => {
        store.activeLane = lane;
        store.peers = store.peers.map((p) => (p.id === peerId ? { ...p, lane } : p));
      },
      onClose: () => {
        link.fail('closed');
        this.links.delete(peerId);
        this.engine.onPeerClosed();
        store.peers = store.peers.filter((p) => p.id !== peerId);
      },
    }, offlineOnly);
    const link = new LintelLink(peer, this.localStatic);
    this.links.set(peerId, link);
    if (initiator && !offlineOnly) peer.start().catch(() => {});
    return link;
  }

  private async runHandshake(link: LintelLink): Promise<void> {
    const peerId = link.peer.peerId;
    store.phase = 'pairing';
    try {
      const matched = await link.handshakeAndSas((code) => {
        const laneKey = store.activeLane === 'lan' ? 'web.lane.lan' : store.activeLane === 'relay' ? 'web.lane.relay' : 'web.lane.wan';
        store.sas = { peerId, code: formatSas(code), transport: tr(store.lang, laneKey), expiresAt: Date.now() + 120_000, phase: 'compare', matchedName: '' };
        store.sheet = 'sas';
      });
      if (!matched) {
        if (store.sas?.peerId === peerId) store.sas = { ...store.sas, phase: 'rejected' };
        store.phase = 'idle';
        link.peer.close();
        return;
      }

      await link.sendFrame(encodeHello(link.sessionId, CHANNEL_WEBRTC, this.groupId, CAPS.PICTURE, store.deviceName));
      const frames = await link.recvFrames();
      const hello = frames.find((f) => f.kind === FrameType.Hello);
      const info = hello ? decodeHello(hello.body) : { name: 'Peer' };

      const kind: RemotePeerMeta['kind'] = store.nearby.find((n) => n.id === peerId)?.kind ?? 'laptop';
      store.nearby = store.nearby.filter((n) => n.id !== peerId);
      store.peers = [...store.peers.filter((p) => p.id !== peerId), { id: peerId, name: info.name, kind, paired: true, lane: store.activeLane ?? 'lan', connected: true }];
      store.selectedPeerId = peerId;
      store.phase = 'idle';
      store.ripple();
      if (store.sas?.peerId === peerId) store.sas = { ...store.sas, phase: 'matched', matchedName: info.name };
      this.room?.close();
      this.room = null;
      store.roomCode = '';
      store.roomExpiresAt = 0;
      this.readLoop(link);
    } catch {
      store.phase = 'idle';
      link.peer.close();
    }
  }

  private async readLoop(link: LintelLink): Promise<void> {
    try {
      while (true) {
        for (const frame of await link.recvFrames()) await this.engine.handleFrame(link, frame);
      }
    } catch {
      // Peer closed.
    }
  }

  answerSas(match: boolean): void {
    const peerId = store.sas?.peerId;
    if (!peerId) return;
    if (match && store.sas) store.sas = { ...store.sas, phase: 'waiting' };
    this.links.get(peerId)?.confirmSas(match);
  }

  async answerOffer(accept: boolean, conflict: ConflictPolicy): Promise<void> {
    const link = store.offer ? this.links.get(store.offer.peerId) : null;
    if (link) await this.engine.answerOffer(link, accept, conflict, true).catch(() => { store.phase = 'failed'; });
  }

  async sendTray(): Promise<void> {
    const peer = store.selectedPeer;
    const link = peer ? this.links.get(peer.id) : null;
    if (peer && link && store.tray.length > 0) {
      await this.engine
        .sendFiles(link, peer.name, store.tray.map((t) => ({ file: t.file, relPath: t.relPath })))
        .catch(() => { store.phase = 'failed'; });
    }
  }

  async sendText(text: string): Promise<void> {
    const link = store.selectedPeer ? this.links.get(store.selectedPeer.id) : null;
    if (link) await this.engine.sendText(link, text).catch(() => {});
  }

  async sendClipboard(): Promise<void> {
    const link = store.selectedPeer ? this.links.get(store.selectedPeer.id) : null;
    if (link) await this.engine.sendClipboard(link).catch(() => {});
  }

  togglePause(): void { store.paused = !store.paused; }
  async cancelTransfer(): Promise<void> { await this.engine.cancel(store.selectedPeer ? this.links.get(store.selectedPeer.id) ?? null : null); }
  resetDone(): void { store.phase = 'idle'; store.progress = 0; store.speedBps = 0; }
  renamePeer(peerId: string, name: string): void { store.peers = store.peers.map((p) => (p.id === peerId ? { ...p, name } : p)); }
  unpairPeer(peerId: string): void { this.links.get(peerId)?.peer.close(); this.links.delete(peerId); store.peers = store.peers.filter((p) => p.id !== peerId); }
  destroy(): void { window.removeEventListener('hashchange', this.onHash); this.radar?.close(); this.room?.close(); for (const link of this.links.values()) link.peer.close(); this.links.clear(); }
}
