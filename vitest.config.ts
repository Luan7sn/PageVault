import { defineConfig } from 'vitest/config'
import vue from '@vitejs/plugin-vue'

export default defineConfig({
  // The component tests mount `.vue` files, which only the Vue plugin understands.
  plugins: [vue()],
  test: {
    // jsdom is required by the ComicInfo parser tests (DOMParser).
    environment: 'jsdom',
    setupFiles: ['./test-setup.ts'],
    // jsdom only hands out `localStorage` for a real origin.
    environmentOptions: {
      jsdom: { url: 'http://localhost:3000' }
    },
    include: ['src/**/*.spec.ts']
  }
})