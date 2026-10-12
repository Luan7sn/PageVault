<script setup lang="ts">
import { ref, computed, onMounted, watch } from 'vue'
import type { DoujinshiInfo } from '../types/doujinshi'
import { useDirectoryScan } from '../composables/useDirectoryScan'
import { useModal } from '../composables/useModal'
import { useOperationState } from '../composables/useOperationState'
import { useSettings, numberFields, type AppSettings, type PathKey } from '../composables/useSettings'
import { open } from '@tauri-apps/plugin-dialog'
import { invoke } from '@tauri-apps/api/core'
import ModalDialog from './ModalDialog.vue'

const emit = defineEmits<{
  (e: 'select', doujinshi: DoujinshiInfo): void
}>()

const {
  rootPath,
  doujinshiList,
  isScanning,
  scanError,
  scanDirectory,
  refreshDirectory,
  getDefaultDirectory
} = useDirectoryScan()

const { isOpen, options, showModal, handleConfirm, handleCancel } = useModal()
const { settings: savedSettings, loadSettings, saveSettings } = useSettings()
const {
  runningOperation,
  progressCurrent,
  progressTotal,
  progressMessage,
  runOperation,
  takeOperationResult
} = useOperationState()

// Organizer/optimizer counters
const organizerCount = ref(0)
const optimizePending = ref(0)
const optimizeTotal = ref(0)

// Path settings
const pathFields: { key: PathKey; label: string }[] = [
  { key: 'organizerPath', label: 'Organizer' },
  { key: 'libraryPath', label: 'Library' },
  { key: 'optimizedPath', label: 'Optimized' }
]
const draftSettings = ref<AppSettings | null>(null)
const isSavingSettings = ref(false)

/** The optimizer policy fields, i.e. "Max width" and "WebP quality". */
type PolicyKey = (typeof numberFields)[number]['key']

/**
 * Policy the optimizer would use right now, i.e. the values stored on disk and
 * not the ones being edited, so the confirmation dialog cannot lie.
 */
const policySummary = computed(() => {
  const current = savedSettings.value
  if (!current) return ''

  return (
    `pages are capped at ${current.maxWidth}px of width and encoded at WebP quality ` +
    `${current.webpQuality}, with encoder effort ${current.webpMethod}` +
    (current.compactCbz
      ? '; the chapter folders are packed into .cbz'
      : '; the chapters stay as folders')
  )
})

const xmlCount = computed(() => doujinshiList.value.filter(d => d.hasExistingXml).length)
const optimizedCount = computed(() => optimizeTotal.value - optimizePending.value)

async function loadOrganizerCount() {
  try {
    const result = await invoke<{ count: number }>('count_organizer_folders')
    organizerCount.value = result.count
  } catch (err) {
    console.error('Error reading the organizer count:', err)
    organizerCount.value = 0
  }
}

async function loadOptimizeCount() {
  try {
    const result = await invoke<{ pending: number; total: number }>('count_pending_optimizations')
    optimizePending.value = result.pending
    optimizeTotal.value = result.total
  } catch (err) {
    console.error('Error reading the optimization count:', err)
    optimizePending.value = 0
    optimizeTotal.value = 0
  }
}

/** Reloads the counters shown on the tool buttons, which live on disk. */
async function refreshCounters(): Promise<void> {
  await Promise.all([loadOrganizerCount(), loadOptimizeCount()])
}

/** Refreshes the counters and the library list after a change on disk. */
async function refreshAll(): Promise<void> {
  await refreshCounters()

  const directory = rootPath.value || await getDefaultDirectory()
  if (directory) await scanDirectory(directory)
}

async function handleSelectDirectory() {
  const selected = await open({
    multiple: false,
    directory: true
  })

  if (!selected || typeof selected !== 'string') return

  await scanDirectory(selected)
}

async function handleRescan() {
  // The counters live on disk as well, so they are reloaded along with the list.
  await refreshAll()
}

function handleSelectDoujinshi(doujinshi: DoujinshiInfo) {
  emit('select', doujinshi)
}

async function handleSelectPath(key: PathKey) {
  const selected = await open({
    multiple: false,
    directory: true,
    defaultPath: draftSettings.value?.[key]
  })

  if (!selected || typeof selected !== 'string') return
  if (!draftSettings.value) return

  draftSettings.value = { ...draftSettings.value, [key]: selected }
}

