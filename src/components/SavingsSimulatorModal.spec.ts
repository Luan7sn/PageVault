import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { useI18n } from '../composables/useI18n'
import { useSimulator } from '../composables/useSimulator'
import type { SeriesInfo } from '../types/series'
import SavingsSimulatorModal from './SavingsSimulatorModal.vue'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn().mockResolvedValue(null) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))

const sampleSeries: SeriesInfo[] = [
  {
    name: 'Series One',
    path: 'C:/Lib/Series One',
    chapters: [{ name: 'Chapter 1', path: 'C:/Lib/Series One/Chapter 1', pageCount: 15, sizeBytes: 15_000_000 }],
    coverPath: null,
    totalPages: 15,
    totalBytes: 15_000_000,
    hasExistingXml: false,
    existingXmlPath: null
  }
]

describe('SavingsSimulatorModal', () => {
  beforeEach(() => {
    useI18n().setLocale('en')
    useSimulator().resetSimulation()
    invoke.mockReset().mockImplementation((cmd: string) => {
      if (cmd === 'run_savings_simulation') {
        return Promise.resolve({
          chapterPath: 'C:/Lib/Series One/Chapter 1',
          chapterName: 'Chapter 1',
          pageCount: 15,
          originalBytes: 15_000_000,
          totalLibraryPages: 15,
          totalLibraryBytes: 15_000_000,
          cancelled: false,
          codecs: [
            {
              format: 'webp',
              available: true,
              error: null,
              outputBytes: 6_000_000,
              savedBytes: 9_000_000,
              savedPercent: 60,
              convertedCount: 15,
              keptCount: 0,
              failedCount: 0,
              durationMs: 900,
              estimatedLibraryMs: 900,
              estimatedLibraryBytes: 6_000_000
            },
            {
              format: 'avif',
              available: true,
              error: null,
              outputBytes: 4_500_000,
              savedBytes: 10_500_000,
              savedPercent: 70,
              convertedCount: 15,
              keptCount: 0,
              failedCount: 0,
              durationMs: 3200,
              estimatedLibraryMs: 3200,
              estimatedLibraryBytes: 4_500_000
            },
            {
              format: 'jxl',
              available: false,
              error: 'cjxl not found',
              outputBytes: 0,
              savedBytes: 0,
              savedPercent: 0,
              convertedCount: 0,
              keptCount: 0,
              failedCount: 0,
              durationMs: 0,
              estimatedLibraryMs: 0,
              estimatedLibraryBytes: 0
            }
          ]
        })
      }
      return Promise.resolve(null)
    })
  })

  it('runs 1-chapter benchmark, highlights best savings, and emits select-codec', async () => {
    const wrapper = mount(SavingsSimulatorModal, {
      props: {
        seriesList: sampleSeries,
        settings: null,
        policySummary: '1600px — WebP (q 75, effort 6)'
      },
      global: { stubs: { Teleport: true } }
    })
    await flushPromises()

    await wrapper.get('[data-testid="sim-run-btn"]').trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('Best savings')
    expect(wrapper.text()).toContain('70.0%')
    expect(wrapper.text()).toContain('cjxl not found')

    await wrapper.get('[data-testid="sim-use-avif"]').trigger('click')
    expect(wrapper.emitted('select-codec')?.[0]).toEqual(['avif'])
  })
})
