/** Coordinates signaling (RadarDO/RoomDO), offline host-only SDP, WebRTC peers, Noise/SAS, and TransferEngine. */
import { store, type ConflictPolicy, type LaneKind } from '../state/app.svelte';
import { tr } from '../i18n/strings';
import { CAPS, CHANNEL_WEBRTC } from '../proto/frame';
import { encodeHello } from '../proto/messages';
import { generateKeyPair } from '../proto/noise';
import { defaultSignalBase, type SignalEvent, SignalSocket } from './signal';
import { decodeOfflineSdp, encodeOfflineSdp } from './offline-sdp';
import { parseRoomInput } from './room-parse';
import { buildPeerQuery, EarlyIceQueue, executePeerHandshake, sanitizeDeviceName, stableClientId } from './session-helpers';
import { Quiet } from './away';
import { RtcPeer } from './peer';
import { LintelLink } from './link';
import { TransferEngine } from './transfer';
import type { StrictSession } from './v2/session';

const ROOM_TTL_MS = 600_000;
const CONNECT_TIMEOUT_MS = 12_000;

export class WebSessionController {
  private readonly selfId = stableClientId();
  private readonly localStatic = generateKeyPair();
  private readonly groupId = crypto.getRandomValues(new Uint8Array(16));
  private readonly engine = new TransferEngine();
  private readonly earlyIce = new EarlyIceQueue();
  private radar: SignalSocket | null = null; private room: SignalSocket | null = null;
  private links = new Map<string, LintelLink>(); private peerEpoch = new Map<string, number>();
  private epochSeq = 0; private connectTimer = 0; private offlinePeerId: string | null = null;
  private readonly quiet = new Quiet(); private quietMs = 0; private quietTimer = 0;
  /** Closed, reloaded or left by a link: the other side need not wait for this page. Another app on top is none of these. */
  private onLeave = () => { for (const id of [...this.links.keys()]) this.unpairPeer(id); this.engine.onPeerClosed(); };
  private onHash = () => { this.checkRoomUrl(); };

  start(): void {
    this.radar = new SignalSocket(
      () => `${defaultSignalBase()}/ws/radar?${buildPeerQuery(this.selfId, store.deviceName)}`,
      (ev) => this.onSignal(ev, this.radar!),
      (online) => (store.signalOnline = online),
      () => this.radar?.send({ type: 'rename', name: store.deviceName }),
    );
    this.radar.connect(); this.checkRoomUrl();
    window.addEventListener('hashchange', this.onHash); window.addEventListener('pagehide', this.onLeave);
    this.quietTimer = window.setInterval(() => {
      this.quietMs = this.quiet.check(store.phase === 'active' && !store.paused);
      store.quiet = this.quietMs > 0;
      if (store.quiet) { store.speedBps = 0; store.etaSec = 0; }
    }, 1000);
  }
  private heard(): void {
    this.quiet.heard();
    if (store.quiet) { store.quiet = false; this.engine.wasAway(this.quietMs); }
  }
  private checkRoomUrl(): void {
    const code = parseRoomInput(window.location.href);
    if (!code) return;
    history.replaceState(null, '', window.location.pathname);
    store.splash = false; this.joinRoom(code, 'joining'); store.sheet = 'connect';
  }

  renameSelf(raw: string): void {
    const clean = sanitizeDeviceName(raw);
    if (!clean) return;
    store.deviceName = clean; store.saveSettings();
    this.radar?.send({ type: 'rename', name: clean }); this.room?.send({ type: 'rename', name: clean });
    for (const [peerId, link] of this.links) {
      // To native a second HELLO is a violation: the new name counts from the next connection.
      if (!link.strict && store.peers.some((p) => p.id === peerId && p.paired)) {
        void link.sendFrame(encodeHello(link.sessionId, CHANNEL_WEBRTC, this.groupId, CAPS.PICTURE | CAPS.CADENCE, clean)).catch(() => {});
      }
    }
    store.showToast(tr(store.lang, 'web.device.saved'));
  }
  createRoom(): void { this.joinRoom(String(crypto.getRandomValues(new Uint32Array(1))[0]! % 1_000_000).padStart(6, '0'), 'hosting'); }

