import type { Lang } from '../i18n/strings';
import { CANCEL_SECS, effectivePhase, type ScreenPhase } from '../fibre/tone';
import type { QueuedFile } from '../storage/files';
import { applyDocumentLang, loadAllPrefs, PREF_KEYS, readPref, writeFlag, writePref } from './prefs';

export type SheetKind = 'none' | 'connect' | 'sas' | 'offer' | 'settings' | 'history' | 'device' | 'about' | 'onboarding' | 'text';
export type LaneKind = 'lan' | 'wan' | 'relay';
export type ConnectStep = 'idle' | 'waiting' | 'connecting' | 'securing' | 'sas';
export type ConflictPolicy = 1 | 2 | 3; // 1 keep both, 2 skip, 3 replace

export interface PeerInfo {
  id: string;
  name: string;
  kind: 'phone' | 'laptop' | 'nearby';
  paired: boolean;
  lane: LaneKind | null;
  connected: boolean;
  /** The PC program: takes files, and no text or pictures from the clipboard. */
  filesOnly?: boolean;
}

export interface TrayItem {
  id: string;
  file: File;
  name: string;
  relPath: string;
  size: number;
  kind: 'file' | 'photo' | 'movie';
}

export interface HistoryItem {
  id: string;
  title: string;
  peerName: string;
  bytes: number;
  received: boolean;
  at: number;
  more: number;
}

export interface ReceivedClip {
  id: string;
  peerName: string;
  bytes: Uint8Array;
  size: number;
  url: string;
  at: number;
  autoCopied: boolean;
}

export interface SasState {
  peerId: string;
  code: string;
  transport: string;
  expiresAt: number;
  phase: 'compare' | 'waiting' | 'matched' | 'rejected';
  matchedName: string;
}

export interface OfferState {
  peerId: string;
  peerName: string;
  transferId: number;
  title: string;
  entries: number;
  bytes: number;
  conflict: ConflictPolicy;
}

export const REPO_URL = 'https://github.com/TarekAboElftuoh/Lintel';
export const RELEASES_URL = `${REPO_URL}/releases/latest`;
export const ONBOARDING_KEY = PREF_KEYS.onboarding;

export function detectDeviceName(): string {
  const ua = typeof navigator !== 'undefined' ? navigator.userAgent : '';
  const os = /Android/i.test(ua)
    ? 'Android'
    : /iPhone|iPad/i.test(ua)
      ? 'iOS'
      : /Windows/i.test(ua)
        ? 'Windows'
        : /Mac/i.test(ua)
          ? 'macOS'
          : /Linux/i.test(ua)
            ? 'Linux'
            : 'Device';
  const browser = /Edg\//i.test(ua)
    ? 'Edge'
    : /OPR\//i.test(ua)
      ? 'Opera'
      : /Firefox\//i.test(ua)
        ? 'Firefox'
        : /Chrome\//i.test(ua)
          ? 'Chrome'
          : /Safari\//i.test(ua)
            ? 'Safari'
            : 'Browser';
  return `${os} · ${browser}`;
}

const isHistoryList = (v: unknown): v is HistoryItem[] => Array.isArray(v);

export class LintelStore {
  splash = $state(true);
  lang = $state<Lang>('en');
  sheet = $state<SheetKind>('none');
  phase = $state<ScreenPhase>('idle');
  receiving = $state(false);
  paused = $state(false);
  /** Nothing comes in although a transfer runs. */
  quiet = $state(false);
  progress = $state(0);
  rail = $state(0);
  speedBps = $state(0);
  transferredBytes = $state(0);
  etaSec = $state(0);
  activeLane = $state<LaneKind | null>(null);
  activePeerName = $state('');
  endNote = $state('');
  cancels = $state(0);
  cancelPulse = $state(false);
  waves = $state<[number, number, number, number]>([0, 0, 0, 0]);
  signalOnline = $state(false);

  deviceName = $state<string>(detectDeviceName());
  autoAccept = $state<boolean>(false);
  skipExisting = $state<boolean>(false);
  clipboardSync = $state<boolean>(false);
  turnFallback = $state<boolean>(false);
  onboardingSeen = $state<boolean>(false);
  saveDirName = $state<string>('');

  peers = $state<PeerInfo[]>([]);
  nearby = $state<PeerInfo[]>([]);
  selectedPeerId = $state<string | null>(null);
  tray = $state<TrayItem[]>([]);
  history = $state<HistoryItem[]>([]);
  receivedClip = $state<ReceivedClip | null>(null);
  private cancelTimer = 0;

