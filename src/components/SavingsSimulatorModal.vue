<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import type { SeriesInfo } from '../types/series'
import type { AppSettings, OutputFormat } from '../composables/useSettings'
import { useSimulator, type CodecSimulationResult } from '../composables/useSimulator'
import { useI18n } from '../composables/useI18n'
import { formatBytes, formatDurationMs } from '../utils/format'

const props = defineProps<{
  seriesList: SeriesInfo[]
  settings: AppSettings | null
  policySummary: string
}>()

const emit = defineEmits<{
  (e: 'close'): void
  (e: 'select-codec', format: OutputFormat): void
}>()

const { t } = useI18n()
const {
  isRunning,
  isCancelling,
  progressCurrent,
  progressTotal,
  progressMessage,
  result,
  error,
  runSimulation,
  cancelSimulation
} = useSimulator()

const closeButton = ref<HTMLButtonElement | null>(null)
const selectedSeriesPath = ref('')
const selectedChapterPath = ref('')
const customChapterPath = ref('')
let previouslyFocused: HTMLElement | null = null

const selectedSeries = computed(
  () => props.seriesList.find(s => s.path === selectedSeriesPath.value) ?? null
)

const chapters = computed(() => selectedSeries.value?.chapters ?? [])

const activeChapterPath = computed(() => customChapterPath.value || selectedChapterPath.value)

const totalLibraryPages = computed(() =>
  props.seriesList.reduce((acc, s) => acc + s.totalPages, 0)
)
const totalLibraryBytes = computed(() =>
  props.seriesList.reduce((acc, s) => acc + (s.totalBytes ?? 0), 0)
)

const bestFormat = computed<OutputFormat | null>(() => {
  const codecs = result.value?.codecs.filter(c => c.available && c.outputBytes > 0) ?? []
  if (codecs.length === 0) return null
  return codecs.reduce((best, cur) => (cur.outputBytes < best.outputBytes ? cur : best)).format
})

function initSelection() {
  if (props.seriesList.length === 0) return
  const firstWithChapter = props.seriesList.find(s => s.chapters.length > 0) ?? props.seriesList[0]
  selectedSeriesPath.value = firstWithChapter.path
  const ch = firstWithChapter.chapters.find(c => c.pageCount > 0) ?? firstWithChapter.chapters[0]
  selectedChapterPath.value = ch?.path ?? ''
}

watch(selectedSeriesPath, next => {
  const found = props.seriesList.find(s => s.path === next)
  const ch = found?.chapters.find(c => c.pageCount > 0) ?? found?.chapters[0]
  selectedChapterPath.value = ch?.path ?? ''
  customChapterPath.value = ''
})

function codecLabel(format: OutputFormat): string {
  if (format === 'avif') return 'AVIF'
  if (format === 'jxl') return 'JPEG XL'
  return 'WebP'
}

function widthRatio(codec: CodecSimulationResult): number {
  const orig = result.value?.originalBytes ?? 0
  if (orig <= 0 || !codec.available) return 0
  return Math.min(100, Math.max(4, Math.round((codec.outputBytes / orig) * 100)))
}

async function handleBrowseChapter() {
  const selected = await open({
    multiple: false,
    directory: true,
    defaultPath: props.settings?.libraryPath
  })
  if (!selected || typeof selected !== 'string') return
  customChapterPath.value = selected
}

async function handleRunBenchmark() {
  if (!activeChapterPath.value || isRunning.value) return
  const s = props.settings
  await runSimulation({
    chapterPath: activeChapterPath.value,
    totalLibraryPages: totalLibraryPages.value,
    totalLibraryBytes: totalLibraryBytes.value,
    policy: s
      ? {
          maxWidth: s.maxWidth,
          grayscale: s.grayscale,
          webpQuality: s.webpQuality,
          webpMethod: s.webpMethod,
          avifQuality: s.avifQuality,
          avifSpeed: s.avifSpeed,
          jxlQuality: s.jxlQuality,
          jxlEffort: s.jxlEffort,
          jxlLosslessJpeg: s.jxlLosslessJpeg
        }
      : undefined
  })
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && !isRunning.value) emit('close')
}

