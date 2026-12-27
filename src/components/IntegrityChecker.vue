<script setup lang="ts">
import { computed, onMounted } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { useI18n } from '../composables/useI18n'
import { useOperationState } from '../composables/useOperationState'
import { useSettings } from '../composables/useSettings'
import {
  useIntegrityCheck,
  type IntegrityFilter,
  type IntegrityIssueKind
} from '../composables/useIntegrityCheck'

const { t } = useI18n()
const { runningOperation } = useOperationState()
const { settings, loadSettings } = useSettings()

const {
  targetPath,
  deepCheck,
  isChecking,
  isCancelling,
  progressCurrent,
  progressTotal,
  progressMessage,
  checkError,
  report,
  activeFilter,
  filteredIssues,
  initDefaultPath,
  startCheck,
  cancelCheck
} = useIntegrityCheck()

const busy = computed(() => isChecking.value || runningOperation.value !== null)
const canRun = computed(() => !busy.value && targetPath.value.trim().length > 0)

const progressPercent = computed(() => {
  if (progressTotal.value <= 0) return 0
  return Math.min(100, Math.round((progressCurrent.value / progressTotal.value) * 100))
})

const filterOptions = computed<{ key: IntegrityFilter; label: string; count: number }[]>(() => {
  const r = report.value
  if (!r) return []
  return [
    { key: 'all', label: t('integrity.filter.all'), count: r.issues.length },
    { key: 'corruptArchive', label: t('integrity.filter.corruptArchive'), count: r.corruptArchives },
    { key: 'zeroByteImage', label: t('integrity.filter.zeroByteImage'), count: r.zeroByteImages },
    { key: 'corruptImage', label: t('integrity.filter.corruptImage'), count: r.corruptImages },
    { key: 'emptyChapter', label: t('integrity.filter.emptyChapter'), count: r.emptyChapters }
  ]
})

function issueKindLabel(kind: IntegrityIssueKind): string {
  switch (kind) {
    case 'corruptArchive':
      return t('integrity.kind.corruptArchive')
    case 'zeroByteImage':
      return t('integrity.kind.zeroByteImage')
    case 'corruptImage':
      return t('integrity.kind.corruptImage')
    case 'emptyChapter':
      return t('integrity.kind.emptyChapter')
  }
}

function issueBadgeClass(kind: IntegrityIssueKind): string {
  if (kind === 'emptyChapter') return 'badge-warn'
  return 'border-red-500/30 bg-red-500/10 text-red-300'
}

async function browseTarget() {
  const selected = await open({
    multiple: false,
    directory: true,
    defaultPath: targetPath.value || undefined
  })
  if (selected && typeof selected === 'string') {
    targetPath.value = selected
  }
}

onMounted(async () => {
  try {
    const loaded = settings.value ?? (await loadSettings())
    initDefaultPath(loaded.libraryPath)
  } catch {
    // Ignore settings load error
  }
})
</script>

