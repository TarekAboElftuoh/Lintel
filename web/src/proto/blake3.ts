/** Streaming BLAKE3 leaf + Lintel-FileRoot-v2 root (matches crates/lintel-core/src/integrity.rs). */
import { createBLAKE3 } from 'hash-wasm';

const ROOT_DOMAIN = new TextEncoder().encode('Lintel-FileRoot-v2');
/** One for the page: each new one takes its own WebAssembly memory, and a big file has thousands of leaves. Use it without awaiting between `init` and `digest`. */
const hasher = createBLAKE3();

export async function blake3Hash(data: Uint8Array): Promise<Uint8Array> {
  const h = await hasher;
  h.init();
  h.update(data);
  return h.digest('binary');
}

export async function blake3Keyed(key: Uint8Array, data: Uint8Array): Promise<Uint8Array> {
  if (key.length !== 32) throw new Error('BLAKE3 keyed hash requires 32-byte key');
  const h = await createBLAKE3(256, key);
  h.init();
  h.update(data);
  return h.digest('binary');
}

export async function fileRootFromLeaves(leaves: Uint8Array[]): Promise<Uint8Array> {
  const h = await hasher;
  h.init();
  h.update(ROOT_DOMAIN);
  for (const leaf of leaves) h.update(leaf);
  return h.digest('binary');
}

/** Constant-time 32-byte equality check. */
export function ctEqual(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a[i]! ^ b[i]!;
  return diff === 0;
}

export function concatBytes(...parts: Uint8Array[]): Uint8Array {
  const total = parts.reduce((sum, p) => sum + p.length, 0);
  const out = new Uint8Array(total);
  let pos = 0;
  for (const p of parts) {
    out.set(p, pos);
    pos += p.length;
  }
  return out;
}
