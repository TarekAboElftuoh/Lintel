/** What is known of one incoming transfer, and how a MANIFEST fills it. */
import type { RawFrame } from '../../proto/frame';
import { openReceiveSink, type ReceiveSink } from '../../storage/sink';
import { RxFile } from './rx-file';
import { type Entry, uniquePath, Violation } from './wire';

const MAX_ENTRIES = 1_000_000;
const MAX_PATH_CHARS = 32 * 1024 * 1024;

export interface RxInfo { id: number; title: string; entries: number; bytes: number }
export interface RxHost {
  send(frame: RawFrame): void;
  /** These bytes are out of memory: the sender may send as many again. `now` when it may be waiting for just these. */
  release(bytes: number, now?: boolean): void;
  busy(): boolean;
  offered(info: RxInfo): void;
  started(): void;
  progress(done: number, total: number): void;
  ended(info: RxInfo, skipped: number, code: number | null): void;
}

export interface Rx extends RxInfo {
  /** The conflict rule it was accepted with; 0 before that. */
  accepted: number;
  /** Null for a folder. */
  files: Array<RxFile | null>;
  /** A repeated MANIFEST must say what the first one said. */
  listed: string[];
  taken: Set<string>;
  pathChars: number;
  sinks: Map<RxFile, ReceiveSink>;
  /** Opened by the user's own click, for the first file. */
  first: ReceiveSink | null;
  open: number; skipped: number;
  done: number; held: number;
  manifestDone: boolean; transferDone: boolean;
}

export function newRx(info: RxInfo): Rx {
  return {
    ...info, accepted: 0, files: [], listed: [], taken: new Set(), pathChars: 0, sinks: new Map(), first: null,
    open: 0, skipped: 0, done: 0, held: 0, manifestDone: false, transferDone: false,
  };
}

/** Lists new entries or checks repeated ones. False when they pass the limits. */
export function list(rx: Rx, first: number, entries: Entry[]): boolean {
  const repeat = first < rx.files.length;
  if (repeat && first + entries.length > rx.files.length) throw new Violation('manifest order');
  entries.forEach((e, n) => {
    const said = `${e.file ? `${e.file.size}:${e.file.mtimeMs}` : 'folder'}:${e.path}`;
    if (repeat) { if (rx.listed[first + n] !== said) throw new Violation('manifest changed'); return; }
    rx.listed.push(said);
    rx.pathChars += said.length;
    if (!e.file) { rx.files.push(null); return; }
    rx.files.push(new RxFile(uniquePath(e.path, rx.taken), e.file.size));
    rx.open += 1;
  });
  const tooBig = entries.some((e) => e.file && !Number.isSafeInteger(e.file.size));
  return !tooBig && rx.files.length <= MAX_ENTRIES && rx.pathChars <= MAX_PATH_CHARS;
}

/** Where a file is written, opened on first use. `live` turns false when the transfer is over. */
export async function sinkOf(rx: Rx, file: RxFile, live: () => boolean): Promise<ReceiveSink> {
  const open = rx.sinks.get(file);
  if (open) return open;
  const first = rx.first;
  rx.first = null;
  const sink = await openReceiveSink(file.path, file.size, first);
  if (!live() || file.settled) { await sink.abort().catch(() => {}); throw new Error('over'); }
  rx.sinks.set(file, sink);
  return sink;
}
