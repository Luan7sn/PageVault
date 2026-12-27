<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { SHORTCUT_DEFINITIONS } from '../composables/useKeyboardShortcuts'
import { useI18n } from '../composables/useI18n'

const emit = defineEmits<{
  (e: 'close'): void
}>()

const { t } = useI18n()
const closeButton = ref<HTMLButtonElement | null>(null)
let previouslyFocused: HTMLElement | null = null

const navShortcuts = computed(() => SHORTCUT_DEFINITIONS.filter(s => s.group === 'navigation'))
const libShortcuts = computed(() => SHORTCUT_DEFINITIONS.filter(s => s.group === 'library'))

function handleKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') emit('close')
}

onMounted(() => {
  previouslyFocused = document.activeElement as HTMLElement | null
  closeButton.value?.focus()
  window.addEventListener('keydown', handleKeydown)
})

onUnmounted(() => {
  window.removeEventListener('keydown', handleKeydown)
  if (previouslyFocused?.isConnected) previouslyFocused.focus()
})
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-50 flex items-center justify-center p-4">
      <div
        class="absolute inset-0 bg-black/60 backdrop-blur-sm"
        @click="emit('close')"
      ></div>

      <div
        class="modal-panel max-w-lg max-h-[90vh] overflow-y-auto fade-in"
        role="dialog"
        aria-modal="true"
        aria-labelledby="shortcuts-modal-title"
      >
        <div class="mb-4 flex items-center justify-between gap-3">
          <div class="flex items-center gap-2">
            <span class="modal-title-bar"></span>
            <div>
              <h3 id="shortcuts-modal-title" class="text-lg font-semibold text-zinc-100">
                {{ t('shortcuts.title') }}
              </h3>
              <p class="text-xs text-zinc-400">{{ t('shortcuts.subtitle') }}</p>
            </div>
          </div>
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            :aria-label="t('shortcuts.close')"
            @click="emit('close')"
          >
            ✕
          </button>
        </div>

        <div class="flex flex-col gap-4">
          <section class="panel-inset flex flex-col gap-2">
            <h4 class="text-xs font-semibold uppercase tracking-wider text-zinc-400">
              {{ t('shortcuts.group.navigation') }}
            </h4>
            <div
              v-for="item in navShortcuts"
              :key="item.labelKey"
              class="flex items-center justify-between gap-3 text-xs"
            >
              <span class="text-zinc-300">{{ t(item.labelKey) }}</span>
              <kbd class="rounded border border-zinc-700 bg-zinc-900 px-2 py-0.5 font-mono text-[11px] text-zinc-200">
                {{ item.keys }}
              </kbd>
            </div>
          </section>

          <section class="panel-inset flex flex-col gap-2">
            <h4 class="text-xs font-semibold uppercase tracking-wider text-zinc-400">
              {{ t('shortcuts.group.library') }}
            </h4>
            <div
              v-for="item in libShortcuts"
              :key="item.labelKey"
              class="flex items-center justify-between gap-3 text-xs"
            >
              <span class="text-zinc-300">{{ t(item.labelKey) }}</span>
              <kbd class="rounded border border-zinc-700 bg-zinc-900 px-2 py-0.5 font-mono text-[11px] text-zinc-200">
                {{ item.keys }}
              </kbd>
            </div>
          </section>
        </div>

        <div class="mt-5 flex justify-end">
          <button
            ref="closeButton"
            type="button"
            class="btn btn-sm btn-primary"
            @click="emit('close')"
          >
            {{ t('shortcuts.close') }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
