/** Recursive folder drop & FileList collector preserving relative paths. */

export interface QueuedFile {
  file: File;
  relPath: string;
}

type EntryLike = {
  isFile: boolean;
  isDirectory: boolean;
  name: string;
  file?: (cb: (f: File) => void, err?: () => void) => void;
  createReader?: () => { readEntries: (cb: (entries: EntryLike[]) => void, err?: () => void) => void };
};

async function walkEntry(entry: EntryLike, prefix: string, out: QueuedFile[]): Promise<void> {
  if (entry.isFile && entry.file) {
    const file = await new Promise<File | null>((resolve) => {
      entry.file!((f) => resolve(f), () => resolve(null));
    });
    if (file) out.push({ file, relPath: prefix ? `${prefix}/${file.name}` : file.name });
    return;
  }
  if (entry.isDirectory && entry.createReader) {
    const reader = entry.createReader();
    const nextPrefix = prefix ? `${prefix}/${entry.name}` : entry.name;
    while (true) {
      const batch = await new Promise<EntryLike[]>((resolve) => {
        reader.readEntries((entries) => resolve(entries), () => resolve([]));
      });
      if (batch.length === 0) break;
      for (const child of batch) {
        await walkEntry(child, nextPrefix, out);
      }
    }
  }
}

export async function collectDroppedFiles(dt: DataTransfer): Promise<QueuedFile[]> {
  const out: QueuedFile[] = [];
  const items = Array.from(dt.items ?? []);
  const entries = items
    .map((it) => (it as unknown as { webkitGetAsEntry?: () => EntryLike | null }).webkitGetAsEntry?.() ?? null)
    .filter((e): e is EntryLike => e !== null);

  if (entries.length > 0) {
    for (const entry of entries) {
      await walkEntry(entry, '', out);
    }
    if (out.length > 0) return out;
  }

  return Array.from(dt.files ?? []).map((file) => ({
    file,
    relPath: (file as File & { webkitRelativePath?: string }).webkitRelativePath || file.name,
  }));
}

export function fromFileList(files: FileList | File[]): QueuedFile[] {
  return Array.from(files).map((file) => ({
    file,
    relPath: (file as File & { webkitRelativePath?: string }).webkitRelativePath || file.name,
  }));
}
