import { ref } from 'vue'
import type { DoujinshiInfo, ChapterInfo } from '../types/doujinshi'
import { readDir } from '@tauri-apps/plugin-fs'
import { COMIC_INFO_FILE_NAME } from '../utils/comicInfo'
import { mapWithConcurrency } from '../utils/async'
import { useSettings } from './useSettings'

/**
 * Extensions the optimizer is able to convert (kept in sync with the
 * `IMAGE_EXTENSIONS` constant on the Rust side).
 */
export const IMAGE_EXTENSIONS = new Set(['.png', '.jpg', '.jpeg', '.webp', '.bmp', '.gif', '.tif', '.tiff'])

const LAST_DIRECTORY_KEY = 'lastScanDirectory'
const SCAN_CONCURRENCY = 8

// The scan result is module level so switching between the scanner and the
// editor screens keeps the list on screen while it is revalidated.
const rootPath = ref<string>('')
const doujinshiList = ref<DoujinshiInfo[]>([])
const isScanning = ref(false)
/** Silently rebuilds the list that is already on screen. */
const isRefreshing = ref(false)
const scanError = ref<string | null>(null)

function isImageFile(name: string): boolean {
  const extension = name.toLowerCase().split('.').pop()
  return extension ? IMAGE_EXTENSIONS.has('.' + extension) : false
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
 * Reads the whole library. When `keepPreviousList` is set, the list that is on
 * screen stays there until the new one is ready, which is what the background
 * revalidation needs.
 */
async function readDirectory(dirPath: string, keepPreviousList: boolean): Promise<void> {
  scanError.value = null
  rootPath.value = dirPath
  if (!keepPreviousList) doujinshiList.value = []
  localStorage.setItem(LAST_DIRECTORY_KEY, dirPath)

  try {
    const rootEntries = await readDir(dirPath)
    const folderNames = rootEntries
      .filter(entry => entry.isDirectory && entry.name)
      .map(entry => entry.name as string)

    const found = await mapWithConcurrency(folderNames, SCAN_CONCURRENCY, folder =>
      scanDoujinshi(dirPath, folder)
    )

    doujinshiList.value = found
      .filter((doujinshi): doujinshi is DoujinshiInfo => doujinshi !== null)
      .sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' }))

    if (doujinshiList.value.length === 0) {
      scanError.value = 'No doujinshi found in the selected directory.'
    }
  } catch (err) {
    console.error('Error scanning directory:', err)
    scanError.value = 'Error scanning directory. Check permissions.'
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
 * Re-reads a single doujinshi folder, so an edit saved by the editor (a new
 * ComicInfo.xml, for instance) shows up in the list without a full rescan.
 */
async function refreshDoujinshi(doujinshiPath: string): Promise<void> {
  const index = doujinshiList.value.findIndex(item => item.path === doujinshiPath)
  if (index < 0) return

  const separatorIndex = Math.max(doujinshiPath.lastIndexOf('/'), doujinshiPath.lastIndexOf('\\'))
  const basePath = separatorIndex > 0 ? doujinshiPath.slice(0, separatorIndex) : rootPath.value
  const folderName = separatorIndex > 0
    ? doujinshiPath.slice(separatorIndex + 1)
    : doujinshiList.value[index].name

  const refreshed = await scanDoujinshi(basePath, folderName)
  if (!refreshed) return

  const nextList = [...doujinshiList.value]
  nextList[index] = refreshed
  doujinshiList.value = nextList
}

async function scanDoujinshi(basePath: string, folderName: string): Promise<DoujinshiInfo | null> {
  const doujinshiPath = `${basePath}/${folderName}`
  let totalPages = 0
  let coverPath: string | null = null
  const chapters: ChapterInfo[] = []
  let hasExistingXml = false
  let existingXmlPath: string | null = null

  try {
    const entries = await readDir(doujinshiPath)

    for (const entry of entries) {
      if (!entry.name) continue

      const entryPath = `${doujinshiPath}/${entry.name}`

      if (entry.isDirectory) {
        const chapter = await scanChapter(doujinshiPath, entry.name)
        if (chapter) {
          chapters.push(chapter)
          totalPages += chapter.images.length
        }
      } else {
        const lowerName = entry.name.toLowerCase()

        if (lowerName.startsWith('cover') && isImageFile(entry.name)) {
          coverPath = entryPath
        }

        if (lowerName === COMIC_INFO_FILE_NAME.toLowerCase()) {
          hasExistingXml = true
          existingXmlPath = entryPath
        }
      }
    }

    if (chapters.length === 0) {
      console.warn(`No chapters found in: ${folderName}`)
      return null
    }

    chapters.sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' }))

    return {
      name: folderName,
      path: doujinshiPath,
      chapters,
      coverPath,
      totalPages,
      hasExistingXml,
      existingXmlPath
    }
  } catch (err) {
    console.error(`Error scanning doujinshi ${folderName}:`, err)
    return null
  }
}

async function scanChapter(doujinshiPath: string, chapterName: string): Promise<ChapterInfo | null> {
  const chapterPath = `${doujinshiPath}/${chapterName}`

  try {
    const entries = await readDir(chapterPath)
    const images = entries
      .filter(entry => entry.name && entry.isFile && isImageFile(entry.name))
      .map(entry => entry.name as string)

    // Natural order, so "10.jpg" comes after "9.jpg" even when the numbers are
    // not at the very beginning of the file name.
    images.sort(sortImageNames)

    return {
      name: chapterName,
      path: chapterPath,
      images
    }
  } catch (err) {
    console.error(`Error scanning chapter ${chapterName}:`, err)
    return null
  }
}

/**
 * Compares two file names using the first number found in them, falling back to
 * a natural locale comparison.
 */
export function sortImageNames(a: string, b: string): number {
  const numA = extractNumber(a)
  const numB = extractNumber(b)

  if (numA !== null && numB !== null && numA !== numB) return numA - numB

  return a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' })
}

function extractNumber(filename: string): number | null {
  const match = filename.match(/(\d+)/)
  return match ? parseInt(match[1], 10) : null
}

export function useDirectoryScan() {
  return {
    rootPath,
    doujinshiList,
    isScanning,
    isRefreshing,
    scanError,
    scanDirectory,
    refreshDirectory,
    refreshDoujinshi,
    getDefaultDirectory
  }
}