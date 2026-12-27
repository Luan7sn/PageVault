import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { useI18n } from '../composables/useI18n'
import { useDuplicateFinder } from '../composables/useDuplicateFinder'
import DuplicateFinder from './DuplicateFinder.vue'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn().mockResolvedValue(null) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))

const baseSettings = {
  organizerPath: 'C:/PageVault/Inbox',
  libraryPath: 'C:/PageVault/Library',
  optimizedPath: 'C:/PageVault/Optimized',
  outputFormat: 'webp' as const,
  maxWidth: 1600,
  webpQuality: 75,
  webpMethod: 6,
  avifQuality: 68,
  avifSpeed: 4,
  jxlQuality: 78,
  jxlEffort: 7,
  jxlLosslessJpeg: true,
  grayscale: false,
  compactCbz: true,
  customPresets: [],
  language: 'en' as const
}

describe('DuplicateFinder', () => {
  beforeEach(() => {
    useI18n().setLocale('en')
    useDuplicateFinder().resetState()
    invoke.mockReset().mockImplementation((command: string) => {
      if (command === 'get_settings') return Promise.resolve({ ...baseSettings })
      if (command === 'get_image_thumbnail') return Promise.resolve('data:image/webp;base64,AAAA')
      if (command === 'run_duplicate_scan') {
        return Promise.resolve({
          mode: 'compareFolders',
          algorithm: 'pHash',
          tolerance: 5,
          scannedImages: 1,
          referenceImages: 1,
          unreadableImages: 0,
          durationMs: 18,
          cancelled: false,
          pairs: [
            {
              id: 'pair-0',
              distance: 1,
              similarity: 98.4,
              exactMatch: false,
              left: {
                path: 'C:/PageVault/Library/ref.png',
                deletePath: 'C:/PageVault/Library/ref.png',
                fileName: 'ref.png',
                parentLabel: 'Library',
                width: 1200,
                height: 1800,
                format: 'PNG',
                sizeBytes: 20480,
                isReference: true
              },
              right: {
                path: 'C:/PageVault/Inbox/new.jpg',
                deletePath: 'C:/PageVault/Inbox/new.jpg',
                fileName: 'new.jpg',
                parentLabel: 'Inbox',
                width: 800,
                height: 1200,
                format: 'JPEG',
                sizeBytes: 10240,
                isReference: false
              }
            }
          ]
        })
      }
      if (command === 'trash_duplicate_files') {
        return Promise.resolve({
          dryRun: true,
          requested: 1,
          trashed: 0,
          skippedProtected: 0,
          freedBytes: 10240,
          failures: []
        })
      }
      return Promise.resolve(null)
    })
  })

  it('scans duplicates, smart-selects non-reference side, and runs Dry-Run simulation', async () => {
    const wrapper = mount(DuplicateFinder, {
      global: { stubs: { Teleport: true } }
    })
    await flushPromises()

    expect(wrapper.find('[role="dialog"]').exists()).toBe(false)

    const scanBtn = wrapper.findAll('button').find(b => b.text() === 'Scan Duplicates')
    await scanBtn?.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('98.4% similar (dist 1)')
    expect(wrapper.text()).toContain('Reference (Protected)')

    const keepRefBtn = wrapper
      .findAll('button')
      .find(b => b.text() === 'Keep Reference (Select New)')
    await keepRefBtn?.trigger('click')
    await flushPromises()

    const simBtn = wrapper
      .findAll('button')
      .find(b => b.text().startsWith('Simulate Cleanup (1'))
    expect(simBtn).toBeDefined()
    await simBtn?.trigger('click')
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('trash_duplicate_files', {
      paths: ['C:/PageVault/Inbox/new.jpg'],
      dryRun: true,
      protectedRoot: 'C:/PageVault/Library'
    })
    expect(wrapper.text()).toContain('Dry-Run Simulation Result')

    const okBtn = wrapper.find('[role="dialog"] button.btn-primary')
    expect(okBtn.exists()).toBe(true)
    await okBtn.trigger('click')
    await flushPromises()

    expect(wrapper.find('[role="dialog"]').exists()).toBe(false)
  })
})
