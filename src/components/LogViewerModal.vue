<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import { useExecutionLogs, type LogFilterLevel } from '../composables/useExecutionLogs'
import { useI18n } from '../composables/useI18n'

const emit = defineEmits<{
  (e: 'close'): void
}>()

const { t } = useI18n()
const {
  payload,
  filteredEntries,
  errorCount,
  warnCount,
  isLoading,
  logError,
  levelFilter,
  searchQuery,
  loadLogs,
  clearLogs,
  openLogsFolder
} = useExecutionLogs()

const closeButton = ref<HTMLButtonElement | null>(null)
const copied = ref(false)
let previouslyFocused: HTMLElement | null = null

const filters: { key: LogFilterLevel; labelKey: 'logs.filter.all' | 'logs.filter.error' | 'logs.filter.warn' | 'logs.filter.info' }[] = [
  { key: 'all', labelKey: 'logs.filter.all' },
  { key: 'error', labelKey: 'logs.filter.error' },
  { key: 'warn', labelKey: 'logs.filter.warn' },
  { key: 'info', labelKey: 'logs.filter.info' }
]

function levelBadgeClass(level: string): string {
  if (level === 'ERROR') return 'border-red-500/40 bg-red-500/10 text-red-300'
  if (level === 'WARN') return 'badge-warn'
  return 'border-zinc-700 bg-zinc-900/70 text-zinc-300'
}

async function handleCopy() {
  const text = filteredEntries.value.map(e => e.raw).join('\n')
  if (!text) return
  try {
    await navigator.clipboard.writeText(text)
    copied.value = true
    setTimeout(() => {
      copied.value = false
    }, 1500)
  } catch {
    // Ignore clipboard errors in restricted contexts
  }
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') emit('close')
}

onMounted(() => {
  previouslyFocused = document.activeElement as HTMLElement | null
  closeButton.value?.focus()
  window.addEventListener('keydown', handleKeydown)
  void loadLogs()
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
        @click="emit('close')"
      ></div>

      <div
        class="modal-panel max-w-3xl max-h-[90vh] flex flex-col fade-in"
        role="dialog"
        aria-modal="true"
        aria-labelledby="logs-modal-title"
      >
        <div class="mb-3 flex items-center justify-between gap-3">
          <div class="flex items-center gap-2">
            <span class="modal-title-bar"></span>
            <div>
              <h3 id="logs-modal-title" class="text-lg font-semibold text-zinc-100">
                {{ t('logs.title') }}
              </h3>
              <p class="text-xs text-zinc-400">{{ t('logs.subtitle') }}</p>
            </div>
          </div>
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            :aria-label="t('logs.close')"
            @click="emit('close')"
          >
            ✕
          </button>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-2 mb-3">
          <div class="flex flex-wrap items-center gap-1.5">
            <button
              v-for="f in filters"
              :key="f.key"
              type="button"
              class="filter-pill"
              :class="{ 'filter-pill-active': levelFilter === f.key }"
              @click="levelFilter = f.key"
            >
              {{ t(f.labelKey) }}
              <template v-if="f.key === 'error'"> ({{ errorCount }})</template>
              <template v-else-if="f.key === 'warn'"> ({{ warnCount }})</template>
            </button>
          </div>

          <div class="flex flex-wrap items-center gap-1.5">
            <button type="button" class="btn btn-sm" :disabled="isLoading" @click="loadLogs()">
              {{ t('logs.refresh') }}
            </button>
            <button type="button" class="btn btn-sm" :disabled="filteredEntries.length === 0" @click="handleCopy">
              {{ copied ? t('logs.copied') : t('logs.copy') }}
            </button>
            <button type="button" class="btn btn-sm" @click="openLogsFolder">
              {{ t('logs.openFolder') }}
            </button>
            <button type="button" class="btn btn-sm btn-danger" data-testid="logs-clear-btn" @click="clearLogs">
              {{ t('logs.clear') }}
            </button>
          </div>
        </div>

        <input
          v-model="searchQuery"
          type="search"
          class="mb-3"
          :placeholder="t('logs.searchPlaceholder')"
          :aria-label="t('logs.searchPlaceholder')"
        >

        <div
          v-if="logError"
          class="mb-3 rounded-control border border-red-500/30 bg-red-500/10 p-2.5 text-xs text-red-300"
        >
          {{ logError }}
        </div>

        <div class="panel-inset flex-1 min-h-48 max-h-96 overflow-y-auto flex flex-col gap-1.5 font-mono text-xs">
          <div v-if="filteredEntries.length === 0" class="py-8 text-center font-sans text-zinc-400">
            {{ t('logs.empty') }}
          </div>

          <div
            v-for="(entry, idx) in filteredEntries"
            :key="`${idx}-${entry.timestamp}`"
            class="rounded border border-zinc-800/60 bg-zinc-900/40 px-2.5 py-1.5"
          >
            <div class="flex flex-wrap items-center gap-2">
              <span class="badge" :class="levelBadgeClass(entry.level)">{{ entry.level }}</span>
              <span v-if="entry.timestamp" class="text-[11px] text-zinc-500">{{ entry.timestamp }}</span>
              <span v-if="entry.target" class="text-[11px] text-accent-soft">{{ entry.target }}</span>
            </div>
            <p class="mt-1 break-words text-zinc-200">{{ entry.message }}</p>
          </div>
        </div>

        <div class="mt-3 flex flex-wrap items-center justify-between gap-2 text-[11px] text-zinc-500">
          <span class="font-mono break-all">
            {{ t('logs.fileLabel') }} {{ payload?.logFilePath || t('logs.noFile') }}
          </span>
          <button
            ref="closeButton"
            type="button"
            class="btn btn-sm btn-primary"
            @click="emit('close')"
          >
            {{ t('logs.close') }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