/**
 * Applies a policy field, clamped to the range the app accepts. A field left
 * empty (or filled with something that is not a number) keeps the value it had,
 * and the input shows it again.
 */
function handleNumberChange(key: PolicyKey, event: Event) {
  const input = event.target as HTMLInputElement
  const current = draftSettings.value
  const field = numberFields.find(candidate => candidate.key === key)

  if (!current || !field) return

  const parsed = Math.round(Number(input.value))

  if (!Number.isFinite(parsed) || parsed <= 0) {
    input.value = String(current[key])
    return
  }

  const value = Math.min(field.max, Math.max(field.min, parsed))
  input.value = String(value)

  // One indexed write covers the three counters: they all hold a number.
  const next: AppSettings = { ...current }
  next[key] = value

  draftSettings.value = next
}

/** Applies the packing checkbox, which needs no clamping: a checkbox is boolean. */
function handleCompactCbzChange(event: Event) {
  const input = event.target as HTMLInputElement
  const current = draftSettings.value

  if (!current) return

  draftSettings.value = { ...current, compactCbz: input.checked }
}

async function handleSaveSettings() {
  if (!draftSettings.value) return

  isSavingSettings.value = true
  const previous = savedSettings.value ? { ...savedSettings.value } : null

  try {
    const nextSettings = { ...draftSettings.value }
    await saveSettings(nextSettings)
    draftSettings.value = nextSettings
    await refreshCounters()

    const policyChanged =
      previous !== null &&
      (previous.maxWidth !== nextSettings.maxWidth ||
        previous.webpQuality !== nextSettings.webpQuality ||
        previous.webpMethod !== nextSettings.webpMethod)

    const packingChanged = previous !== null && previous.compactCbz !== nextSettings.compactCbz

    await showModal({
      title: 'Settings saved',
      message:
        `Library folder:\n${nextSettings.libraryPath}\n\n` +
        `Optimizer: pages are capped at ${nextSettings.maxWidth}px of width and encoded ` +
        `at WebP quality ${nextSettings.webpQuality} with encoder effort ` +
        `${nextSettings.webpMethod}.` +
        (nextSettings.compactCbz
          ? '\n\nChapters are packed into .cbz at the end of the next optimization.'
          : '\n\nChapters stay as folders in the optimized folder.') +
        (policyChanged
          ? '\n\nThe next optimization rebuilds every doujinshi, because the optimized folder ' +
            'was produced with the previous values.'
          : packingChanged
            ? '\n\nThe pages are already converted, so the next run only rearranges the chapters.'
            : '')
    })
    await scanDirectory(nextSettings.libraryPath)
  } catch (err) {
    console.error('Error saving the settings:', err)
    await showModal({ title: 'Error', message: String(err) })
  } finally {
    isSavingSettings.value = false
  }
}

async function handleOrganize() {
  const confirmed = await showModal({
    title: 'Organize Doujinshi',
    message: `${organizerCount.value} doujinshi found in the Organizer folder.\n\nThis will organize them (create the cover and the Chapter 1 folder) and move them to the library.\n\nFolders that already exist in the library are kept, the new one is moved as "name (2)".\n\nProceed?`,
    showCancel: true,
    confirmText: 'Organize'
  })
  if (!confirmed) return

  // The outcome and the refresh are handled by `reportFinishedOperation`, which
  // also covers the case where the user leaves this screen mid operation.
  await runOperation('organize', () => invoke<string>('run_organize'))
}

async function handleOptimize() {
  const policy = policySummary.value
  const confirmed = await showModal({
    title: 'Optimize Images',
    message:
      'This will optimize all images in the library and save them to the optimized folder.\n\n' +
      'Original files are preserved and already optimized folders are skipped.\n\n' +
      (policy ? `Settings: ${policy}.\n\n` : '') +
      'Pages are encoded again, exactly like the original script, and the result is ' +
      'written whether or not it is smaller than the source. A page that is already a ' +
      'WebP the width cap would not touch is kept as it is.\n\n' +
      'Proceed?',
    showCancel: true,
    confirmText: 'Optimize'
  })
  if (!confirmed) return

  await runOperation('optimize', () => invoke<string>('run_optimize'))
}

