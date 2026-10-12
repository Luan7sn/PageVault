<script setup lang="ts">
import { ref } from 'vue'
import type { DoujinshiInfo } from './types/doujinshi'
import { useDirectoryScan } from './composables/useDirectoryScan'
import LibraryScanner from './components/LibraryScanner.vue'
import ComicInfoForm from './components/ComicInfoForm.vue'

type Screen = 'scanner' | 'editor'

const currentScreen = ref<Screen>('scanner')
const selectedDoujinshi = ref<DoujinshiInfo | null>(null)

const { refreshDoujinshi } = useDirectoryScan()

function handleSelectDoujinshi(doujinshi: DoujinshiInfo) {
  selectedDoujinshi.value = doujinshi
  currentScreen.value = 'editor'
}

function handleBack() {
  selectedDoujinshi.value = null
  currentScreen.value = 'scanner'
}

/**
 * The editor wrote a new ComicInfo.xml, so that single entry has to be read
 * again before the list is shown: the XML badge and the page count may have
 * changed.
 */
async function handleSaved() {
  const doujinshiPath = selectedDoujinshi.value?.path
  if (doujinshiPath) await refreshDoujinshi(doujinshiPath)

  handleBack()
}
</script>

<template>
  <!-- `items-start` keeps the scanner glued to the top; the editor's box carries
       `my-auto`, so it centres itself whenever the window is tall enough and
       falls back to the top (scrollable) when the content does not fit. -->
  <div class="flex min-h-screen items-start justify-center bg-zinc-950">
    <div
      class="w-full px-4"
      :class="currentScreen === 'editor' ? 'my-auto max-w-5xl py-3' : 'max-w-3xl pt-14 pb-10'"
    >
      <LibraryScanner
        v-if="currentScreen === 'scanner'"
        @select="handleSelectDoujinshi"
      />

      <ComicInfoForm
        v-else
        :doujinshi="selectedDoujinshi"
        @back="handleBack"
        @saved="handleSaved"
      />
    </div>
  </div>
</template>
