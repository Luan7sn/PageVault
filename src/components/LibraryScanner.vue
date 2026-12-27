<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted, watch } from 'vue'
import type { SeriesInfo } from '../types/series'
import { useDirectoryScan, type LibraryFilter } from '../composables/useDirectoryScan'
import { useI18n } from '../composables/useI18n'
import { useModal } from '../composables/useModal'
import { useOperationState } from '../composables/useOperationState'
import { useIntegrityCheck } from '../composables/useIntegrityCheck'
import { useBatchQueue } from '../composables/useBatchQueue'
import {
  useSettings,
  clampPolicyNumber,
  metadataTargetOptions,
  numberFields,
  outputFormatOptions,
  type AppSettings,
  type CustomPreset,
  type MetadataTarget,
  type NumericPolicyKey,
  type OutputFormat,
  type PathKey
} from '../composables/useSettings'
import {
  DEVICE_PRESETS,
  applyCustomPreset,
  applyDevicePreset,
  createCustomPreset,
  matchesCustomPreset,
  matchesDevicePreset,
  type DevicePreset
} from '../utils/presets'
import type { MessageKey } from '../i18n/en'
import { open } from '@tauri-apps/plugin-dialog'
import { invoke } from '@tauri-apps/api/core'
import { formatBytes } from '../utils/format'
import { SUPPORT_LINKS } from '../data/support'
import ModalDialog from './ModalDialog.vue'
import WorkflowPipelineBar from './WorkflowPipelineBar.vue'
import ExtractModal, { type ExtractCount } from './ExtractModal.vue'
import ExportCbzModal from './ExportCbzModal.vue'
import OrganizeDryRunModal, {
  type OrganizePreview,
  type OrganizeRunOptions
} from './OrganizeDryRunModal.vue'
import BatchMetadataModal from './BatchMetadataModal.vue'
import LibraryDashboard, { type OptimizationSavingsSummary } from './LibraryDashboard.vue'
import SavingsSimulatorModal from './SavingsSimulatorModal.vue'
import BatchQueueModal from './BatchQueueModal.vue'

const emit = defineEmits<{
  (e: 'select', series: SeriesInfo): void
  (e: 'check-integrity', path: string): void
}>()

const { t } = useI18n()