/**
 * Reports an operation that finished while this screen was off and refreshes
 * whatever it changed. The result is consumed, so it is shown only once.
 */
async function reportFinishedOperation(): Promise<void> {
  const result = takeOperationResult()
  if (!result) return

  await showModal(
    result.ok
      ? { title: 'Finished', message: result.message }
      : { title: 'Error', message: result.message }
  )

  // Organizing moves folders in and out of the library, while the optimizer only
  // writes to the optimized folder, so only the counters change there.
  if (result.operation === 'optimize') {
    await refreshCounters()
    return
  }

  await refreshAll()
}

// The progress listeners live in `useOperationState`, so an operation that is
// still running when this screen comes back shows up right away.
watch(runningOperation, async (current, previous) => {
  if (previous === null || current !== null) return

  await reportFinishedOperation()
})

onMounted(async () => {
  try {
    const settings = await loadSettings()
    draftSettings.value = { ...settings }
  } catch (err) {
    console.error('Error loading the settings:', err)
  }

  await refreshCounters()

  // An operation may have finished while the editor was open; its outcome is
  // reported before the library is refreshed.
  await reportFinishedOperation()

  const directory = rootPath.value || await getDefaultDirectory()
  if (!directory) return

  // The first visit needs the visible loading state; coming back from the editor
  // revalidates in the background, so the list never flashes.
  if (doujinshiList.value.length === 0) {
    await scanDirectory(directory)
  } else {
    await refreshDirectory(directory)
  }
})
</script>
<template>
  <section class="panel fade-in">
    <div class="flex flex-col gap-4">
      <!-- Header with buttons -->
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="section-title">Directory Scanner</h2>
        <div class="flex flex-wrap items-center gap-2">
          <button
            type="button"
            class="btn btn-sm"
            @click="handleRescan"
            :disabled="isScanning || runningOperation !== null"
          >
            {{ isScanning ? 'Scanning...' : 'Rescan' }}
          </button>
          <button
            type="button"
            class="btn btn-primary"
            @click="handleSelectDirectory"
            :disabled="isScanning || runningOperation !== null"
          >
            Select Directory
          </button>
        </div>
      </div>

      <!-- Path settings -->
      <details class="panel-inset">
        <summary class="cursor-pointer text-sm font-semibold text-zinc-200 marker:text-zinc-600">Folders and optimizer</summary>
        <div class="flex flex-col gap-2 mt-3">
          <div
            v-for="field in pathFields"
            :key="field.key"
            class="flex flex-col sm:flex-row sm:items-center gap-2"
          >
            <span class="sm:w-24 shrink-0 text-sm text-zinc-400">{{ field.label }}</span>
            <input
              type="text"
              readonly
              class="field-path flex-1 min-w-0"
              :value="draftSettings?.[field.key] ?? ''"
              :title="draftSettings?.[field.key] ?? ''"
            >
            <button
              type="button"
              class="btn btn-sm"
              @click="handleSelectPath(field.key)"
            >
              Change
            </button>
          </div>

          <!-- Optimizer policy. The values are clamped on the Rust side too, so
               a hand edited settings.json cannot break the optimizer. -->
          <template v-if="draftSettings">
            <div
              v-for="field in numberFields"
              :key="field.key"
              class="flex flex-col sm:flex-row sm:items-center gap-2"
            >
              <span class="sm:w-24 shrink-0 text-sm text-zinc-400">{{ field.label }}</span>
              <input
                type="number"
                :min="field.min"
                :max="field.max"
                :step="field.step"
                class="w-32 shrink-0"
                :value="draftSettings?.[field.key] ?? ''"
                @change="handleNumberChange(field.key, $event)"
              >
              <span class="field-hint">{{ field.hint }}</span>
            </div>
            <!-- Chapters are packed into .cbz the way the original script did it;
                 turning it off keeps the pages as folders the reader also reads. -->
            <div class="flex flex-col sm:flex-row sm:items-center gap-2">
              <span class="sm:w-24 shrink-0 text-sm text-zinc-400">Chapters</span>
              <label class="flex items-center gap-2 text-sm text-zinc-300">
                <input
                  type="checkbox"
                  class="shrink-0"
                  :checked="draftSettings.compactCbz"
                  @change="handleCompactCbzChange"
                >
                Pack into .cbz
              </label>
              <span class="field-hint">
                chapter folders are zipped into .cbz and deleted from the optimized folder
              </span>
            </div>
          </template>

          <div class="flex justify-end">
            <button
              type="button"
              class="btn btn-sm btn-primary"
              :disabled="isSavingSettings || !draftSettings"
              @click="handleSaveSettings"
            >
              {{ isSavingSettings ? 'Saving...' : 'Save settings' }}
            </button>
          </div>
        </div>
      </details>

      <!-- Tool buttons -->
      <div class="flex flex-wrap gap-2">
        <button
          type="button"
          class="btn btn-sm btn-organize"
          @click="handleOrganize"
          :disabled="runningOperation !== null"
        >
          {{ runningOperation === 'organize' ? 'Organizing...' : `Organize (${organizerCount})` }}
        </button>
        <button
          type="button"
          class="btn btn-sm btn-optimize"
          @click="handleOptimize"
          :disabled="runningOperation !== null"
        >
          {{ runningOperation === 'optimize' ? 'Optimizing...' : `Optimize Images (${optimizedCount}/${optimizeTotal})` }}
        </button>
      </div>

      <!-- Progress bar -->
      <div v-if="runningOperation" class="panel-inset">
        <div class="flex justify-between text-sm mb-1">
          <span class="text-zinc-300">{{ progressMessage }}</span>
          <span class="font-mono text-zinc-400" v-if="progressTotal > 0">{{ progressCurrent }}/{{ progressTotal }}</span>
        </div>
        <div class="progress-track" v-if="progressTotal > 0">
          <div
            class="progress-fill"
            :style="{ width: `${(progressCurrent / progressTotal) * 100}%` }"
          ></div>
        </div>
      </div>

      <!-- Error -->
      <article class="rounded-control border border-red-500/30 bg-red-500/10 text-red-300" v-if="scanError">
        <div class="p-3 text-sm">{{ scanError }}</div>
      </article>

      <!-- Loading -->
      <div v-if="isScanning" class="py-8 text-center">
        <p class="text-zinc-400">Scanning directory...</p>
      </div>

      <!-- Doujinshi list -->
      <div v-else-if="rootPath" class="flex flex-col gap-2">
        <p class="text-sm text-zinc-400">
          Directory: <span class="font-mono break-all text-zinc-300">{{ rootPath }}</span>
        </p>
        <div class="mb-2 flex items-center gap-2 font-mono text-sm text-zinc-400">
          <span>{{ doujinshiList.length }} doujinshi found</span>
          <span class="text-zinc-700">|</span>
          <span>
            XML: <span class="font-mono text-emerald-400">{{ xmlCount }}</span>/<span class="font-mono text-zinc-400">{{ doujinshiList.length }}</span>
          </span>
        </div>

        <div
          v-for="doujinshi in doujinshiList"
          :key="doujinshi.path"
          class="row-card row-card-interactive flex items-center justify-between"
          @click="handleSelectDoujinshi(doujinshi)"
        >
          <div class="flex flex-col gap-1">
            <span class="font-semibold text-zinc-100">{{ doujinshi.name }}</span>
            <div class="flex flex-wrap items-center gap-4 font-mono text-xs text-zinc-500">
              <span>{{ doujinshi.chapters.length }} chapter(s)</span>
              <span>{{ doujinshi.totalPages }} page(s)</span>
              <span v-if="doujinshi.hasExistingXml" class="badge badge-ok">✓ XML</span>
              <span v-else class="badge badge-warn">✗ No XML</span>
              <span v-if="doujinshi.coverPath" class="badge badge-ok">✓ Cover</span>
              <span v-else class="badge badge-warn">✗ No Cover</span>
            </div>
          </div>
          <button
            type="button"
            class="btn btn-sm btn-primary"
            @click.stop="handleSelectDoujinshi(doujinshi)"
          >
            Edit
          </button>
        </div>
      </div>

      <!-- Empty state -->
      <div v-else class="py-8 text-center">
        <p class="text-zinc-400">Select a directory to get started.</p>
      </div>
    </div>
  </section>

  <!-- Modal Dialog -->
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
</template>
