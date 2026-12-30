/** Vaudenay commit-reveal SAS matching docs/protocol.md §4 byte-for-byte. */
import { blake3Hash, blake3Keyed, concatBytes, ctEqual } from './blake3';

const enc = new TextEncoder();
const COMMIT_TAG = enc.encode('Lintel-SAS-Commit-v2');
const SAS_TAG = enc.encode('Lintel-SAS-v2');
export const SAS_MATCH_MSG = enc.encode('Lintel-SAS-Match-v2');

export function random32(): Uint8Array {
  const b = new Uint8Array(32);
  crypto.getRandomValues(b);
  return b;
}

export async function sasCommit(
  handshakeHash: Uint8Array,
  sInit: Uint8Array,
  sResp: Uint8Array,
  rInit: Uint8Array,
): Promise<Uint8Array> {
  return blake3Keyed(handshakeHash, concatBytes(COMMIT_TAG, sInit, sResp, rInit));
}

export async function sasCode(
  handshakeHash: Uint8Array,
  sInit: Uint8Array,
  sResp: Uint8Array,
  rInit: Uint8Array,
  rResp: Uint8Array,
): Promise<number> {
  const digest = await blake3Hash(concatBytes(SAS_TAG, handshakeHash, sInit, sResp, rInit, rResp));
  const val = new DataView(digest.buffer, digest.byteOffset, 8).getBigUint64(0, false);
  return Number(val % 1_000_000n);
}

export async function verifySasCommit(
  commit: Uint8Array,
  handshakeHash: Uint8Array,
  sInit: Uint8Array,
  sResp: Uint8Array,
  rInit: Uint8Array,
): Promise<boolean> {
  const expected = await sasCommit(handshakeHash, sInit, sResp, rInit);
  return ctEqual(commit, expected);
}
