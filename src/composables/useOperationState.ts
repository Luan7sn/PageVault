import { ref } from 'vue'
import { listen } from '@tauri-apps/api/event'
import { t } from './useI18n'
import { appendSessionLog } from './useExecutionLogs'

export type RunningOperation = 'extract' | 'organize' | 'optimize' | 'export'

export interface ProgressEventPayload {
  current: number
  total: number
  message: string
  done: boolean
}

export interface OperationResult {
  operation: RunningOperation
  ok: boolean
  message: string
}

/**
 * The organize/optimize commands keep running on the Rust side when the user
 * leaves the scanner screen, so their state lives at module level: the buttons
 * stay disabled and the progress bar recovers its position when the screen comes
 * back.
 */
const runningOperation = ref<RunningOperation | null>(null)
const progressCurrent = ref(0)
const progressTotal = ref(0)
const progressMessage = ref('')

let pendingResult: OperationResult | null = null
let listenersRegistered = false

function handleProgress(payload: ProgressEventPayload): void {
  progressCurrent.value = payload.current
  progressTotal.value = payload.total
  progressMessage.value = payload.message
}

/**
 * Registers the progress listeners once per session, because the state they feed
 * is shared between every screen.
 */
async function registerListeners(): Promise<void> {
  if (listenersRegistered) return

  listenersRegistered = true

  try {
    await listen<ProgressEventPayload>('extract-progress', event => handleProgress(event.payload))
    await listen<ProgressEventPayload>('organize-progress', event => handleProgress(event.payload))
    await listen<ProgressEventPayload>('optimize-progress', event => handleProgress(event.payload))
    await listen<ProgressEventPayload>('export-progress', event => handleProgress(event.payload))
  } catch (err) {
    listenersRegistered = false
    console.error('Error registering the progress listeners:', err)
  }
}

function resetProgress(): void {
  progressCurrent.value = 0
  progressTotal.value = 0
  progressMessage.value = ''
}

/**
 * Runs an operation keeping the shared state in sync. The outcome is stored for
 * the next `takeOperationResult` call, so a screen that is not mounted while the
 * task ends still reports it when the user comes back.
 */
export async function runOperation(
  operation: RunningOperation,
  task: () => Promise<string>
): Promise<void> {
  if (runningOperation.value !== null) return

  await registerListeners()

  pendingResult = null
  runningOperation.value = operation
  resetProgress()
  progressMessage.value = t('operation.starting')

  try {
    const message = await task()
    pendingResult = { operation, ok: true, message }
    appendSessionLog('INFO', `operation:${operation}`, message)
  } catch (err) {
    console.error(`Error running the ${operation} operation:`, err)
    const errMsg = err instanceof Error ? err.message : String(err)
    pendingResult = {
      operation,
      ok: false,
      message: errMsg
    }
    appendSessionLog('ERROR', `operation:${operation}`, errMsg)
  } finally {
    runningOperation.value = null
    resetProgress()
  }
}

/** Reads and clears the outcome of the last finished operation. */
export function takeOperationResult(): OperationResult | null {
  const result = pendingResult
  pendingResult = null
  return result
}

export function useOperationState() {
  return {
    runningOperation,
    progressCurrent,
    progressTotal,
    progressMessage,
    runOperation,
    takeOperationResult
  }
}
