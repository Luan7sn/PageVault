<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useI18n } from '../composables/useI18n'
import { useSettings } from '../composables/useSettings'
import { APP_LICENSE, APP_VERSION, THIRD_PARTY_LICENSES } from '../data/licenses'
import { SUPPORT_LINKS } from '../data/support'
import { openExternalUrl } from '../utils/externalLinks'

const emit = defineEmits<{
  (e: 'close'): void
}>()

const { t } = useI18n()
const { settings } = useSettings()
const showSupportLinks = computed(() => !(settings.value?.hideSupportLinks ?? false))
const closeButton = ref<HTMLButtonElement | null>(null)
let previouslyFocused: HTMLElement | null = null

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
        class="modal-panel max-w-2xl fade-in"
        role="dialog"
        aria-modal="true"
        aria-labelledby="about-modal-title"
      >
        <div class="mb-3 flex items-center justify-between gap-3">
          <div class="flex items-center gap-2">
            <span class="modal-title-bar"></span>
            <h3 id="about-modal-title" class="text-lg font-semibold text-zinc-100">
              {{ t('app.name') }} — {{ t('about.title') }}
            </h3>
          </div>
          <span class="badge badge-ok">v{{ APP_VERSION }}</span>
        </div>

        <p class="mb-4 text-sm text-zinc-300">{{ t('about.subtitle') }}</p>

        <div class="panel-inset mb-4 flex flex-col gap-1.5 text-xs text-zinc-300">
          <div class="flex items-center justify-between gap-2">
            <span class="text-zinc-400">{{ t('about.licenseLabel') }}</span>
            <span class="font-mono font-semibold text-accent-soft">{{ APP_LICENSE }}</span>
          </div>
          <p class="leading-relaxed text-zinc-400">{{ t('about.licenseSummary') }}</p>
        </div>

        <div
          v-if="showSupportLinks"
          data-testid="about-support-section"
          class="panel-inset mb-4 flex flex-col gap-2 text-xs text-zinc-300"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="font-semibold text-zinc-200">{{ t('about.supportTitle') }}</span>
            <div class="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                class="btn btn-sm"
                @click="openExternalUrl(SUPPORT_LINKS.kofi)"
              >
                {{ t('support.kofi') }}
              </button>
              <button
                type="button"
                class="btn btn-sm"
                @click="openExternalUrl(SUPPORT_LINKS.githubSponsors)"
              >
                {{ t('support.githubSponsors') }}
              </button>
              <button
                type="button"
                class="btn btn-sm"
                @click="openExternalUrl(SUPPORT_LINKS.itchIo)"
              >
                {{ t('support.itchIo') }}
              </button>
            </div>
          </div>
          <p class="leading-relaxed text-zinc-400">{{ t('support.note') }}</p>
        </div>

        <div class="mb-5">
          <h4 class="mb-2 text-xs font-semibold uppercase tracking-wider text-zinc-400">
            {{ t('about.thirdPartyTitle') }}
          </h4>
          <div class="panel-inset max-h-56 overflow-y-auto divide-y divide-zinc-800/60 p-0">
            <div
              v-for="item in THIRD_PARTY_LICENSES"
              :key="item.name"
              class="flex flex-col sm:flex-row sm:items-center justify-between gap-1 px-3 py-2 text-xs"
            >
              <div>
                <span class="font-semibold text-zinc-200">{{ item.name }}</span>
                <span class="ml-2 text-zinc-500">{{ item.role }}</span>
              </div>
              <span class="font-mono text-zinc-400 shrink-0">{{ item.license }}</span>
            </div>
          </div>
        </div>

        <div class="flex justify-end">
          <button
            ref="closeButton"
            type="button"
            class="btn btn-sm btn-primary"
            @click="emit('close')"
          >
            {{ t('about.close') }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