const {
  rootPath,
  seriesList,
  isScanning,
  isRefreshing,
  scanError,
  searchQuery,
  activeFilter,
  clearFilters,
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
const { report: integrityReport } = useIntegrityCheck()
const { isQueueRunning, activeOrPendingCount } = useBatchQueue()

// Organizer/optimizer counters
const extractCount = ref(0)
const organizerCount = ref(0)
const optimizePending = ref(0)
const optimizeTotal = ref(0)
const savingsSummary = ref<OptimizationSavingsSummary | null>(null)
const jxlAvailable = ref<boolean | null>(null)
const isCancelling = ref(false)
const customPresetName = ref('')
const settingsDetailsRef = ref<HTMLDetailsElement | null>(null)
const searchInputRef = ref<HTMLInputElement | null>(null)
const showSimulator = ref(false)
const showBatchQueue = ref(false)
const showExportCbzModal = ref(false)

// Extractor modal & quick menu
const showExtractModal = ref(false)
const extractInitialMode = ref<'inbox' | 'custom'>('inbox')
const extractCustomPath = ref('')
const showExtractMenu = ref(false)
const extractMenuRef = ref<HTMLElement | null>(null)

function handleDocumentClick(event: MouseEvent) {
  if (!showExtractMenu.value || !extractMenuRef.value) return
  if (!(event.target instanceof Node) || !extractMenuRef.value.contains(event.target)) {
    showExtractMenu.value = false
  }
}

// Organize Dry-Run preview modal
const showOrganizePreview = ref(false)
const organizePreview = ref<OrganizePreview | null>(null)
const organizePreviewLoading = ref(false)
const organizePreviewError = ref<string | null>(null)

// Batch selection & metadata editing
const batchMode = ref(false)
const selectedPaths = ref<string[]>([])
const showBatchModal = ref(false)

const selectedSeriesList = computed(() => {
  const set = new Set(selectedPaths.value)
  return seriesList.value.filter(s => set.has(s.path))
})

function toggleBatchMode() {
  batchMode.value = !batchMode.value
  if (!batchMode.value) selectedPaths.value = []
}

function toggleSeriesSelection(path: string) {
  if (selectedPaths.value.includes(path)) {
    selectedPaths.value = selectedPaths.value.filter(p => p !== path)
  } else {
    selectedPaths.value = [...selectedPaths.value, path]
  }
}

function selectAllVisible() {
  selectedPaths.value = filteredSeries.value.map(s => s.path)
}

function clearBatchSelection() {
  selectedPaths.value = []
}

async function handleBatchApplied() {
  const directory = rootPath.value || await getDefaultDirectory()
  if (directory) await refreshDirectory(directory)
}

// Path settings
const pathFields: { key: PathKey; labelKey: MessageKey }[] = [
  { key: 'organizerPath', labelKey: 'scanner.path.organizer' },
  { key: 'libraryPath', labelKey: 'scanner.path.library' },
  { key: 'optimizedPath', labelKey: 'scanner.path.optimized' }
]
const draftSettings = ref<AppSettings | null>(null)
const isSavingSettings = ref(false)

const visibleNumberFields = computed(() => {
  const format = draftSettings.value?.outputFormat ?? 'webp'
  return numberFields.filter(field => !field.format || field.format === format)
})

const selectedFormatOption = computed(() => {
  const format = draftSettings.value?.outputFormat ?? 'webp'
  return outputFormatOptions.find(option => option.value === format) ?? outputFormatOptions[0]
})

function formatPolicyDescription(current: AppSettings): string {
  const base = current.maxWidth === 0
    ? t('scanner.policy.originalWidth')
    : t('scanner.policy.cappedWidth', { width: current.maxWidth })

  const codec = (() => {
    switch (current.outputFormat) {
      case 'avif':
        return `AVIF (q ${current.avifQuality}, speed ${current.avifSpeed})`
      case 'jxl':
        return `JPEG XL (q ${current.jxlQuality}, effort ${current.jxlEffort}${
          current.jxlLosslessJpeg ? ', lossless JPEG' : ''
        })`
      default:
        return `WebP (q ${current.webpQuality}, effort ${current.webpMethod})`
    }
  })()

  const grayscale = current.grayscale ? t('scanner.policy.grayscaleSuffix') : ''
  const packing = current.compactCbz
    ? t('scanner.policy.packCbz')
    : t('scanner.policy.keepFolders')

  return `${base} — ${codec}${grayscale}${packing}`
}

/**
 * Policy the optimizer would use right now, i.e. the values stored on disk and
 * not the ones being edited, so the confirmation dialog cannot lie.
 */
const policySummary = computed(() => {
  const current = savedSettings.value
  if (!current) return ''
  return formatPolicyDescription(current)
})

const xmlCount = computed(() => seriesList.value.filter(d => d.hasExistingXml).length)
const noXmlCount = computed(() => seriesList.value.length - xmlCount.value)
const noCoverCount = computed(() => seriesList.value.filter(d => !d.coverPath).length)
const optimizedCount = computed(() => optimizeTotal.value - optimizePending.value)

const quickFilters = computed<{ key: LibraryFilter; label: string; count: number }[]>(() => [
  { key: 'all', label: t('scanner.filter.all'), count: seriesList.value.length },
  { key: 'no-xml', label: t('scanner.filter.noXml'), count: noXmlCount.value },
  { key: 'no-cover', label: t('scanner.filter.noCover'), count: noCoverCount.value }
])

const hasActiveFilter = computed(
  () => searchQuery.value.trim().length > 0 || activeFilter.value !== 'all'
)

const filteredSeries = computed(() => {
  const query = searchQuery.value.trim().toLowerCase()

  return seriesList.value.filter(item => {
    if (activeFilter.value === 'no-xml' && item.hasExistingXml) return false
    if (activeFilter.value === 'no-cover' && item.coverPath !== null) return false
    if (query && !item.name.toLowerCase().includes(query)) return false
    return true
  })
})

async function loadExtractCount() {
  try {
    const result = await invoke<ExtractCount>('count_extractable_archives', { path: null })
    extractCount.value = result.count
  } catch (err) {
    console.error('Error reading the extractable archive count:', err)
    extractCount.value = 0
  }
}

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

async function loadJxlAvailability() {
  try {
    jxlAvailable.value = await invoke<boolean>('check_jxl_available')
  } catch (err) {
    console.error('Error checking cjxl availability:', err)
    jxlAvailable.value = false
  }
}

async function loadSavingsSummary() {
  try {
    savingsSummary.value = await invoke<OptimizationSavingsSummary>('get_optimization_savings')
  } catch (err) {
    console.error('Error reading optimization savings:', err)
    savingsSummary.value = null
  }
}

/** Reloads the counters shown on the tool buttons, which live on disk. */
async function refreshCounters(): Promise<void> {
  await Promise.all([
    loadExtractCount(),
    loadOrganizerCount(),
    loadOptimizeCount(),
    loadSavingsSummary()
  ])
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
  await refreshAll()
}

function handleSelectSeries(series: SeriesInfo) {
  if (batchMode.value) {
    toggleSeriesSelection(series.path)
    return
  }
  emit('select', series)
}

function handleCheckIntegrity() {
  const target = rootPath.value || savedSettings.value?.libraryPath || ''
  emit('check-integrity', target)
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

function handleApplyDevicePreset(preset: DevicePreset) {
  if (!draftSettings.value) return
  draftSettings.value = applyDevicePreset(draftSettings.value, preset)
}

function handleApplyCustomPreset(preset: CustomPreset) {
  if (!draftSettings.value) return
  draftSettings.value = applyCustomPreset(draftSettings.value, preset)
}

async function handleSaveCustomPreset() {
  const current = draftSettings.value
  const name = customPresetName.value.trim()
  if (!current || !name) return

  const created = createCustomPreset(name, current)
  const nextSettings: AppSettings = {
    ...current,
    customPresets: [...current.customPresets, created]
  }
  draftSettings.value = nextSettings
  customPresetName.value = ''

  try {
    const saved = await saveSettings(nextSettings)
    draftSettings.value = { ...saved }
  } catch (err) {
    console.error('Error saving custom preset:', err)
  }
}

async function handleDeleteCustomPreset(id: string) {
  const current = draftSettings.value
  if (!current) return

  const nextSettings: AppSettings = {
    ...current,
    customPresets: current.customPresets.filter(preset => preset.id !== id)
  }
  draftSettings.value = nextSettings

  try {
    const saved = await saveSettings(nextSettings)
    draftSettings.value = { ...saved }
  } catch (err) {
    console.error('Error deleting custom preset:', err)
  }
}

function handleOutputFormatChange(event: Event) {
  const select = event.target as HTMLSelectElement
  const current = draftSettings.value
  if (!current) return

  const value = select.value as OutputFormat
  if (value !== 'webp' && value !== 'avif' && value !== 'jxl') return

  draftSettings.value = { ...current, outputFormat: value }
}

/**
 * Applies a policy field, clamped to the range the app accepts. Allows `0`
 * for `maxWidth` (Original), `webpMethod`, and `avifSpeed`.
 */
function handleNumberChange(key: NumericPolicyKey, event: Event) {
  const input = event.target as HTMLInputElement
  const current = draftSettings.value
  if (!current) return

  const raw = input.value.trim()
  const parsed = Math.round(Number(raw))

  if (raw === '' || !Number.isFinite(parsed)) {
    input.value = String(current[key])
    return
  }

  const value = clampPolicyNumber(key, parsed)
  input.value = String(value)

  draftSettings.value = { ...current, [key]: value }
}

function handleJxlLosslessJpegChange(event: Event) {
  const input = event.target as HTMLInputElement
  const current = draftSettings.value
  if (!current) return

  draftSettings.value = { ...current, jxlLosslessJpeg: input.checked }
}

function handleGrayscaleChange(event: Event) {
  const input = event.target as HTMLInputElement
  const current = draftSettings.value
  if (!current) return

  draftSettings.value = { ...current, grayscale: input.checked }
}

/** Applies the packing checkbox, which needs no clamping: a checkbox is boolean. */
function handleCompactCbzChange(event: Event) {
  const input = event.target as HTMLInputElement
  const current = draftSettings.value

  if (!current) return

  draftSettings.value = { ...current, compactCbz: input.checked }
}

function handleMetadataTargetChange(event: Event) {
  const select = event.target as HTMLSelectElement
  const current = draftSettings.value
  if (!current) return

  const value = select.value as MetadataTarget
  if (value !== 'mihon' && value !== 'komga' && value !== 'hybrid') return

  draftSettings.value = { ...current, metadataTarget: value }
}

function hasActivePolicyChanged(previous: AppSettings | null, next: AppSettings): boolean {
  if (!previous) return false
  if (
    previous.outputFormat !== next.outputFormat ||
    previous.maxWidth !== next.maxWidth ||
    previous.grayscale !== next.grayscale
  ) {
    return true
  }

  switch (next.outputFormat) {
    case 'avif':
      return previous.avifQuality !== next.avifQuality || previous.avifSpeed !== next.avifSpeed
    case 'jxl':
      return (
        previous.jxlQuality !== next.jxlQuality ||
        previous.jxlEffort !== next.jxlEffort ||
        previous.jxlLosslessJpeg !== next.jxlLosslessJpeg
      )
    default:
      return previous.webpQuality !== next.webpQuality || previous.webpMethod !== next.webpMethod
  }
}

async function handleSaveSettings() {
  if (!draftSettings.value) return

  isSavingSettings.value = true
  const previous = savedSettings.value ? { ...savedSettings.value } : null

  try {
    const saved = await saveSettings({ ...draftSettings.value })
    draftSettings.value = { ...saved }
    await refreshCounters()

    const policyChanged = hasActivePolicyChanged(previous, saved)
    const packingChanged = previous !== null && previous.compactCbz !== saved.compactCbz
    const extra = policyChanged
      ? t('scanner.modal.policyChangedExtra')
      : packingChanged
        ? t('scanner.modal.packingChangedExtra')
        : ''

    await showModal({
      title: t('scanner.modal.settingsSavedTitle'),
      message: t('scanner.modal.settingsSavedBody', {
        libraryPath: saved.libraryPath,
        policy: formatPolicyDescription(saved),
        extra
      })
    })
    await scanDirectory(saved.libraryPath)
  } catch (err) {
    console.error('Error saving the settings:', err)
    await showModal({ title: t('common.error'), message: String(err) })
  } finally {
    isSavingSettings.value = false
  }
}

function handleOpenExtractModal(mode: 'inbox' | 'custom' = 'inbox', customPath = '') {
  showExtractMenu.value = false
  extractInitialMode.value = mode
  extractCustomPath.value = customPath
  showExtractModal.value = true
}

async function handleOpenExtractFolder() {
  showExtractMenu.value = false
  const selected = await open({
    multiple: false,
    directory: true,
    defaultPath: savedSettings.value?.organizerPath
  })

  if (!selected || typeof selected !== 'string') return
  handleOpenExtractModal('custom', selected)
}

async function handleConfirmExtract(payload: { targetPath: string | null; moveToTrash: boolean }) {
  showExtractModal.value = false
  await runOperation('extract', () =>
    invoke<string>('run_extract', {
      targetPath: payload.targetPath,
      moveToTrash: payload.moveToTrash
    })
  )
}

async function handleOpenOrganizePreview() {
  showExtractMenu.value = false
  showOrganizePreview.value = true
  organizePreviewLoading.value = true
  organizePreviewError.value = null
  organizePreview.value = null

  try {
    organizePreview.value = await invoke<OrganizePreview>('preview_organize')
  } catch (err) {
    console.error('Error previewing organize:', err)
    organizePreviewError.value = err instanceof Error ? err.message : String(err)
  } finally {
    organizePreviewLoading.value = false
  }
}

async function handleConfirmOrganize(options: OrganizeRunOptions) {
  showOrganizePreview.value = false
  await runOperation('organize', () => invoke<string>('run_organize', { options }))
}

function handleToggleSettings() {
  if (!settingsDetailsRef.value) return
  settingsDetailsRef.value.open = !settingsDetailsRef.value.open
}

async function handleOptimize() {
  const policy = policySummary.value
  const policyLine = policy ? t('scanner.modal.optimizeSettingsLine', { policy }) : ''
  const confirmed = await showModal({
    title: t('scanner.modal.optimizeTitle'),
    message: t('scanner.modal.optimizeBody', { policyLine }),
    showCancel: true,
    confirmText: t('scanner.modal.optimizeConfirm')
  })
  if (!confirmed) return

  await runOperation('optimize', () => invoke<string>('run_optimize'))
}

async function handleCancelActiveOperation() {
  if (isCancelling.value) return
  if (runningOperation.value !== 'optimize' && runningOperation.value !== 'export') return

  isCancelling.value = true
  try {
    const command = runningOperation.value === 'export' ? 'cancel_export_cbz' : 'cancel_optimize'
    await invoke(command)
  } catch (err) {
    console.error('Error cancelling operation:', err)
    isCancelling.value = false
  }
}

async function handleConfirmExportCbz(payload: {
  destinationPath: string | null
  overwriteExisting: boolean
}) {
  showExportCbzModal.value = false
  const sourcePath =
    rootPath.value && rootPath.value !== savedSettings.value?.libraryPath
      ? rootPath.value
      : null

  await runOperation('export', () =>
    invoke<string>('run_export_cbz', {
      destinationPath: payload.destinationPath,
      overwriteExisting: payload.overwriteExisting,
      sourcePath
    })
  )
}

async function handleSelectSimulatedCodec(format: OutputFormat) {
  const current = draftSettings.value ?? savedSettings.value
  if (!current) return

  const nextSettings: AppSettings = { ...current, outputFormat: format }
  draftSettings.value = nextSettings
  try {
    const saved = await saveSettings(nextSettings)
    draftSettings.value = { ...saved }
    await refreshCounters()
  } catch (err) {
    console.error('Error applying simulated codec:', err)
  }
  showSimulator.value = false
}

/**
 * Reports an operation that finished while this screen was off and refreshes
 * whatever it changed. The result is consumed, so it is shown only once.
 */
async function reportFinishedOperation(): Promise<void> {
  const result = takeOperationResult()
  if (!result) return

  if (result.operation === 'optimize' || result.operation === 'export') {
    await refreshCounters()
  }

  if (!isQueueRunning.value) {
    const showGratitude =
      result.ok &&
      result.operation === 'optimize' &&
      !result.message.toLowerCase().includes('cancelled') &&
      !(savedSettings.value?.hideSupportLinks ?? false) &&
      savingsSummary.value !== null &&
      savingsSummary.value.savedBytes > 0

    const supportNote = showGratitude && savingsSummary.value
      ? t('scanner.modal.optimizeSupportNote', {
          saved: formatBytes(savingsSummary.value.savedBytes),
          percent: savingsSummary.value.savedPercent.toFixed(1)
        })
      : undefined

    const supportActions = showGratitude
      ? [
          { label: t('support.kofi'), url: SUPPORT_LINKS.kofi },
          { label: t('support.githubSponsors'), url: SUPPORT_LINKS.githubSponsors }
        ]
      : undefined

    await showModal(
      result.ok
        ? { title: t('common.finished'), message: result.message, supportNote, supportActions }
        : { title: t('common.error'), message: result.message }
    )
  }

  if (result.operation !== 'optimize' && result.operation !== 'export') {
    await refreshAll()
  }
}

defineExpose({
  focusSearch: () => searchInputRef.value?.focus(),
  rescan: handleRescan,
  selectDirectory: handleSelectDirectory,
  openSimulator: () => { showSimulator.value = true },
  openQueue: () => { showBatchQueue.value = true },
  openExtractForPath: (path: string) => handleOpenExtractModal('custom', path),
  scanDroppedDirectory: (path: string) => scanDirectory(path),
  hasOpenSubmodal: () =>
    isOpen.value ||
    showExtractMenu.value ||
    showExtractModal.value ||
    showExportCbzModal.value ||
    showOrganizePreview.value ||
    showBatchModal.value ||
    showSimulator.value ||
    showBatchQueue.value,
  closeTopSubmodal: () => {
    if (showExtractMenu.value) showExtractMenu.value = false
    else if (showSimulator.value) showSimulator.value = false
    else if (showBatchQueue.value) showBatchQueue.value = false
    else if (showBatchModal.value) showBatchModal.value = false
    else if (showOrganizePreview.value) showOrganizePreview.value = false
    else if (showExportCbzModal.value) showExportCbzModal.value = false
    else if (showExtractModal.value) showExtractModal.value = false
  }
})

watch(runningOperation, async (current, previous) => {
  if (current === null) isCancelling.value = false
  if (previous === null || current !== null) return

  await reportFinishedOperation()
})

onMounted(async () => {
  window.addEventListener('click', handleDocumentClick, true)
  try {
    const settings = await loadSettings()
    draftSettings.value = { ...settings }
  } catch (err) {
    console.error('Error loading the settings:', err)
  }

  await Promise.all([refreshCounters(), loadJxlAvailability()])

  await reportFinishedOperation()

  const directory = rootPath.value || await getDefaultDirectory()
  if (!directory) return

  if (seriesList.value.length === 0) {
    await scanDirectory(directory)
  } else {
    await refreshDirectory(directory)
  }
})

onUnmounted(() => {
  window.removeEventListener('click', handleDocumentClick, true)
})
</script>
<template>
  <section class="panel fade-in">
    <div class="flex flex-col gap-4">
      <!-- Header with buttons -->
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="section-title">{{ t('scanner.title') }}</h2>
        <div class="flex flex-wrap items-center gap-2">
          <button
            type="button"
            class="btn btn-sm"
            @click="handleCheckIntegrity"
            :disabled="isScanning || isRefreshing || runningOperation !== null"
          >
            {{ t('scanner.checkIntegrity') }}
          </button>
          <button
            type="button"
            class="btn btn-sm"
            @click="handleRescan"
            :disabled="isScanning || isRefreshing || runningOperation !== null"
          >
            {{ isScanning ? t('scanner.scanning') : isRefreshing ? t('scanner.refreshing') : t('scanner.rescan') }}
          </button>
          <button
            type="button"
            class="btn btn-primary"
            @click="handleSelectDirectory"
            :disabled="isScanning || isRefreshing || runningOperation !== null"
          >
            {{ t('scanner.selectDirectory') }}
          </button>
        </div>
      </div>

      <!-- Core workflow pipeline -->
      <WorkflowPipelineBar
        :series-count="seriesList.length"
        :organizer-count="organizerCount"
        :extract-count="extractCount"
        :optimized-count="optimizedCount"
        :optimize-total="optimizeTotal"
        :compact-cbz="savedSettings?.compactCbz ?? true"
        :output-format="savedSettings?.outputFormat ?? 'webp'"
        :busy="isScanning || isRefreshing || runningOperation !== null"
        @scan="handleRescan"
        @organize="handleOpenOrganizePreview"
        @optimize="handleOptimize"
        @export-cbz="showExportCbzModal = true"
        @toggle-settings="handleToggleSettings"
      />

      <!-- Library Health Dashboard -->
      <LibraryDashboard
        v-if="seriesList.length > 0 || savingsSummary !== null"
        :series-list="seriesList"
        :savings="savingsSummary"
        :integrity-report="integrityReport"
        :active-filter="activeFilter"
        @filter-select="activeFilter = $event"
        @check-integrity="handleCheckIntegrity"
        @open-simulator="showSimulator = true"
      />

      <!-- Path & optimizer settings -->
      <details ref="settingsDetailsRef" class="panel-inset">
        <summary class="cursor-pointer text-sm font-semibold text-zinc-200 marker:text-zinc-600">{{ t('scanner.settingsSummary') }}</summary>
        <div class="flex flex-col gap-3 mt-3">
          <div
            v-for="field in pathFields"
            :key="field.key"
            class="flex flex-col sm:flex-row sm:items-center gap-2"
          >
            <span class="sm:w-28 shrink-0 text-sm text-zinc-400">{{ t(field.labelKey) }}</span>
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
              {{ t('common.change') }}
            </button>
          </div>

          <template v-if="draftSettings">
            <!-- Device presets -->
            <div class="flex flex-col sm:flex-row sm:items-start gap-2 border-t border-zinc-800/60 pt-3">
              <span class="sm:w-28 shrink-0 text-sm text-zinc-400 sm:pt-1">{{ t('scanner.presets.deviceLabel') }}</span>
              <div class="flex flex-wrap gap-1.5 flex-1">
                <button
                  v-for="preset in DEVICE_PRESETS"
                  :key="preset.id"
                  type="button"
                  class="filter-pill"
                  :class="{ 'filter-pill-active': matchesDevicePreset(draftSettings, preset) }"
                  :data-preset-id="preset.id"
                  @click="handleApplyDevicePreset(preset)"
                >
                  {{ t(preset.labelKey) }}
                </button>
              </div>
            </div>

            <!-- Custom presets -->
            <div class="flex flex-col sm:flex-row sm:items-start gap-2">
              <span class="sm:w-28 shrink-0 text-sm text-zinc-400 sm:pt-1">{{ t('scanner.presets.customLabel') }}</span>
              <div class="flex flex-col gap-2 flex-1">
                <div v-if="draftSettings.customPresets.length > 0" class="flex flex-wrap gap-1.5">
                  <div
                    v-for="preset in draftSettings.customPresets"
                    :key="preset.id"
                    class="inline-flex items-center rounded-control border text-xs transition-colors"
                    :class="matchesCustomPreset(draftSettings, preset)
                      ? 'border-accent/50 bg-accent/15 text-accent-soft'
                      : 'border-zinc-800 bg-zinc-950/50 text-zinc-300'"
                  >
                    <button
                      type="button"
                      class="px-2.5 py-1 font-medium cursor-pointer"
                      @click="handleApplyCustomPreset(preset)"
                    >
                      {{ preset.name }}
                    </button>
                    <button
                      type="button"
                      class="px-1.5 py-1 text-zinc-500 hover:text-red-300 cursor-pointer"
                      :aria-label="t('scanner.presets.deletePreset', { name: preset.name })"
                      @click="handleDeleteCustomPreset(preset.id)"
                    >
                      ×
                    </button>
                  </div>
                </div>
                <div class="flex items-center gap-2">
                  <input
                    v-model="customPresetName"
                    type="text"
                    class="max-w-xs"
                    :placeholder="t('scanner.presets.customPlaceholder')"
                  >
                  <button
                    type="button"
                    class="btn btn-sm shrink-0"
                    :disabled="!customPresetName.trim()"
                    @click="handleSaveCustomPreset"
                  >
                    {{ t('scanner.presets.savePreset') }}
                  </button>
                </div>
              </div>
            </div>

            <div class="flex flex-col sm:flex-row sm:items-center gap-2 border-t border-zinc-800/60 pt-3">
              <label for="output-format" class="sm:w-28 shrink-0 text-sm text-zinc-400">{{ t('scanner.format.label') }}</label>
              <select
                id="output-format"
                class="w-36 shrink-0"
                :value="draftSettings.outputFormat"
                @change="handleOutputFormatChange"
              >
                <option
                  v-for="option in outputFormatOptions"
                  :key="option.value"
                  :value="option.value"
                  class="custom-option"
                >
                  {{ option.label }}
                </option>
              </select>
              <span class="field-hint">{{ t(selectedFormatOption.hintKey) }}</span>
            </div>

            <div
              v-if="draftSettings.outputFormat === 'jxl' && jxlAvailable === false"
              class="rounded-control border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-300"
            >
              {{ t('scanner.jxlMissingWarning') }}
            </div>

            <div
              v-for="field in visibleNumberFields"
              :key="field.key"
              class="flex flex-col sm:flex-row sm:items-center gap-2"
            >
              <span class="sm:w-28 shrink-0 text-sm text-zinc-400">{{ t(field.labelKey) }}</span>
              <input
                type="number"
                :min="field.min"
                :max="field.max"
                :step="field.step"
                class="w-32 shrink-0"
                :value="draftSettings?.[field.key] ?? ''"
                @change="handleNumberChange(field.key, $event)"
              >
              <span class="field-hint">{{ t(field.hintKey) }}</span>
            </div>

            <div
              v-if="draftSettings.outputFormat === 'jxl'"
              class="flex flex-col sm:flex-row sm:items-center gap-2"
            >
              <span class="sm:w-28 shrink-0 text-sm text-zinc-400">{{ t('scanner.jxlLossless.label') }}</span>
              <label class="flex items-center gap-2 text-sm text-zinc-300">
                <input
                  type="checkbox"
                  class="shrink-0"
                  :checked="draftSettings.jxlLosslessJpeg"
                  @change="handleJxlLosslessJpegChange"
                >
                {{ t('scanner.jxlLossless.checkbox') }}
              </label>
              <span class="field-hint">{{ t('scanner.jxlLossless.hint') }}</span>
            </div>

            <div class="flex flex-col sm:flex-row sm:items-center gap-2">
              <span class="sm:w-28 shrink-0 text-sm text-zinc-400">{{ t('scanner.grayscale.label') }}</span>
              <label class="flex items-center gap-2 text-sm text-zinc-300">
                <input
                  id="grayscale-toggle"
                  type="checkbox"
                  class="shrink-0"
                  :checked="draftSettings.grayscale"
                  @change="handleGrayscaleChange"
                >
                {{ t('scanner.grayscale.checkbox') }}
              </label>
              <span class="field-hint">{{ t('scanner.grayscale.hint') }}</span>
            </div>

            <div class="flex flex-col sm:flex-row sm:items-center gap-2">
              <span class="sm:w-28 shrink-0 text-sm text-zinc-400">{{ t('scanner.chapters.label') }}</span>
              <label class="flex items-center gap-2 text-sm text-zinc-300">
                <input
                  type="checkbox"
                  class="shrink-0"
                  :checked="draftSettings.compactCbz"
                  @change="handleCompactCbzChange"
                >
                {{ t('scanner.chapters.checkbox') }}
              </label>
              <span class="field-hint">{{ t('scanner.chapters.hint') }}</span>
            </div>

            <div class="flex flex-col sm:flex-row sm:items-center gap-2">
              <label for="scanner-metadata-target" class="sm:w-28 shrink-0 text-sm text-zinc-400">
                {{ t('settings.metadata.targetLabel') }}
              </label>
              <select
                id="scanner-metadata-target"
                class="sm:w-64 shrink-0"
                :value="draftSettings.metadataTarget"
                @change="handleMetadataTargetChange"
              >
                <option
                  v-for="option in metadataTargetOptions"
                  :key="option.value"
                  :value="option.value"
                  class="custom-option"
                >
                  {{ t(option.labelKey) }}
                </option>
              </select>
            </div>
          </template>

          <div class="flex justify-end">
            <button
              type="button"
              class="btn btn-sm btn-primary"
              :disabled="isSavingSettings || !draftSettings"
              @click="handleSaveSettings"
            >
              {{ isSavingSettings ? t('scanner.savingSettings') : t('scanner.saveSettings') }}
            </button>
          </div>
        </div>
      </details>

      <!-- Tool buttons -->
      <div class="flex flex-wrap items-center gap-2">
        <div
          ref="extractMenuRef"
          class="relative inline-flex items-center"
          @keydown.escape="showExtractMenu = false"
        >
          <button
            type="button"
            class="btn btn-sm btn-extract rounded-r-none border-r-0"
            @click="handleOpenExtractModal('inbox')"
            :disabled="runningOperation !== null"
          >
            {{ runningOperation === 'extract' ? t('scanner.extracting') : t('scanner.extract', { count: extractCount }) }}
          </button>
          <button
            type="button"
            class="btn btn-sm btn-extract rounded-l-none px-2"
            aria-haspopup="menu"
            :aria-label="t('scanner.extractMenuLabel')"
            :aria-expanded="showExtractMenu"
            :disabled="runningOperation !== null"
            @click="showExtractMenu = !showExtractMenu"
          >
            ▾
          </button>
          <div
            v-if="showExtractMenu"
            data-testid="extract-menu"
            class="dropdown-menu absolute left-0 top-full z-30 mt-1 flex min-w-52 flex-col gap-0.5"
            role="menu"
          >
            <button
              type="button"
              class="dropdown-item"
              role="menuitem"
              @click="handleOpenExtractModal('inbox')"
            >
              {{ t('scanner.extractInbox') }}
            </button>
            <button
              type="button"
              class="dropdown-item"
              role="menuitem"
              @click="handleOpenExtractFolder"
            >
              {{ t('scanner.extractFolder') }}
            </button>
          </div>
        </div>

        <button
          type="button"
          class="btn btn-sm btn-organize"
          @click="handleOpenOrganizePreview"
          :disabled="runningOperation !== null"
        >
          {{ runningOperation === 'organize' ? t('scanner.organizing') : t('scanner.organize', { count: organizerCount }) }}
        </button>
        <button
          type="button"
          class="btn btn-sm btn-optimize"
          @click="handleOptimize"
          :disabled="runningOperation !== null"
        >
          {{ runningOperation === 'optimize' ? t('scanner.optimizing') : t('scanner.optimize', { done: optimizedCount, total: optimizeTotal }) }}
        </button>
        <button
          type="button"
          class="btn btn-sm btn-export"
          data-testid="open-export-cbz-btn"
          @click="showExportCbzModal = true"
          :disabled="runningOperation !== null"
        >
          {{ runningOperation === 'export' ? t('scanner.exportingCbz') : t('scanner.exportCbz') }}
        </button>
        <button
          type="button"
          class="btn btn-sm btn-secondary"
          data-testid="open-simulator-btn"
          @click="showSimulator = true"
          :disabled="runningOperation !== null"
        >
          {{ t('scanner.simulateSavings') }}
        </button>
        <button
          type="button"
          class="btn btn-sm"
          data-testid="open-queue-btn"
          @click="showBatchQueue = true"
        >
          {{ t('scanner.batchQueue', { count: activeOrPendingCount }) }}
        </button>
      </div>

      <!-- Progress bar -->
      <div v-if="runningOperation" class="panel-inset">
        <div class="flex items-center justify-between gap-2 text-sm mb-1">
          <span class="text-zinc-300">{{ progressMessage }}</span>
          <div class="flex items-center gap-2 shrink-0">
            <span class="font-mono text-zinc-400" v-if="progressTotal > 0">{{ progressCurrent }}/{{ progressTotal }}</span>
            <button
              v-if="runningOperation === 'optimize' || runningOperation === 'export'"
              type="button"
              class="btn btn-sm btn-danger"
              :disabled="isCancelling"
              @click="handleCancelActiveOperation"
            >
              {{ isCancelling ? t('scanner.cancelling') : t('scanner.cancel') }}
            </button>
          </div>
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
        <p class="text-zinc-400">{{ t('scanner.scanningDir') }}</p>
      </div>

      <!-- Series list -->
      <div v-else-if="rootPath" class="flex flex-col gap-2">
        <p class="text-sm text-zinc-400">
          {{ t('scanner.directoryLabel') }} <span class="font-mono break-all text-zinc-300">{{ rootPath }}</span>
        </p>

        <div class="flex flex-col sm:flex-row sm:items-center justify-between gap-2">
          <div class="flex items-center gap-2 font-mono text-sm text-zinc-400">
            <span>{{ t('scanner.seriesFound', { count: seriesList.length }) }}</span>
            <template v-if="hasActiveFilter">
              <span class="text-zinc-700">|</span>
              <span>{{ t('scanner.showingOf', { shown: filteredSeries.length, total: seriesList.length }) }}</span>
            </template>
            <span class="text-zinc-700">|</span>
            <span>
              XML: <span class="font-mono text-emerald-400">{{ xmlCount }}</span>/<span class="font-mono text-zinc-400">{{ seriesList.length }}</span>
            </span>
          </div>

          <div class="flex flex-wrap items-center gap-1.5">
            <button
              v-for="filter in quickFilters"
              :key="filter.key"
              type="button"
              class="filter-pill"
              :class="{ 'filter-pill-active': activeFilter === filter.key }"
              @click="activeFilter = filter.key"
            >
              {{ filter.label }} ({{ filter.count }})
            </button>
            <button
              type="button"
              class="filter-pill"
              :class="{ 'filter-pill-active': batchMode }"
              @click="toggleBatchMode"
            >
              {{ batchMode ? t('scanner.batch.exit') : t('scanner.batch.toggle') }}
            </button>
          </div>
        </div>

        <div
          v-if="batchMode"
          class="panel-inset flex flex-wrap items-center justify-between gap-2"
        >
          <div class="flex flex-wrap items-center gap-2 text-xs text-zinc-300">
            <span class="font-mono font-semibold text-accent-soft">
              {{ t('scanner.batch.selectedCount', { count: selectedPaths.length }) }}
            </span>
            <button type="button" class="btn btn-sm" @click="selectAllVisible">
              {{ t('scanner.batch.selectAll') }}
            </button>
            <button
              type="button"
              class="btn btn-sm"
              :disabled="selectedPaths.length === 0"
              @click="clearBatchSelection"
            >
              {{ t('scanner.batch.clear') }}
            </button>
          </div>
          <button
            type="button"
            class="btn btn-sm btn-primary"
            :disabled="selectedPaths.length === 0"
            @click="showBatchModal = true"
          >
            {{ t('scanner.batch.editBtn', { count: selectedPaths.length }) }}
          </button>
        </div>

        <input
          ref="searchInputRef"
          type="search"
          v-model="searchQuery"
          :placeholder="t('scanner.searchPlaceholder')"
          :aria-label="t('scanner.searchPlaceholder')"
        >

        <div v-if="filteredSeries.length === 0 && seriesList.length > 0" class="panel-inset py-6 text-center">
          <p class="text-sm text-zinc-400 mb-3">{{ t('scanner.noFilterMatches') }}</p>
          <button type="button" class="btn btn-sm" @click="clearFilters">
            {{ t('scanner.clearFilters') }}
          </button>
        </div>

        <button
          v-for="series in filteredSeries"
          :key="series.path"
          type="button"
          class="row-card row-card-interactive w-full text-left flex items-center justify-between gap-3"
          @click="handleSelectSeries(series)"
        >
          <div class="flex items-center gap-3 min-w-0 flex-1">
            <input
              v-if="batchMode"
              type="checkbox"
              class="shrink-0 pointer-events-none"
              :checked="selectedPaths.includes(series.path)"
              tabindex="-1"
              aria-hidden="true"
            >
            <div class="flex flex-col gap-1 min-w-0 flex-1">
              <span class="font-semibold text-zinc-100 truncate">{{ series.name }}</span>
              <div class="flex flex-wrap items-center gap-4 font-mono text-xs text-zinc-500">
                <span>{{ t('scanner.chaptersCount', { count: series.chapters.length }) }}</span>
                <span>{{ t('scanner.pagesCount', { count: series.totalPages }) }}</span>
                <span v-if="series.hasExistingXml" class="badge badge-ok">{{ t('scanner.badge.xmlOk') }}</span>
                <span v-else class="badge badge-warn">{{ t('scanner.badge.noXml') }}</span>
                <span v-if="series.coverPath" class="badge badge-ok">{{ t('scanner.badge.coverOk') }}</span>
                <span v-else class="badge badge-warn">{{ t('scanner.badge.noCover') }}</span>
              </div>
            </div>
          </div>
        </button>
      </div>

      <!-- Empty state -->
      <div v-else class="py-8 text-center">
        <p class="text-zinc-400">{{ t('scanner.emptyState') }}</p>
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
    :support-note="options.supportNote"
    :support-actions="options.supportActions"
    @confirm="handleConfirm"
    @cancel="handleCancel"
  />

  <ExtractModal
    v-if="showExtractModal"
    :inbox-path="savedSettings?.organizerPath ?? draftSettings?.organizerPath ?? ''"
    :initial-mode="extractInitialMode"
    :initial-custom-path="extractCustomPath"
    @close="showExtractModal = false"
    @confirm="handleConfirmExtract"
  />

  <ExportCbzModal
    v-if="showExportCbzModal"
    :source-path="rootPath || savedSettings?.libraryPath || draftSettings?.libraryPath || ''"
    :optimized-path="savedSettings?.optimizedPath ?? draftSettings?.optimizedPath ?? ''"
    :metadata-target="savedSettings?.metadataTarget ?? draftSettings?.metadataTarget ?? 'mihon'"
    @close="showExportCbzModal = false"
    @confirm="handleConfirmExportCbz"
  />

  <OrganizeDryRunModal
    v-if="showOrganizePreview"
    :preview="organizePreview"
    :loading="organizePreviewLoading"
    :error="organizePreviewError"
    :unextracted-archive-count="extractCount"
    @close="showOrganizePreview = false"
    @confirm="handleConfirmOrganize"
    @open-extract="showOrganizePreview = false; handleOpenExtractModal('inbox')"
  />

  <BatchMetadataModal
    v-if="showBatchModal"
    :selected-series="selectedSeriesList"
    :metadata-target="savedSettings?.metadataTarget ?? draftSettings?.metadataTarget ?? 'mihon'"
    @close="showBatchModal = false"
    @applied="handleBatchApplied"
  />

  <SavingsSimulatorModal
    v-if="showSimulator"
    :series-list="seriesList"
    :settings="draftSettings ?? savedSettings"
    :policy-summary="policySummary || formatPolicyDescription(draftSettings ?? savedSettings!)"
    @close="showSimulator = false"
    @select-codec="handleSelectSimulatedCodec"
  />

  <BatchQueueModal
    v-if="showBatchQueue"
    @close="showBatchQueue = false"
    @completed="refreshAll"
  />
</template>
