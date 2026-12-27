import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useDuplicateFinder, type DuplicatePair } from './useDuplicateFinder'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))

const samplePair: DuplicatePair = {
  id: 'pair-0',
  distance: 2,
  similarity: 96.9,
  exactMatch: false,
  left: {
    path: 'C:/Ref/a.png',
    deletePath: 'C:/Ref/a.png',
    fileName: 'a.png',
    parentLabel: 'Ref',
    width: 1200,
    height: 1800,
    format: 'PNG',
    sizeBytes: 204800,
    isReference: true
  },
  right: {
    path: 'C:/New/a.jpg',
    deletePath: 'C:/New/a.jpg',
    fileName: 'a.jpg',
    parentLabel: 'New',
    width: 800,
    height: 1200,
    format: 'JPEG',
    sizeBytes: 102400,
    isReference: false
  }
}

const internalPair: DuplicatePair = {
  id: 'pair-1',
  distance: 0,
  similarity: 100,
  exactMatch: true,
  left: {
    path: 'C:/Lib/Ch1/01.png',
    deletePath: 'C:/Lib/Ch1/01.png',
    fileName: '01.png',
    parentLabel: 'Ch1',
    width: 1600,
    height: 2400,
    format: 'PNG',
    sizeBytes: 300000,
    isReference: false
  },
  right: {
    path: 'C:/Lib/Ch1/02.jpg',
    deletePath: 'C:/Lib/Ch1/02.jpg',
    fileName: '02.jpg',
    parentLabel: 'Ch1',
    width: 1000,
    height: 1500,
    format: 'JPEG',
    sizeBytes: 120000,
    isReference: false
  }
}

describe('useDuplicateFinder', () => {
  beforeEach(() => {
    invoke.mockReset()
    useDuplicateFinder().resetState()
  })

  it('prevents selecting protected reference side and keeps per-pair selection mutually exclusive', () => {
    const df = useDuplicateFinder()

    df.toggleSideSelection(samplePair, 'left')
    expect(df.selectedPaths.value.size).toBe(0)

    df.toggleSideSelection(samplePair, 'right')
    expect(df.selectedPaths.value.has('C:/New/a.jpg')).toBe(true)

    df.toggleSideSelection(internalPair, 'left')
    expect(df.selectedPaths.value.has('C:/Lib/Ch1/01.png')).toBe(true)

    // Selecting right side in internalPair deselects left side
    df.toggleSideSelection(internalPair, 'right')
    expect(df.selectedPaths.value.has('C:/Lib/Ch1/01.png')).toBe(false)
    expect(df.selectedPaths.value.has('C:/Lib/Ch1/02.jpg')).toBe(true)
  })

  it('smart-selects lower resolution and clears trashed pairs after non-dry-run cleanup', async () => {
    const df = useDuplicateFinder()
    df.mode.value = 'internal'
    df.internalFolderPath.value = 'C:/Lib'
    df.dryRun.value = false

    invoke.mockResolvedValueOnce({
      mode: 'internal',
      algorithm: 'pHash',
      tolerance: 5,
      scannedImages: 2,
      referenceImages: 0,
      unreadableImages: 0,
      pairs: [internalPair],
      durationMs: 12,
      cancelled: false
    })

    await df.startScan()
    expect(df.result.value?.pairs).toHaveLength(1)

    df.smartSelectKeepHighestRes()
    expect(df.selectedStats.value).toEqual({ count: 1, bytes: 120000 })

    invoke.mockResolvedValueOnce({
      dryRun: false,
      requested: 1,
      trashed: 1,
      skippedProtected: 0,
      freedBytes: 120000,
      failures: []
    })

    const trashRes = await df.executeTrash()
    expect(trashRes?.trashed).toBe(1)
    expect(df.result.value?.pairs).toHaveLength(0)
    expect(df.selectedPaths.value.size).toBe(0)
  })
})