  joinRoom(code: string, role: 'hosting' | 'joining' = 'joining'): void {
    const clean = parseRoomInput(code);
    if (!clean) return;
    this.clearConnectTimeout();
    store.roomCode = clean; store.roomExpiresAt = Date.now() + ROOM_TTL_MS;
    store.roomRole = role; store.connectStep = 'waiting'; store.connectError = '';
    this.room?.close();
    this.room = new SignalSocket(
      () => `${defaultSignalBase()}/ws/room/${clean}?${buildPeerQuery(this.selfId, store.deviceName)}`,
      (ev) => this.onSignal(ev, this.room!),
    );
    this.room.connect();
  }

  retryConnection(enableTurn = false): void {
    if (enableTurn && !store.turnFallback) { store.turnFallback = true; store.saveSettings(); }
    store.connectError = '';
    if (store.roomCode) this.joinRoom(store.roomCode, store.roomRole === 'hosting' ? 'hosting' : 'joining');
    else this.createRoom();
  }
  connectToPeer(peerId: string): void {
    store.connectError = ''; store.roomRole = 'connecting'; store.connectStep = 'connecting';
    this.beginOffer(peerId, this.radar!); store.phase = 'pairing';
  }

  async createOfflineOffer(): Promise<string> {
    if (this.offlinePeerId) this.unpairPeer(this.offlinePeerId);
    const id = (this.offlinePeerId = `offline-${crypto.randomUUID().slice(0, 8)}`);
    return encodeOfflineSdp(await this.startLink(id, true, null, true, 0).peer.createGatheredOffer());
  }
  async acceptOfflineOffer(token: string): Promise<string> {
    if (this.offlinePeerId) this.unpairPeer(this.offlinePeerId);
    const offer = decodeOfflineSdp(token);
    if (offer.type !== 'offer') throw new Error('Expected offer');
    const id = (this.offlinePeerId = `offline-${crypto.randomUUID().slice(0, 8)}`);
    return encodeOfflineSdp(await this.startLink(id, false, null, true, 0).peer.acceptGatheredOffer(offer));
  }
  async applyOfflineAnswer(token: string): Promise<void> {
    const ans = decodeOfflineSdp(token);
    const link = this.offlinePeerId ? this.links.get(this.offlinePeerId) : null;
    if (ans.type !== 'answer' || !link) throw new Error('Expected answer');
    await link.peer.handleRemoteSdp(ans);
  }

  private beginOffer(peerId: string, via: SignalSocket): void {
    const epoch = ++this.epochSeq;
    this.peerEpoch.set(peerId, epoch);
    const link = this.startLink(peerId, true, via, false, epoch);
    for (const c of this.earlyIce.take(peerId, epoch)) link.peer.handleRemoteIce(c).catch(() => {});
    link.peer.start().catch(() => {});
  }

