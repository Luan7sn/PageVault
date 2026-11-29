import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { DoujinshiInfo } from '../types/doujinshi'
import { useDirectoryScan } from './useDirectoryScan'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invoke(...args)
}))

function sampleEntry(name: string, hasExistingXml = false): DoujinshiInfo {
  const path = `D:/Manga/${name}`
  return {
    name,
    path,
    chapters: [
      {
        name: 'Chapter 1',
        path: `${path}/Chapter 1`,
        pageCount: 12
      }
    ],
    coverPath: `${path}/cover.webp`,
    totalPages: 12,
    hasExistingXml,
    existingXmlPath: hasExistingXml ? `${path}/ComicInfo.xml` : null
  }
}

describe('useDirectoryScan', () => {
  beforeEach(() => {
    invoke.mockReset()
    localStorage.clear()
    const { doujinshiList, rootPath, scanError, clearFilters } = useDirectoryScan()
    doujinshiList.value = []
    rootPath.value = ''
    scanError.value = null
    clearFilters()
  })

  it('invokes scan_library and populates doujinshiList on scanDirectory', async () => {
    const entries = [sampleEntry('Series A'), sampleEntry('Series B', true)]
    invoke.mockResolvedValue(entries)

    const { rootPath, doujinshiList, scanError, isScanning, scanDirectory } = useDirectoryScan()
    await scanDirectory('D:/Manga')

    expect(invoke).toHaveBeenCalledWith('scan_library', { path: 'D:/Manga' })
    expect(rootPath.value).toBe('D:/Manga')
    expect(doujinshiList.value).toEqual(entries)
    expect(scanError.value).toBeNull()
    expect(isScanning.value).toBe(false)
    expect(localStorage.getItem('lastScanDirectory')).toBe('D:/Manga')
  })

  it('sets an empty-state message when scan_library returns no entries', async () => {
    invoke.mockResolvedValue([])

    const { doujinshiList, scanError, scanDirectory } = useDirectoryScan()
    await scanDirectory('D:/Empty')

    expect(doujinshiList.value).toEqual([])
    expect(scanError.value).toBe('No doujinshi found in the selected directory.')
  })

  it('sets an error message when scan_library rejects', async () => {
    invoke.mockRejectedValue(new Error('Permission denied'))

    const { scanError, isScanning, scanDirectory } = useDirectoryScan()
    await scanDirectory('D:/Restricted')

    expect(scanError.value).toBe('Error scanning directory. Check permissions.')
    expect(isScanning.value).toBe(false)
  })

  it('keeps the previous list visible during refreshDirectory and updates it on completion', async () => {
    const initial = [sampleEntry('Series A')]
    const updated = [sampleEntry('Series A', true), sampleEntry('Series B')]
    let resolveScan: (value: DoujinshiInfo[]) => void = () => {}

    invoke.mockImplementationOnce(() => Promise.resolve(initial))
    const { doujinshiList, isRefreshing, scanDirectory, refreshDirectory } = useDirectoryScan()
    await scanDirectory('D:/Manga')

    invoke.mockImplementationOnce(
      () => new Promise<DoujinshiInfo[]>(resolve => { resolveScan = resolve })
    )

    const refreshPromise = refreshDirectory('D:/Manga')
    expect(isRefreshing.value).toBe(true)
    expect(doujinshiList.value).toEqual(initial)

    resolveScan(updated)
    await refreshPromise

    expect(isRefreshing.value).toBe(false)
    expect(doujinshiList.value).toEqual(updated)
  })

  it('invokes scan_doujinshi on refreshDoujinshi and updates only the matching entry', async () => {
    const first = sampleEntry('Series A')
    const second = sampleEntry('Series B')
    const updatedFirst = sampleEntry('Series A', true)

    invoke.mockResolvedValueOnce([first, second])
    const { doujinshiList, scanDirectory, refreshDoujinshi } = useDirectoryScan()
    await scanDirectory('D:/Manga')

    invoke.mockResolvedValueOnce(updatedFirst)
    await refreshDoujinshi(first.path)

    expect(invoke).toHaveBeenLastCalledWith('scan_doujinshi', { path: first.path })
    expect(doujinshiList.value).toEqual([updatedFirst, second])
  })

  it('preserves filters on refresh/rescan of the same directory and resets when switching directories', async () => {
    const entries = [sampleEntry('Series A')]
    invoke.mockResolvedValue(entries)

    const { searchQuery, activeFilter, scanDirectory, refreshDirectory } = useDirectoryScan()
    await scanDirectory('D:/Manga')

    searchQuery.value = 'Series'
    activeFilter.value = 'no-xml'

    await refreshDirectory('D:/Manga')
    expect(searchQuery.value).toBe('Series')
    expect(activeFilter.value).toBe('no-xml')

    await scanDirectory('D:/Manga')
    expect(searchQuery.value).toBe('Series')
    expect(activeFilter.value).toBe('no-xml')

    await scanDirectory('D:/OtherManga')
    expect(searchQuery.value).toBe('')
    expect(activeFilter.value).toBe('all')
  })
})
