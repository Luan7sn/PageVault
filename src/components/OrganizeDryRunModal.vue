<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from '../composables/useI18n'

export type ChapterNamingMode = 'smart' | 'replace' | 'keep'
export type OrganizeSeriesKind = 'single' | 'multi'

export interface OrganizeChapterPreview {
  sourceName: string
  smartName: string
  replaceName: string
  pageCount: number
}

export interface OrganizeRunOptions {
  defaultMode: ChapterNamingMode
  seriesModes: Record<string, ChapterNamingMode>
}

export interface OrganizePreviewItem {
  sourceName: string
  sourcePath: string
  destinationName: string
  destinationPath: string
  kind: OrganizeSeriesKind
  chapterCount: number
  chapters: OrganizeChapterPreview[]
  emptySubfoldersIgnored: number
  pageCount: number
  willCreateCover: boolean
  coverSourceName: string | null
  renamedOnConflict: boolean
  status: 'ready' | 'skipped'
  issue: string | null
}

export interface OrganizePreview {
  inboxPath: string
  libraryPath: string
  readyCount: number
  skippedCount: number
  items: OrganizePreviewItem[]
}

const props = defineProps<{
  preview: OrganizePreview | null
  loading: boolean
  error: string | null
  unextractedArchiveCount: number
}>()

const emit = defineEmits<{
  (e: 'close'): void
  (e: 'confirm', options: OrganizeRunOptions): void
  (e: 'open-extract'): void
}>()

const { t } = useI18n()

const confirmButton = ref<HTMLButtonElement | null>(null)
let previouslyFocused: HTMLElement | null = null

const globalMode = ref<ChapterNamingMode>('smart')
const seriesModes = ref<Record<string, ChapterNamingMode>>({})
const expandedSeries = ref<Record<string, boolean>>({})

const modeOptions: {
  value: ChapterNamingMode
  labelKey: 'organize.mode.smart' | 'organize.mode.replace' | 'organize.mode.keep'
}[] = [
  { value: 'smart', labelKey: 'organize.mode.smart' },
  { value: 'replace', labelKey: 'organize.mode.replace' },
  { value: 'keep', labelKey: 'organize.mode.keep' }
]

const hasMultiChapterItems = computed(() =>
  Boolean(props.preview?.items.some(item => item.status === 'ready' && item.kind === 'multi'))
)

const globalModeHint = computed(() => {
  switch (globalMode.value) {
    case 'replace':
      return t('organize.mode.replaceHint')
    case 'keep':
      return t('organize.mode.keepHint')
    default:
      return t('organize.mode.smartHint')
  }
})

watch(
  () => props.preview,
  nextPreview => {
    globalMode.value = 'smart'
    const nextModes: Record<string, ChapterNamingMode> = {}
    const nextExpanded: Record<string, boolean> = {}

    if (nextPreview) {
      const multiItems = nextPreview.items.filter(
        item => item.status === 'ready' && item.kind === 'multi'
      )
      const autoExpand = multiItems.length <= 2

      for (const item of multiItems) {
        nextModes[item.sourceName] = 'smart'
        nextExpanded[item.sourceName] = autoExpand && item.chapters.length <= 8
      }
    }

    seriesModes.value = nextModes
    expandedSeries.value = nextExpanded
  },
  { immediate: true }
)

function applyGlobalMode(mode: ChapterNamingMode) {
  globalMode.value = mode
  if (!props.preview) return

  const nextModes: Record<string, ChapterNamingMode> = { ...seriesModes.value }
  for (const item of props.preview.items) {
    if (item.status === 'ready' && item.kind === 'multi') {
      nextModes[item.sourceName] = mode
    }
  }
  seriesModes.value = nextModes
}

function getSeriesMode(sourceName: string): ChapterNamingMode {
  return seriesModes.value[sourceName] ?? globalMode.value
}

function setSeriesMode(sourceName: string, mode: ChapterNamingMode) {
  seriesModes.value = { ...seriesModes.value, [sourceName]: mode }
}

function handleSeriesModeSelect(sourceName: string, event: Event) {
  const value = (event.target as HTMLSelectElement).value as ChapterNamingMode
  if (value !== 'smart' && value !== 'replace' && value !== 'keep') return
  setSeriesMode(sourceName, value)
}

function toggleExpanded(sourceName: string) {
  expandedSeries.value = {
    ...expandedSeries.value,
    [sourceName]: !expandedSeries.value[sourceName]
  }
}

