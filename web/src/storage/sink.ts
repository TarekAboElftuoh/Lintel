/** Two-tier multi-GB disk sink: Tier 1 File System Access API, Tier 2 OPFS streaming fallback. */

interface WritableLike {
  write(data: Uint8Array): Promise<void>;
  close(): Promise<void>;
  abort(): Promise<void>;
}

export interface ReceiveSink {
  writeChunk(chunk: Uint8Array): Promise<void>;
  commit(): Promise<void>;
  abort(): Promise<void>;
}

function sanitizeFilename(name: string): string {
  const leaf = name.split('/').pop() ?? 'lintel-file';
  return leaf.replace(/[<>:"/\\|?*\u0000-\u001f]/g, '_').slice(0, 200) || 'lintel-file';
}

export async function checkQuota(requiredBytes: number): Promise<boolean> {
  if (!navigator.storage?.estimate) return true;
  try {
    const est = await navigator.storage.estimate();
    if (est.quota !== undefined && est.usage !== undefined) {
      return est.quota - est.usage > requiredBytes + 16 * 1024 * 1024;
    }
  } catch {
    // Allow if quota API is restricted.
  }
  return true;
}

/** Opens a streaming disk sink for a received file (bounded RAM). */
export async function openReceiveSink(filename: string, size: number): Promise<ReceiveSink> {
  const safeName = sanitizeFilename(filename);

  // Tier 1: File System Access API (Chromium desktop/Android)
  const picker = (window as unknown as {
    showSaveFilePicker?: (opts: { suggestedName: string }) => Promise<{ createWritable: () => Promise<WritableLike> }>;
  }).showSaveFilePicker;

  if (picker && size > 16 * 1024 * 1024) {
    try {
      const handle = await picker({ suggestedName: safeName });
      const writable = await handle.createWritable();
      return {
        writeChunk: (chunk) => writable.write(chunk),
        commit: () => writable.close(),
        abort: () => writable.abort(),
      };
    } catch {
      // User dismissed picker or headless mode; fall through to OPFS / Blob.
    }
  }

  // Tier 2: OPFS streaming (Safari/Firefox/Chromium headless)
  if (navigator.storage?.getDirectory) {
    try {
      const root = await navigator.storage.getDirectory();
      const tempName = `lintel-${Date.now()}-${Math.random().toString(36).slice(2, 8)}.part`;
      const fileHandle = await root.getFileHandle(tempName, { create: true });
      const writable = await (fileHandle as unknown as { createWritable?: () => Promise<WritableLike> }).createWritable?.();
      if (writable) {
        return {
          writeChunk: (chunk) => writable.write(chunk),
          async commit() {
            await writable.close();
            const file = await fileHandle.getFile();
            triggerDownload(file, safeName);
            window.setTimeout(() => {
              root.removeEntry(tempName).catch(() => {});
            }, 30_000);
          },
          async abort() {
            await writable.abort().catch(() => {});
            await root.removeEntry(tempName).catch(() => {});
          },
        };
      }
      // Tier 2b: Dedicated Worker createSyncAccessHandle (Safari / iOS Safari OPFS).
      const workerSink = await openOpfsWorkerSink(root, tempName, safeName);
      if (workerSink) return workerSink;
    } catch {
      // Fall through to in-memory Blob for small files.
    }
  }

  // Last resort for environments without File System Access or OPFS writable streams.
  const parts: BlobPart[] = [];
  return {
    async writeChunk(chunk) {
      const copy = new Uint8Array(chunk.byteLength);
      copy.set(chunk);
      parts.push(copy);
    },
    async commit() {
      triggerDownload(new Blob(parts), safeName);
      parts.length = 0;
    },
    async abort() {
      parts.length = 0;
    },
  };
}

function triggerDownload(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.rel = 'noopener';
  document.body.appendChild(a);
  a.click();
  a.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 15_000);
}

async function openOpfsWorkerSink(
  root: FileSystemDirectoryHandle,
  tempName: string,
  safeName: string,
): Promise<ReceiveSink | null> {
  if (typeof Worker === 'undefined') return null;
  const worker = new Worker(new URL('./opfs-worker.ts', import.meta.url), { type: 'module' });
  let seq = 0;
  const call = (payload: Record<string, unknown>, transfer: Transferable[] = []) =>
    new Promise<void>((resolve, reject) => {
      const id = ++seq;
      const onMsg = (ev: MessageEvent<{ id: number; ok: boolean; error?: string }>) => {
        if (ev.data.id !== id) return;
        worker.removeEventListener('message', onMsg);
        ev.data.ok ? resolve() : reject(new Error(ev.data.error ?? 'OPFS worker error'));
      };
      worker.addEventListener('message', onMsg);
      worker.postMessage({ ...payload, id }, transfer);
    });
  try {
    await call({ op: 'open', name: tempName });
  } catch {
    worker.terminate();
    return null;
  }
  return {
    async writeChunk(chunk) {
      const buf = chunk.slice().buffer;
      await call({ op: 'write', chunk: buf }, [buf]);
    },
    async commit() {
      await call({ op: 'commit' });
      worker.terminate();
      const fh = await root.getFileHandle(tempName);
      triggerDownload(await fh.getFile(), safeName);
      window.setTimeout(() => { root.removeEntry(tempName).catch(() => {}); }, 30_000);
    },
    async abort() {
      await call({ op: 'abort' }).catch(() => {});
      worker.terminate();
    },
  };
}