  sas = $state<SasState | null>(null);
  /** The matched code is still turning mint: the name waits (SasSheet.svelte). */
  sasLocking = $state(false);
  offer = $state<OfferState | null>(null);
  roomCode = $state('');
  roomExpiresAt = $state(0);
  roomRole = $state<'idle' | 'hosting' | 'joining' | 'connecting'>('idle');
  connectStep = $state<ConnectStep>('idle');
  connectError = $state('');
  toast = $state('');

  constructor() {
    this.hydratePrefs();
  }

  hydratePrefs(): void {
    const p = loadAllPrefs(detectDeviceName());
    this.lang = p.lang;
    this.deviceName = p.deviceName;
    this.autoAccept = p.autoAccept;
    this.skipExisting = p.skipExisting;
    this.clipboardSync = p.clipboardSync;
    this.turnFallback = p.turnFallback;
    this.onboardingSeen = p.onboardingSeen;
    this.history = readPref(PREF_KEYS.history, isHistoryList, []);
    applyDocumentLang(p.lang);
  }

  get rtl(): boolean { return this.lang === 'ar'; }
  get shownPhase(): ScreenPhase {
    const silent = this.phase === 'waiting' ? this.selectedPeer?.connected === false : this.phase === 'active' && this.quiet;
    return silent ? 'stalled' : effectivePhase(this.phase, this.paused);
  }
  get connectedCount(): number { return this.peers.filter((p) => p.connected && p.paired).length; }
  get selectedPeer(): PeerInfo | null { return this.peers.find((p) => p.id === this.selectedPeerId) ?? this.peers[0] ?? null; }
  get trayBytes(): number { return this.tray.reduce((sum, item) => sum + item.size, 0); }

  triggerCancelPulse(): void {
    this.cancels += 1;
    this.cancelPulse = true;
    if (typeof window === 'undefined') return;
    if (this.cancelTimer) window.clearTimeout(this.cancelTimer);
    this.cancelTimer = window.setTimeout(() => { this.cancelTimer = 0; this.cancelPulse = false; }, Math.round(CANCEL_SECS * 1000));
  }

  setLang(next: Lang): void {
    this.lang = next;
    writePref(PREF_KEYS.lang, next);
    applyDocumentLang(next);
  }

  saveSettings(): void {
    writePref(PREF_KEYS.name, this.deviceName);
    writePref(PREF_KEYS.autoAccept, this.autoAccept);
    writePref(PREF_KEYS.skipExisting, this.skipExisting);
    writePref(PREF_KEYS.clipboardSync, this.clipboardSync);
    writePref(PREF_KEYS.turnFallback, this.turnFallback);
  }

  shouldShowOnboarding(): boolean { return !this.onboardingSeen; }

  markOnboardingSeen(): void {
    this.onboardingSeen = true;
    writeFlag(PREF_KEYS.onboarding, true);
  }

  setReceivedClip(clip: ReceivedClip): void {
    if (this.receivedClip?.url) URL.revokeObjectURL(this.receivedClip.url);
    this.receivedClip = clip;
  }

  dismissReceivedClip(): void {
    if (this.receivedClip?.url) URL.revokeObjectURL(this.receivedClip.url);
    this.receivedClip = null;
  }

  addQueuedFiles(entries: QueuedFile[]): void {
    const items: TrayItem[] = entries.map(({ file, relPath }, idx) => ({
      id: `${Date.now()}-${idx}-${relPath}`,
      file,
      name: file.name,
      relPath: relPath || file.name,
      size: file.size,
      kind: file.type.startsWith('image/') ? 'photo' : file.type.startsWith('video/') ? 'movie' : 'file',
    }));
    this.tray = [...this.tray, ...items];
  }

  addFiles(files: FileList | File[]): void {
    this.addQueuedFiles(Array.from(files).map((file) => ({ file, relPath: file.name })));
  }

  removeTray(id: string): void { this.tray = this.tray.filter((item) => item.id !== id); }

  pushHistory(entry: Omit<HistoryItem, 'id' | 'at'>): void {
    const item: HistoryItem = { ...entry, id: crypto.randomUUID(), at: Date.now() };
    this.history = [item, ...this.history].slice(0, 50);
    writePref(PREF_KEYS.history, this.history);
  }

  clearHistory(): void { this.history = []; writePref(PREF_KEYS.history, []); }
  ripple(): void { this.waves = [this.waves[0] + 1, this.waves[1] + 1, this.waves[2] + 1, this.waves[3] + 1]; }
  showToast(msg: string): void { this.toast = msg; window.setTimeout(() => { if (this.toast === msg) this.toast = ''; }, 2800); }
}

export const store = new LintelStore();
