import type { PeerMeta } from './radar-do';

/** Deterministic offerer tie-breaker: lower clientId always initiates (zero offer glare). */
export function pickRoomInitiator(selfId: string, others: PeerMeta[], hasReplay: boolean): boolean {
  if (hasReplay || others.length !== 1) return false;
  return selfId < others[0]!.id;
}

export interface RoomSocketEntry<T> {
  socket: T;
  meta: PeerMeta | null;
}

/**
 * Deduplicates room sockets by clientId, closing older duplicates and excluding the joining peer's own ID.
 * Guarantees at most 1 socket per logical clientId and prevents ghost peer #2 on reconnect.
 */
export function dedupeOtherRoomSockets<T>(
  entries: RoomSocketEntry<T>[],
  excludeId: string,
  closeDuplicate: (sock: T) => void,
): { sockets: T[]; peers: PeerMeta[] } {
  const byId = new Map<string, { socket: T; meta: PeerMeta }>();
  for (const { socket, meta } of entries) {
    if (!meta || meta.id === excludeId) continue;
    const prev = byId.get(meta.id);
    if (prev) closeDuplicate(prev.socket);
    byId.set(meta.id, { socket, meta });
  }
  const sockets: T[] = [];
  const peers: PeerMeta[] = [];
  for (const entry of byId.values()) {
    sockets.push(entry.socket);
    peers.push(entry.meta);
  }
  return { sockets, peers };
}
