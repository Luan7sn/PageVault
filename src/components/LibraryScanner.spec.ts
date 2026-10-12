import { describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import type { DoujinshiInfo } from '../types/doujinshi'
import LibraryScanner from './LibraryScanner.vue'

const invoke = vi.fn()
const readDir = vi.fn()
const open = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }))
vi.mock('@tauri-apps/plugin-fs', () => ({ readDir: (...args: unknown[]) => readDir(...args) }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: (...args: unknown[]) => open(...args) }))
vi.mock('@tauri-apps/plugin-http', () => ({ fetch: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))

const libraryPath = 'C:/Mihon Room/Biblioteca'

const settings = {
  organizerPath: 'C:/Mihon Room/Organizer',
  libraryPath,
  optimizedPath: 'C:/Mihon Room/Biblioteca_Otimizada',
  maxWidth: 1600,
  webpQuality: 75,
  webpMethod: 6,
  compactCbz: true
}

function entry(name: string, isDirectory: boolean) {
  return { name, isDirectory, isFile: !isDirectory, isSymlink: false }
}

/** The three folders the scanner walks: the library, one doujinshi and a chapter. */
function tree(path: string) {
  switch (path) {
    case libraryPath:
      return [entry('Arora Girls Surprise', true)]
    case `${libraryPath}/Arora Girls Surprise`:
      return [entry('Chapter 1', true), entry('cover.webp', false), entry('ComicInfo.xml', false)]
    case `${libraryPath}/Arora Girls Surprise/Chapter 1`:
      return [entry('001.webp', false), entry('002.webp', false)]
    default:
      return []
  }
}

function mountScanner() {
  invoke.mockImplementation((command: string) => {
    if (command === 'get_settings') return Promise.resolve(settings)
    if (command === 'count_organizer_folders') return Promise.resolve({ count: 3 })
    if (command === 'count_pending_optimizations') return Promise.resolve({ pending: 1, total: 4 })
    return Promise.reject(new Error(`unexpected command: ${command}`))
  })

  readDir.mockImplementation((path: string) => Promise.resolve(tree(path)))
  open.mockResolvedValue(null)

  return mount(LibraryScanner)
}

describe('LibraryScanner', () => {
  it('lists the library with its badges and counters, and emits the entry the user picks', async () => {
    const wrapper = mountScanner()
    await flushPromises()

    expect(readDir).toHaveBeenCalledWith(libraryPath)
    expect(wrapper.text()).toContain('1 doujinshi found')
    expect(wrapper.text()).toContain('Arora Girls Surprise')
    expect(wrapper.text()).toContain('1 chapter(s)')
    expect(wrapper.text()).toContain('2 page(s)')
    expect(wrapper.text()).toContain('✓ XML')
    expect(wrapper.text()).toContain('✓ Cover')

    // The counters come from the two backend commands.
    expect(wrapper.text()).toContain('Organize (3)')
    expect(wrapper.text()).toContain('Optimize Images (3/4)')

    const edit = wrapper.findAll('button').find(button => button.text() === 'Edit')
    await edit?.trigger('click')

    const selected = wrapper.emitted('select')?.[0][0] as DoujinshiInfo
    expect(selected.name).toBe('Arora Girls Surprise')
    expect(selected.path).toBe(`${libraryPath}/Arora Girls Surprise`)
    expect(selected.totalPages).toBe(2)
    expect(selected.hasExistingXml).toBe(true)
    expect(selected.coverPath).toBe(`${libraryPath}/Arora Girls Surprise/cover.webp`)
    expect(selected.chapters).toHaveLength(1)
  })

  it('shows the stored folders and the optimizer policy, and lets them be changed', async () => {
    const wrapper = mountScanner()
    await flushPromises()

    const paths = wrapper.findAll<HTMLInputElement>('input[readonly]').map(input => input.element.value)
    expect(paths).toEqual([settings.organizerPath, settings.libraryPath, settings.optimizedPath])

    const policy = wrapper.findAll<HTMLInputElement>('input[type="number"]').map(input => input.element.value)
    expect(policy).toEqual(['1600', '75', '6'])

    const change = wrapper.findAll('button').find(button => button.text() === 'Change')
    await change?.trigger('click')

    expect(open).toHaveBeenCalledWith({
      multiple: false,
      directory: true,
      defaultPath: settings.organizerPath
    })
  })
})
