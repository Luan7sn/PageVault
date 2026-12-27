import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useBatchQueue } from './useBatchQueue'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))

const baseSettings = {
  organizerPath: 'C:/PageVault/Inbox',
  libraryPath: 'C:/PageVault/Library',
  optimizedPath: 'C:/PageVault/Optimized',
  outputFormat: 'webp',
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
  language: 'en',
  theme: 'dark',
  metadataTarget: 'mihon',
  enabledModules: [],
  hideSupportLinks: false
}

describe('useBatchQueue', () => {
  beforeEach(() => {
    useBatchQueue().resetQueue()
    invoke.mockReset().mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === 'get_settings') return Promise.resolve({ ...baseSettings })
      if (cmd === 'save_settings') return Promise.resolve(args?.settings ?? baseSettings)
      if (cmd === 'run_extract') return Promise.resolve('Extracted 2 archive(s).')
      if (cmd === 'run_organize') return Promise.resolve('Organized 2 series.')
      if (cmd === 'run_optimize') return Promise.resolve('Optimized 2 series.')
      if (cmd === 'run_export_cbz') return Promise.resolve('Exported 2 series.')
      return Promise.resolve(null)
    })
  })

  it('queues full pipeline, reorders pending jobs, and executes sequentially with preset', async () => {
    const queue = useBatchQueue()
    queue.enqueueFullPipeline({
      moveToTrash: true,
      presetId: 'ereader',
      presetLabel: '1440px — E-Reader'
    })

    expect(queue.jobs.value).toHaveLength(3)
    expect(queue.pendingCount.value).toBe(3)

    const secondId = queue.jobs.value[1].id
    queue.moveJob(secondId, 'up')
    expect(queue.jobs.value[0].kind).toBe('organize')
    queue.moveJob(secondId, 'down')
    expect(queue.jobs.value[0].kind).toBe('extract')

    const after = vi.fn()
    await queue.runQueue(after)

    expect(queue.jobs.value.every(j => j.status === 'done')).toBe(true)
    expect(after).toHaveBeenCalledTimes(1)

    const saveCall = invoke.mock.calls.find(c => c[0] === 'save_settings')
    expect(saveCall?.[1]).toMatchObject({
      settings: expect.objectContaining({
        maxWidth: 1440,
        grayscale: true
      })
    })
  })

  it('halts remaining jobs when stopQueue is requested during execution', async () => {
    const queue = useBatchQueue()
    queue.enqueueFullPipeline({ moveToTrash: false })

    invoke.mockImplementation((cmd: string) => {
      if (cmd === 'run_extract') {
        queue.stopQueue()
        return Promise.resolve('Extracted 1 archive.')
      }
      return Promise.resolve('OK')
    })

    await queue.runQueue()

    expect(queue.jobs.value[0].status).toBe('done')
    expect(queue.jobs.value[1].status).toBe('cancelled')
    expect(queue.jobs.value[2].status).toBe('cancelled')
  })

  it('executes an export job via run_export_cbz', async () => {
    const queue = useBatchQueue()
    queue.enqueueJob({ kind: 'export' })

    await queue.runQueue()

    expect(invoke).toHaveBeenCalledWith('run_export_cbz', {
      destinationPath: null,
      overwriteExisting: false,
      sourcePath: null
    })
    expect(queue.jobs.value[0].status).toBe('done')
    expect(queue.jobs.value[0].message).toBe('Exported 2 series.')
  })
})
