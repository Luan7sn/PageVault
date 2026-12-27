<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useI18n } from '../composables/useI18n'

const props = withDefaults(defineProps<{
  tags: string[]
  unknownTags?: string[]
}>(), {
  unknownTags: () => []
})

const emit = defineEmits<{
  (e: 'close'): void
  (e: 'remove-tag', tag: string): void
}>()

const { t } = useI18n()
const closeButton = ref<HTMLButtonElement | null>(null)
let previouslyFocused: HTMLElement | null = null

const sortedTags = computed(() =>
  [...props.tags].sort((a, b) => a.localeCompare(b, undefined, { sensitivity: 'base' }))
)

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
        class="modal-panel max-w-2xl max-h-[85vh] flex flex-col fade-in"
        role="dialog"
        aria-modal="true"
        aria-labelledby="view-tags-title"
      >
        <div class="mb-4 flex items-center justify-between gap-3">
          <div class="flex items-center gap-2">
            <span class="modal-title-bar"></span>
            <h3 id="view-tags-title" class="text-lg font-semibold text-zinc-100">
              {{ t('viewTags.title') }}
            </h3>
          </div>
          <span class="badge badge-ok">{{ t('viewTags.count', { count: sortedTags.length }) }}</span>
        </div>

        <p
          v-if="unknownTags.length > 0"
          class="mb-3 rounded-control border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-300"
        >
          {{ t('viewTags.unknownBanner', { tags: unknownTags.join(', ') }) }}
        </p>

        <div v-if="sortedTags.length === 0" class="panel-inset py-8 text-center text-sm text-zinc-400">
          {{ t('viewTags.empty') }}
        </div>

        <div
          v-else
          data-testid="view-tags-grid"
          class="panel-inset grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-2 overflow-y-auto max-h-[55vh]"
        >
          <div
            v-for="tag in sortedTags"
            :key="tag"
            class="flex items-center justify-between gap-1.5 rounded-control border border-zinc-800 bg-zinc-900/70 px-2.5 py-1.5 text-xs text-zinc-200"
          >
            <span class="truncate" :title="tag">{{ tag }}</span>
            <button
              type="button"
              class="shrink-0 text-zinc-500 hover:text-red-300 cursor-pointer"
              :aria-label="t('viewTags.removeTag', { tag })"
              @click="emit('remove-tag', tag)"
            >
              ×
            </button>
          </div>
        </div>

        <div class="mt-5 flex justify-end">
          <button
            ref="closeButton"
            type="button"
            class="btn btn-sm btn-primary"
            @click="emit('close')"
          >
            {{ t('viewTags.close') }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
