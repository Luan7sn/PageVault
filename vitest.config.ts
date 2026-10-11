import { defineConfig } from 'vitest/config'

export default defineConfig({
  test: {
    // jsdom is required by the ComicInfo parser tests (DOMParser).
    environment: 'jsdom',
    include: ['src/**/*.spec.ts']
  }
})