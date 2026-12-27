<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import { useI18n } from '../composables/useI18n'
import type { MetadataTarget } from '../composables/useSettings'

export interface ExportCbzCount {
  seriesCount: number
  chapterCount: number
  existingCbzCount: number
  alreadyExportedCount: number
  pathOverlap: boolean
}

const props = defineProps<{
  sourcePath: string
  optimizedPath: string
  metadataTarget: MetadataTarget
}>()

const emit = defineEmits<{
  (e: 'close'): void
  (e: 'confirm', payload: { destinationPath: string | null; overwriteExisting: boolean }): void
}>()

const { t } = useI18n()

const mode = ref<'optimized' | 'custom'>('optimized')
const customPath = ref('')
const overwriteExisting = ref(false)
const counts = ref<ExportCbzCount>({
  seriesCount: 0,
  chapterCount: 0,
  existingCbzCount: 0,
  alreadyExportedCount: 0,
  pathOverlap: false
})
const isCounting = ref(false)

const confirmButton = ref<HTMLButtonElement | null>(null)
let previouslyFocused: HTMLElement | null = null

const activeDestination = computed(() =>
  mode.value === 'optimized' ? props.optimizedPath : customPath.value
)

const metadataTargetLabel = computed(() => {
  if (props.metadataTarget === 'komga') return t('settings.metadata.komgaLabel')
  if (props.metadataTarget === 'hybrid') return t('settings.metadata.hybridLabel')
  return t('settings.metadata.mihonLabel')
})

const canConfirm = computed(() =>
  !isCounting.value &&
  !counts.value.pathOverlap &&
  counts.value.chapterCount > 0 &&
  (mode.value === 'optimized' || customPath.value.trim().length > 0)
)

async function refreshCounts() {
  const dest = activeDestination.value.trim()
  if (!dest) {
    counts.value = {
      seriesCount: 0,
      chapterCount: 0,
      existingCbzCount: 0,
      alreadyExportedCount: 0,
      pathOverlap: false
    }
    return
  }

  isCounting.value = true
  try {
    counts.value = await invoke<ExportCbzCount>('count_exportable_cbz', {
      sourcePath: props.sourcePath || null,
      destinationPath: mode.value === 'optimized' ? null : customPath.value
    })
  } catch {
    counts.value = {
      seriesCount: 0,
      chapterCount: 0,
      existingCbzCount: 0,
      alreadyExportedCount: 0,
      pathOverlap: false
    }
  } finally {
    isCounting.value = false
  }
}

async function handleChooseFolder() {
  const selected = await open({
    multiple: false,
    directory: true,
    defaultPath: customPath.value || props.optimizedPath
  })

  if (!selected || typeof selected !== 'string') return
  customPath.value = selected
  mode.value = 'custom'
}

function handleConfirm() {
  if (!canConfirm.value) return
  emit('confirm', {
    destinationPath: mode.value === 'optimized' ? null : customPath.value,
    overwriteExisting: overwriteExisting.value
  })
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') emit('close')
}

watch([mode, customPath], () => {
  void refreshCounts()
})

onMounted(() => {
  previouslyFocused = document.activeElement as HTMLElement | null
  confirmButton.value?.focus()
  window.addEventListener('keydown', handleKeydown)
  void refreshCounts()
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
        class="modal-panel max-w-lg fade-in"
        role="dialog"
        aria-modal="true"
        aria-labelledby="export-cbz-modal-title"
      >
        <div class="mb-4 flex items-center gap-2">
          <span class="modal-title-bar"></span>
          <h3 id="export-cbz-modal-title" class="text-lg font-semibold text-zinc-100">
            {{ t('export.modal.title') }}
          </h3>
        </div>

        <div class="flex flex-col gap-4 mb-6">
          <div class="flex flex-col gap-1">
            <span class="text-xs font-medium text-zinc-400">{{ t('export.modal.sourceLabel') }}</span>
            <input
              type="text"
              readonly
              class="field-path"
              :value="sourcePath"
              :title="sourcePath"
            >
          </div>

          <div class="flex flex-col gap-2">
            <span class="text-xs font-medium text-zinc-400">{{ t('export.modal.destLabel') }}</span>
            <div class="flex flex-wrap gap-2">
              <button
                type="button"
                class="filter-pill"
                :class="{ 'filter-pill-active': mode === 'optimized' }"
                @click="mode = 'optimized'"
              >
                {{ t('export.modal.modeOptimized') }}
              </button>
              <button
                type="button"
                class="filter-pill"
                :class="{ 'filter-pill-active': mode === 'custom' }"
                @click="mode = 'custom'"
              >
                {{ t('export.modal.modeCustom') }}
              </button>
            </div>

            <div class="flex items-center gap-2">
              <input
                type="text"
                readonly
                class="field-path flex-1 min-w-0"
                :value="activeDestination || t('export.modal.noFolderSelected')"
                :title="activeDestination"
              >
              <button
                v-if="mode === 'custom'"
                type="button"
                class="btn btn-sm shrink-0"
                @click="handleChooseFolder"
              >
                {{ t('export.modal.chooseFolder') }}
              </button>
            </div>

            <p v-if="isCounting" class="font-mono text-xs text-zinc-500">...</p>
            <p v-else-if="counts.pathOverlap" class="text-xs text-red-300">
              {{ t('export.modal.overlapError') }}
            </p>
            <div v-else-if="counts.chapterCount > 0" class="flex flex-col gap-0.5 font-mono text-xs">
              <p class="text-accent-soft">
                {{ t('export.modal.foundSummary', { chapters: counts.chapterCount, series: counts.seriesCount }) }}<template v-if="counts.existingCbzCount > 0">{{ t('export.modal.existingCbzNote', { count: counts.existingCbzCount }) }}</template>
              </p>
              <p v-if="counts.alreadyExportedCount > 0" class="text-amber-300">
                {{ t('export.modal.alreadyInDestNote', { count: counts.alreadyExportedCount }) }}
              </p>
            </div>
            <p v-else class="font-mono text-xs text-zinc-500">
              {{ t('export.modal.noneFound') }}
            </p>
          </div>

          <label class="panel-inset flex items-start gap-2.5 cursor-pointer">
            <input
              v-model="overwriteExisting"
              type="checkbox"
              class="mt-0.5 shrink-0"
            >
            <div class="flex flex-col gap-0.5">
              <span class="text-sm font-medium text-zinc-200">{{ t('export.modal.overwriteLabel') }}</span>
              <span class="field-hint">{{ t('export.modal.overwriteHint') }}</span>
            </div>
          </label>

          <p class="field-hint">{{ t('export.modal.safetyNote', { target: metadataTargetLabel }) }}</p>
        </div>

        <div class="flex justify-end gap-3">
          <button type="button" class="btn btn-sm" @click="emit('close')">
            {{ t('common.cancel') }}
          </button>
          <button
            ref="confirmButton"
            type="button"
            class="btn btn-sm btn-export"
            :disabled="!canConfirm"
            @click="handleConfirm"
          >
            {{ t('export.modal.confirm', { count: counts.chapterCount }) }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
