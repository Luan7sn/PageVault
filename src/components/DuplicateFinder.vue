<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { useI18n } from '../composables/useI18n'
import { useModal } from '../composables/useModal'
import { useOperationState } from '../composables/useOperationState'
import { useSettings } from '../composables/useSettings'
import {
  formatBytes,
  useDuplicateFinder,
  type DuplicatePair,
  type ImageEntryInfo,
  type InternalScope
} from '../composables/useDuplicateFinder'
import ModalDialog from './ModalDialog.vue'

const BATCH_SIZE = 40

const { t } = useI18n()
const { isOpen, options, showModal, handleConfirm, handleCancel } = useModal()
const { runningOperation } = useOperationState()
const { settings, loadSettings } = useSettings()

const {
  mode,
  internalScope,
  algorithm,
  tolerance,
  newFolderPath,
  referenceFolderPath,
  internalFolderPath,
  dryRun,
  isScanning,
  isTrashing,
  isCancelling,
  progressCurrent,
  progressTotal,
  progressMessage,
  scanError,
  result,
  selectedPaths,
  selectedStats,
  thumbnailCache,
  initDefaultPaths,
  startScan,
  cancelScan,
  loadThumbnail,
  toggleSideSelection,
  smartSelectKeepReference,
  smartSelectKeepHighestRes,
  smartSelectKeepLargestFile,
  clearSelection,
  executeTrash
} = useDuplicateFinder()

const visibleLimit = ref(BATCH_SIZE)

const busy = computed(() => isScanning.value || isTrashing.value || runningOperation.value !== null)
const canScan = computed(() => {
  if (busy.value) return false
  if (mode.value === 'compareFolders') {
    return newFolderPath.value.trim().length > 0 && referenceFolderPath.value.trim().length > 0
  }
  return internalFolderPath.value.trim().length > 0
})

const progressPercent = computed(() => {
  if (progressTotal.value <= 0) return 0
  return Math.min(100, Math.round((progressCurrent.value / progressTotal.value) * 100))
})

const visiblePairs = computed(() => (result.value?.pairs ?? []).slice(0, visibleLimit.value))
const remainingPairs = computed(() =>
  Math.max(0, (result.value?.pairs.length ?? 0) - visibleLimit.value)
)

const internalScopeOptions: { value: InternalScope; labelKey: 'duplicates.scope.chapterPages' | 'duplicates.scope.seriesTitles' | 'duplicates.scope.allPages' }[] = [
  { value: 'chapterPages', labelKey: 'duplicates.scope.chapterPages' },
  { value: 'seriesTitles', labelKey: 'duplicates.scope.seriesTitles' },
  { value: 'allPages', labelKey: 'duplicates.scope.allPages' }
]

watch(
  visiblePairs,
  pairs => {
    for (const pair of pairs) {
      void loadThumbnail(pair.left.path)
      void loadThumbnail(pair.right.path)
    }
  },
  { immediate: true }
)

watch(result, () => {
  visibleLimit.value = BATCH_SIZE
})

async function browseFolder(target: 'new' | 'reference' | 'internal') {
  const defaultPath =
    target === 'new'
      ? newFolderPath.value
      : target === 'reference'
        ? referenceFolderPath.value
        : internalFolderPath.value

  const selected = await open({
    multiple: false,
    directory: true,
    defaultPath: defaultPath || undefined
  })

  if (!selected || typeof selected !== 'string') return

  if (target === 'new') newFolderPath.value = selected
  else if (target === 'reference') referenceFolderPath.value = selected
  else internalFolderPath.value = selected
}

function isSideSelected(entry: ImageEntryInfo): boolean {
  return !entry.isReference && selectedPaths.value.has(entry.deletePath)
}

function pairSimilarityLabel(pair: DuplicatePair): string {
  if (pair.exactMatch || pair.distance === 0) return t('duplicates.pair.exact')
  return t('duplicates.pair.similar', {
    similarity: pair.similarity.toFixed(1),
    distance: pair.distance
  })
}

