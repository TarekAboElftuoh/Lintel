/** One incoming file: bytes land by offset, leaves leave in order. */
import { LEAF_SIZE } from '../../proto/frame';
import { leafCount, leafLen } from './wire';

interface Piece { at: number; bytes: Uint8Array }
interface Leaf { pieces: Piece[]; have: number; digest: Uint8Array | null; tries: number; checking: boolean }

export class RxFile {
  /** Committed or skipped. */
  settled = false;
  committed = false;
  root: Uint8Array | null = null;
  readonly digests: Uint8Array[] = [];
  /** Verified leaves that wait for an earlier one. */
  readonly ready = new Map<number, Uint8Array>();
  nextWrite = 0;
  private verified = 0;
  private readonly leaves = new Map<number, Leaf>();

  constructor(readonly path: string, readonly size: number) {}

  get leafCount(): number { return leafCount(this.size); }
  get allVerified(): boolean { return this.verified === this.leafCount; }
  isVerified(leaf: number): boolean { return this.digests[leaf] !== undefined; }

  private leaf(index: number): Leaf {
    let leaf = this.leaves.get(index);
    if (!leaf) this.leaves.set(index, (leaf = { pieces: [], have: 0, digest: null, tries: 0, checking: false }));
    return leaf;
  }

  /** Keeps the bytes it did not have; returns how many. */
  add(offset: number, bytes: Uint8Array): number {
    let kept = 0;
    for (let at = 0; at < bytes.length;) {
      const index = Math.floor((offset + at) / LEAF_SIZE);
      const start = offset + at - index * LEAF_SIZE;
      const part = bytes.subarray(at, at + LEAF_SIZE - start);
      at += part.length;
      if (!this.isVerified(index)) kept += this.put(this.leaf(index), start, part);
    }
    return kept;
  }

  private put(leaf: Leaf, start: number, bytes: Uint8Array): number {
    // Its bytes are whole and being hashed: a second copy is not needed.
    if (leaf.checking) return 0;
    const end = start + bytes.length;
    const fresh: Piece[] = [];
    let at = start;
    const gap = (to: number): void => { if (to > at) fresh.push({ at, bytes: bytes.subarray(at - start, to - start) }); };
    for (const p of leaf.pieces) {
      if (p.at >= end) break;
      gap(p.at);
      at = Math.max(at, p.at + p.bytes.length);
    }
    gap(end);
    if (fresh.length === 0) return 0;
    leaf.pieces = [...leaf.pieces, ...fresh].sort((a, b) => a.at - b.at);
    const kept = fresh.reduce((sum, p) => sum + p.bytes.length, 0);
    leaf.have += kept;
    return kept;
  }

  holdDigest(index: number, digest: Uint8Array): void {
    const leaf = this.leaf(index);
    if (!leaf.checking) leaf.digest = digest;
  }

  /** A whole leaf whose digest is known, once. */
  take(index: number): { bytes: Uint8Array; digest: Uint8Array } | null {
    const leaf = this.leaves.get(index);
    if (!leaf?.digest || leaf.have !== leafLen(this.size, index)) return null;
    const bytes = new Uint8Array(leaf.have);
    for (const p of leaf.pieces) bytes.set(p.bytes, p.at);
    const { digest } = leaf;
    leaf.pieces = []; leaf.have = 0; leaf.digest = null; leaf.checking = true;
    return { bytes, digest };
  }

  accept(index: number, digest: Uint8Array, bytes: Uint8Array): void {
    this.leaves.delete(index);
    this.digests[index] = digest;
    this.verified += 1;
    this.ready.set(index, bytes);
  }

  /** How often this leaf has failed its check, this time included. */
  reject(index: number): number {
    const leaf = this.leaf(index);
    leaf.checking = false;
    return (leaf.tries += 1);
  }

  /** Forgets what it holds; returns how many bytes that was. */
  clear(): number {
    let held = 0;
    for (const leaf of this.leaves.values()) held += leaf.have;
    for (const bytes of this.ready.values()) held += bytes.length;
    this.leaves.clear(); this.ready.clear();
    return held;
  }
}
