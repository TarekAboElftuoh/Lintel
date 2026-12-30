import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, searchForWorkspaceRoot } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

const dir = path.dirname(fileURLToPath(import.meta.url));
const designDir = path.resolve(dir, '../design');

export default defineConfig({
  base: '/Lintel/',
  plugins: [svelte()],
  resolve: {
    alias: {
      '@design': designDir,
    },
  },
  server: {
    port: 5173,
    fs: {
      allow: [searchForWorkspaceRoot(process.cwd()), designDir],
    },
  },
  worker: {
    format: 'es',
  },
  build: {
    target: 'es2022',
    sourcemap: false,
  },
});