async function handleRunCleanup() {
  if (selectedStats.value.count === 0 || busy.value) return

  const formattedSize = formatBytes(selectedStats.value.bytes)

  if (!dryRun.value) {
    const confirmed = await showModal({
      title: t('duplicates.modal.confirmTitle'),
      message: t('duplicates.modal.confirmBody', {
        count: selectedStats.value.count,
        size: formattedSize
      }),
      showCancel: true,
      confirmText: t('duplicates.modal.confirmBtn')
    })
    if (!confirmed) return
  }

  try {
    const res = await executeTrash()
    if (!res) return

    if (res.dryRun) {
      await showModal({
        title: t('duplicates.modal.dryRunTitle'),
        message: t('duplicates.modal.dryRunBody', {
          requested: res.requested,
          size: formatBytes(res.freedBytes),
          skipped: res.skippedProtected
        })
      })
    } else {
      const failuresSuffix =
        res.failures.length > 0
          ? t('duplicates.modal.failuresSuffix', { failures: res.failures.join('\n') })
          : ''
      await showModal({
        title: t('duplicates.modal.resultTitle'),
        message:
          t('duplicates.modal.resultBody', {
            trashed: res.trashed,
            requested: res.requested,
            size: formatBytes(res.freedBytes),
            skipped: res.skippedProtected
          }) + failuresSuffix
      })
    }
  } catch (err) {
    await showModal({
      title: t('common.error'),
      message: err instanceof Error ? err.message : String(err)
    })
  }
}

onMounted(async () => {
  try {
    const loaded = settings.value ?? (await loadSettings())
    initDefaultPaths(loaded)
  } catch {
    // Ignore settings load error
  }
})
</script>

