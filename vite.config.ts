import { fileURLToPath, URL } from 'node:url'
import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

export default defineConfig({
  plugins: [vue()],

  // `@/…` points at `src`, so the components do not have to count `../`.
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url))
    }
  },

  // Tauri opens the dev server itself, so the port has to be free and fixed.
  server: {
    port: 3000,
    strictPort: true,
    watch: {
      ignored: ['**/src-tauri/**']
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
