import { ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { OutputFormat } from './useSettings'
import type { ProgressEventPayload } from './useOperationState'

export interface SimulationPolicy {
  maxWidth?: number
  grayscale?: boolean
  webpQuality?: number
  webpMethod?: number
  avifQuality?: number
  avifSpeed?: number
  jxlQuality?: number
  jxlEffort?: number
  jxlLosslessJpeg?: boolean
}

export interface SimulationRequest {
  chapterPath: string
  totalLibraryPages: number
  totalLibraryBytes: number
  policy?: SimulationPolicy
}

export interface CodecSimulationResult {
  format: OutputFormat
  available: boolean
  error: string | null
  outputBytes: number
  savedBytes: number
  savedPercent: number
  convertedCount: number
  keptCount: number
  failedCount: number
  durationMs: number
  estimatedLibraryMs: number
  estimatedLibraryBytes: number
}

export interface SimulationResult {
  chapterPath: string
  chapterName: string
  pageCount: number
  originalBytes: number
  totalLibraryPages: number
  totalLibraryBytes: number
  codecs: CodecSimulationResult[]
  cancelled: boolean
}

const isRunning = ref(false)
const isCancelling = ref(false)
const progressCurrent = ref(0)
const progressTotal = ref(0)
const progressMessage = ref('')
const result = ref<SimulationResult | null>(null)
const error = ref<string | null>(null)

let listenerRegistered = false

async function ensureProgressListener(): Promise<void> {
  if (listenerRegistered) return
  listenerRegistered = true
  try {
    await listen<ProgressEventPayload>('simulator-progress', event => {
      progressCurrent.value = event.payload.current
      progressTotal.value = event.payload.total
      progressMessage.value = event.payload.message
    })
  } catch (err) {
    listenerRegistered = false
    console.error('Error registering simulator-progress listener:', err)
  }
}

export function useSimulator() {
  async function runSimulation(request: SimulationRequest): Promise<SimulationResult | null> {
    if (isRunning.value) return null
    await ensureProgressListener()

    isRunning.value = true
    isCancelling.value = false
    error.value = null
    progressCurrent.value = 0
    progressTotal.value = 3
    progressMessage.value = ''

    try {
      const response = await invoke<SimulationResult>('run_savings_simulation', { request })
      result.value = response
      return response
    } catch (err) {
      error.value = err instanceof Error ? err.message : String(err)
      return null
    } finally {
      isRunning.value = false
      isCancelling.value = false
    }
  }

  async function cancelSimulation(): Promise<void> {
    if (!isRunning.value || isCancelling.value) return
    isCancelling.value = true
    try {
      await invoke('cancel_simulation')
    } catch (err) {
      console.error('Error cancelling simulation:', err)
      isCancelling.value = false
    }
  }

  function resetSimulation(): void {
    isRunning.value = false
    isCancelling.value = false
    progressCurrent.value = 0
    progressTotal.value = 0
    progressMessage.value = ''
    result.value = null
    error.value = null
  }

  return {
    isRunning,
    isCancelling,
    progressCurrent,
    progressTotal,
    progressMessage,
    result,
    error,
    runSimulation,
    cancelSimulation,
    resetSimulation
  }
}
