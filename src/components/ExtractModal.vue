<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import { useI18n } from '../composables/useI18n'

export interface ExtractCount {
  count: number
  zipCount: number
  cbzCount: number
}

const props = withDefaults(defineProps<{
  inboxPath: string
  initialMode?: 'inbox' | 'custom'
  initialCustomPath?: string
}>(), {
  initialMode: 'inbox',
  initialCustomPath: ''
})

const emit = defineEmits<{
  (e: 'close'): void
  (e: 'confirm', payload: { targetPath: string | null; moveToTrash: boolean }): void
}>()

const { t } = useI18n()

const mode = ref<'inbox' | 'custom'>(props.initialMode)
const customPath = ref(props.initialCustomPath)
const moveToTrash = ref(false)
const counts = ref<ExtractCount>({ count: 0, zipCount: 0, cbzCount: 0 })
const isCounting = ref(false)

const confirmButton = ref<HTMLButtonElement | null>(null)
let previouslyFocused: HTMLElement | null = null

const activePath = computed(() => (mode.value === 'inbox' ? props.inboxPath : customPath.value))

async function refreshCounts() {
  const path = activePath.value.trim()
  if (!path) {
    counts.value = { count: 0, zipCount: 0, cbzCount: 0 }
    return
  }

  isCounting.value = true
  try {
    counts.value = await invoke<ExtractCount>('count_extractable_archives', {
      path: mode.value === 'inbox' ? null : path
    })
  } catch {
    counts.value = { count: 0, zipCount: 0, cbzCount: 0 }
  } finally {
    isCounting.value = false
  }
}

async function handleChooseFolder() {
  const selected = await open({
    multiple: false,
    directory: true,
    defaultPath: customPath.value || props.inboxPath
  })

  if (!selected || typeof selected !== 'string') return
  customPath.value = selected
  mode.value = 'custom'
}

function handleConfirm() {
  if (counts.value.count === 0) return
  emit('confirm', {
    targetPath: mode.value === 'inbox' ? null : customPath.value,
    moveToTrash: moveToTrash.value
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
        aria-labelledby="extract-modal-title"
      >
        <div class="mb-4 flex items-center gap-2">
          <span class="modal-title-bar"></span>
          <h3 id="extract-modal-title" class="text-lg font-semibold text-zinc-100">
            {{ t('extract.modal.title') }}
          </h3>
        </div>

        <div class="flex flex-col gap-4 mb-6">
          <div class="flex flex-col gap-2">
            <span class="text-xs font-medium text-zinc-400">{{ t('extract.modal.targetLabel') }}</span>
            <div class="flex flex-wrap gap-2">
              <button
                type="button"
                class="filter-pill"
                :class="{ 'filter-pill-active': mode === 'inbox' }"
                @click="mode = 'inbox'"
              >
                {{ t('extract.modal.modeInbox') }}
              </button>
              <button
                type="button"
                class="filter-pill"
                :class="{ 'filter-pill-active': mode === 'custom' }"
                @click="mode = 'custom'"
              >
                {{ t('extract.modal.modeCustom') }}
              </button>
            </div>

            <div class="flex items-center gap-2">
              <input
                type="text"
                readonly
                class="field-path flex-1 min-w-0"
                :value="activePath || t('extract.modal.noFolderSelected')"
                :title="activePath"
              >
              <button
                v-if="mode === 'custom'"
                type="button"
                class="btn btn-sm shrink-0"
                @click="handleChooseFolder"
              >
                {{ t('extract.modal.chooseFolder') }}
              </button>
            </div>

            <p class="font-mono text-xs" :class="counts.count > 0 ? 'text-amber-300' : 'text-zinc-500'">
              <template v-if="isCounting">...</template>
              <template v-else-if="counts.count > 0">
                {{ t('extract.modal.foundSummary', { count: counts.count, zip: counts.zipCount, cbz: counts.cbzCount }) }}
              </template>
              <template v-else>
                {{ t('extract.modal.noneFound') }}
              </template>
            </p>
          </div>

          <label class="panel-inset flex items-start gap-2.5 cursor-pointer">
            <input
              v-model="moveToTrash"
              type="checkbox"
              class="mt-0.5 shrink-0"
            >
            <div class="flex flex-col gap-0.5">
              <span class="text-sm font-medium text-zinc-200">{{ t('extract.modal.trashLabel') }}</span>
              <span class="field-hint">{{ t('extract.modal.trashHint') }}</span>
            </div>
          </label>

          <p class="field-hint">{{ t('extract.modal.safetyNote') }}</p>
        </div>

        <div class="flex justify-end gap-3">
          <button type="button" class="btn btn-sm" @click="emit('close')">
            {{ t('common.cancel') }}
          </button>
          <button
            ref="confirmButton"
            type="button"
            class="btn btn-sm btn-extract"
            :disabled="isCounting || counts.count === 0"
            @click="handleConfirm"
          >
            {{ t('extract.modal.confirm', { count: counts.count }) }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
