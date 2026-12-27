import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { useI18n } from '../composables/useI18n'
import ExportCbzModal from './ExportCbzModal.vue'

const invoke = vi.fn()
const open = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: (...args: unknown[]) => open(...args) }))

describe('ExportCbzModal', () => {
  beforeEach(() => {
    invoke.mockReset()
    open.mockReset()
    useI18n().setLocale('en')
  })

  it('loads chapter counts in optimized mode, toggles overwrite, and emits confirm payload', async () => {
    invoke.mockResolvedValue({
      seriesCount: 2,
      chapterCount: 5,
      existingCbzCount: 1,
      alreadyExportedCount: 2,
      pathOverlap: false
    })

    const wrapper = mount(ExportCbzModal, {
      props: {
        sourcePath: 'C:/PageVault/Library',
        optimizedPath: 'C:/PageVault/Optimized',
        metadataTarget: 'mihon'
      },
      global: { stubs: { Teleport: true } }
    })
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('count_exportable_cbz', {
      sourcePath: 'C:/PageVault/Library',
      destinationPath: null
    })
    expect(wrapper.text()).toContain('Found 5 chapter(s) across 2 series.')
    expect(wrapper.text()).toContain('1 already .cbz in Library')
    expect(wrapper.text()).toContain('2 .cbz archive(s) already exist in destination.')

    const checkbox = wrapper.get<HTMLInputElement>('input[type="checkbox"]')
    expect(checkbox.element.checked).toBe(false)
    await checkbox.setValue(true)

    const confirmBtn = wrapper.findAll('button').find(b => b.text() === 'Export .cbz (5)')
    await confirmBtn?.trigger('click')

    expect(wrapper.emitted('confirm')?.[0][0]).toEqual({
      destinationPath: null,
      overwriteExisting: true
    })
  })

  it('shows overlap error and disables confirm when custom destination overlaps source library', async () => {
    invoke.mockImplementation((_cmd: string, args?: { destinationPath: string | null }) => {
      if (args?.destinationPath === 'C:/PageVault/Library') {
        return Promise.resolve({
          seriesCount: 0,
          chapterCount: 0,
          existingCbzCount: 0,
          alreadyExportedCount: 0,
          pathOverlap: true
        })
      }
      return Promise.resolve({
        seriesCount: 1,
        chapterCount: 2,
        existingCbzCount: 0,
        alreadyExportedCount: 0,
        pathOverlap: false
      })
    })
    open.mockResolvedValue('C:/PageVault/Library')

    const wrapper = mount(ExportCbzModal, {
      props: {
        sourcePath: 'C:/PageVault/Library',
        optimizedPath: 'C:/PageVault/Optimized',
        metadataTarget: 'komga'
      },
      global: { stubs: { Teleport: true } }
    })
    await flushPromises()

    const customModeBtn = wrapper.findAll('button').find(b => b.text() === 'Custom folder')
    await customModeBtn?.trigger('click')
    await flushPromises()

    const chooseBtn = wrapper.findAll('button').find(b => b.text() === 'Choose folder')
    await chooseBtn?.trigger('click')
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('count_exportable_cbz', {
      sourcePath: 'C:/PageVault/Library',
      destinationPath: 'C:/PageVault/Library'
    })
    expect(wrapper.text()).toContain(
      'Destination folder cannot be the same as or overlap with the source library folder.'
    )

    const confirmBtn = wrapper.findAll('button').find(b => b.text() === 'Export .cbz (0)')
    expect(confirmBtn?.attributes('disabled')).toBeDefined()
  })

  it('disables confirm when 0 exportable chapters are found', async () => {
    invoke.mockResolvedValue({
      seriesCount: 0,
      chapterCount: 0,
      existingCbzCount: 0,
      alreadyExportedCount: 0,
      pathOverlap: false
    })

    const wrapper = mount(ExportCbzModal, {
      props: {
        sourcePath: 'C:/PageVault/Library',
        optimizedPath: 'C:/PageVault/Optimized',
        metadataTarget: 'hybrid'
      },
      global: { stubs: { Teleport: true } }
    })
    await flushPromises()

    expect(wrapper.text()).toContain('No exportable chapters found in this library.')
    const confirmBtn = wrapper.findAll('button').find(b => b.text() === 'Export .cbz (0)')
    expect(confirmBtn?.attributes('disabled')).toBeDefined()
  })
})
