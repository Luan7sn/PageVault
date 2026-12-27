import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { useOperationState, runOperation, takeOperationResult } from './useOperationState'

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn().mockResolvedValue(() => {})
}))

const { runningOperation, progressMessage } = useOperationState()

/** `registerListeners` awaits a few promises before the task is started. */
async function flushMicrotasks(times = 10): Promise<void> {
  for (let index = 0; index < times; index += 1) {
    await Promise.resolve()
  }
}

/** Starts an operation that is only resolved when `release` is called. */
function startPendingOperation() {
  let release: (message: string) => void = () => {}

  const finished = runOperation(
    'organize',
    () => new Promise<string>(resolve => { release = resolve })
  )

  return { finished, release: (message: string) => release(message) }
}

describe('useOperationState', () => {
  let consoleError: ReturnType<typeof vi.spyOn>

  beforeEach(() => {
    consoleError = vi.spyOn(console, 'error').mockImplementation(() => {})
  })

  afterEach(() => {
    consoleError.mockRestore()
    takeOperationResult()
  })

  it('keeps the operation running and consumes its result only once', async () => {
    expect(takeOperationResult()).toBeNull()

    const { finished, release } = startPendingOperation()
    await flushMicrotasks()

    expect(runningOperation.value).toBe('organize')
    expect(progressMessage.value).toBe('Starting...')

    release('Organized 2 doujinshi')
    await finished

    expect(runningOperation.value).toBeNull()
    expect(progressMessage.value).toBe('')
    expect(takeOperationResult()).toEqual({
      operation: 'organize',
      ok: true,
      message: 'Organized 2 doujinshi'
    })
    expect(takeOperationResult()).toBeNull()
  })

  it('stores the error message of a failed operation', async () => {
    await runOperation('optimize', () => Promise.reject(new Error('boom')))

    expect(runningOperation.value).toBeNull()
    expect(takeOperationResult()).toEqual({
      operation: 'optimize',
      ok: false,
      message: 'boom'
    })
  })

  it('ignores an operation that is started while another one is running', async () => {
    const secondTask = vi.fn().mockResolvedValue('never used')

    const { finished, release } = startPendingOperation()
    await flushMicrotasks()

    await runOperation('optimize', secondTask)

    expect(secondTask).not.toHaveBeenCalled()
    expect(runningOperation.value).toBe('organize')

    release('done')
    await finished

    expect(takeOperationResult()).toEqual({ operation: 'organize', ok: true, message: 'done' })
  })

  it('tracks extract operation lifecycle and consumes its result', async () => {
    await runOperation('extract', () => Promise.resolve('Extracted 2/2 archive(s)'))

    expect(runningOperation.value).toBeNull()
    expect(progressMessage.value).toBe('')
    expect(takeOperationResult()).toEqual({
      operation: 'extract',
      ok: true,
      message: 'Extracted 2/2 archive(s)'
    })
    expect(takeOperationResult()).toBeNull()
  })

  it('tracks export operation lifecycle and consumes its result', async () => {
    await runOperation('export', () => Promise.resolve('Exported 2 series without optimization'))

    expect(runningOperation.value).toBeNull()
    expect(progressMessage.value).toBe('')
    expect(takeOperationResult()).toEqual({
      operation: 'export',
      ok: true,
      message: 'Exported 2 series without optimization'
    })
    expect(takeOperationResult()).toBeNull()
  })
})