<template>
  <section class="panel fade-in">
    <div class="flex flex-col gap-4">
      <div class="flex flex-col gap-1">
        <h2 class="section-title">{{ t('integrity.title') }}</h2>
        <p class="field-hint">{{ t('integrity.subtitle') }}</p>
      </div>

      <!-- Target Selection -->
      <div class="panel-inset flex flex-col gap-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <label for="integrity-target" class="text-xs font-medium text-zinc-300">
            {{ t('integrity.targetFolder') }}
          </label>
          <div v-if="settings" class="flex flex-wrap items-center gap-2">
            <button
              type="button"
              class="filter-pill"
              :disabled="busy"
              @click="targetPath = settings.organizerPath"
            >
              {{ t('integrity.preset.inbox') }}
            </button>
            <button
              type="button"
              class="filter-pill"
              :disabled="busy"
              @click="targetPath = settings.libraryPath"
            >
              {{ t('integrity.preset.library') }}
            </button>
            <button
              type="button"
              class="filter-pill"
              :disabled="busy"
              @click="targetPath = settings.optimizedPath"
            >
              {{ t('integrity.preset.optimized') }}
            </button>
          </div>
        </div>

        <div class="flex flex-wrap gap-2">
          <input
            id="integrity-target"
            v-model="targetPath"
            type="text"
            class="field-path flex-1"
            :disabled="busy"
          />
          <button
            type="button"
            class="btn btn-sm"
            :disabled="busy"
            @click="browseTarget"
          >
            {{ t('integrity.selectFolder') }}
          </button>
          <button
            v-if="isChecking"
            type="button"
            class="btn btn-danger"
            :disabled="isCancelling"
            @click="cancelCheck"
          >
            {{ isCancelling ? t('integrity.cancelling') : t('integrity.cancel') }}
          </button>
          <button
            v-else
            type="button"
            class="btn btn-primary"
            :disabled="!canRun"
            @click="startCheck()"
          >
            {{ t('integrity.run') }}
          </button>
        </div>

        <div class="flex flex-col sm:flex-row sm:items-center justify-between gap-2 pt-2 border-t border-zinc-800/50">
          <div>
            <span class="text-xs font-medium text-zinc-300">{{ t('integrity.deepCheck.label') }}</span>
            <p class="field-hint">{{ t('integrity.deepCheck.hint') }}</p>
          </div>
          <button
            type="button"
            role="switch"
            :aria-checked="deepCheck"
            :aria-label="t('integrity.deepCheck.label')"
            data-testid="integrity-deep-check-toggle"
            class="btn btn-sm shrink-0 self-start sm:self-center"
            :class="deepCheck ? 'btn-primary' : ''"
            :disabled="busy"
            @click="deepCheck = !deepCheck"
          >
            {{ deepCheck ? t('integrity.deepCheck.modeDeep') : t('integrity.deepCheck.modeFast') }}
          </button>
        </div>
      </div>

      <!-- Progress -->
      <div v-if="isChecking" class="panel-inset flex flex-col gap-1.5">
        <div class="flex items-center justify-between text-xs text-zinc-400">
          <span class="truncate">{{ progressMessage || t('integrity.running') }}</span>
          <span class="font-mono tabular-nums">{{ progressCurrent }}/{{ progressTotal }}</span>
        </div>
        <div class="progress-track">
          <div class="progress-fill" :style="{ width: `${progressPercent}%` }" />
        </div>
      </div>

      <!-- Error -->
      <div v-if="checkError" class="rounded-control border border-red-500/30 bg-red-500/10 p-3 text-sm text-red-300">
        {{ checkError }}
      </div>

      <!-- Report -->
      <template v-if="report">
        <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-zinc-400">
          <span>{{ report.deepCheck ? t('integrity.reportMode.deep') : t('integrity.reportMode.fast') }}</span>
          <span class="font-mono tabular-nums">{{ report.durationMs }}ms</span>
        </div>

        <div class="grid grid-cols-2 gap-2 sm:grid-cols-4">
          <div class="panel-inset flex flex-col gap-0.5">
            <span class="text-xs text-zinc-500">{{ t('integrity.stat.images') }}</span>
            <span class="font-mono text-lg font-semibold tabular-nums text-zinc-100">{{ report.scannedImages }}</span>
          </div>
          <div class="panel-inset flex flex-col gap-0.5">
            <span class="text-xs text-zinc-500">{{ t('integrity.stat.archives') }}</span>
            <span class="font-mono text-lg font-semibold tabular-nums text-zinc-100">{{ report.scannedArchives }}</span>
          </div>
          <div class="panel-inset flex flex-col gap-0.5">
            <span class="text-xs text-zinc-500">{{ t('integrity.stat.chapters') }}</span>
            <span class="font-mono text-lg font-semibold tabular-nums text-zinc-100">{{ report.scannedChapters }}</span>
          </div>
          <div class="panel-inset flex flex-col gap-0.5">
            <span class="text-xs text-zinc-500">{{ t('integrity.stat.issues') }}</span>
            <span
              class="font-mono text-lg font-semibold tabular-nums"
              :class="report.issues.length === 0 ? 'text-emerald-400' : 'text-red-400'"
            >
              {{ report.issues.length }}
            </span>
          </div>
        </div>

        <div v-if="report.cancelled" class="text-xs text-amber-400">
          {{ t('integrity.cancelledNote') }}
        </div>

        <div
          v-if="report.issues.length === 0"
          class="rounded-control border border-emerald-500/30 bg-emerald-500/10 p-4 text-center text-sm font-medium text-emerald-300"
        >
          {{ t('integrity.healthyBadge', { duration: report.durationMs }) }}
        </div>

        <template v-else>
          <div class="flex flex-wrap items-center gap-1.5">
            <button
              v-for="opt in filterOptions"
              :key="opt.key"
              type="button"
              class="filter-pill"
              :class="{ 'filter-pill-active': activeFilter === opt.key }"
              @click="activeFilter = opt.key"
            >
              {{ opt.label }} ({{ opt.count }})
            </button>
          </div>

          <div class="flex flex-col gap-2">
            <div
              v-for="(issue, idx) in filteredIssues"
              :key="`${issue.path}-${idx}`"
              class="row-card flex flex-col gap-1"
            >
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="font-mono text-xs font-medium text-zinc-200">{{ issue.relativePath }}</span>
                <span class="badge" :class="issueBadgeClass(issue.kind)">
                  {{ issueKindLabel(issue.kind) }}
                </span>
              </div>
              <span class="text-xs text-zinc-400">{{ issue.detail }}</span>
            </div>
          </div>
        </template>
      </template>

      <div v-else-if="!isChecking && !checkError" class="panel-inset py-8 text-center text-sm text-zinc-500">
        {{ t('integrity.emptyState') }}
      </div>
    </div>
  </section>
</template>