  private onSignal(ev: SignalEvent, via: SignalSocket): void {
    if (ev.type === 'roster') {
      store.nearby = ev.peers
        .filter((p) => p.id !== this.selfId && !store.peers.some((c) => c.id === p.id))
        .map((p) => ({ ...p, paired: false, lane: null, connected: false }));
    } else if (ev.type === 'peer-joined' && ev.peer.id !== this.selfId) {
      if (via === this.room) {
        store.roomRole = 'connecting'; store.connectStep = 'connecting';
        if (this.selfId < ev.peer.id) this.beginOffer(ev.peer.id, via);
      } else if (!store.nearby.some((p) => p.id === ev.peer.id) && !store.peers.some((p) => p.id === ev.peer.id)) {
        store.nearby = [...store.nearby, { ...ev.peer, paired: false, lane: null, connected: false }];
      }
    } else if (ev.type === 'peer-updated') {
      store.nearby = store.nearby.map((p) => (p.id === ev.peer.id ? { ...p, name: ev.peer.name } : p));
      store.peers = store.peers.map((p) => (p.id === ev.peer.id ? { ...p, name: ev.peer.name } : p));
      if (store.selectedPeerId === ev.peer.id) store.activePeerName = ev.peer.name;
    } else if (ev.type === 'peer-left') {
      store.nearby = store.nearby.filter((p) => p.id !== ev.id);
    } else if (ev.type === 'room-joined') {
      store.roomExpiresAt = Date.now() + ROOM_TTL_MS;
      const others = ev.peers.filter((p) => p.id !== this.selfId);
      if (others.length > 0) { store.roomRole = 'connecting'; store.connectStep = 'connecting'; if (ev.initiator) this.beginOffer(others[0]!.id, via); }
    } else if (ev.type === 'sdp' && ev.from !== this.selfId) {
      const epoch = ev.epoch ?? 0;
      if (ev.sdp.type === 'offer') {
        if (epoch < (this.peerEpoch.get(ev.from) ?? 0)) return;
        this.peerEpoch.set(ev.from, epoch); store.roomRole = 'connecting'; store.connectStep = 'connecting';
        const link = this.startLink(ev.from, false, via, false, epoch);
        for (const c of this.earlyIce.take(ev.from, epoch)) link.peer.handleRemoteIce(c).catch(() => {});
        link.peer.handleRemoteSdp(ev.sdp).catch(() => {});
      } else if (ev.sdp.type === 'answer' && epoch === (this.peerEpoch.get(ev.from) ?? 0)) {
        this.links.get(ev.from)?.peer.handleRemoteSdp(ev.sdp).catch(() => {});
      }
    } else if (ev.type === 'ice' && ev.from !== this.selfId) {
      const epoch = ev.epoch ?? 0; const known = this.peerEpoch.get(ev.from);
      if (known !== undefined && epoch < known) return;
      const link = this.links.get(ev.from);
      if (link && (known === undefined || epoch === known || epoch === 0)) link.peer.handleRemoteIce(ev.candidate).catch(() => {});
      else this.earlyIce.push(ev.from, epoch, ev.candidate);
    }
  }

  private armConnectTimeout(peerId: string, link: LintelLink): void {
    this.clearConnectTimeout();
    this.connectTimer = window.setTimeout(() => {
      this.connectTimer = 0;
      if (this.links.get(peerId) !== link || store.sas?.peerId === peerId) return;
      link.peer.close(); this.links.delete(peerId);
      store.connectError = tr(store.lang, 'web.ice.failed');
      store.connectStep = 'idle'; store.roomRole = 'idle'; store.phase = 'idle';
      if (store.sheet === 'none' || store.sheet === 'connect') store.sheet = 'connect';
    }, CONNECT_TIMEOUT_MS);
  }
  private clearConnectTimeout(): void { if (this.connectTimer) { window.clearTimeout(this.connectTimer); this.connectTimer = 0; } }

  private startLink(peerId: string, initiator: boolean, via: SignalSocket | null, offlineOnly: boolean, epoch: number): LintelLink {
    const prev = this.links.get(peerId);
    if (prev) { this.links.delete(peerId); prev.fail('replaced'); prev.peer.close(); prev.strict?.onPeerClosed(); }
    const peer = new RtcPeer(peerId, initiator, store.turnFallback, {
      onSignalSdp: (sdp) => via?.send({ type: 'sdp', to: peerId, epoch, sdp }),
      onSignalIce: (candidate) => via?.send({ type: 'ice', to: peerId, epoch, candidate }),
      onOpen: () => {
        if (this.links.get(peerId) !== link) return;
        void executePeerHandshake(link, {
          groupId: this.groupId,
          isCurrent: () => this.links.get(peerId) === link,
          onSecuring: () => { if (!offlineOnly) this.armConnectTimeout(peerId, link); },
          onSasShown: () => this.clearConnectTimeout(),
          onPaired: () => { this.room?.close(); this.room = null; store.roomCode = ''; store.roomExpiresAt = 0; },
          onReadLoop: () => { void this.readLoop(link); },
          onAutoSend: () => { void this.sendTray(); },
        });
      },
      onBytes: (chunk) => { if (this.links.get(peerId) === link) { this.heard(); link.feedBytes(chunk); } },
      onLane: (lane: LaneKind) => {
        if (this.links.get(peerId) !== link) return;
        store.activeLane = lane;
        store.peers = store.peers.map((p) => (p.id === peerId ? { ...p, lane } : p));
      },
      onAway: (away) => {
        if (this.links.get(peerId) === link) store.peers = store.peers.map((p) => (p.id === peerId ? { ...p, connected: !away } : p));
      },
      onFailed: () => {
        if (this.links.get(peerId) !== link) return;
        this.clearConnectTimeout();
        store.connectError = tr(store.lang, 'web.ice.failed');
        store.connectStep = 'idle'; store.roomRole = 'idle';
        // A transfer that was cut must end as failed (onClose follows), not vanish.
        if (store.phase !== 'active' && store.phase !== 'waiting') store.phase = 'idle';
        if (store.sheet !== 'sas' || store.sas?.peerId === peerId) store.sheet = 'connect';
      },
      onClose: () => {
        if (this.links.get(peerId) !== link) return;
        this.clearConnectTimeout();
        link.fail('closed'); this.links.delete(peerId);
        this.engineOf(link).onPeerClosed();
        store.peers = store.peers.filter((p) => p.id !== peerId);
      },
    }, offlineOnly);
    const link = new LintelLink(peer, this.localStatic);
    this.links.set(peerId, link);
    if (!offlineOnly) this.armConnectTimeout(peerId, link);
    return link;
  }

