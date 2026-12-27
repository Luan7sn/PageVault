<script setup lang="ts">
import { computed } from 'vue'
import type { SeriesInfo } from '../types/series'
import type { LibraryFilter } from '../composables/useDirectoryScan'
import type { IntegrityReport } from '../composables/useIntegrityCheck'
import type { OutputFormat } from '../composables/useSettings'
import { useI18n } from '../composables/useI18n'
import { formatBytes } from '../utils/format'

export interface OptimizationSavingsSummary {
  originalBytes: number
  optimizedBytes: number
  savedBytes: number
  savedPercent: number
  optimizedSeriesCount: number
  totalSeriesCount: number
  outputFormat: OutputFormat
}

const props = defineProps<{
  seriesList: SeriesInfo[]
  savings: OptimizationSavingsSummary | null
  integrityReport: IntegrityReport | null
  activeFilter: LibraryFilter
}>()

const emit = defineEmits<{
  (e: 'filter-select', filter: LibraryFilter): void
  (e: 'check-integrity'): void
  (e: 'open-simulator'): void
}>()

const { t } = useI18n()

const totalChapters = computed(() =>
  props.seriesList.reduce((acc, s) => acc + s.chapters.length, 0)
)
const totalPages = computed(() =>
  props.seriesList.reduce((acc, s) => acc + s.totalPages, 0)
)
const totalBytes = computed(() =>
  props.seriesList.reduce((acc, s) => acc + (s.totalBytes ?? 0), 0)
)
const noCoverCount = computed(() =>
  props.seriesList.filter(s => !s.coverPath).length
)
const noXmlCount = computed(() =>
  props.seriesList.filter(s => !s.hasExistingXml).length
)
const integrityIssueCount = computed(() =>
  props.integrityReport ? props.integrityReport.issues.length : null
)

function toggleFilter(target: LibraryFilter) {
  emit('filter-select', props.activeFilter === target ? 'all' : target)
}
</script>

<template>
  <section class="flex flex-col gap-2" :aria-label="t('dashboard.series')">
    <!-- 4 KPI cards -->
    <div class="grid grid-cols-2 sm:grid-cols-4 gap-2">
      <div class="panel-inset flex flex-col gap-0.5">
        <span class="text-[11px] font-medium text-zinc-500">{{ t('dashboard.series') }}</span>
        <span class="font-mono text-lg font-bold tabular-nums text-zinc-100">
          {{ seriesList.length }}
        </span>
        <span class="font-mono text-[11px] tabular-nums text-zinc-500">
          {{ t('dashboard.chaptersSub', { count: totalChapters }) }}
        </span>
      </div>

      <div class="panel-inset flex flex-col gap-0.5">
        <span class="text-[11px] font-medium text-zinc-500">{{ t('dashboard.pages') }}</span>
        <span class="font-mono text-lg font-bold tabular-nums text-zinc-100">
          {{ totalPages.toLocaleString() }}
        </span>
      </div>

      <div class="panel-inset flex flex-col gap-0.5">
        <span class="text-[11px] font-medium text-zinc-500">{{ t('dashboard.diskSize') }}</span>
        <span class="font-mono text-lg font-bold tabular-nums text-zinc-100">
          {{ formatBytes(totalBytes) }}
        </span>
      </div>

      <div class="panel-inset flex flex-col gap-0.5">
        <span class="text-[11px] font-medium text-zinc-500">{{ t('dashboard.spaceSaved') }}</span>
        <template v-if="savings && savings.optimizedSeriesCount > 0">
          <div class="flex items-baseline gap-1.5">
            <span class="font-mono text-lg font-bold tabular-nums text-emerald-400">
              {{ formatBytes(Math.max(0, savings.savedBytes)) }}
            </span>
            <span class="badge badge-ok">-{{ savings.savedPercent.toFixed(1) }}%</span>
          </div>
          <span class="font-mono text-[11px] tabular-nums text-zinc-500">
            {{ t('dashboard.savedOf', {
              optimized: savings.optimizedSeriesCount,
              total: savings.totalSeriesCount,
              saved: formatBytes(Math.max(0, savings.savedBytes))
            }) }}
          </span>
        </template>
        <template v-else>
          <span class="text-xs text-zinc-500 mt-0.5">{{ t('dashboard.notOptimizedYet') }}</span>
          <button
            type="button"
            class="mt-1 self-start text-[11px] font-medium text-accent-soft hover:underline cursor-pointer focus:outline-hidden focus-visible:ring-2 focus-visible:ring-accent/40 rounded"
            @click="emit('open-simulator')"
          >
            {{ t('dashboard.openSimulator') }} →
          </button>
        </template>
      </div>
    </div>

    <!-- Clickable health alerts -->
    <div class="flex flex-wrap items-center gap-1.5">
      <button
        type="button"
        class="filter-pill font-mono tabular-nums"
        :class="[
          activeFilter === 'no-cover' ? 'filter-pill-active' : '',
          noCoverCount > 0 && activeFilter !== 'no-cover' ? 'border-amber-500/30 text-amber-300' : ''
        ]"
        :aria-pressed="activeFilter === 'no-cover'"
        data-testid="dashboard-alert-no-cover"
        @click="toggleFilter('no-cover')"
      >
        {{ t('dashboard.alert.noCover', { count: noCoverCount }) }}
      </button>

      <button
        type="button"
        class="filter-pill font-mono tabular-nums"
        :class="[
          activeFilter === 'no-xml' ? 'filter-pill-active' : '',
          noXmlCount > 0 && activeFilter !== 'no-xml' ? 'border-amber-500/30 text-amber-300' : ''
        ]"
        :aria-pressed="activeFilter === 'no-xml'"
        data-testid="dashboard-alert-no-xml"
        @click="toggleFilter('no-xml')"
      >
        {{ t('dashboard.alert.noXml', { count: noXmlCount }) }}
      </button>

      <button
        type="button"
        class="filter-pill font-mono tabular-nums"
        :class="integrityIssueCount !== null && integrityIssueCount > 0
          ? 'border-red-500/40 bg-red-500/10 text-red-300'
          : integrityIssueCount === 0
            ? 'border-emerald-500/30 text-emerald-300'
            : ''"
        data-testid="dashboard-alert-integrity"
        @click="emit('check-integrity')"
      >
        <template v-if="integrityIssueCount === null">
          {{ t('dashboard.alert.integrityUnchecked') }}
        </template>
        <template v-else-if="integrityIssueCount === 0">
          {{ t('dashboard.alert.integrityOk') }}
        </template>
        <template v-else>
          {{ t('dashboard.alert.integrityIssues', { count: integrityIssueCount }) }}
        </template>
      </button>
    </div>
  </section>
</template>
