import { computed, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { ProgressEventPayload } from './useOperationState'

export type IntegrityIssueKind =
  | 'corruptArchive'
  | 'zeroByteImage'
  | 'corruptImage'
  | 'emptyChapter'

export interface IntegrityIssue {
  kind: IntegrityIssueKind
  path: string
  relativePath: string
  detail: string
}

export interface IntegrityReport {
  targetPath: string
  scannedImages: number
  scannedArchives: number
  scannedChapters: number
  corruptArchives: number
  zeroByteImages: number
  corruptImages: number
  emptyChapters: number
  issues: IntegrityIssue[]
  durationMs: number
  cancelled: boolean
  deepCheck: boolean
}

export type IntegrityFilter = 'all' | IntegrityIssueKind

const targetPath = ref('')
const deepCheck = ref(false)
const isChecking = ref(false)
const isCancelling = ref(false)
const progressCurrent = ref(0)
const progressTotal = ref(0)
const progressMessage = ref('')
const checkError = ref<string | null>(null)
const report = ref<IntegrityReport | null>(null)
const activeFilter = ref<IntegrityFilter>('all')

let listenerRegistered = false

async function ensureProgressListener(): Promise<void> {
  if (listenerRegistered) return
  listenerRegistered = true
  try {
    await listen<ProgressEventPayload>('integrity-progress', event => {
      progressCurrent.value = event.payload.current
      progressTotal.value = event.payload.total
      progressMessage.value = event.payload.message
    })
  } catch (err) {
    listenerRegistered = false
    console.error('Error registering integrity-progress listener:', err)
  }
}

const filteredIssues = computed(() => {
  const issues = report.value?.issues ?? []
  if (activeFilter.value === 'all') return issues
  return issues.filter(issue => issue.kind === activeFilter.value)
})

export function useIntegrityCheck() {
  function initDefaultPath(path: string | undefined | null): void {
    if (!targetPath.value && path) {
      targetPath.value = path
    }
  }

  async function startCheck(overridePath?: string, overrideDeepCheck?: boolean): Promise<void> {
    if (isChecking.value) return
    if (overridePath) {
      targetPath.value = overridePath
    }
    if (overrideDeepCheck !== undefined) {
      deepCheck.value = overrideDeepCheck
    }

    await ensureProgressListener()
    isChecking.value = true
    isCancelling.value = false
    checkError.value = null
    progressCurrent.value = 0
    progressTotal.value = 0
    progressMessage.value = ''

    try {
      const result = await invoke<IntegrityReport>('run_integrity_check', {
        targetPath: targetPath.value.trim() ? targetPath.value : null,
        deepCheck: deepCheck.value
      })
      report.value = result
      activeFilter.value = 'all'
    } catch (err) {
      checkError.value = err instanceof Error ? err.message : String(err)
    } finally {
      isChecking.value = false
      isCancelling.value = false
    }
  }

  async function cancelCheck(): Promise<void> {
    if (!isChecking.value || isCancelling.value) return
    isCancelling.value = true
    try {
      await invoke('cancel_audit')
    } catch (err) {
      console.error('Error cancelling integrity check:', err)
      isCancelling.value = false
    }
  }

  function resetState(): void {
    targetPath.value = ''
    deepCheck.value = false
    isChecking.value = false
    isCancelling.value = false
    progressCurrent.value = 0
    progressTotal.value = 0
    progressMessage.value = ''
    checkError.value = null
    report.value = null
    activeFilter.value = 'all'
  }

  return {
    targetPath,
    deepCheck,
    isChecking,
    isCancelling,
    progressCurrent,
    progressTotal,
    progressMessage,
    checkError,
    report,
    activeFilter,
    filteredIssues,
    initDefaultPath,
    startCheck,
    cancelCheck,
    resetState
  }
}
