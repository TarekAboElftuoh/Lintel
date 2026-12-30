/** Coordinates signaling (RadarDO/RoomDO), WebRTC peers, Noise/SAS, and TransferEngine. */
import { store, type ConflictPolicy, type LaneKind } from '../state/app.svelte';
import { formatSas } from '../i18n/bidi';
import { tr } from '../i18n/strings';
import { CAPS, CHANNEL_WEBRTC, FrameType } from '../proto/frame';
import { decodeHello, encodeHello } from '../proto/messages';
import { generateKeyPair } from '../proto/noise';
import { defaultSignalBase, type RemotePeerMeta, type SignalEvent, SignalSocket } from './signal';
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

  start(): void {
    const kind = /Android|iPhone|iPad/i.test(navigator.userAgent) ? 'phone' : 'laptop';
    const qs = `id=${encodeURIComponent(this.selfId)}&name=${encodeURIComponent(store.deviceName)}&kind=${kind}`;
    this.radar = new SignalSocket(
      `${defaultSignalBase()}/ws/radar?${qs}`,
      (ev) => this.onSignal(ev, this.radar!),
      (online) => (store.signalOnline = online),
    );
    this.radar.connect();

    const hashMatch = /r=(\d{6})/.exec(window.location.hash);
    if (hashMatch) {
      history.replaceState(null, '', window.location.pathname);
      this.joinRoom(hashMatch[1]!);
    }
  }

  createRoom(): void {
    const digits = String(crypto.getRandomValues(new Uint32Array(1))[0]! % 1_000_000).padStart(6, '0');
    store.roomCode = digits;
    store.roomExpiresAt = Date.now() + 120_000;
    this.openRoomSocket(digits);
  }

  joinRoom(code: string): void {
    store.roomCode = code;
    store.roomExpiresAt = Date.now() + 120_000;
    this.openRoomSocket(code);
  }

  private openRoomSocket(code: string): void {
    this.room?.close();
    const kind = /Android|iPhone|iPad/i.test(navigator.userAgent) ? 'phone' : 'laptop';
    const qs = `id=${encodeURIComponent(this.selfId)}&name=${encodeURIComponent(store.deviceName)}&kind=${kind}`;
    this.room = new SignalSocket(`${defaultSignalBase()}/ws/room/${code}?${qs}`, (ev) => this.onSignal(ev, this.room!));
    this.room.connect();
  }

  connectToPeer(peerId: string): void {
    this.startLink(peerId, true, this.radar!);
    store.sheet = 'sas';
  }

  private onSignal(ev: SignalEvent, via: SignalSocket): void {
    if (ev.type === 'roster') {
      store.nearby = ev.peers.map((p) => ({ ...p, paired: false, lane: null, connected: false }));
    } else if (ev.type === 'peer-joined') {
      if (!store.nearby.some((p) => p.id === ev.peer.id) && !store.peers.some((p) => p.id === ev.peer.id)) {
        store.nearby = [...store.nearby, { ...ev.peer, paired: false, lane: null, connected: false }];
      }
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

  private startLink(peerId: string, initiator: boolean, via: SignalSocket): LintelLink {
    const peer = new RtcPeer(peerId, initiator, store.turnFallback, {
      onSignalSdp: (sdp) => via.send({ type: 'sdp', to: peerId, sdp }),
      onSignalIce: (candidate) => via.send({ type: 'ice', to: peerId, candidate }),
      onOpen: () => this.runHandshake(link),
      onBytes: (chunk) => link.feedBytes(chunk),
      onLane: (lane: LaneKind) => {
        store.activeLane = lane;
        store.peers = store.peers.map((p) => (p.id === peerId ? { ...p, lane } : p));
      },
      onClose: () => {
        link.fail('closed');
        this.links.delete(peerId);
        store.peers = store.peers.filter((p) => p.id !== peerId);
      },
    });
    const link = new LintelLink(peer, this.localStatic);
    this.links.set(peerId, link);
    if (initiator) peer.start().catch(() => {});
    return link;
  }

  private async runHandshake(link: LintelLink): Promise<void> {
    const peerId = link.peer.peerId;
    store.phase = 'pairing';
    try {
      const matched = await link.handshakeAndSas((code) => {
        store.sas = {
          peerId,
          code: formatSas(code),
          transport: tr(store.lang, store.activeLane === 'lan' ? 'web.lane.lan' : 'web.lane.wan'),
          expiresAt: Date.now() + 120_000,
          phase: 'compare',
          matchedName: '',
        };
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

      const nearbyMeta = store.nearby.find((n) => n.id === peerId);
      const kind: RemotePeerMeta['kind'] = nearbyMeta?.kind ?? 'laptop';
      store.nearby = store.nearby.filter((n) => n.id !== peerId);
      store.peers = [...store.peers.filter((p) => p.id !== peerId), { id: peerId, name: info.name, kind, paired: true, lane: store.activeLane ?? 'lan', connected: true }];
      store.selectedPeerId = peerId;
      store.phase = 'idle';
      store.ripple();
      if (store.sas?.peerId === peerId) store.sas = { ...store.sas, phase: 'matched', matchedName: info.name };
      this.room?.close();
      this.room = null;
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
    if (link) await this.engine.answerOffer(link, accept, conflict);
  }

  async sendTray(): Promise<void> {
    const peer = store.selectedPeer;
    const link = peer ? this.links.get(peer.id) : null;
    if (peer && link && store.tray.length > 0) {
      await this.engine.sendFiles(link, peer.name, store.tray.map((t) => t.file));
    }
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
  destroy(): void { this.radar?.close(); this.room?.close(); for (const link of this.links.values()) link.peer.close(); this.links.clear(); }
}