function resolvedChapterName(ch: OrganizeChapterPreview, mode: ChapterNamingMode): string {
  switch (mode) {
    case 'replace':
      return ch.replaceName
    case 'keep':
      return ch.sourceName
    default:
      return ch.smartName
  }
}

function renamedCount(item: OrganizePreviewItem): number {
  const mode = getSeriesMode(item.sourceName)
  return item.chapters.filter(ch => resolvedChapterName(ch, mode) !== ch.sourceName).length
}

function handleConfirm() {
  emit('confirm', {
    defaultMode: globalMode.value,
    seriesModes: { ...seriesModes.value }
  })
}

function fileExtension(name: string | null): string {
  if (!name) return 'jpg'
  const idx = name.lastIndexOf('.')
  return idx >= 0 && idx < name.length - 1 ? name.slice(idx + 1).toLowerCase() : 'jpg'
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') emit('close')
}

onMounted(() => {
  previouslyFocused = document.activeElement as HTMLElement | null
  confirmButton.value?.focus()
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
      <div class="absolute inset-0 bg-black/60 backdrop-blur-sm" @click="emit('close')"></div>

      <div
        class="modal-panel max-w-3xl fade-in"
        role="dialog"
        aria-modal="true"
        aria-labelledby="organize-preview-title"
      >
        <div class="mb-4 flex items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <span class="modal-title-bar"></span>
            <h3 id="organize-preview-title" class="text-lg font-semibold text-zinc-100">
              {{ t('organize.preview.title') }}
            </h3>
          </div>

          <div v-if="preview" class="flex items-center gap-2">
            <span class="badge badge-ok">{{ t('organize.preview.readyBadge', { count: preview.readyCount }) }}</span>
            <span v-if="preview.skippedCount > 0" class="badge badge-warn">
              {{ t('organize.preview.skippedBadge', { count: preview.skippedCount }) }}
            </span>
          </div>
        </div>

        <div
          v-if="unextractedArchiveCount > 0"
          class="mb-4 flex flex-wrap items-center justify-between gap-2 rounded-control border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-200"
        >
          <span>{{ t('organize.preview.unextractedHint', { count: unextractedArchiveCount }) }}</span>
          <button
            type="button"
            class="btn btn-sm btn-extract"
            @click="emit('open-extract')"
          >
            {{ t('organize.preview.openExtractor') }}
          </button>
        </div>

        <div v-if="loading" class="py-8 text-center text-sm text-zinc-400">
          {{ t('organize.preview.loading') }}
        </div>

        <div
          v-else-if="error"
          class="mb-6 rounded-control border border-red-500/30 bg-red-500/10 p-3 text-sm text-red-300"
        >
          {{ error }}
        </div>

        <div v-else-if="preview" class="flex flex-col gap-3 mb-6">
          <div class="panel-inset flex flex-col gap-1 text-xs font-mono text-zinc-400">
            <div class="truncate" :title="preview.inboxPath">{{ preview.inboxPath }}</div>
            <div class="truncate text-sky-300" :title="preview.libraryPath">→ {{ preview.libraryPath }}</div>
          </div>

          <div v-if="hasMultiChapterItems" class="panel-inset flex flex-col gap-2">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="text-xs font-medium text-zinc-300">
                {{ t('organize.preview.globalModeLabel') }}
              </span>
              <div class="flex flex-wrap items-center gap-1.5">
                <button
                  v-for="opt in modeOptions"
                  :key="opt.value"
                  type="button"
                  class="filter-pill"
                  :class="{ 'filter-pill-active': globalMode === opt.value }"
                  @click="applyGlobalMode(opt.value)"
                >
                  {{ t(opt.labelKey) }}
                </button>
              </div>
            </div>
            <p class="field-hint">{{ globalModeHint }}</p>
          </div>

          <div v-if="preview.items.length === 0" class="panel-inset py-6 text-center text-sm text-zinc-400">
            {{ t('organize.preview.empty') }}
          </div>

          <div v-else class="flex max-h-80 flex-col gap-2 overflow-y-auto pr-1">
            <div
              v-for="item in preview.items"
              :key="item.sourcePath"
              class="panel-inset flex flex-col gap-1.5"
            >
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-1.5 text-sm font-medium text-zinc-100">
                  <span>{{ item.sourceName }}</span>
                  <template v-if="item.status === 'ready'">
                    <span class="text-zinc-500">→</span>
                    <span class="text-sky-300">{{ item.destinationName }}</span>
                  </template>
                </div>

                <div class="flex items-center gap-2">
                  <span v-if="item.renamedOnConflict" class="badge badge-warn">
                    {{ t('organize.preview.conflictBadge') }}
                  </span>

                  <select
                    v-if="item.status === 'ready' && item.kind === 'multi'"
                    class="!w-auto !py-1 !px-2 !text-xs"
                    :aria-label="t('organize.preview.seriesModeLabel', { series: item.sourceName })"
                    :value="getSeriesMode(item.sourceName)"
                    @change="handleSeriesModeSelect(item.sourceName, $event)"
                  >
                    <option
                      v-for="opt in modeOptions"
                      :key="opt.value"
                      class="custom-option"
                      :value="opt.value"
                    >
                      {{ t(opt.labelKey) }}
                    </option>
                  </select>
                </div>
              </div>

              <div v-if="item.status === 'ready'" class="flex flex-wrap items-center gap-2 text-xs text-zinc-400">
                <span v-if="item.kind === 'multi'">
                  {{ t('organize.preview.multiChapterSummary', { chapters: item.chapterCount, pages: item.pageCount }) }}
                </span>
                <span v-else>{{ t('organize.preview.movesToChapter', { count: item.pageCount }) }}</span>
                <span>·</span>
                <span v-if="item.willCreateCover">
                  {{ t('organize.preview.createsCover', { ext: fileExtension(item.coverSourceName), source: item.coverSourceName ?? '' }) }}
                </span>
                <span v-else>{{ t('organize.preview.keepsCover') }}</span>
                <template v-if="item.emptySubfoldersIgnored > 0">
                  <span>·</span>
                  <span class="text-amber-300">
                    {{ t('organize.preview.emptySubfoldersIgnored', { count: item.emptySubfoldersIgnored }) }}
                  </span>
                </template>
              </div>

              <div v-else class="text-xs text-amber-300">
                {{ t('organize.preview.skippedStatus', { issue: item.issue ?? '' }) }}
              </div>

              <div v-if="item.status === 'ready' && item.kind === 'multi' && item.chapters.length > 0" class="mt-0.5">
                <button
                  type="button"
                  class="text-xs font-medium text-accent-soft hover:underline focus:outline-hidden focus-visible:ring-2 focus-visible:ring-accent/40 rounded"
                  @click="toggleExpanded(item.sourceName)"
                >
                  {{
                    expandedSeries[item.sourceName]
                      ? t('organize.preview.hideChapters', { renamed: renamedCount(item), total: item.chapters.length })
                      : t('organize.preview.showChapters', { renamed: renamedCount(item), total: item.chapters.length })
                  }}
                </button>

                <div
                  v-if="expandedSeries[item.sourceName]"
                  class="mt-2 flex max-h-44 flex-col gap-1 overflow-y-auto rounded-control border border-zinc-800/70 bg-zinc-950/70 p-2 font-mono text-xs"
                >
                  <div
                    v-for="ch in item.chapters"
                    :key="ch.sourceName"
                    class="flex items-center justify-between gap-2"
                  >
                    <div class="flex min-w-0 items-center gap-1.5 truncate">
                      <span class="truncate text-zinc-400">{{ ch.sourceName }}</span>
                      <span class="text-zinc-600">→</span>
                      <span
                        class="truncate"
                        :class="
                          resolvedChapterName(ch, getSeriesMode(item.sourceName)) !== ch.sourceName
                            ? 'text-sky-300'
                            : 'text-zinc-500'
                        "
                      >
                        {{ resolvedChapterName(ch, getSeriesMode(item.sourceName)) }}
                      </span>
                      <span
                        v-if="resolvedChapterName(ch, getSeriesMode(item.sourceName)) === ch.sourceName"
                        class="text-[11px] text-zinc-600"
                      >
                        ({{ t('organize.preview.unchanged') }})
                      </span>
                    </div>
                    <span class="shrink-0 tabular-nums text-zinc-500">
                      {{ t('organize.preview.chapterPages', { count: ch.pageCount }) }}
                    </span>
                  </div>
                </div>
              </div>
            </div>
          </div>

          <p class="field-hint">{{ t('organize.preview.dryRunNote') }}</p>
        </div>

        <div class="flex justify-end gap-3">
          <button type="button" class="btn btn-sm" @click="emit('close')">
            {{ t('common.cancel') }}
          </button>
          <button
            ref="confirmButton"
            type="button"
            class="btn btn-sm btn-organize"
            :disabled="loading || !preview || preview.readyCount === 0"
            @click="handleConfirm"
          >
            {{ t('organize.preview.confirm', { count: preview?.readyCount ?? 0 }) }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
