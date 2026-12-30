/** Dedicated Worker for Safari/iOS OPFS sync streaming via createSyncAccessHandle(). */
interface SyncHandle {
  write(buf: ArrayBufferView, opts?: { at?: number }): number;
  flush(): void;
  close(): void;
}

type OpfsReq =
  | { id: number; op: 'open'; name: string }
  | { id: number; op: 'write'; chunk: ArrayBuffer }
  | { id: number; op: 'commit' }
  | { id: number; op: 'abort' };

let rootDir: FileSystemDirectoryHandle | null = null;
let tempName = '';
let handle: SyncHandle | null = null;
let offset = 0;

self.onmessage = async (ev: MessageEvent<OpfsReq>) => {
  const msg = ev.data;
  try {
    if (msg.op === 'open') {
      rootDir = await navigator.storage.getDirectory();
      tempName = msg.name;
      const fh = await rootDir.getFileHandle(tempName, { create: true });
      const createSync = (fh as unknown as { createSyncAccessHandle?: () => Promise<SyncHandle> }).createSyncAccessHandle;
      if (!createSync) throw new Error('OPFS sync handle unsupported');
      handle = await createSync.call(fh);
      offset = 0;
    } else if (msg.op === 'write' && handle) {
      offset += handle.write(new Uint8Array(msg.chunk), { at: offset });
    } else if (msg.op === 'commit' && handle) {
      handle.flush();
      handle.close();
      handle = null;
    } else if (msg.op === 'abort') {
      try { handle?.close(); } catch { /* ignore */ }
      handle = null;
      if (rootDir && tempName) await rootDir.removeEntry(tempName).catch(() => {});
    }
    self.postMessage({ id: msg.id, ok: true });
  } catch (err) {
    self.postMessage({ id: msg.id, ok: false, error: err instanceof Error ? err.message : String(err) });
  }
};
