<script setup lang="ts">
import { onMounted, onUnmounted, reactive, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import type { SeriesInfo } from '../types/series'
import type { TachiyomiEntry } from '../types/tachiyomi'
import { useI18n } from '../composables/useI18n'
import type { MetadataTarget } from '../composables/useSettings'
import {
  DEFAULT_STATUS,
  TACHIYOMI_STATUSES,
  buildComicInfoXml,
  parseComicInfoXml
} from '../utils/comicInfo'
import {
  applyBatchPatch,
  createEmptyBatchPatch,
  type BatchMetadataPatch
} from '../utils/batchMetadata'

const props = defineProps<{
  selectedSeries: SeriesInfo[]
  metadataTarget: MetadataTarget
}>()

const emit = defineEmits<{
  (e: 'close'): void
  (e: 'applied'): void
}>()

const { t } = useI18n()
const patch = reactive<BatchMetadataPatch>(createEmptyBatchPatch())
const isApplying = ref(false)
const doneCount = ref(0)
const summaryMessage = ref('')
const failureMessage = ref('')
const closeButton = ref<HTMLButtonElement | null>(null)
let previouslyFocused: HTMLElement | null = null

function buildFallbackEntry(series: SeriesInfo): TachiyomiEntry {
  return {
    title: series.name,
    summary: '',
    artists: '',
    groups: '',
    parodies: 'original',
    characters: '',
    url: '',
    tags: '',
    languages: 'english',
    pages: String(series.totalPages || ''),
    status: DEFAULT_STATUS
  }
}

async function handleApply() {
  if (isApplying.value || props.selectedSeries.length === 0) return

  isApplying.value = true
  doneCount.value = 0
  summaryMessage.value = ''
  failureMessage.value = ''

  let updatedSeries = 0
  let updatedCbz = 0
  const failedNames: string[] = []

  for (const series of props.selectedSeries) {
    try {
      let baseEntry = buildFallbackEntry(series)
      if (series.hasExistingXml && series.existingXmlPath) {
        try {
          const existingXml = await invoke<string>('read_comic_info', {
            path: series.existingXmlPath
          })
          const parsed = parseComicInfoXml(existingXml)
          if (parsed) {
            baseEntry = {
              title: parsed.title || series.name,
              summary: parsed.summary || '',
              artists: parsed.artists,
              groups: parsed.groups,
              parodies: parsed.parodies || 'original',
              characters: parsed.characters,
              url: parsed.url,
              tags: parsed.tags,
              languages: parsed.languages || 'english',
              pages: parsed.pages || String(series.totalPages || ''),
              status: parsed.status || DEFAULT_STATUS
            }
          }
        } catch {
          // Keep fallback entry if existing XML cannot be read
        }
      }

      const nextEntry = applyBatchPatch(baseEntry, patch)
      const writeResult = await invoke<{
        wroteSeriesXml: boolean
        updatedCbzCount: number
        failedCbz: string[]
      }>('write_series_metadata', {
        seriesPath: series.path,
        content: buildComicInfoXml(nextEntry),
        target: props.metadataTarget
      })

      updatedSeries += 1
      updatedCbz += writeResult?.updatedCbzCount ?? 0
    } catch (err) {
      console.error(`Batch metadata failed for ${series.name}:`, err)
      failedNames.push(series.name)
    } finally {
      doneCount.value += 1
    }
  }

  isApplying.value = false
  summaryMessage.value = t('batch.result', { updated: updatedSeries, cbz: updatedCbz })
  if (failedNames.length > 0) {
    failureMessage.value = t('batch.failures', {
      count: failedNames.length,
      names: failedNames.join(', ')
    })
  }
  emit('applied')
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && !isApplying.value) emit('close')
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
        @click="!isApplying && emit('close')"
      ></div>

      <div
        class="modal-panel max-w-xl max-h-[90vh] overflow-y-auto fade-in"
        role="dialog"
        aria-modal="true"
        aria-labelledby="batch-modal-title"
      >
        <div class="mb-2 flex items-center gap-2">
          <span class="modal-title-bar"></span>
          <h3 id="batch-modal-title" class="text-lg font-semibold text-zinc-100">
            {{ t('batch.title', { count: selectedSeries.length }) }}
          </h3>
        </div>
        <p class="mb-4 text-xs text-zinc-400">{{ t('batch.subtitle') }}</p>

        <div class="flex flex-col gap-3">
          <!-- Artists -->
          <div class="panel-inset flex flex-col gap-2">
            <div class="flex items-center justify-between gap-2">
              <label for="batch-artists-mode" class="text-xs font-semibold text-zinc-300">
                {{ t('batch.artistsLabel') }}
              </label>
              <select id="batch-artists-mode" v-model="patch.artistsMode" class="w-40" :disabled="isApplying">
                <option value="none" class="custom-option">{{ t('batch.keepUnchanged') }}</option>
                <option value="append" class="custom-option">{{ t('batch.mode.append') }}</option>
                <option value="replace" class="custom-option">{{ t('batch.mode.replace') }}</option>
              </select>
            </div>
            <input
              v-if="patch.artistsMode !== 'none'"
              id="batch-artists-input"
              v-model="patch.artists"
              type="text"
              :disabled="isApplying"
              placeholder="Author, Artist..."
            >
          </div>

          <!-- Languages -->
          <div class="panel-inset flex flex-col gap-2">
            <div class="flex items-center justify-between gap-2">
              <label for="batch-languages-mode" class="text-xs font-semibold text-zinc-300">
                {{ t('batch.languagesLabel') }}
              </label>
              <select id="batch-languages-mode" v-model="patch.languagesMode" class="w-40" :disabled="isApplying">
                <option value="none" class="custom-option">{{ t('batch.keepUnchanged') }}</option>
                <option value="replace" class="custom-option">{{ t('batch.mode.replace') }}</option>
                <option value="append" class="custom-option">{{ t('batch.mode.append') }}</option>
              </select>
            </div>
            <input
              v-if="patch.languagesMode !== 'none'"
              id="batch-languages-input"
              v-model="patch.languages"
              type="text"
              :disabled="isApplying"
              placeholder="english, japanese..."
            >
          </div>

          <!-- Status -->
          <div class="panel-inset flex items-center justify-between gap-2">
            <label for="batch-status-select" class="text-xs font-semibold text-zinc-300">
              {{ t('batch.statusLabel') }}
            </label>
            <select id="batch-status-select" v-model="patch.status" class="w-44" :disabled="isApplying">
              <option value="" class="custom-option">{{ t('batch.keepUnchanged') }}</option>
              <option v-for="s in TACHIYOMI_STATUSES" :key="s" :value="s" class="custom-option">
                {{ s }}
              </option>
            </select>
          </div>

          <!-- Tags -->
          <div class="panel-inset flex flex-col gap-2">
            <div class="flex items-center justify-between gap-2">
              <label for="batch-tags-mode" class="text-xs font-semibold text-zinc-300">
                {{ t('batch.tagsLabel') }}
              </label>
              <select id="batch-tags-mode" v-model="patch.tagsMode" class="w-40" :disabled="isApplying">
                <option value="none" class="custom-option">{{ t('batch.keepUnchanged') }}</option>
                <option value="append" class="custom-option">{{ t('batch.mode.append') }}</option>
                <option value="replace" class="custom-option">{{ t('batch.mode.replace') }}</option>
                <option value="remove" class="custom-option">{{ t('batch.mode.remove') }}</option>
              </select>
            </div>
            <textarea
              v-if="patch.tagsMode !== 'none'"
              id="batch-tags-input"
              v-model="patch.tags"
              rows="2"
              :disabled="isApplying"
              :placeholder="t('form.tagsPlaceholder')"
            ></textarea>
          </div>
        </div>

        <p v-if="summaryMessage" class="mt-4 rounded-control border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-300">
          {{ summaryMessage }}
        </p>
        <p v-if="failureMessage" class="mt-2 rounded-control border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
          {{ failureMessage }}
        </p>

        <div class="mt-5 flex justify-end gap-2">
          <button
            ref="closeButton"
            type="button"
            class="btn btn-sm"
            :disabled="isApplying"
            @click="emit('close')"
          >
            {{ t('common.cancel') }}
          </button>
          <button
            type="button"
            class="btn btn-sm btn-primary"
            :disabled="isApplying || selectedSeries.length === 0"
            @click="handleApply"
          >
            {{ isApplying ? t('batch.applying', { done: doneCount, total: selectedSeries.length }) : t('batch.apply', { count: selectedSeries.length }) }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
