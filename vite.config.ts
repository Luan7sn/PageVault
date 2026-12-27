import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

const projectRoot = fileURLToPath(new URL('.', import.meta.url))
  .replace(/\\/g, '/')
  .replace(/\/+$/, '')
  .toLowerCase()

const ignoredRootDirs = [
  'src-tauri',
  'inbox',
  'library',
  'optimized',
  'release-artifacts'
]

function isIgnoredWatchPath(filePath: string): boolean {
  const normalized = filePath.replace(/\\/g, '/').toLowerCase()
  if (!normalized.startsWith(`${projectRoot}/`)) return false
  const relative = normalized.slice(projectRoot.length + 1)
  return ignoredRootDirs.some((dir) => relative === dir || relative.startsWith(`${dir}/`))
}

export default defineConfig({
  plugins: [vue()],

  // Tauri opens the dev server itself, so the port has to be free and fixed.
  server: {
    port: 3000,
    strictPort: true,
    watch: {
      // Ignore Rust build trees, release artifacts, and default local library
      // folders (`Inbox`, `Library`, `Optimized`) when the repo lives under
      // Documents/PageVault, preventing Windows EBUSY watcher crashes.
      ignored: ['**/src-tauri/**', isIgnoredWatchPath]
    }
  },

  // `TAURI_` variables are read by the app at build time.
  envPrefix: ['VITE_', 'TAURI_'],

  // The Rust errors printed next to `tauri dev` must not be wiped by Vite.
  clearScreen: false,

  build: {
    target: 'es2021',
    sourcemap: false
  }
})
