import { computed, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { AppSettings } from './useSettings'
import type { ProgressEventPayload } from './useOperationState'

export type DuplicateMode = 'compareFolders' | 'internal'
export type InternalScope = 'chapterPages' | 'seriesTitles' | 'allPages'
export type HashAlgorithm = 'pHash' | 'dHash'

export interface ImageEntryInfo {
  path: string
  deletePath: string
  fileName: string
  parentLabel: string
  width: number
  height: number
  format: string
  sizeBytes: number
  isReference: boolean
}

export interface DuplicatePair {
  id: string
  left: ImageEntryInfo
  right: ImageEntryInfo
  distance: number
  similarity: number
  exactMatch: boolean
}

export interface DuplicateScanResult {
  mode: DuplicateMode
  algorithm: HashAlgorithm
  tolerance: number
  scannedImages: number
  referenceImages: number
  unreadableImages: number
  pairs: DuplicatePair[]
  durationMs: number
  cancelled: boolean
}

export interface DuplicateTrashResult {
  dryRun: boolean
  requested: number
  trashed: number
  skippedProtected: number
  freedBytes: number
  failures: string[]
}

const mode = ref<DuplicateMode>('compareFolders')
const internalScope = ref<InternalScope>('chapterPages')
const algorithm = ref<HashAlgorithm>('pHash')
const tolerance = ref(5)
const newFolderPath = ref('')
const referenceFolderPath = ref('')
const internalFolderPath = ref('')
const dryRun = ref(true)

const isScanning = ref(false)
const isTrashing = ref(false)
const isCancelling = ref(false)
const progressCurrent = ref(0)
const progressTotal = ref(0)
const progressMessage = ref('')
const scanError = ref<string | null>(null)
const result = ref<DuplicateScanResult | null>(null)

const selectedPaths = ref<Set<string>>(new Set())
const thumbnailCache = ref<Record<string, string>>({})
const inFlightThumbnails = new Set<string>()
let listenerRegistered = false

async function ensureProgressListener(): Promise<void> {
  if (listenerRegistered) return
  listenerRegistered = true
  try {
    await listen<ProgressEventPayload>('duplicate-progress', event => {
      progressCurrent.value = event.payload.current
      progressTotal.value = event.payload.total
      progressMessage.value = event.payload.message
    })
  } catch (err) {
    listenerRegistered = false
    console.error('Error registering duplicate-progress listener:', err)
  }
}

export { formatBytes } from '../utils/format'

const sizeByDeletePath = computed(() => {
  const map = new Map<string, number>()
  for (const pair of result.value?.pairs ?? []) {
    if (!map.has(pair.left.deletePath)) map.set(pair.left.deletePath, pair.left.sizeBytes)
    if (!map.has(pair.right.deletePath)) map.set(pair.right.deletePath, pair.right.sizeBytes)
  }
  return map
})

const selectedStats = computed(() => {
  let bytes = 0
  for (const path of selectedPaths.value) {
    bytes += sizeByDeletePath.value.get(path) ?? 0
  }
  return {
    count: selectedPaths.value.size,
    bytes
  }
})

export function useDuplicateFinder() {
  function initDefaultPaths(settings: AppSettings | null): void {
    if (!settings) return
    if (!newFolderPath.value && settings.organizerPath) {
      newFolderPath.value = settings.organizerPath
    }
    if (!referenceFolderPath.value && settings.libraryPath) {
      referenceFolderPath.value = settings.libraryPath
    }
    if (!internalFolderPath.value && settings.libraryPath) {
      internalFolderPath.value = settings.libraryPath
    }
  }

  async function startScan(): Promise<void> {
    if (isScanning.value || isTrashing.value) return
    await ensureProgressListener()

    isScanning.value = true
    isCancelling.value = false
    scanError.value = null
    progressCurrent.value = 0
    progressTotal.value = 0
    progressMessage.value = ''

    try {
      const scanResult = await invoke<DuplicateScanResult>('run_duplicate_scan', {
        request: {
          mode: mode.value,
          internalScope: mode.value === 'internal' ? internalScope.value : null,
          algorithm: algorithm.value,
          tolerance: tolerance.value,
          newFolderPath: mode.value === 'compareFolders' ? newFolderPath.value : null,
          referenceFolderPath: mode.value === 'compareFolders' ? referenceFolderPath.value : null,
          internalFolderPath: mode.value === 'internal' ? internalFolderPath.value : null
        }
      })
      result.value = scanResult
      selectedPaths.value = new Set()
    } catch (err) {
      scanError.value = err instanceof Error ? err.message : String(err)
    } finally {
      isScanning.value = false
      isCancelling.value = false
    }
  }

  async function cancelScan(): Promise<void> {
    if (!isScanning.value || isCancelling.value) return
    isCancelling.value = true
    try {
      await invoke('cancel_audit')
    } catch (err) {
      console.error('Error cancelling duplicate scan:', err)
      isCancelling.value = false
    }
  }

  async function loadThumbnail(path: string): Promise<void> {
    if (!path || thumbnailCache.value[path] || inFlightThumbnails.has(path)) return
    inFlightThumbnails.add(path)
    try {
      const dataUrl = await invoke<string>('get_image_thumbnail', { path, maxDim: 320 })
      thumbnailCache.value = { ...thumbnailCache.value, [path]: dataUrl }
    } catch {
      // Leave uncached on error; UI falls back to placeholder
    } finally {
      inFlightThumbnails.delete(path)
    }
  }

  function toggleSideSelection(pair: DuplicatePair, side: 'left' | 'right'): void {
    const target = side === 'left' ? pair.left : pair.right
    const other = side === 'left' ? pair.right : pair.left
    if (target.isReference) return

    const next = new Set(selectedPaths.value)
    if (next.has(target.deletePath)) {
      next.delete(target.deletePath)
    } else {
      if (!other.isReference && other.deletePath !== target.deletePath) {
        next.delete(other.deletePath)
      }
      next.add(target.deletePath)
    }
    selectedPaths.value = next
  }

  function smartSelectKeepReference(): void {
    const next = new Set<string>()
    for (const pair of result.value?.pairs ?? []) {
      if (!pair.right.isReference) {
        next.add(pair.right.deletePath)
      } else if (!pair.left.isReference) {
        next.add(pair.left.deletePath)
      }
    }
    selectedPaths.value = next
  }

  function smartSelectKeepHighestRes(): void {
    const next = new Set<string>()
    for (const pair of result.value?.pairs ?? []) {
      if (pair.left.isReference && !pair.right.isReference) {
        next.add(pair.right.deletePath)
        continue
      }
      const leftPixels = pair.left.width * pair.left.height
      const rightPixels = pair.right.width * pair.right.height
      if (rightPixels > leftPixels) {
        if (!pair.left.isReference) next.add(pair.left.deletePath)
      } else if (leftPixels > rightPixels) {
        if (!pair.right.isReference) next.add(pair.right.deletePath)
      } else if (pair.right.sizeBytes > pair.left.sizeBytes) {
        if (!pair.left.isReference) next.add(pair.left.deletePath)
      } else if (!pair.right.isReference) {
        next.add(pair.right.deletePath)
      }
    }
    selectedPaths.value = next
  }

  function smartSelectKeepLargestFile(): void {
    const next = new Set<string>()
    for (const pair of result.value?.pairs ?? []) {
      if (pair.left.isReference && !pair.right.isReference) {
        next.add(pair.right.deletePath)
        continue
      }
      if (pair.right.sizeBytes > pair.left.sizeBytes) {
        if (!pair.left.isReference) next.add(pair.left.deletePath)
      } else if (!pair.right.isReference) {
        next.add(pair.right.deletePath)
      }
    }
    selectedPaths.value = next
  }

  function clearSelection(): void {
    selectedPaths.value = new Set()
  }

  async function executeTrash(): Promise<DuplicateTrashResult | null> {
    if (isTrashing.value || selectedPaths.value.size === 0) return null
    isTrashing.value = true
    try {
      const paths = Array.from(selectedPaths.value)
      const protectedRoot =
        mode.value === 'compareFolders' && referenceFolderPath.value.trim()
          ? referenceFolderPath.value
          : null

      const trashResult = await invoke<DuplicateTrashResult>('trash_duplicate_files', {
        paths,
        dryRun: dryRun.value,
        protectedRoot
      })

      if (!dryRun.value && trashResult.trashed > 0 && result.value) {
        const trashedSet = new Set(paths)
        result.value = {
          ...result.value,
          pairs: result.value.pairs.filter(
            p => !trashedSet.has(p.left.deletePath) && !trashedSet.has(p.right.deletePath)
          )
        }
        selectedPaths.value = new Set()
      }

      return trashResult
    } finally {
      isTrashing.value = false
    }
  }

  function resetState(): void {
    mode.value = 'compareFolders'
    internalScope.value = 'chapterPages'
    algorithm.value = 'pHash'
    tolerance.value = 5
    newFolderPath.value = ''
    referenceFolderPath.value = ''
    internalFolderPath.value = ''
    dryRun.value = true
    isScanning.value = false
    isTrashing.value = false
    isCancelling.value = false
    progressCurrent.value = 0
    progressTotal.value = 0
    progressMessage.value = ''
    scanError.value = null
    result.value = null
    selectedPaths.value = new Set()
    thumbnailCache.value = {}
  }

  return {
    mode,
    internalScope,
    algorithm,
    tolerance,
    newFolderPath,
    referenceFolderPath,
    internalFolderPath,
    dryRun,
    isScanning,
    isTrashing,
    isCancelling,
    progressCurrent,
    progressTotal,
    progressMessage,
    scanError,
    result,
    selectedPaths,
    selectedStats,
    thumbnailCache,
    initDefaultPaths,
    startScan,
    cancelScan,
    loadThumbnail,
    toggleSideSelection,
    smartSelectKeepReference,
    smartSelectKeepHighestRes,
    smartSelectKeepLargestFile,
    clearSelection,
    executeTrash,
    resetState
  }
}
