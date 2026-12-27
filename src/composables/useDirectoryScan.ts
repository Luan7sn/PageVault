import { ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import type { SeriesInfo } from '../types/series'
import { useSettings } from './useSettings'
import { t } from './useI18n'

export type LibraryFilter = 'all' | 'no-xml' | 'no-cover'

const LAST_DIRECTORY_KEY = 'lastScanDirectory'

// The scan result is module level so switching between the scanner and the
// editor screens keeps the list on screen while it is revalidated.
const rootPath = ref<string>('')
const seriesList = ref<SeriesInfo[]>([])
const isScanning = ref(false)
/** Silently rebuilds the list that is already on screen. */
const isRefreshing = ref(false)
const scanError = ref<string | null>(null)
const searchQuery = ref('')
const activeFilter = ref<LibraryFilter>('all')

function clearFilters(): void {
  searchQuery.value = ''
  activeFilter.value = 'all'
}

async function getDefaultDirectory(): Promise<string> {
  const lastDirectory = localStorage.getItem(LAST_DIRECTORY_KEY)
  if (lastDirectory) return lastDirectory

  try {
    const { libraryPath } = await useSettings().loadSettings()
    return libraryPath
  } catch (err) {
    console.error('Error loading the configured library path:', err)
    return ''
  }
}

/**
 * Reads the whole library via the Rust `scan_library` command. When
 * `keepPreviousList` is set, the list that is on screen stays there until the
 * new one is ready, which is what background revalidation needs.
 */
async function readDirectory(dirPath: string, keepPreviousList: boolean): Promise<void> {
  const switchingDirectory = rootPath.value !== '' && rootPath.value !== dirPath
  if (switchingDirectory) clearFilters()

  scanError.value = null
  rootPath.value = dirPath
  if (!keepPreviousList) seriesList.value = []
  localStorage.setItem(LAST_DIRECTORY_KEY, dirPath)

  try {
    const entries = await invoke<SeriesInfo[]>('scan_library', { path: dirPath })
    seriesList.value = entries

    if (seriesList.value.length === 0) {
      scanError.value = t('scanner.noSeriesError')
    }
  } catch (err) {
    console.error('Error scanning directory:', err)
    scanError.value = t('scanner.scanError')
  }
}

/**
 * Blocking scan, used when the user picks a fresh directory: the loading state is
 * displayed and the previous list is dropped.
 */
async function scanDirectory(dirPath: string): Promise<void> {
  if (!dirPath || isScanning.value || isRefreshing.value) return

  isScanning.value = true

  try {
    await readDirectory(dirPath, false)
  } finally {
    isScanning.value = false
  }
}

/**
 * Background revalidation, used when a screen comes back: the current list keeps
 * being displayed while it is rebuilt, so nothing flashes on screen.
 */
async function refreshDirectory(dirPath: string): Promise<void> {
  if (!dirPath || isScanning.value || isRefreshing.value) return

  isRefreshing.value = true

  try {
    await readDirectory(dirPath, true)
  } finally {
    isRefreshing.value = false
  }
}

/**
 * Re-reads a single series folder, so an edit saved by the editor (a new
 * ComicInfo.xml, for instance) shows up in the list without a full rescan.
 */
async function refreshSeries(seriesPath: string): Promise<void> {
  const index = seriesList.value.findIndex(item => item.path === seriesPath)
  if (index < 0) return

  const refreshed = await invoke<SeriesInfo | null>('scan_series', { path: seriesPath })
  if (!refreshed) return

  const nextList = [...seriesList.value]
  nextList[index] = refreshed
  seriesList.value = nextList
}

export function useDirectoryScan() {
  return {
    rootPath,
    seriesList,
    isScanning,
    isRefreshing,
    scanError,
    searchQuery,
    activeFilter,
    clearFilters,
    scanDirectory,
    refreshDirectory,
    refreshSeries,
    getDefaultDirectory
  }
}