<template>
  <section class="panel fade-in">
    <div class="flex flex-col gap-4">
      <!-- Header -->
      <div class="flex flex-col gap-1">
        <h2 class="section-title">{{ t('duplicates.title') }}</h2>
        <p class="field-hint">{{ t('duplicates.subtitle') }}</p>
      </div>

      <!-- Mode & Configuration -->
      <div class="panel-inset flex flex-col gap-3">
        <!-- Mode Switcher -->
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-1.5" role="group" :aria-label="t('duplicates.title')">
            <button
              type="button"
              class="filter-pill"
              :class="{ 'filter-pill-active': mode === 'compareFolders' }"
              :disabled="busy"
              @click="mode = 'compareFolders'"
            >
              {{ t('duplicates.mode.compareFolders') }}
            </button>
            <button
              type="button"
              class="filter-pill"
              :class="{ 'filter-pill-active': mode === 'internal' }"
              :disabled="busy"
              @click="mode = 'internal'"
            >
              {{ t('duplicates.mode.internal') }}
            </button>
          </div>

          <!-- Internal Scope -->
          <div v-if="mode === 'internal'" class="flex flex-wrap items-center gap-1.5">
            <span class="text-xs text-zinc-500">{{ t('duplicates.scope.label') }}:</span>
            <button
              v-for="opt in internalScopeOptions"
              :key="opt.value"
              type="button"
              class="filter-pill"
              :class="{ 'filter-pill-active': internalScope === opt.value }"
              :disabled="busy"
              @click="internalScope = opt.value"
            >
              {{ t(opt.labelKey) }}
            </button>
          </div>
        </div>

        <!-- Folder Pickers -->
        <div v-if="mode === 'compareFolders'" class="grid gap-3 sm:grid-cols-2">
          <div class="flex flex-col gap-1">
            <div class="flex items-center justify-between gap-2">
              <label class="text-xs font-medium text-zinc-300">{{ t('duplicates.newFolder') }}</label>
              <button
                v-if="settings?.organizerPath"
                type="button"
                class="text-[11px] text-accent-soft hover:underline cursor-pointer"
                :disabled="busy"
                @click="newFolderPath = settings.organizerPath"
              >
                {{ t('duplicates.useInbox') }}
              </button>
            </div>
            <div class="flex gap-2">
              <input
                v-model="newFolderPath"
                type="text"
                class="field-path"
                :disabled="busy"
              />
              <button
                type="button"
                class="btn btn-sm shrink-0"
                :disabled="busy"
                @click="browseFolder('new')"
              >
                {{ t('duplicates.selectFolder') }}
              </button>
            </div>
          </div>

          <div class="flex flex-col gap-1">
            <div class="flex items-center justify-between gap-2">
              <label class="text-xs font-medium text-emerald-300">{{ t('duplicates.referenceFolder') }}</label>
              <button
                v-if="settings?.libraryPath"
                type="button"
                class="text-[11px] text-accent-soft hover:underline cursor-pointer"
                :disabled="busy"
                @click="referenceFolderPath = settings.libraryPath"
              >
                {{ t('duplicates.useLibrary') }}
              </button>
            </div>
            <div class="flex gap-2">
              <input
                v-model="referenceFolderPath"
                type="text"
                class="field-path"
                :disabled="busy"
              />
              <button
                type="button"
                class="btn btn-sm shrink-0"
                :disabled="busy"
                @click="browseFolder('reference')"
              >
                {{ t('duplicates.selectFolder') }}
              </button>
            </div>
          </div>
        </div>

        <div v-else class="flex flex-col gap-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-xs font-medium text-zinc-300">{{ t('duplicates.internalFolder') }}</label>
            <div class="flex items-center gap-3">
              <button
                v-if="settings?.organizerPath"
                type="button"
                class="text-[11px] text-accent-soft hover:underline cursor-pointer"
                :disabled="busy"
                @click="internalFolderPath = settings.organizerPath"
              >
                {{ t('duplicates.useInbox') }}
              </button>
              <button
                v-if="settings?.libraryPath"
                type="button"
                class="text-[11px] text-accent-soft hover:underline cursor-pointer"
                :disabled="busy"
                @click="internalFolderPath = settings.libraryPath"
              >
                {{ t('duplicates.useLibrary') }}
              </button>
            </div>
          </div>
          <div class="flex gap-2">
            <input
              v-model="internalFolderPath"
              type="text"
              class="field-path"
              :disabled="busy"
            />
            <button
              type="button"
              class="btn btn-sm shrink-0"
              :disabled="busy"
              @click="browseFolder('internal')"
            >
              {{ t('duplicates.selectFolder') }}
            </button>
          </div>
        </div>

        <!-- Algorithm, Tolerance & Scan Action -->
        <div class="grid items-end gap-3 pt-1 sm:grid-cols-[minmax(230px,max-content)_1fr_auto]">
          <div class="flex flex-col gap-1">
            <label for="dup-algo" class="text-xs font-medium text-zinc-400">{{ t('duplicates.algorithm') }}</label>
            <select id="dup-algo" v-model="algorithm" :disabled="busy">
              <option value="pHash">{{ t('duplicates.algo.phash') }}</option>
              <option value="dHash">{{ t('duplicates.algo.dhash') }}</option>
            </select>
          </div>

          <div class="flex flex-col gap-1">
            <label for="dup-tol" class="font-mono text-xs font-medium tabular-nums text-zinc-300">
              {{ t('duplicates.tolerance', { value: tolerance }) }}
            </label>
            <input
              id="dup-tol"
              v-model.number="tolerance"
              type="range"
              min="0"
              max="10"
              step="1"
              class="accent-accent cursor-pointer"
              :disabled="busy"
            />
            <span class="field-hint">{{ t('duplicates.toleranceHint') }}</span>
          </div>

          <div class="flex items-center gap-2">
            <button
              v-if="isScanning"
              type="button"
              class="btn btn-danger"
              :disabled="isCancelling"
              @click="cancelScan"
            >
              {{ isCancelling ? t('duplicates.cancelling') : t('duplicates.cancel') }}
            </button>
            <button
              v-else
              type="button"
              class="btn btn-primary"
              :disabled="!canScan"
              @click="startScan"
            >
              {{ t('duplicates.scan') }}
            </button>
          </div>
        </div>
      </div>

      <!-- Progress Bar -->
      <div v-if="isScanning" class="panel-inset flex flex-col gap-1.5">
        <div class="flex items-center justify-between text-xs text-zinc-400">
          <span class="truncate">{{ progressMessage || t('duplicates.scanning') }}</span>
          <span class="font-mono tabular-nums">{{ progressCurrent }}/{{ progressTotal }}</span>
        </div>
        <div class="progress-track">
          <div class="progress-fill" :style="{ width: `${progressPercent}%` }" />
        </div>
      </div>

      <!-- Error -->
      <div v-if="scanError" class="rounded-control border border-red-500/30 bg-red-500/10 p-3 text-sm text-red-300">
        {{ scanError }}
      </div>

      <!-- Results Toolbar & List -->
      <template v-if="result">
        <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-zinc-400">
          <span class="font-mono tabular-nums">
            {{
              t('duplicates.summary', {
                pairs: result.pairs.length,
                scanned: result.scannedImages,
                ref: result.referenceImages,
                duration: result.durationMs
              })
            }}
          </span>
          <span v-if="result.unreadableImages > 0" class="text-amber-400">
            {{ t('duplicates.unreadableNote', { count: result.unreadableImages }) }}
          </span>
          <span v-if="result.cancelled" class="text-amber-400">
            {{ t('duplicates.cancelledNote') }}
          </span>
        </div>

        <!-- Smart Auto-Select & Safe Cleanup Bar -->
        <div v-if="result.pairs.length > 0" class="panel-inset flex flex-wrap items-center justify-between gap-3">
          <div class="flex flex-wrap items-center gap-1.5">
            <button
              v-if="result.mode === 'compareFolders'"
              type="button"
              class="btn btn-sm btn-secondary"
              :disabled="busy"
              @click="smartSelectKeepReference"
            >
              {{ t('duplicates.autoSelect.keepReference') }}
            </button>
            <template v-else>
              <button
                type="button"
                class="btn btn-sm btn-secondary"
                :disabled="busy"
                @click="smartSelectKeepHighestRes"
              >
                {{ t('duplicates.autoSelect.keepHighestRes') }}
              </button>
              <button
                type="button"
                class="btn btn-sm"
                :disabled="busy"
                @click="smartSelectKeepLargestFile"
              >
                {{ t('duplicates.autoSelect.keepLargest') }}
              </button>
            </template>
            <button
              type="button"
              class="btn btn-sm btn-ghost"
              :disabled="busy || selectedStats.count === 0"
              @click="clearSelection"
            >
              {{ t('duplicates.autoSelect.clear') }}
            </button>
          </div>

          <div class="flex flex-wrap items-center gap-3">
            <label class="inline-flex items-center gap-2 text-xs text-zinc-300 cursor-pointer select-none">
              <input v-model="dryRun" type="checkbox" :disabled="busy" />
              <span>{{ t('duplicates.dryRunLabel') }}</span>
            </label>

            <button
              type="button"
              class="btn btn-sm"
              :class="dryRun ? 'btn-organize' : 'btn-danger'"
              :disabled="busy || selectedStats.count === 0"
              @click="handleRunCleanup"
            >
              <template v-if="isTrashing">
                {{ t('duplicates.action.processing') }}
              </template>
              <template v-else-if="dryRun">
                {{ t('duplicates.action.simulate', { count: selectedStats.count, size: formatBytes(selectedStats.bytes) }) }}
              </template>
              <template v-else>
                {{ t('duplicates.action.trash', { count: selectedStats.count, size: formatBytes(selectedStats.bytes) }) }}
              </template>
            </button>
          </div>
        </div>

        <!-- Empty Pairs State -->
        <div v-if="result.pairs.length === 0" class="panel-inset py-8 text-center text-sm text-zinc-400">
          {{ t('duplicates.noPairs', { tolerance: result.tolerance }) }}
        </div>

        <!-- Side-by-Side Pairs -->
        <div v-else class="flex flex-col gap-3">
          <div
            v-for="pair in visiblePairs"
            :key="pair.id"
            class="row-card flex flex-col gap-3"
          >
            <div class="flex items-center justify-between gap-2">
              <span
                class="badge"
                :class="pair.exactMatch || pair.distance === 0 ? 'badge-ok' : 'badge-warn'"
              >
                {{ pairSimilarityLabel(pair) }}
              </span>
              <span class="font-mono text-[11px] text-zinc-500">{{ pair.id }}</span>
            </div>

            <div class="grid gap-3 sm:grid-cols-2">
              <div
                v-for="side in (['left', 'right'] as const)"
                :key="side"
                class="panel-inset flex gap-3 transition-colors"
                :class="
                  isSideSelected(pair[side])
                    ? 'border-red-500/50 bg-red-500/5'
                    : pair[side].isReference
                      ? 'border-emerald-500/30 bg-emerald-500/5'
                      : ''
                "
              >
                <div class="flex h-28 w-20 shrink-0 items-center justify-center overflow-hidden rounded border border-zinc-800 bg-zinc-950">
                  <img
                    v-if="thumbnailCache[pair[side].path]"
                    :src="thumbnailCache[pair[side].path]"
                    :alt="pair[side].fileName"
                    class="h-full w-full object-contain"
                  />
                  <span v-else class="px-1 text-center text-[10px] text-zinc-600">
                    {{ t('duplicates.side.loadingThumb') }}
                  </span>
                </div>

                <div class="flex min-w-0 flex-1 flex-col justify-between gap-1.5">
                  <div class="flex flex-col gap-0.5">
                    <span class="truncate text-sm font-medium text-zinc-200" :title="pair[side].path">
                      {{ pair[side].fileName }}
                    </span>
                    <span class="truncate font-mono text-[11px] text-zinc-500" :title="pair[side].parentLabel">
                      {{ pair[side].parentLabel }}
                    </span>
                    <div class="flex flex-wrap items-center gap-1.5 pt-0.5 font-mono text-[11px] tabular-nums text-zinc-400">
                      <span>{{ pair[side].width }}×{{ pair[side].height }}</span>
                      <span>·</span>
                      <span>{{ pair[side].format }}</span>
                      <span>·</span>
                      <span>{{ formatBytes(pair[side].sizeBytes) }}</span>
                    </div>
                  </div>

                  <div>
                    <span v-if="pair[side].isReference" class="badge badge-ok">
                      {{ t('duplicates.side.referenceProtected') }}
                    </span>
                    <button
                      v-else
                      type="button"
                      class="btn btn-sm"
                      :class="isSideSelected(pair[side]) ? 'btn-danger' : ''"
                      :aria-pressed="isSideSelected(pair[side])"
                      :aria-label="t('duplicates.side.toggleTrash')"
                      :disabled="busy"
                      @click="toggleSideSelection(pair, side)"
                    >
                      {{
                        isSideSelected(pair[side])
                          ? t('duplicates.side.markedTrash')
                          : t('duplicates.side.keep')
                      }}
                    </button>
                  </div>
                </div>
              </div>
            </div>
          </div>

          <button
            v-if="remainingPairs > 0"
            type="button"
            class="btn self-center"
            @click="visibleLimit += BATCH_SIZE"
          >
            {{ t('duplicates.loadMore', { remaining: remainingPairs }) }}
          </button>
        </div>
      </template>

      <div v-else-if="!isScanning && !scanError" class="panel-inset py-8 text-center text-sm text-zinc-500">
        {{ t('duplicates.emptyState') }}
      </div>
    </div>

    <ModalDialog
      v-if="isOpen"
      :title="options.title"
      :message="options.message"
      :confirm-text="options.confirmText"
      :show-cancel="options.showCancel"
      :cancel-text="options.cancelText"
      @confirm="handleConfirm"
      @cancel="handleCancel"
    />
  </section>
</template>
