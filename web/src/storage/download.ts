/** Hands finished files to the browser's own downloads. */

/** Chrome drops a page's downloads beyond ten a second and says nothing, so they take turns. */
const PER_WINDOW = 9;
const WINDOW_MS = 1100;
const clicked: number[] = [];
let turn: Promise<void> = Promise.resolve();

/** How long the browser may still be reading a file it was given: a slow phone saves 5 MB/s, and may ask first. */
export function keepMs(size: number): number { return 120_000 + size / 5000; }

/** Temporary copies that a closed tab left behind. A day old, so no other tab is using them. */
export async function sweepTemp(root: FileSystemDirectoryHandle, now = Date.now()): Promise<void> {
  try {
    for await (const name of (root as unknown as { keys(): AsyncIterable<string> }).keys()) {
      const at = /^lintel-(\d+)-\w+\.part$/.exec(name);
      if (at && now - Number(at[1]) > 86_400_000) await root.removeEntry(name).catch(() => {});
    }
  } catch { /* an old browser without keys() */ }
}

/** Resolves once the browser has been given the file. */
export function triggerDownload(blob: Blob, filename: string): Promise<void> {
  const mine = turn.then(async () => {
    const wait = clicked.length < PER_WINDOW ? 0 : clicked.shift()! + WINDOW_MS - performance.now();
    if (wait > 0) await new Promise((r) => window.setTimeout(r, Math.min(wait, WINDOW_MS)));
    clicked.push(performance.now());
    clickDownload(blob, filename);
  });
  // One that fails must not stop the rest.
  turn = mine.catch(() => {});
  return mine;
}

function clickDownload(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.rel = 'noopener';
  document.body.appendChild(a);
  a.click();
  a.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), keepMs(blob.size));
}
