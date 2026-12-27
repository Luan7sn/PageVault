import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useIntegrityCheck } from './useIntegrityCheck'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))

describe('useIntegrityCheck', () => {
  beforeEach(() => {
    invoke.mockReset()
    useIntegrityCheck().resetState()
  })

  it('runs integrity check and filters issues by kind', async () => {
    const ic = useIntegrityCheck()
    invoke.mockResolvedValueOnce({
      targetPath: 'C:/PageVault/Library',
      scannedImages: 10,
      scannedArchives: 2,
      scannedChapters: 3,
      corruptArchives: 1,
      zeroByteImages: 1,
      corruptImages: 0,
      emptyChapters: 0,
      issues: [
        {
          kind: 'corruptArchive',
          path: 'C:/PageVault/Library/A/Ch1.cbz',
          relativePath: 'A/Ch1.cbz',
          detail: 'Invalid ZIP header'
        },
        {
          kind: 'zeroByteImage',
          path: 'C:/PageVault/Library/A/Ch2/01.png',
          relativePath: 'A/Ch2/01.png',
          detail: 'Image file is 0 bytes'
        }
      ],
      durationMs: 25,
      cancelled: false,
      deepCheck: false
    })

    await ic.startCheck('C:/PageVault/Library')

    expect(invoke).toHaveBeenCalledWith('run_integrity_check', {
      targetPath: 'C:/PageVault/Library',
      deepCheck: false
    })
    expect(ic.report.value?.issues).toHaveLength(2)
    expect(ic.filteredIssues.value).toHaveLength(2)

    ic.activeFilter.value = 'corruptArchive'
    expect(ic.filteredIssues.value).toHaveLength(1)
    expect(ic.filteredIssues.value[0].relativePath).toBe('A/Ch1.cbz')
  })

  it('defaults deepCheck to false, sends deepCheck when enabled, and resets on resetState', async () => {
    const ic = useIntegrityCheck()
    expect(ic.deepCheck.value).toBe(false)

    invoke.mockResolvedValueOnce({
      targetPath: 'C:/PageVault/Library',
      scannedImages: 12,
      scannedArchives: 2,
      scannedChapters: 3,
      corruptArchives: 0,
      zeroByteImages: 0,
      corruptImages: 0,
      emptyChapters: 0,
      issues: [],
      durationMs: 80,
      cancelled: false,
      deepCheck: true
    })

    await ic.startCheck('C:/PageVault/Library', true)

    expect(ic.deepCheck.value).toBe(true)
    expect(invoke).toHaveBeenCalledWith('run_integrity_check', {
      targetPath: 'C:/PageVault/Library',
      deepCheck: true
    })
    expect(ic.report.value?.deepCheck).toBe(true)

    ic.resetState()
    expect(ic.deepCheck.value).toBe(false)
  })
})
