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
  <div class="mx-auto max-w-3xl bg-zinc-950 pt-14 pb-10">
    <div class="px-4">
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
