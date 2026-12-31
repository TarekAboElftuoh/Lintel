import type { Lang } from '../i18n/strings';
import type { ScreenPhase } from '../fibre/tone';
import type { QueuedFile } from '../storage/files';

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

export const RELEASES_URL = 'https://github.com/TarekAboElftuoh/Lintel/releases/latest';
export const ONBOARDING_KEY = 'lintel_onboarding_v1';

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

function loadJson<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

export class LintelStore {
  splash = $state(true);
  lang = $state<Lang>(loadJson<Lang>('lintel.lang', 'en'));
  sheet = $state<SheetKind>('none');
  phase = $state<ScreenPhase>('idle');
  receiving = $state(false);
  paused = $state(false);
  progress = $state(0);
  rail = $state(0);
  speedBps = $state(0);
  etaSec = $state(0);
  activeLane = $state<LaneKind | null>(null);
  activePeerName = $state('');
  endNote = $state('');
  cancels = $state(0);
  waves = $state<[number, number, number, number]>([0, 0, 0, 0]);
  signalOnline = $state(false);

  deviceName = $state<string>(loadJson('lintel.name', detectDeviceName()));
  autoAccept = $state<boolean>(loadJson('lintel.autoAccept', false));
  skipExisting = $state<boolean>(loadJson('lintel.skipExisting', false));
  clipboardSync = $state<boolean>(loadJson('lintel.clipboardSync', false));
  turnFallback = $state<boolean>(loadJson('lintel.turnFallback', false));
  saveDirName = $state<string>('');

  peers = $state<PeerInfo[]>([]);
  nearby = $state<PeerInfo[]>([]);
  selectedPeerId = $state<string | null>(null);
  tray = $state<TrayItem[]>([]);
  history = $state<HistoryItem[]>(loadJson('lintel.history', []));

  sas = $state<SasState | null>(null);
  offer = $state<OfferState | null>(null);
  roomCode = $state('');
  roomExpiresAt = $state(0);
  roomRole = $state<'idle' | 'hosting' | 'joining' | 'connecting'>('idle');
  connectStep = $state<ConnectStep>('idle');
  connectError = $state('');
  toast = $state('');

  get rtl(): boolean { return this.lang === 'ar'; }
  get connectedCount(): number { return this.peers.filter((p) => p.connected && p.paired).length; }
  get selectedPeer(): PeerInfo | null { return this.peers.find((p) => p.id === this.selectedPeerId) ?? this.peers[0] ?? null; }
  get trayBytes(): number { return this.tray.reduce((sum, item) => sum + item.size, 0); }

  setLang(next: Lang): void {
    this.lang = next;
    this.save('lintel.lang', next);
    if (typeof document !== 'undefined') {
      document.documentElement.lang = next;
      document.documentElement.dir = next === 'ar' ? 'rtl' : 'ltr';
    }
  }

  saveSettings(): void {
    this.save('lintel.name', this.deviceName);
    this.save('lintel.autoAccept', this.autoAccept);
    this.save('lintel.skipExisting', this.skipExisting);
    this.save('lintel.clipboardSync', this.clipboardSync);
    this.save('lintel.turnFallback', this.turnFallback);
  }

  shouldShowOnboarding(): boolean {
    try { return localStorage.getItem(ONBOARDING_KEY) !== '1'; } catch { return false; }
  }

  markOnboardingSeen(): void {
    try { localStorage.setItem(ONBOARDING_KEY, '1'); } catch { /* ignore */ }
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
    this.save('lintel.history', this.history);
  }

  clearHistory(): void { this.history = []; this.save('lintel.history', []); }
  ripple(): void { this.waves = [this.waves[0] + 1, this.waves[1] + 1, this.waves[2] + 1, this.waves[3] + 1]; }

  showToast(msg: string): void {
    this.toast = msg;
    window.setTimeout(() => { if (this.toast === msg) this.toast = ''; }, 2800);
  }

  private save(key: string, val: unknown): void {
    try { localStorage.setItem(key, JSON.stringify(val)); } catch { /* ignore */ }
  }
}

export const store = new LintelStore();
