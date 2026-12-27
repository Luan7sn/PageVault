<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useBatchQueue, type QueueJob } from '../composables/useBatchQueue'
import { useSettings } from '../composables/useSettings'
import { useI18n } from '../composables/useI18n'
import { DEVICE_PRESETS } from '../utils/presets'

const emit = defineEmits<{
  (e: 'close'): void
  (e: 'completed'): void
}>()

const { t } = useI18n()
const { settings } = useSettings()
const {
  jobs,
  isQueueRunning,
  stopRequested,
  pendingCount,
  enqueueJob,
  enqueueFullPipeline,
  removeJob,
  moveJob,
  clearCompleted,
  stopQueue,
  runQueue
} = useBatchQueue()

const closeButton = ref<HTMLButtonElement | null>(null)
const selectedProfileId = ref('')
const moveToTrash = ref(false)
let previouslyFocused: HTMLElement | null = null

const profileOptions = computed(() => {
  const device = DEVICE_PRESETS.map(p => ({ id: p.id, label: t(p.labelKey) }))
  const custom = (settings.value?.customPresets ?? []).map(p => ({ id: p.id, label: p.name }))
  return [...device, ...custom]
})

const selectedProfileLabel = computed(() => {
  if (!selectedProfileId.value) return null
  return profileOptions.value.find(p => p.id === selectedProfileId.value)?.label ?? null
})

function jobTitle(job: QueueJob): string {
  switch (job.kind) {
    case 'extract':
      return t('queue.kind.extract')
    case 'organize':
      return t('queue.kind.organize')
    case 'optimize':
      return job.presetLabel
        ? `${t('queue.kind.optimize')} (${job.presetLabel})`
        : t('queue.kind.optimize')
    case 'export':
      return t('queue.kind.export')
    case 'integrity':
      return t('queue.kind.integrity')
  }
}

function statusBadgeClass(status: QueueJob['status']): string {
  if (status === 'done') return 'badge-ok'
  if (status === 'failed') return 'border-red-500/40 bg-red-500/10 text-red-300'
  if (status === 'running') return 'border-sky-500/40 bg-sky-500/10 text-sky-300'
  if (status === 'cancelled') return 'badge-warn'
  return 'border-zinc-700 text-zinc-400'
}

function statusLabel(status: QueueJob['status']): string {
  return t(`queue.status.${status}`)
}

function handleQueuePipeline() {
  enqueueFullPipeline({
    moveToTrash: moveToTrash.value,
    presetId: selectedProfileId.value || null,
    presetLabel: selectedProfileLabel.value
  })
}

async function handleRunQueue() {
  await runQueue(() => {
    emit('completed')
  })
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && !isQueueRunning.value) emit('close')
}

onMounted(() => {
  previouslyFocused = document.activeElement as HTMLElement | null
  closeButton.value?.focus()
  window.addEventListener('keydown', handleKeydown)
})

