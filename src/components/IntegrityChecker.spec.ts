import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { useI18n } from '../composables/useI18n'
import { useIntegrityCheck } from '../composables/useIntegrityCheck'
import IntegrityChecker from './IntegrityChecker.vue'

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

describe('IntegrityChecker', () => {
  beforeEach(() => {
    useI18n().setLocale('en')
    useIntegrityCheck().resetState()
    invoke.mockReset().mockImplementation((command: string) => {
      if (command === 'get_settings') return Promise.resolve({ ...baseSettings })
      if (command === 'run_integrity_check') {
        return Promise.resolve({
          targetPath: 'C:/PageVault/Library',
          scannedImages: 25,
          scannedArchives: 3,
          scannedChapters: 4,
          corruptArchives: 1,
          zeroByteImages: 0,
          corruptImages: 0,
          emptyChapters: 0,
          durationMs: 42,
          cancelled: false,
          deepCheck: false,
          issues: [
            {
              kind: 'corruptArchive',
              path: 'C:/PageVault/Library/Series A/Ch1.cbz',
              relativePath: 'Series A/Ch1.cbz',
              detail: 'Invalid ZIP/CBZ header'
            }
          ]
        })
      }
      return Promise.resolve(null)
    })
  })

  it('runs integrity check and displays summary metrics and issue cards', async () => {
    const wrapper = mount(IntegrityChecker)
    await flushPromises()

    const runBtn = wrapper.findAll('button').find(b => b.text() === 'Run Integrity Check')
    await runBtn?.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('25')
    expect(wrapper.text()).toContain('Series A/Ch1.cbz')
    expect(wrapper.text()).toContain('Corrupt Archive')
  })

  it('defaults deep archive toggle to fast mode and sends deepCheck when toggled', async () => {
    const wrapper = mount(IntegrityChecker)
    await flushPromises()

    const toggle = wrapper.get('[data-testid="integrity-deep-check-toggle"]')
    expect(toggle.attributes('aria-checked')).toBe('false')
    expect(toggle.text()).toBe('Fast (Default)')

    const runBtn = wrapper.findAll('button').find(b => b.text() === 'Run Integrity Check')
    await runBtn?.trigger('click')
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('run_integrity_check', {
      targetPath: 'C:/PageVault/Library',
      deepCheck: false
    })

    await toggle.trigger('click')
    expect(toggle.attributes('aria-checked')).toBe('true')
    expect(toggle.text()).toBe('Deep')

    await runBtn?.trigger('click')
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('run_integrity_check', {
      targetPath: 'C:/PageVault/Library',
      deepCheck: true
    })
  })
})
