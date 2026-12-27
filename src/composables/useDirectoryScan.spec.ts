import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { SeriesInfo } from '../types/series'
import { useDirectoryScan } from './useDirectoryScan'
import { useI18n } from './useI18n'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invoke(...args)
}))

function sampleEntry(name: string, hasExistingXml = false): SeriesInfo {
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
    useI18n().setLocale('en')
    const { seriesList, rootPath, scanError, clearFilters } = useDirectoryScan()
    seriesList.value = []
    rootPath.value = ''
    scanError.value = null
    clearFilters()
  })

  it('invokes scan_library and populates seriesList on scanDirectory', async () => {
    const entries = [sampleEntry('Series A'), sampleEntry('Series B', true)]
    invoke.mockResolvedValue(entries)

    const { rootPath, seriesList, scanError, isScanning, scanDirectory } = useDirectoryScan()
    await scanDirectory('D:/Manga')

    expect(invoke).toHaveBeenCalledWith('scan_library', { path: 'D:/Manga' })
    expect(rootPath.value).toBe('D:/Manga')
    expect(seriesList.value).toEqual(entries)
    expect(scanError.value).toBeNull()
    expect(isScanning.value).toBe(false)
    expect(localStorage.getItem('lastScanDirectory')).toBe('D:/Manga')
  })

  it('sets an empty-state message when scan_library returns no entries', async () => {
    invoke.mockResolvedValue([])

    const { seriesList, scanError, scanDirectory } = useDirectoryScan()
    await scanDirectory('D:/Empty')

    expect(seriesList.value).toEqual([])
    expect(scanError.value).toBe('No series found in the selected directory.')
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
    let resolveScan: (value: SeriesInfo[]) => void = () => {}

    invoke.mockImplementationOnce(() => Promise.resolve(initial))
    const { seriesList, isRefreshing, scanDirectory, refreshDirectory } = useDirectoryScan()
    await scanDirectory('D:/Manga')

    invoke.mockImplementationOnce(
      () => new Promise<SeriesInfo[]>(resolve => { resolveScan = resolve })
    )

    const refreshPromise = refreshDirectory('D:/Manga')
    expect(isRefreshing.value).toBe(true)
    expect(seriesList.value).toEqual(initial)

    resolveScan(updated)
    await refreshPromise

    expect(isRefreshing.value).toBe(false)
    expect(seriesList.value).toEqual(updated)
  })

  it('invokes scan_series on refreshSeries and updates only the matching entry', async () => {
    const first = sampleEntry('Series A')
    const second = sampleEntry('Series B')
    const updatedFirst = sampleEntry('Series A', true)

    invoke.mockResolvedValueOnce([first, second])
    const { seriesList, scanDirectory, refreshSeries } = useDirectoryScan()
    await scanDirectory('D:/Manga')

    invoke.mockResolvedValueOnce(updatedFirst)
    await refreshSeries(first.path)

    expect(invoke).toHaveBeenLastCalledWith('scan_series', { path: first.path })
    expect(seriesList.value).toEqual([updatedFirst, second])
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