onUnmounted(() => {
  window.removeEventListener('keydown', handleKeydown)
  if (previouslyFocused?.isConnected) previouslyFocused.focus()
})
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-50 flex items-center justify-center p-4">
      <div
        class="absolute inset-0 bg-black/60 backdrop-blur-sm"
        @click="!isQueueRunning && emit('close')"
      ></div>

      <div
        class="modal-panel max-w-2xl max-h-[90vh] overflow-y-auto fade-in"
        role="dialog"
        aria-modal="true"
        aria-labelledby="queue-modal-title"
      >
        <div class="mb-4 flex items-center justify-between gap-3">
          <div class="flex items-center gap-2">
            <span class="modal-title-bar"></span>
            <div>
              <h3 id="queue-modal-title" class="text-lg font-semibold text-zinc-100">
                {{ t('queue.title') }}
              </h3>
              <p class="text-xs text-zinc-400">{{ t('queue.subtitle') }}</p>
            </div>
          </div>
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            :disabled="isQueueRunning"
            :aria-label="t('queue.close')"
            @click="emit('close')"
          >
            ✕
          </button>
        </div>

        <div class="flex flex-col gap-4">
          <!-- Quick Full Pipeline -->
          <div class="panel-inset flex flex-col gap-3">
            <h4 class="text-xs font-semibold uppercase tracking-wider text-zinc-400">
              {{ t('queue.pipelineTitle') }}
            </h4>

            <div class="flex flex-col sm:flex-row sm:items-center gap-2">
              <label for="queue-profile" class="text-xs text-zinc-400 sm:w-32 shrink-0">
                {{ t('queue.profileLabel') }}
              </label>
              <select
                id="queue-profile"
                v-model="selectedProfileId"
                :disabled="isQueueRunning"
              >
                <option value="" class="custom-option">{{ t('queue.currentSettings') }}</option>
                <option
                  v-for="opt in profileOptions"
                  :key="opt.id"
                  :value="opt.id"
                  class="custom-option"
                >
                  {{ opt.label }}
                </option>
              </select>
            </div>

            <div class="flex flex-wrap items-center justify-between gap-2">
              <label class="flex items-center gap-2 text-xs text-zinc-300">
                <input
                  type="checkbox"
                  v-model="moveToTrash"
                  :disabled="isQueueRunning"
                >
                {{ t('queue.moveToTrash') }}
              </label>

              <button
                type="button"
                class="btn btn-sm btn-secondary"
                :disabled="isQueueRunning"
                data-testid="queue-add-pipeline"
                @click="handleQueuePipeline"
              >
                {{ t('queue.addPipeline') }}
              </button>
            </div>

            <div class="flex flex-wrap items-center gap-1.5 border-t border-zinc-800/60 pt-2">
              <span class="text-xs text-zinc-500 mr-1">{{ t('queue.addSingleLabel') }}</span>
              <button
                type="button"
                class="filter-pill"
                :disabled="isQueueRunning"
                @click="enqueueJob({ kind: 'extract', moveToTrash })"
              >
                {{ t('queue.addExtract') }}
              </button>
              <button
                type="button"
                class="filter-pill"
                :disabled="isQueueRunning"
                @click="enqueueJob({ kind: 'organize' })"
              >
                {{ t('queue.addOrganize') }}
              </button>
              <button
                type="button"
                class="filter-pill"
                :disabled="isQueueRunning"
                @click="enqueueJob({ kind: 'optimize', presetId: selectedProfileId || null, presetLabel: selectedProfileLabel })"
              >
                {{ t('queue.addOptimize') }}
              </button>
              <button
                type="button"
                class="filter-pill"
                :disabled="isQueueRunning"
                @click="enqueueJob({ kind: 'export' })"
              >
                {{ t('queue.addExport') }}
              </button>
              <button
                type="button"
                class="filter-pill"
                :disabled="isQueueRunning"
                @click="enqueueJob({ kind: 'integrity' })"
              >
                {{ t('queue.addIntegrity') }}
              </button>
            </div>
          </div>

          <!-- Job list -->
          <div v-if="jobs.length === 0" class="panel-inset py-6 text-center text-xs text-zinc-400">
            {{ t('queue.empty') }}
          </div>

          <div v-else class="flex flex-col gap-1.5">
            <div
              v-for="(job, idx) in jobs"
              :key="job.id"
              class="flex items-center justify-between gap-3 rounded-control border border-zinc-800/70 bg-zinc-950/40 px-3 py-2"
            >
              <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-2">
                  <span class="font-mono text-xs text-zinc-500">#{{ idx + 1 }}</span>
                  <span class="text-sm font-medium text-zinc-200">{{ jobTitle(job) }}</span>
                  <span class="badge" :class="statusBadgeClass(job.status)">
                    {{ statusLabel(job.status) }}
                  </span>
                </div>
                <p v-if="job.message" class="mt-0.5 text-xs text-zinc-400 break-words">
                  {{ job.message }}
                </p>
              </div>

              <div class="flex items-center gap-1 shrink-0">
                <button
                  v-if="job.status === 'pending'"
                  type="button"
                  class="btn btn-sm btn-ghost px-2"
                  :aria-label="t('queue.moveUp')"
                  :disabled="isQueueRunning || idx === 0"
                  @click="moveJob(job.id, 'up')"
                >
                  ↑
                </button>
                <button
                  v-if="job.status === 'pending'"
                  type="button"
                  class="btn btn-sm btn-ghost px-2"
                  :aria-label="t('queue.moveDown')"
                  :disabled="isQueueRunning || idx === jobs.length - 1"
                  @click="moveJob(job.id, 'down')"
                >
                  ↓
                </button>
                <button
                  v-if="job.status !== 'running'"
                  type="button"
                  class="btn btn-sm btn-ghost px-2 text-zinc-400 hover:text-red-300"
                  :aria-label="t('queue.remove')"
                  :disabled="isQueueRunning"
                  @click="removeJob(job.id)"
                >
                  ✕
                </button>
              </div>
            </div>
          </div>
        </div>

        <div class="mt-5 flex flex-wrap items-center justify-between gap-2">
          <button
            type="button"
            class="btn btn-sm"
            :disabled="isQueueRunning || jobs.every(j => j.status === 'pending' || j.status === 'running')"
            @click="clearCompleted"
          >
            {{ t('queue.clearFinished') }}
          </button>

          <div class="flex items-center gap-2">
            <button
              v-if="isQueueRunning"
              type="button"
              class="btn btn-sm btn-danger"
              :disabled="stopRequested"
              @click="stopQueue"
            >
              {{ stopRequested ? t('queue.stopping') : t('queue.stop') }}
            </button>
            <button
              v-else
              type="button"
              class="btn btn-sm btn-primary"
              :disabled="pendingCount === 0"
              data-testid="queue-run-btn"
              @click="handleRunQueue"
            >
              {{ t('queue.run', { count: pendingCount }) }}
            </button>
            <button
              ref="closeButton"
              type="button"
              class="btn btn-sm"
              :disabled="isQueueRunning"
              @click="emit('close')"
            >
              {{ t('queue.close') }}
            </button>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>