  private engineOf(link: LintelLink | null): TransferEngine | StrictSession { return link?.strict ?? this.engine; }
  private get selectedLink(): LintelLink | null { return store.selectedPeer ? this.links.get(store.selectedPeer.id) ?? null : null; }
  private readLoop(link: LintelLink): void {
    void (async () => {
      try { while (true) for (const f of await link.recvFrames()) await this.engineOf(link).handleFrame(link, f); } catch {
        // A native peer that broke the rules, or that we no longer understand: say so instead of hanging.
        if (link.strict && this.links.get(link.peer.peerId) === link) this.unpairPeer(link.peer.peerId);
      }
    })();
  }
  answerSas(match: boolean): void {
    const id = store.sas?.peerId; if (!id) return;
    if (match && store.sas) store.sas = { ...store.sas, phase: 'waiting' };
    this.links.get(id)?.confirmSas(match);
  }
  async answerOffer(accept: boolean, conflict: ConflictPolicy): Promise<void> {
    const link = store.offer ? this.links.get(store.offer.peerId) : null;
    if (link) await this.engineOf(link).answerOffer(link, accept, conflict, true).catch(() => { store.phase = 'failed'; });
  }
  async sendTray(): Promise<void> {
    const peer = store.selectedPeer; const link = peer ? this.links.get(peer.id) : null;
    if (peer && link && store.tray.length > 0) await this.engineOf(link).sendFiles(link, peer.name, store.tray.map((t) => ({ file: t.file, relPath: t.relPath }))).catch(() => { store.phase = 'failed'; });
  }
  async sendText(text: string): Promise<void> { const l = this.selectedLink; if (l) await this.engineOf(l).sendText(l, text).catch(() => {}); }
  async sendImage(pngBytes: Uint8Array): Promise<void> { const p = store.selectedPeer; const l = p ? this.links.get(p.id) : null; if (p && l) await this.engineOf(l).sendImage(l, pngBytes, p.name); }
  async sendClipboard(): Promise<void> { const l = this.selectedLink; if (l) await this.engineOf(l).sendClipboard(l).catch(() => {}); }
  togglePause(): void { const l = this.selectedLink; this.engineOf(l).setPaused(l, !store.paused); }
  async cancelTransfer(): Promise<void> { const l = this.selectedLink; await this.engineOf(l).cancel(l); }
  resetDone(): void { store.phase = 'idle'; store.progress = 0; store.speedBps = 0; }
  renamePeer(peerId: string, name: string): void { store.peers = store.peers.map((p) => (p.id === peerId ? { ...p, name } : p)); }
  unpairPeer(peerId: string): void { const l = this.links.get(peerId); l?.peer.close(); this.links.delete(peerId); l?.strict?.onPeerClosed(); store.peers = store.peers.filter((p) => p.id !== peerId); }
  destroy(): void { window.clearInterval(this.quietTimer); this.clearConnectTimeout(); this.earlyIce.clear(); window.removeEventListener('hashchange', this.onHash); window.removeEventListener('pagehide', this.onLeave); this.radar?.close(); this.room?.close(); for (const l of this.links.values()) l.peer.close(); this.links.clear(); }
}
