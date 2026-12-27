import { computed, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { runOperation } from './useOperationState'
import { useSettings, type AppSettings } from './useSettings'
import { useIntegrityCheck } from './useIntegrityCheck'
import { applyCustomPreset, applyDevicePreset, DEVICE_PRESETS } from '../utils/presets'

export type QueueJobKind = 'extract' | 'organize' | 'optimize' | 'export' | 'integrity'
export type QueueJobStatus = 'pending' | 'running' | 'done' | 'failed' | 'cancelled'

export interface QueueJob {
  id: string
  kind: QueueJobKind
  status: QueueJobStatus
  moveToTrash?: boolean
  presetId?: string | null
  presetLabel?: string | null
  targetPath?: string | null
  message?: string
}

export interface NewQueueJobInput {
  kind: QueueJobKind
  moveToTrash?: boolean
  presetId?: string | null
  presetLabel?: string | null
  targetPath?: string | null
}

const jobs = ref<QueueJob[]>([])
const isQueueRunning = ref(false)
const stopRequested = ref(false)

let nextJobSeq = 1

function makeJobId(): string {
  nextJobSeq += 1
  return `job-${Date.now().toString(36)}-${nextJobSeq}`
}

const pendingCount = computed(() => jobs.value.filter(j => j.status === 'pending').length)
const activeOrPendingCount = computed(
  () => jobs.value.filter(j => j.status === 'pending' || j.status === 'running').length
)

function applyPresetById(settings: AppSettings, presetId: string): AppSettings {
  const device = DEVICE_PRESETS.find(p => p.id === presetId)
  if (device) return applyDevicePreset(settings, device)

  const custom = settings.customPresets.find(p => p.id === presetId)
  if (custom) return applyCustomPreset(settings, custom)

  return settings
}

export function useBatchQueue() {
  function enqueueJob(input: NewQueueJobInput): QueueJob {
    const job: QueueJob = {
      id: makeJobId(),
      kind: input.kind,
      status: 'pending',
      moveToTrash: input.moveToTrash,
      presetId: input.presetId ?? null,
      presetLabel: input.presetLabel ?? null,
      targetPath: input.targetPath ?? null
    }
    jobs.value = [...jobs.value, job]
    return job
  }

  function enqueueFullPipeline(options: {
    moveToTrash: boolean
    presetId?: string | null
    presetLabel?: string | null
  }): void {
    enqueueJob({ kind: 'extract', moveToTrash: options.moveToTrash })
    enqueueJob({ kind: 'organize' })
    enqueueJob({
      kind: 'optimize',
      presetId: options.presetId ?? null,
      presetLabel: options.presetLabel ?? null
    })
  }

  function removeJob(id: string): void {
    const target = jobs.value.find(j => j.id === id)
    if (!target || target.status === 'running') return
    jobs.value = jobs.value.filter(j => j.id !== id)
  }

  function moveJob(id: string, direction: 'up' | 'down'): void {
    const index = jobs.value.findIndex(j => j.id === id)
    if (index < 0 || jobs.value[index].status !== 'pending') return

    const swapIndex = direction === 'up' ? index - 1 : index + 1
    if (swapIndex < 0 || swapIndex >= jobs.value.length) return
    if (jobs.value[swapIndex].status !== 'pending') return

    const next = [...jobs.value]
    const [item] = next.splice(index, 1)
    next.splice(swapIndex, 0, item)
    jobs.value = next
  }

  function clearCompleted(): void {
    jobs.value = jobs.value.filter(j => j.status === 'pending' || j.status === 'running')
  }

  function stopQueue(): void {
    if (isQueueRunning.value) {
      stopRequested.value = true
    }
  }

  async function runQueue(onAfterQueue?: () => Promise<void> | void): Promise<void> {
    if (isQueueRunning.value) return
    if (!jobs.value.some(j => j.status === 'pending')) return

    isQueueRunning.value = true
    stopRequested.value = false

    const { loadSettings, saveSettings } = useSettings()
    const { startCheck, checkError, report: integrityReport } = useIntegrityCheck()

    try {
      while (!stopRequested.value) {
        const nextJob = jobs.value.find(j => j.status === 'pending')
        if (!nextJob) break

        nextJob.status = 'running'
        nextJob.message = undefined

        try {
          if (nextJob.kind === 'extract') {
            let resultMsg = ''
            await runOperation('extract', async () => {
              resultMsg = await invoke<string>('run_extract', {
                targetPath: nextJob.targetPath ?? null,
                moveToTrash: Boolean(nextJob.moveToTrash)
              })
              return resultMsg
            })
            nextJob.status = 'done'
            nextJob.message = resultMsg
          } else if (nextJob.kind === 'organize') {
            let resultMsg = ''
            await runOperation('organize', async () => {
              resultMsg = await invoke<string>('run_organize')
              return resultMsg
            })
            nextJob.status = 'done'
            nextJob.message = resultMsg
          } else if (nextJob.kind === 'optimize') {
            if (nextJob.presetId) {
              const current = await loadSettings()
              const patched = applyPresetById(current, nextJob.presetId)
              await saveSettings(patched)
            }
            let resultMsg = ''
            await runOperation('optimize', async () => {
              resultMsg = await invoke<string>('run_optimize')
              return resultMsg
            })
            nextJob.status = 'done'
            nextJob.message = resultMsg
          } else if (nextJob.kind === 'export') {
            let resultMsg = ''
            await runOperation('export', async () => {
              resultMsg = await invoke<string>('run_export_cbz', {
                destinationPath: nextJob.targetPath ?? null,
                overwriteExisting: false,
                sourcePath: null
              })
              return resultMsg
            })
            nextJob.status = 'done'
            nextJob.message = resultMsg
          } else if (nextJob.kind === 'integrity') {
            await startCheck(nextJob.targetPath ?? undefined)
            if (checkError.value) {
              throw new Error(checkError.value)
            }
            const issueCount = integrityReport.value?.issues.length ?? 0
            nextJob.status = 'done'
            nextJob.message = `${issueCount} issue(s)`
          }
        } catch (err) {
          nextJob.status = 'failed'
          nextJob.message = err instanceof Error ? err.message : String(err)
          break
        }
      }

      if (stopRequested.value) {
        for (const job of jobs.value) {
          if (job.status === 'pending') {
            job.status = 'cancelled'
          }
        }
      }
    } finally {
      isQueueRunning.value = false
      stopRequested.value = false
      if (onAfterQueue) {
        await onAfterQueue()
      }
    }
  }

  function resetQueue(): void {
    jobs.value = []
    isQueueRunning.value = false
    stopRequested.value = false
  }

  return {
    jobs,
    isQueueRunning,
    stopRequested,
    pendingCount,
    activeOrPendingCount,
    enqueueJob,
    enqueueFullPipeline,
    removeJob,
    moveJob,
    clearCompleted,
    stopQueue,
    runQueue,
    resetQueue
  }
}
