<script setup lang="ts">
import { useI18n } from '../composables/useI18n'
import type { OutputFormat } from '../composables/useSettings'

defineProps<{
  seriesCount: number
  organizerCount: number
  extractCount: number
  optimizedCount: number
  optimizeTotal: number
  compactCbz: boolean
  outputFormat: OutputFormat
  busy: boolean
}>()

const emit = defineEmits<{
  (e: 'scan'): void
  (e: 'organize'): void
  (e: 'optimize'): void
  (e: 'export-cbz'): void
  (e: 'toggle-settings'): void
}>()

const { t } = useI18n()

function formatLabel(format: OutputFormat): string {
  if (format === 'avif') return 'AVIF'
  if (format === 'jxl') return 'JXL'
  return 'WebP'
}
</script>

<template>
  <nav
    class="panel-inset grid grid-cols-2 sm:grid-cols-[1fr_auto_1fr_auto_1fr_auto_1fr] items-center gap-2"
    :aria-label="t('pipeline.ariaLabel')"
  >
    <button
      type="button"
      class="flex flex-col items-start rounded-control border border-zinc-800/80 bg-zinc-900/50 px-3 py-2 text-left transition-colors cursor-pointer hover:border-accent/50 hover:bg-zinc-900 focus:outline-hidden focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-not-allowed disabled:opacity-50"
      :disabled="busy"
      @click="emit('scan')"
    >
      <span class="text-xs font-semibold text-purple-300">{{ t('pipeline.step.scan') }}</span>
      <span class="font-mono text-[11px] tabular-nums text-zinc-400">
        {{ t('pipeline.status.series', { count: seriesCount }) }}
      </span>
    </button>

    <span class="hidden sm:inline text-xs text-zinc-600 select-none" aria-hidden="true">→</span>

    <button
      type="button"
      class="flex flex-col items-start rounded-control border px-3 py-2 text-left transition-colors cursor-pointer focus:outline-hidden focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-not-allowed disabled:opacity-50"
      :class="organizerCount > 0 || extractCount > 0
        ? 'border-sky-500/40 bg-sky-500/10 hover:border-sky-400/60'
        : 'border-zinc-800/80 bg-zinc-900/50 hover:border-zinc-700'"
      :disabled="busy"
      @click="emit('organize')"
    >
      <span class="text-xs font-semibold text-sky-300">{{ t('pipeline.step.organize') }}</span>
      <span class="font-mono text-[11px] tabular-nums text-zinc-400">
        {{ t('pipeline.status.inbox', { count: organizerCount }) }}<template v-if="extractCount > 0">{{ t('pipeline.status.extractReady', { count: extractCount }) }}</template>
      </span>
    </button>

    <span class="hidden sm:inline text-xs text-zinc-600 select-none" aria-hidden="true">→</span>

    <button
      type="button"
      class="flex flex-col items-start rounded-control border border-zinc-800/80 bg-zinc-900/50 px-3 py-2 text-left transition-colors cursor-pointer hover:border-emerald-500/50 hover:bg-emerald-500/10 focus:outline-hidden focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-not-allowed disabled:opacity-50"
      :disabled="busy"
      @click="emit('optimize')"
    >
      <span class="text-xs font-semibold text-emerald-300">{{ t('pipeline.step.optimize') }}</span>
      <span class="font-mono text-[11px] tabular-nums text-zinc-400">
        {{ t('pipeline.status.optimized', { done: optimizedCount, total: optimizeTotal }) }} · {{ formatLabel(outputFormat) }}
      </span>
    </button>

    <span class="hidden sm:inline text-xs text-zinc-600 select-none" aria-hidden="true">→</span>

    <button
      type="button"
      class="flex flex-col items-start rounded-control border px-3 py-2 text-left transition-colors cursor-pointer focus:outline-hidden focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-not-allowed disabled:opacity-50"
      :class="compactCbz
        ? 'border-accent/40 bg-accent/10 hover:border-accent/60'
        : 'border-zinc-800/80 bg-zinc-900/50 hover:border-zinc-700'"
      :disabled="busy"
      @click="emit('export-cbz')"
    >
      <span class="text-xs font-semibold text-accent-soft">{{ t('pipeline.step.exportCbz') }}</span>
      <span class="font-mono text-[11px] text-zinc-400">
        {{ compactCbz ? t('pipeline.status.cbzOn') : t('pipeline.status.cbzOff') }}
      </span>
    </button>
  </nav>
</template>
