<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import { useI18n } from '../composables/useI18n'
import type { ModalSupportAction } from '../composables/useModal'
import { openExternalUrl } from '../utils/externalLinks'

const props = withDefaults(defineProps<{
  title?: string
  message: string
  confirmText?: string
  showCancel?: boolean
  cancelText?: string
  supportNote?: string
  supportActions?: ModalSupportAction[]
}>(), {
  title: '',
  confirmText: '',
  showCancel: false,
  cancelText: '',
  supportNote: '',
  supportActions: () => []
})

const { t } = useI18n()

const emit = defineEmits<{
  (e: 'confirm'): void
  (e: 'cancel'): void
}>()

/** The button the focus lands on, so `Enter` activates it. */
const confirmButton = ref<HTMLButtonElement | null>(null)

/** Element the focus goes back to when the dialog closes. */
let previouslyFocused: HTMLElement | null = null

/** Clicking the backdrop dismisses: it cancels when there is a choice to make. */
function dismiss() {
  if (props.showCancel) emit('cancel')
  else emit('confirm')
}

/** `Enter` is left to the focused button, so this only has to cover `Escape`. */
function handleKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') dismiss()
}

onMounted(() => {
  previouslyFocused = document.activeElement as HTMLElement | null
  confirmButton.value?.focus()
  window.addEventListener('keydown', handleKeydown)
})

onUnmounted(() => {
  window.removeEventListener('keydown', handleKeydown)

  // A screen may have re-rendered while the dialog was open.
  if (previouslyFocused?.isConnected) previouslyFocused.focus()
})
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-50 flex items-center justify-center p-4">
      <div
        class="absolute inset-0 bg-black/60 backdrop-blur-sm"
        @click="dismiss"
      ></div>

      <div
        class="modal-panel fade-in"
        role="dialog"
        aria-modal="true"
        :aria-labelledby="title ? 'modal-title' : undefined"
      >
        <div v-if="title" class="mb-4 flex items-center gap-2">
          <span class="modal-title-bar"></span>
          <h3 id="modal-title" class="text-lg font-semibold text-zinc-100">{{ title }}</h3>
        </div>

        <p class="mb-6 leading-relaxed whitespace-pre-line text-zinc-300">{{ message }}</p>

        <div
          v-if="supportNote"
          data-testid="modal-support-banner"
          class="panel-inset mb-5 flex flex-col gap-2 text-xs text-zinc-300"
        >
          <p class="leading-relaxed text-zinc-300">{{ supportNote }}</p>
          <div v-if="supportActions && supportActions.length > 0" class="flex flex-wrap items-center gap-2">
            <button
              v-for="action in supportActions"
              :key="action.url"
              type="button"
              class="btn btn-sm"
              @click="openExternalUrl(action.url)"
            >
              {{ action.label }}
            </button>
          </div>
        </div>

        <div class="flex justify-end gap-3">
          <button
            v-if="showCancel"
            type="button"
            class="btn btn-sm"
            @click="emit('cancel')"
          >
            {{ cancelText || t('common.cancel') }}
          </button>
          <button
            ref="confirmButton"
            type="button"
            class="btn btn-sm btn-primary"
            @click="emit('confirm')"
          >
            {{ confirmText || t('common.ok') }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
