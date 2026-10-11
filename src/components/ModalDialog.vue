<script setup lang="ts">
import { onMounted, onUnmounted } from 'vue'

const props = withDefaults(defineProps<{
  title?: string
  message: string
  confirmText?: string
  showCancel?: boolean
  cancelText?: string
}>(), {
  title: '',
  confirmText: 'OK',
  showCancel: false,
  cancelText: 'Cancel'
})

const emit = defineEmits<{
  (e: 'confirm'): void
  (e: 'cancel'): void
}>()

/** Clicking the backdrop dismisses: it cancels when there is a choice to make. */
function dismiss() {
  if (props.showCancel) emit('cancel')
  else emit('confirm')
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') dismiss()
  if (event.key === 'Enter') emit('confirm')
}

onMounted(() => window.addEventListener('keydown', handleKeydown))
onUnmounted(() => window.removeEventListener('keydown', handleKeydown))
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-50 flex items-center justify-center p-4">
      <div
        class="absolute inset-0 bg-black/60 backdrop-blur-sm"
        @click="dismiss"
      ></div>

      <div class="modal-panel fade-in">
        <div v-if="title" class="mb-4 flex items-center gap-2">
          <span class="modal-title-bar"></span>
          <h3 class="text-lg font-semibold text-zinc-100">{{ title }}</h3>
        </div>

        <p class="mb-6 leading-relaxed whitespace-pre-line text-zinc-300">{{ message }}</p>

        <div class="flex justify-end gap-3">
          <button
            v-if="showCancel"
            type="button"
            class="btn btn-sm"
            @click="emit('cancel')"
          >
            {{ cancelText }}
          </button>
          <button
            type="button"
            class="btn btn-sm btn-primary"
            @click="emit('confirm')"
          >
            {{ confirmText }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
