/** Per-tab stable clientId, epoch-aware early ICE queue, peer query builder, and Noise+SAS handshake runner. */
import { store } from '../state/app.svelte';
import { formatSas } from '../i18n/bidi';
import { tr } from '../i18n/strings';
import { CAPS, CHANNEL_WEBRTC, FrameType } from '../proto/frame';
import { decodeHello, encodeHello } from '../proto/messages';
import { AWAY_MS, NATIVE_MS } from './away';
import type { RemotePeerMeta } from './signal';
import type { LintelLink } from './link';
import { StrictSession } from './v2/session';
import { ctEqual } from '../proto/blake3';

export function stableClientId(): string {
  try {
    const saved = sessionStorage.getItem('lintel.clientId');
    if (saved && saved.length >= 8) return saved;
    const fresh = crypto.randomUUID().slice(0, 16);
    sessionStorage.setItem('lintel.clientId', fresh);
    return fresh;
  } catch {
    return crypto.randomUUID().slice(0, 16);
  }
}

export function buildPeerQuery(selfId: string, deviceName: string): string {
  const ua = typeof navigator !== 'undefined' ? navigator.userAgent : '';
  const kind = /Android|iPhone|iPad/i.test(ua) ? 'phone' : 'laptop';
  return `id=${encodeURIComponent(selfId)}&name=${encodeURIComponent(deviceName)}&kind=${kind}`;
}

export function sanitizeDeviceName(raw: string): string {
  return raw.replace(/[\u0000-\u001f\u202a-\u202e\u2066-\u2069]/g, '').trim().slice(0, 40);
}

export class EarlyIceQueue {
  private readonly map = new Map<string, Array<{ epoch: number; candidate: RTCIceCandidateInit }>>();

  push(peerId: string, epoch: number, candidate: RTCIceCandidateInit): void {
    const list = this.map.get(peerId) ?? [];
    if (list.length < 64) {
      list.push({ epoch, candidate });
      this.map.set(peerId, list);
    }
  }

  take(peerId: string, epoch: number): RTCIceCandidateInit[] {
    const queued = this.map.get(peerId);
    if (!queued) return [];
    this.map.delete(peerId);
    return queued.filter((item) => item.epoch === epoch || item.epoch === 0).map((item) => item.candidate);
  }

  clear(peerId?: string): void {
    if (peerId) this.map.delete(peerId);
    else this.map.clear();
  }
}

export interface HandshakeHooks {
  groupId: Uint8Array;
  isCurrent: () => boolean;
  onSecuring: () => void;
  onSasShown: () => void;
  onPaired: () => void;
  onReadLoop: () => void;
  onAutoSend: () => void;
}

/** Executes Noise XX + Vaudenay SAS + Hello exchange, unconditionally opening SasSheet when ready. */
export async function executePeerHandshake(link: LintelLink, hooks: HandshakeHooks): Promise<void> {
  const peerId = link.peer.peerId;
  store.phase = 'pairing';
  store.connectStep = 'securing';
  hooks.onSecuring();
  try {
    const matched = await link.handshakeAndSas((code) => {
      if (!hooks.isCurrent()) return;
      hooks.onSasShown();
      store.connectStep = 'sas';
      store.connectError = '';
      const laneKey = store.activeLane === 'lan' ? 'web.lane.lan' : store.activeLane === 'relay' ? 'web.lane.relay' : 'web.lane.wan';
      store.sas = { peerId, code: formatSas(code), transport: tr(store.lang, laneKey), expiresAt: Date.now() + 120_000, phase: 'compare', matchedName: '' };
      store.sheet = 'sas';
    });
    if (!hooks.isCurrent()) return;
    if (!matched) {
      if (store.sas?.peerId === peerId) store.sas = { ...store.sas, phase: 'rejected' };
      store.phase = 'idle';
      store.roomRole = 'idle';
      store.connectStep = 'idle';
      link.peer.close();
      return;
    }

    await link.sendFrame(encodeHello(link.sessionId, CHANNEL_WEBRTC, hooks.groupId, CAPS.PICTURE | CAPS.CADENCE | CAPS.LANES, store.deviceName));
    const hello = (await link.recvFrames()).find((f) => f.kind === FrameType.Hello);
    const lanes = hello ? (decodeHello(hello.body).caps & CAPS.LANES) !== 0 : false;
    if (!lanes) {
      const h = hello && decodeHello(hello.body);
      if (!h || h.channelType !== CHANNEL_WEBRTC || !ctEqual(h.sessionId, link.sessionId) || h.groupId.every((b) => b === 0)) throw new Error('HELLO expected');
      link.strict = new StrictSession(link);
      link.strict.start();
    }
    const nearbyMeta = store.nearby.find((n) => n.id === peerId);
    const rawName = hello ? sanitizeDeviceName(decodeHello(hello.body).name) : '';
    const peerName = rawName || nearbyMeta?.name || 'Peer';
    const kind: RemotePeerMeta['kind'] = nearbyMeta?.kind ?? 'laptop';
    store.nearby = store.nearby.filter((n) => n.id !== peerId);
    store.peers = [...store.peers.filter((p) => p.id !== peerId), { id: peerId, name: peerName, kind, paired: true, lane: store.activeLane ?? 'lan', connected: true, filesOnly: !lanes }];
    store.selectedPeerId = peerId;
    store.phase = 'idle';
    store.roomRole = 'idle';
    store.connectStep = 'idle';
    store.connectError = '';
    store.ripple();
    if (store.sas?.peerId === peerId) store.sas = { ...store.sas, phase: 'matched', matchedName: peerName };
    link.peer.keepThroughAway(lanes ? AWAY_MS : NATIVE_MS);
    hooks.onPaired();
    hooks.onReadLoop();
    if (lanes && link.peer.initiator) void link.peer.openLanes((body) => link.sendLane(body));
    if (store.tray.length > 0) {
      window.setTimeout(() => {
        if (store.sheet === 'sas') store.sheet = 'none';
        hooks.onAutoSend();
      }, 450);
    }
  } catch {
    if (hooks.isCurrent()) {
      store.phase = 'idle';
      store.roomRole = 'idle';
      store.connectStep = 'idle';
      link.peer.close();
    }
  }
}
