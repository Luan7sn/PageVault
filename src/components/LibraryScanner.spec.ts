import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import type { SeriesInfo } from '../types/series'
import { useDirectoryScan } from '../composables/useDirectoryScan'
import { useI18n } from '../composables/useI18n'
import { useOperationState } from '../composables/useOperationState'
import { useSettings } from '../composables/useSettings'
import LibraryScanner from './LibraryScanner.vue'

const invoke = vi.fn()
const open = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: (...args: unknown[]) => open(...args) }))
vi.mock('@tauri-apps/plugin-http', () => ({ fetch: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))

const libraryPath = 'C:/PageVault/Library'

const baseSettings = {
  organizerPath: 'C:/PageVault/Inbox',
  libraryPath,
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
  language: 'en' as const,
  theme: 'dark' as const,
  metadataTarget: 'mihon' as const,
  enabledModules: [] as string[],
  hideSupportLinks: false
}

const sampleEntries: SeriesInfo[] = [
  {
    name: 'Arora Girls Surprise',
    path: `${libraryPath}/Arora Girls Surprise`,
    chapters: [
      {
        name: 'Chapter 1',
        path: `${libraryPath}/Arora Girls Surprise/Chapter 1`,
        pageCount: 2
      }
    ],
    coverPath: `${libraryPath}/Arora Girls Surprise/cover.webp`,
    totalPages: 2,
    hasExistingXml: true,
    existingXmlPath: `${libraryPath}/Arora Girls Surprise/ComicInfo.xml`
  },
  {
    name: 'Beta Story',
    path: `${libraryPath}/Beta Story`,
    chapters: [
      {
        name: 'Chapter 1',
        path: `${libraryPath}/Beta Story/Chapter 1`,
        pageCount: 5
      }
    ],
    coverPath: null,
    totalPages: 5,
    hasExistingXml: false,
    existingXmlPath: null
  }
]

function mountScanner(options: { entries?: SeriesInfo[]; jxlAvailable?: boolean; attachTo?: HTMLElement } = {}) {
  const entries = options.entries ?? [sampleEntries[0]]
  const jxlAvailable = options.jxlAvailable ?? true

  invoke.mockImplementation((command: string, args?: Record<string, unknown>) => {
    if (command === 'get_settings') return Promise.resolve({ ...baseSettings })
    if (command === 'save_settings') return Promise.resolve(args?.settings)
    if (command === 'scan_library') return Promise.resolve(entries)
    if (command === 'count_extractable_archives') return Promise.resolve({ count: 2, zipCount: 1, cbzCount: 1 })
    if (command === 'count_organizer_folders') return Promise.resolve({ count: 3 })
    if (command === 'count_pending_optimizations') return Promise.resolve({ pending: 1, total: 4 })
    if (command === 'check_jxl_available') return Promise.resolve(jxlAvailable)
    if (command === 'get_optimization_savings') {
      return Promise.resolve({
        originalBytes: 1000,
        optimizedBytes: 400,
        savedBytes: 600,
        savedPercent: 60,
        optimizedSeriesCount: 1,
        totalSeriesCount: 1,
        outputFormat: 'webp'
      })
    }
    if (command === 'preview_organize') {
      return Promise.resolve({
        inboxPath: baseSettings.organizerPath,
        libraryPath: baseSettings.libraryPath,
        readyCount: 1,
        skippedCount: 0,
        items: [
          {
            sourceName: 'New Series',
            sourcePath: `${baseSettings.organizerPath}/New Series`,
            destinationName: 'New Series',
            destinationPath: `${baseSettings.libraryPath}/New Series`,
            pageCount: 12,
            willCreateCover: true,
            coverSourceName: '01.jpg',
            renamedOnConflict: false,
            status: 'ready',
            issue: null
          }
        ]
      })
    }
    if (command === 'run_extract') return Promise.resolve('Done! Extracted 2/2 archive(s).')
    if (command === 'run_organize') return Promise.resolve('Done! 1 series organized successfully.')
    if (command === 'run_optimize') return Promise.resolve('Optimized 2 series.')
    if (command === 'cancel_optimize') return Promise.resolve()
    return Promise.reject(new Error(`unexpected command: ${command}`))
  })

  open.mockResolvedValue(null)

  return mount(LibraryScanner, options.attachTo ? { attachTo: options.attachTo } : undefined)
}

describe('LibraryScanner', () => {
  beforeEach(() => {
    invoke.mockReset()
    localStorage.clear()
    useI18n().setLocale('en')
    const { seriesList, rootPath, scanError, clearFilters } = useDirectoryScan()
    seriesList.value = []
    rootPath.value = ''
    scanError.value = null
    clearFilters()
  })

  it('lists the library with its badges and counters, and emits the entry the user picks', async () => {
    const wrapper = mountScanner()
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('scan_library', { path: libraryPath })
    expect(wrapper.text()).toContain('1 series found')
    expect(wrapper.text()).toContain('Arora Girls Surprise')
    expect(wrapper.text()).toContain('1 chapter(s)')
    expect(wrapper.text()).toContain('2 page(s)')
    expect(wrapper.text()).toContain('✓ XML')
    expect(wrapper.text()).toContain('✓ Cover')

    // The counters come from the two backend commands.
    expect(wrapper.text()).toContain('Organize (3)')
    expect(wrapper.text()).toContain('Optimize Images (3/4)')

    const row = wrapper.get('button.row-card-interactive')
    await row.trigger('click')

    const selected = wrapper.emitted('select')?.[0][0] as SeriesInfo
    expect(selected.name).toBe('Arora Girls Surprise')
    expect(selected.path).toBe(`${libraryPath}/Arora Girls Surprise`)
    expect(selected.totalPages).toBe(2)
    expect(selected.hasExistingXml).toBe(true)
    expect(selected.coverPath).toBe(`${libraryPath}/Arora Girls Surprise/cover.webp`)
    expect(selected.chapters).toHaveLength(1)
  })

  it('shows the stored folders and the optimizer policy, switches codecs, and accepts 0 values', async () => {
    const wrapper = mountScanner({ jxlAvailable: false })
    await flushPromises()

    const paths = wrapper.findAll<HTMLInputElement>('input[readonly]').map(input => input.element.value)
    expect(paths).toEqual([baseSettings.organizerPath, baseSettings.libraryPath, baseSettings.optimizedPath])

    const policy = wrapper.findAll<HTMLInputElement>('input[type="number"]').map(input => input.element.value)
    expect(policy).toEqual(['1600', '75', '6'])

    // Accepts 0 for webpMethod (min = 0)
    const methodInput = wrapper.findAll<HTMLInputElement>('input[type="number"]')[2]
    await methodInput.setValue('0')
    await methodInput.trigger('change')
    expect(methodInput.element.value).toBe('0')

    // Switch to AVIF
    const formatSelect = wrapper.get<HTMLSelectElement>('#output-format')
    await formatSelect.setValue('avif')
    expect(wrapper.findAll<HTMLInputElement>('input[type="number"]').map(i => i.element.value)).toEqual([
      '1600',
      '68',
      '4'
    ])

    // Switch to JXL and verify unavailable warning
    await formatSelect.setValue('jxl')
    expect(wrapper.findAll<HTMLInputElement>('input[type="number"]').map(i => i.element.value)).toEqual([
      '1600',
      '78',
      '7'
    ])
    expect(wrapper.text()).toContain('Lossless JPEG transcoding')
    expect(wrapper.text()).toContain('JPEG XL encoder (cjxl) was not found')

    const change = wrapper.findAll('button').find(button => button.text() === 'Change')
    await change?.trigger('click')

    expect(open).toHaveBeenCalledWith({
      multiple: false,
      directory: true,
      defaultPath: baseSettings.organizerPath
    })
  })

  it('applies built-in device presets including Original (0px) and E-Reader (1440px + grayscale)', async () => {
    const wrapper = mountScanner()
    await flushPromises()

    await wrapper.get('button[data-preset-id="ereader"]').trigger('click')
    expect(wrapper.findAll<HTMLInputElement>('input[type="number"]')[0].element.value).toBe('1440')
    expect(wrapper.get<HTMLInputElement>('#grayscale-toggle').element.checked).toBe(true)

    await wrapper.get('button[data-preset-id="original"]').trigger('click')
    expect(wrapper.findAll<HTMLInputElement>('input[type="number"]')[0].element.value).toBe('0')
    expect(wrapper.get<HTMLInputElement>('#grayscale-toggle').element.checked).toBe(false)

    await wrapper.get('button[data-preset-id="smartphone-hidpi"]').trigger('click')
    expect(wrapper.findAll<HTMLInputElement>('input[type="number"]')[0].element.value).toBe('2400')
    expect(wrapper.get<HTMLInputElement>('#grayscale-toggle').element.checked).toBe(false)
  })

  it('saves, applies, and deletes a custom preset', async () => {
    const wrapper = mountScanner()
    await flushPromises()

    await wrapper.get('button[data-preset-id="ereader"]').trigger('click')

    const nameInput = wrapper.get<HTMLInputElement>('input[placeholder="Preset name..."]')
    await nameInput.setValue('My Kindle')
    const savePresetBtn = wrapper.findAll('button').find(b => b.text() === 'Save preset')
    await savePresetBtn?.trigger('click')
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('save_settings', {
      settings: expect.objectContaining({
        customPresets: [
          expect.objectContaining({
            name: 'My Kindle',
            maxWidth: 1440,
            grayscale: true
          })
        ]
      })
    })
    expect(wrapper.text()).toContain('My Kindle')

    // Switch away then re-apply the saved custom preset
    await wrapper.get('button[data-preset-id="tablet-1080p"]').trigger('click')
    expect(wrapper.get<HTMLInputElement>('#grayscale-toggle').element.checked).toBe(false)

    const customBtn = wrapper.findAll('button').find(b => b.text() === 'My Kindle')
    await customBtn?.trigger('click')
    expect(wrapper.get<HTMLInputElement>('#grayscale-toggle').element.checked).toBe(true)
    expect(wrapper.findAll<HTMLInputElement>('input[type="number"]')[0].element.value).toBe('1440')

    // Delete the custom preset
    const deleteBtn = wrapper.get('button[aria-label="Delete preset My Kindle"]')
    await deleteBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).not.toContain('My Kindle')
  })

  it('updates UI labels reactively when switching language EN <-> PT-BR', async () => {
    const wrapper = mountScanner()
    await flushPromises()

    expect(wrapper.text()).toContain('Library Scanner')
    useI18n().setLocale('pt-BR')
    await flushPromises()

    expect(wrapper.text()).toContain('Scanner da Biblioteca')
    expect(wrapper.text()).toContain('Otimizar Imagens (3/4)')
  })

  it('filters by title and quick filter pills and supports clearing filters', async () => {
    const wrapper = mountScanner({ entries: sampleEntries })
    await flushPromises()

    expect(wrapper.findAll('button.row-card-interactive')).toHaveLength(2)

    const noXmlButton = wrapper.findAll('button.filter-pill').find(b => b.text().includes('No XML (1)'))
    await noXmlButton?.trigger('click')
    expect(wrapper.findAll('button.row-card-interactive')).toHaveLength(1)
    expect(wrapper.text()).toContain('Beta Story')
    expect(wrapper.text()).toContain('Showing 1 of 2')

    const searchInput = wrapper.get<HTMLInputElement>('input[type="search"]')
    await searchInput.setValue('does-not-exist')
    expect(wrapper.findAll('button.row-card-interactive')).toHaveLength(0)
    expect(wrapper.text()).toContain('No entries match the current filter.')

    const clearBtn = wrapper.findAll('button').find(b => b.text() === 'Clear filters')
    await clearBtn?.trigger('click')
    expect(wrapper.findAll('button.row-card-interactive')).toHaveLength(2)
  })

  it('cancels an active optimize operation from the progress bar', async () => {
    const wrapper = mountScanner()
    await flushPromises()

    const { runningOperation } = useOperationState()
    runningOperation.value = 'optimize'
    await flushPromises()

    const cancelBtn = wrapper.findAll('button').find(b => b.text() === 'Cancel')
    expect(cancelBtn).toBeDefined()
    await cancelBtn?.trigger('click')

    expect(invoke).toHaveBeenCalledWith('cancel_optimize')
    runningOperation.value = null
  })

  it('renders the core pipeline bar and extractor button before organize', async () => {
    const wrapper = mountScanner()
    await flushPromises()

    const nav = wrapper.get('nav[aria-label="Core workflow pipeline"]')
    expect(nav.text()).toContain('1. Scan')
    expect(nav.text()).toContain('2. Organize')
    expect(nav.text()).toContain('3. Optimize')
    expect(nav.text()).toContain('4. Export .cbz')
    expect(wrapper.text()).toContain('Extract (2)')
    expect(wrapper.text()).toContain('Organize (3)')
  })

  it('opens extractor quick menu for custom folder and invokes run_extract on confirm', async () => {
    const wrapper = mountScanner()
    await flushPromises()

    open.mockResolvedValueOnce('C:/Downloads/Manga')
    await wrapper.get('button[aria-label="Extractor actions"]').trigger('click')
    await wrapper.findAll('button[role="menuitem"]').find(b => b.text().includes('Extract Any Folder'))?.trigger('click')
    await flushPromises()

    expect(document.body.textContent).toContain('Extract Archives (.zip / .cbz)')

    const confirmBtn = Array.from(document.body.querySelectorAll('button')).find(b =>
      b.textContent?.includes('Extract (2)') && b.closest('[role="dialog"]')
    )
    confirmBtn?.click()
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('run_extract', {
      targetPath: 'C:/Downloads/Manga',
      moveToTrash: false
    })
    wrapper.unmount()
  })

  it('closes extractor dropdown on outside click and Escape while using opaque menu styling', async () => {
    const wrapper = mountScanner({ attachTo: document.body })
    await flushPromises()

    await wrapper.get('button[aria-label="Extractor actions"]').trigger('click')
    const menu = wrapper.get('[data-testid="extract-menu"]')
    expect(menu.classes()).toContain('dropdown-menu')
    expect(menu.classes()).not.toContain('panel-inset')

    // Clicking inside the menu container should keep it open
    await menu.trigger('click')
    expect(wrapper.find('[data-testid="extract-menu"]').exists()).toBe(true)

    // Clicking outside should close it
    await wrapper.get('h2').trigger('click')
    expect(wrapper.find('[data-testid="extract-menu"]').exists()).toBe(false)

    // Re-open and close via Escape keydown
    await wrapper.get('button[aria-label="Extractor actions"]').trigger('click')
    expect(wrapper.find('[data-testid="extract-menu"]').exists()).toBe(true)
    await wrapper.get('[data-testid="extract-menu"]').trigger('keydown', { key: 'Escape' })
    expect(wrapper.find('[data-testid="extract-menu"]').exists()).toBe(false)

    wrapper.unmount()
  })

  it('opens Organize Dry-Run preview and invokes run_organize on confirm', async () => {
    const wrapper = mountScanner()
    await flushPromises()

    const organizeBtn = wrapper.findAll('button').find(b => b.text() === 'Organize (3)')
    await organizeBtn?.trigger('click')
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('preview_organize')
    expect(document.body.textContent).toContain('Organize Dry-Run Preview')
    expect(document.body.textContent).toContain('New Series')

    const confirmBtn = Array.from(document.body.querySelectorAll('button')).find(b =>
      b.textContent?.includes('Organize (1)') && b.closest('[role="dialog"]')
    )
    confirmBtn?.click()
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('run_organize', {
      options: {
        defaultMode: 'smart',
        seriesModes: {}
      }
    })
    wrapper.unmount()
  })

  it('supports batch selection mode and opens BatchMetadataModal', async () => {
    const wrapper = mountScanner({ entries: sampleEntries })
    await flushPromises()

    const batchToggle = wrapper.findAll('button').find(b => b.text() === 'Batch Select')
    await batchToggle?.trigger('click')
    await flushPromises()

    const selectAllBtn = wrapper.findAll('button').find(b => b.text() === 'Select all visible')
    await selectAllBtn?.trigger('click')
    expect(wrapper.text()).toContain('2 selected')

    const editBtn = wrapper.findAll('button').find(b => b.text() === 'Batch Edit (2)')
    await editBtn?.trigger('click')
    await flushPromises()

    expect(document.body.textContent).toContain('Batch Metadata Editor (2 series)')
    wrapper.unmount()
  })

  it('shows post-optimization gratitude banner with savings when enabled, and omits it when hideSupportLinks is true', async () => {
    const savingsPayload = {
      originalBytes: 100 * 1024 * 1024,
      optimizedBytes: 40 * 1024 * 1024,
      savedBytes: 60 * 1024 * 1024,
      savedPercent: 60.0,
      optimizedSeriesCount: 2,
      totalSeriesCount: 2,
      outputFormat: 'webp'
    }

    const wrapper = mountScanner({ entries: sampleEntries })
    await flushPromises()

    invoke.mockImplementation((command: string) => {
      if (command === 'get_optimization_savings') return Promise.resolve(savingsPayload)
      if (command === 'count_pending_optimizations') return Promise.resolve({ pending: 0, total: 2 })
      if (command === 'count_extractable_archives') return Promise.resolve({ count: 0, zipCount: 0, cbzCount: 0 })
      if (command === 'count_organizer_folders') return Promise.resolve({ count: 0 })
      if (command === 'run_optimize') return Promise.resolve('Optimized 2 series.')
      return Promise.resolve(null)
    })

    const optimizeBtn = wrapper.findAll('button').find(b => b.text().includes('Optimize Images'))
    await optimizeBtn?.trigger('click')
    await flushPromises()

    const confirmBtn = Array.from(document.body.querySelectorAll('button')).find(b =>
      b.textContent?.includes('Optimize') && b.closest('[role="dialog"]')
    )
    confirmBtn?.click()
    await flushPromises()

    const banner = document.body.querySelector('[data-testid="modal-support-banner"]')
    expect(banner).not.toBeNull()
    expect(banner?.textContent).toContain('60.0%')
    expect(banner?.textContent).toContain('Ko-fi')
    expect(banner?.textContent).toContain('itch.io ($0+)')
    expect(banner?.textContent).not.toContain('GitHub Sponsors')

    const okBtn = Array.from(document.body.querySelectorAll('button')).find(b =>
      b.textContent?.trim() === 'OK' && b.closest('[role="dialog"]')
    )
    okBtn?.click()
    await flushPromises()
    wrapper.unmount()

    // Now with hideSupportLinks: true
    useSettings().settings.value = { ...baseSettings, hideSupportLinks: true }
    const hiddenWrapper = mountScanner({ entries: sampleEntries })
    await flushPromises()

    const optimizeBtn2 = hiddenWrapper.findAll('button').find(b => b.text().includes('Optimize Images'))
    await optimizeBtn2?.trigger('click')
    await flushPromises()

    const confirmBtn2 = Array.from(document.body.querySelectorAll('button')).find(b =>
      b.textContent?.includes('Optimize') && b.closest('[role="dialog"]')
    )
    confirmBtn2?.click()
    await flushPromises()

    expect(document.body.querySelector('[data-testid="modal-support-banner"]')).toBeNull()
    hiddenWrapper.unmount()
  })

  it('opens ExportCbzModal from toolbar or pipeline step 4 and invokes run_export_cbz on confirm', async () => {
    const wrapper = mountScanner({ entries: sampleEntries })
    await flushPromises()

    invoke.mockImplementation((command: string) => {
      if (command === 'count_exportable_cbz') {
        return Promise.resolve({
          seriesCount: 2,
          chapterCount: 4,
          existingCbzCount: 0,
          alreadyExportedCount: 0,
          pathOverlap: false
        })
      }
      if (command === 'run_export_cbz') {
        return Promise.resolve('Done! Exported 2 series without optimization.')
      }
      if (command === 'count_extractable_archives') return Promise.resolve({ count: 0, zipCount: 0, cbzCount: 0 })
      if (command === 'count_organizer_folders') return Promise.resolve({ count: 0 })
      if (command === 'count_pending_optimizations') return Promise.resolve({ pending: 1, total: 2 })
      if (command === 'get_optimization_savings') return Promise.resolve(null)
      return Promise.resolve(null)
    })

    await wrapper.get('[data-testid="open-export-cbz-btn"]').trigger('click')
    await flushPromises()

    expect(document.body.textContent).toContain('Export .cbz (No Optimization)')
    expect(invoke).toHaveBeenCalledWith('count_exportable_cbz', {
      sourcePath: baseSettings.libraryPath,
      destinationPath: null
    })

    const confirmBtn = Array.from(document.body.querySelectorAll('button')).find(b =>
      b.textContent?.includes('Export .cbz (4)') && b.closest('[role="dialog"]')
    )
    confirmBtn?.click()
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('run_export_cbz', {
      destinationPath: null,
      overwriteExisting: false,
      sourcePath: null
    })
    expect(document.body.textContent).toContain('Done! Exported 2 series without optimization.')

    const okBtn = Array.from(document.body.querySelectorAll('button')).find(b =>
      b.textContent?.trim() === 'OK' && b.closest('[role="dialog"]')
    )
    okBtn?.click()
    await flushPromises()
    wrapper.unmount()
  })
})