onMounted(() => {
  previouslyFocused = document.activeElement as HTMLElement | null
  initSelection()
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
        @click="!isRunning && emit('close')"
      ></div>

      <div
        class="modal-panel max-w-3xl max-h-[90vh] overflow-y-auto fade-in"
        role="dialog"
        aria-modal="true"
        aria-labelledby="simulator-modal-title"
      >
        <div class="mb-4 flex items-center justify-between gap-3">
          <div class="flex items-center gap-2">
            <span class="modal-title-bar"></span>
            <div>
              <h3 id="simulator-modal-title" class="text-lg font-semibold text-zinc-100">
                {{ t('simulator.title') }}
              </h3>
              <p class="text-xs text-zinc-400">{{ t('simulator.subtitle') }}</p>
            </div>
          </div>
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            :disabled="isRunning"
            :aria-label="t('simulator.close')"
            @click="emit('close')"
          >
            ✕
          </button>
        </div>

        <div class="flex flex-col gap-4">
          <!-- Target chapter picker -->
          <div class="panel-inset flex flex-col gap-3">
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-2">
              <div class="flex flex-col gap-1">
                <label for="sim-series" class="text-xs font-medium text-zinc-400">
                  {{ t('simulator.seriesLabel') }}
                </label>
                <select
                  id="sim-series"
                  v-model="selectedSeriesPath"
                  :disabled="isRunning || seriesList.length === 0"
                >
                  <option
                    v-for="s in seriesList"
                    :key="s.path"
                    :value="s.path"
                    class="custom-option"
                  >
                    {{ s.name }}
                  </option>
                </select>
              </div>

              <div class="flex flex-col gap-1">
                <label for="sim-chapter" class="text-xs font-medium text-zinc-400">
                  {{ t('simulator.chapterLabel') }}
                </label>
                <div class="flex items-center gap-2">
                  <select
                    id="sim-chapter"
                    v-model="selectedChapterPath"
                    :disabled="isRunning || chapters.length === 0"
                    class="flex-1"
                    @change="customChapterPath = ''"
                  >
                    <option
                      v-for="ch in chapters"
                      :key="ch.path"
                      :value="ch.path"
                      class="custom-option"
                    >
                      {{ ch.name }} ({{ ch.pageCount }})
                    </option>
                  </select>
                  <button
                    type="button"
                    class="btn btn-sm shrink-0"
                    :disabled="isRunning"
                    @click="handleBrowseChapter"
                  >
                    {{ t('simulator.browseChapter') }}
                  </button>
                </div>
              </div>
            </div>

            <p v-if="customChapterPath" class="font-mono text-xs text-sky-300 break-all">
              {{ t('simulator.customChapter', { path: customChapterPath }) }}
            </p>

            <div class="flex flex-wrap items-center justify-between gap-2 border-t border-zinc-800/60 pt-2">
              <span class="text-xs text-zinc-400">
                {{ t('simulator.activePolicy', { policy: policySummary }) }}
              </span>
              <div class="flex items-center gap-2">
                <button
                  v-if="isRunning"
                  type="button"
                  class="btn btn-sm btn-danger"
                  :disabled="isCancelling"
                  @click="cancelSimulation"
                >
                  {{ isCancelling ? t('simulator.cancelling') : t('simulator.cancel') }}
                </button>
                <button
                  type="button"
                  class="btn btn-sm btn-primary"
                  :disabled="isRunning || !activeChapterPath"
                  data-testid="sim-run-btn"
                  @click="handleRunBenchmark"
                >
                  {{ isRunning ? t('simulator.running') : t('simulator.run') }}
                </button>
              </div>
            </div>
          </div>

          <!-- Progress -->
          <div v-if="isRunning" class="panel-inset">
            <div class="flex items-center justify-between gap-2 text-xs mb-1">
              <span class="text-zinc-300">{{ progressMessage || t('simulator.running') }}</span>
              <span class="font-mono tabular-nums text-zinc-400">{{ progressCurrent }}/{{ progressTotal }}</span>
            </div>
            <div class="progress-track">
              <div
                class="progress-fill"
                :style="{ width: `${progressTotal > 0 ? (progressCurrent / progressTotal) * 100 : 0}%` }"
              ></div>
            </div>
          </div>

          <!-- Error -->
          <div
            v-if="error"
            class="rounded-control border border-red-500/30 bg-red-500/10 p-3 text-xs text-red-300"
          >
            {{ error }}
          </div>

          <!-- Results -->
          <template v-if="result">
            <div
              v-if="result.cancelled"
              class="rounded-control border border-amber-500/30 bg-amber-500/10 p-2.5 text-xs text-amber-300"
            >
              {{ t('simulator.cancelledNote') }}
            </div>

            <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-zinc-400 font-mono">
              <span>
                {{ t('simulator.sampleSummary', {
                  name: result.chapterName,
                  pages: result.pageCount,
                  size: formatBytes(result.originalBytes)
                }) }}
              </span>
            </div>

            <div class="overflow-x-auto rounded-control border border-zinc-800/80">
              <table class="w-full text-left text-xs">
                <thead class="border-b border-zinc-800 bg-zinc-950/60 text-zinc-400">
                  <tr>
                    <th class="px-3 py-2 font-medium">{{ t('simulator.col.codec') }}</th>
                    <th class="px-3 py-2 font-medium">{{ t('simulator.col.chapterSize') }}</th>
                    <th class="px-3 py-2 font-medium">{{ t('simulator.col.savings') }}</th>
                    <th class="px-3 py-2 font-medium">{{ t('simulator.col.chapterTime') }}</th>
                    <th class="px-3 py-2 font-medium">{{ t('simulator.col.estLibrarySize') }}</th>
                    <th class="px-3 py-2 font-medium">{{ t('simulator.col.estLibraryTime') }}</th>
                    <th class="px-3 py-2 font-medium text-right">{{ t('simulator.col.action') }}</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-zinc-800/60 font-mono tabular-nums">
                  <tr class="bg-zinc-900/30">
                    <td class="px-3 py-2 font-sans font-semibold text-zinc-200">{{ t('simulator.originalLabel') }}</td>
                    <td class="px-3 py-2 text-zinc-300">{{ formatBytes(result.originalBytes) }}</td>
                    <td class="px-3 py-2 text-zinc-500">—</td>
                    <td class="px-3 py-2 text-zinc-500">—</td>
                    <td class="px-3 py-2 text-zinc-300">{{ formatBytes(result.totalLibraryBytes || result.originalBytes) }}</td>
                    <td class="px-3 py-2 text-zinc-500">—</td>
                    <td class="px-3 py-2 text-right text-zinc-500">—</td>
                  </tr>

                  <tr
                    v-for="codec in result.codecs"
                    :key="codec.format"
                    :class="codec.format === bestFormat ? 'bg-emerald-500/5' : ''"
                  >
                    <td class="px-3 py-2 font-sans">
                      <div class="flex items-center gap-1.5">
                        <span class="font-semibold text-zinc-100">{{ codecLabel(codec.format) }}</span>
                        <span v-if="codec.format === bestFormat" class="badge badge-ok">
                          {{ t('simulator.bestBadge') }}
                        </span>
                        <span v-else-if="!codec.available" class="badge badge-warn">
                          {{ t('simulator.unavailableBadge') }}
                        </span>
                      </div>
                    </td>
                    <template v-if="codec.available">
                      <td class="px-3 py-2 text-zinc-200">
                        <div>{{ formatBytes(codec.outputBytes) }}</div>
                        <div class="mt-1 h-1 w-20 overflow-hidden rounded-full bg-zinc-800">
                          <div
                            class="h-full rounded-full bg-accent"
                            :style="{ width: `${widthRatio(codec)}%` }"
                          ></div>
                        </div>
                      </td>
                      <td class="px-3 py-2" :class="codec.savedBytes >= 0 ? 'text-emerald-400' : 'text-amber-300'">
                        {{ codec.savedPercent.toFixed(1) }}%
                      </td>
                      <td class="px-3 py-2 text-zinc-300">{{ formatDurationMs(codec.durationMs) }}</td>
                      <td class="px-3 py-2 text-zinc-200">{{ formatBytes(codec.estimatedLibraryBytes) }}</td>
                      <td class="px-3 py-2 text-zinc-300">{{ formatDurationMs(codec.estimatedLibraryMs) }}</td>
                      <td class="px-3 py-2 text-right font-sans">
                        <span
                          v-if="settings?.outputFormat === codec.format"
                          class="badge badge-ok"
                        >
                          {{ t('simulator.activeCodec') }}
                        </span>
                        <button
                          v-else
                          type="button"
                          class="btn btn-sm btn-secondary"
                          :data-testid="`sim-use-${codec.format}`"
                          @click="emit('select-codec', codec.format)"
                        >
                          {{ t('simulator.useCodec', { codec: codecLabel(codec.format) }) }}
                        </button>
                      </td>
                    </template>
                    <template v-else>
                      <td colspan="6" class="px-3 py-2 font-sans text-xs text-amber-300">
                        {{ codec.error || t('simulator.unavailableBadge') }}
                      </td>
                    </template>
                  </tr>
                </tbody>
              </table>
            </div>
          </template>

          <div v-else-if="!isRunning && !error" class="panel-inset py-6 text-center text-xs text-zinc-400">
            {{ t('simulator.emptyState') }}
          </div>
        </div>

        <div class="mt-5 flex justify-end">
          <button
            ref="closeButton"
            type="button"
            class="btn btn-sm btn-primary"
            :disabled="isRunning"
            @click="emit('close')"
          >
            {{ t('simulator.close') }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
