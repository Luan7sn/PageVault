<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import type { SeriesInfo } from './types/series'
import { useDirectoryScan } from './composables/useDirectoryScan'
import { useI18n } from './composables/useI18n'
import { useTheme } from './composables/useTheme'
import { useIntegrityCheck } from './composables/useIntegrityCheck'
import { useDuplicateFinder } from './composables/useDuplicateFinder'
import { useExecutionLogs } from './composables/useExecutionLogs'
import { useDragDrop } from './composables/useDragDrop'
import { useKeyboardShortcuts } from './composables/useKeyboardShortcuts'
import { useSettings } from './composables/useSettings'
import { usePlugins } from './composables/usePlugins'
import { APP_VERSION } from './data/licenses'
import { SUPPORT_LINKS } from './data/support'
import { openExternalUrl } from './utils/externalLinks'
import LibraryScanner from './components/LibraryScanner.vue'
import ComicInfoForm from './components/ComicInfoForm.vue'
import DuplicateFinder from './components/DuplicateFinder.vue'
import IntegrityChecker from './components/IntegrityChecker.vue'
import AboutModal from './components/AboutModal.vue'
import SettingsModal from './components/SettingsModal.vue'
import LogViewerModal from './components/LogViewerModal.vue'
import ShortcutsModal from './components/ShortcutsModal.vue'

type Screen = 'scanner' | 'editor' | 'duplicates' | 'integrity'

interface DroppedPathInfo {
  path: string
  targetDir: string
  isDir: boolean
  isArchiveFile: boolean
  archiveCount: number
  seriesCount: number
}

const currentScreen = ref<Screen>('scanner')
const selectedSeries = ref<SeriesInfo | null>(null)
const showAbout = ref(false)
const showSettings = ref(false)
const showLogs = ref(false)
const showShortcuts = ref(false)
const showSupportMenu = ref(false)
const supportMenuRef = ref<HTMLElement | null>(null)
const dropNotice = ref<string | null>(null)
const scannerRef = ref<InstanceType<typeof LibraryScanner> | null>(null)

const { refreshSeries } = useDirectoryScan()
const { setLocale, t } = useI18n()
const { setTheme } = useTheme()
const { targetPath: integrityTargetPath, startCheck: startIntegrityCheck } = useIntegrityCheck()
const { mode: duplicateMode, newFolderPath: duplicateNewFolderPath, internalFolderPath: duplicateInternalPath } = useDuplicateFinder()
const { errorCount: logErrorCount, loadLogs } = useExecutionLogs()
const { settings, loadSettings } = useSettings()
const { loadPlugins } = usePlugins()
const showSupportLinks = computed(() => !(settings.value?.hideSupportLinks ?? false))

const { isDraggingOver } = useDragDrop(async paths => {
  const first = paths[0]
  if (!first) return
  dropNotice.value = null

  try {
    const info = await invoke<DroppedPathInfo>('inspect_dropped_path', { path: first })
    if (currentScreen.value === 'duplicates') {
      if (duplicateMode.value === 'internal') {
        duplicateInternalPath.value = info.targetDir
      } else {
        duplicateNewFolderPath.value = info.targetDir
      }
      return
    }
    if (currentScreen.value === 'integrity') {
      integrityTargetPath.value = info.targetDir
      void startIntegrityCheck(info.targetDir)
      return
    }

    currentScreen.value = 'scanner'
    if (info.isArchiveFile || (info.archiveCount > 0 && info.seriesCount === 0)) {
      scannerRef.value?.openExtractForPath(info.targetDir)
    } else {
      await scannerRef.value?.scanDroppedDirectory(info.targetDir)
    }
  } catch {
    dropNotice.value = t('dragDrop.unsupported')
    setTimeout(() => {
      dropNotice.value = null
    }, 4000)
  }
})

useKeyboardShortcuts({
  onTabLibrary: () => {
    currentScreen.value = selectedSeries.value && currentScreen.value === 'editor' ? 'editor' : 'scanner'
  },
  onTabDuplicates: () => {
    currentScreen.value = 'duplicates'
  },
  onTabIntegrity: () => {
    currentScreen.value = 'integrity'
  },
  onOpenSettings: () => {
    showSettings.value = true
  },
  onOpenLogs: () => {
    showLogs.value = true
  },
  onOpenShortcuts: () => {
    showShortcuts.value = true
  },
  onFocusSearch: () => {
    currentScreen.value = 'scanner'
    scannerRef.value?.focusSearch()
  },
  onRescan: () => {
    if (currentScreen.value === 'scanner') {
      void scannerRef.value?.rescan()
    }
  },
  onSelectDirectory: () => {
    if (currentScreen.value === 'scanner') {
      void scannerRef.value?.selectDirectory()
    }
  },
  onOpenSimulator: () => {
    currentScreen.value = 'scanner'
    scannerRef.value?.openSimulator()
  },
  onOpenQueue: () => {
    currentScreen.value = 'scanner'
    scannerRef.value?.openQueue()
  },
  onEscape: () => {
    if (showSupportMenu.value) showSupportMenu.value = false
    else if (showShortcuts.value) showShortcuts.value = false
    else if (showLogs.value) showLogs.value = false
    else if (showSettings.value) showSettings.value = false
    else if (showAbout.value) showAbout.value = false
    else if (scannerRef.value?.hasOpenSubmodal()) scannerRef.value.closeTopSubmodal()
  }
})

function handleTabKeydown(event: KeyboardEvent) {
  const order: Screen[] = ['scanner', 'duplicates', 'integrity']
  const activeTab: Screen = currentScreen.value === 'editor' ? 'scanner' : currentScreen.value
  const idx = order.indexOf(activeTab)
  if (idx < 0) return

  if (event.key === 'ArrowRight') {
    event.preventDefault()
    currentScreen.value = order[(idx + 1) % order.length]
  } else if (event.key === 'ArrowLeft') {
    event.preventDefault()
    currentScreen.value = order[(idx - 1 + order.length) % order.length]
  }
}

function handleSelectSeries(series: SeriesInfo) {
  selectedSeries.value = series
  currentScreen.value = 'editor'
}

function handleBack() {
  selectedSeries.value = null
  currentScreen.value = 'scanner'
}

function handleCheckIntegrity(path: string) {
  currentScreen.value = 'integrity'
  void startIntegrityCheck(path)
}

/**
 * The editor wrote a new ComicInfo.xml, so that single entry has to be read
 * again before the list is shown: the XML badge and the page count may have
 * changed.
 */
async function handleSaved() {
  const seriesPath = selectedSeries.value?.path
  if (seriesPath) await refreshSeries(seriesPath)

  handleBack()
}

function handleDocumentClick(event: MouseEvent) {
  if (showSupportMenu.value && supportMenuRef.value && !supportMenuRef.value.contains(event.target as Node)) {
    showSupportMenu.value = false
  }
}

async function handleSupportLinkClick(url: string) {
  showSupportMenu.value = false
  try {
    await openExternalUrl(url)
  } catch (err) {
    console.error('Error opening external URL:', err)
  }
}

onMounted(async () => {
  window.addEventListener('click', handleDocumentClick)
  try {
    const loaded = await loadSettings()
    if (!localStorage.getItem('pagevault.locale') && (loaded.language === 'en' || loaded.language === 'pt-BR')) {
      setLocale(loaded.language)
    }
    if (!localStorage.getItem('pagevault.theme') && (loaded.theme === 'dark' || loaded.theme === 'light')) {
      setTheme(loaded.theme)
    }
  } catch {
    // Ignore settings load error on startup
  }

  void loadPlugins()
  void loadLogs()
})

onUnmounted(() => {
  window.removeEventListener('click', handleDocumentClick)
})
</script>

<template>
  <!-- `items-start` keeps the scanner glued to the top; the editor's box carries
       `my-auto`, so it centres itself whenever the window is tall enough and
       falls back to the top (scrollable) when the content does not fit. -->
  <div class="flex min-h-screen flex-col items-center bg-zinc-950">
    <header class="relative z-30 w-full border-b border-zinc-800/70 bg-zinc-950/90 backdrop-blur-sm">
      <div class="mx-auto flex w-full max-w-5xl items-center justify-between gap-3 px-4 py-2.5">
        <div class="flex items-center gap-2.5">
          <span class="text-base font-bold tracking-tight text-purple-400">{{ t('app.name') }}</span>
          <span class="hidden sm:inline text-xs text-zinc-500">{{ t('app.tagline') }}</span>
          <span class="badge border-zinc-800 bg-zinc-900/70 text-zinc-400">v{{ APP_VERSION }}</span>
        </div>

        <nav
          class="flex items-center gap-1 rounded-control border border-zinc-800 bg-zinc-900/70 p-0.5"
          role="tablist"
          :aria-label="t('nav.ariaLabel')"
          @keydown="handleTabKeydown"
        >
          <button
            type="button"
            role="tab"
            :aria-selected="currentScreen === 'scanner' || currentScreen === 'editor'"
            class="rounded px-2.5 py-1 text-xs font-medium transition-colors cursor-pointer"
            :class="currentScreen === 'scanner' || currentScreen === 'editor' ? 'bg-accent/20 text-accent-soft' : 'text-zinc-400 hover:text-zinc-200'"
            @click="currentScreen = selectedSeries && currentScreen === 'editor' ? 'editor' : 'scanner'"
          >
            {{ t('nav.library') }}
          </button>
          <button
            type="button"
            role="tab"
            :aria-selected="currentScreen === 'duplicates'"
            class="rounded px-2.5 py-1 text-xs font-medium transition-colors cursor-pointer"
            :class="currentScreen === 'duplicates' ? 'bg-accent/20 text-accent-soft' : 'text-zinc-400 hover:text-zinc-200'"
            @click="currentScreen = 'duplicates'"
          >
            {{ t('nav.duplicates') }}
          </button>
          <button
            type="button"
            role="tab"
            :aria-selected="currentScreen === 'integrity'"
            class="rounded px-2.5 py-1 text-xs font-medium transition-colors cursor-pointer"
            :class="currentScreen === 'integrity' ? 'bg-accent/20 text-accent-soft' : 'text-zinc-400 hover:text-zinc-200'"
            @click="currentScreen = 'integrity'"
          >
            {{ t('nav.integrity') }}
          </button>
        </nav>

        <div class="flex items-center gap-1.5">
          <button
            type="button"
            class="btn btn-sm btn-ghost px-2 relative"
            :aria-label="t('logs.headerBtn')"
            :title="t('logs.headerBtn')"
            data-testid="logs-btn"
            @click="showLogs = true"
          >
            <svg
              class="size-4"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
              <polyline points="14 2 14 8 20 8" />
              <line x1="16" y1="13" x2="8" y2="13" />
              <line x1="16" y1="17" x2="8" y2="17" />
            </svg>
            <span
              v-if="logErrorCount > 0"
              class="ml-0.5 rounded-full bg-red-500/20 px-1.5 py-0.2 font-mono text-[10px] font-semibold text-red-300"
            >
              {{ logErrorCount }}
            </span>
          </button>

          <button
            type="button"
            class="btn btn-sm btn-ghost px-2 font-mono text-xs"
            :aria-label="t('shortcuts.headerBtn')"
            :title="t('shortcuts.headerBtn')"
            data-testid="shortcuts-btn"
            @click="showShortcuts = true"
          >
            ?
          </button>

          <button
            type="button"
            class="btn btn-sm btn-ghost px-2"
            :aria-label="t('app.settings')"
            :title="t('app.settings')"
            data-testid="settings-gear-btn"
            @click="showSettings = true"
          >
            <svg
              class="size-4"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <circle cx="12" cy="12" r="3" />
              <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-2 2 2 2 0 0 1-2-2v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83 0 2 2 0 0 1 0-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1-2-2 2 2 0 0 1 2-2h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 0-2.83 2 2 0 0 1 2.83 0l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 2-2 2 2 0 0 1 2 2v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 0 2 2 0 0 1 0 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 2 2 2 2 0 0 1-2 2h-.09a1.65 1.65 0 0 0-1.51 1Z" />
            </svg>
          </button>

          <div v-if="showSupportLinks" ref="supportMenuRef" class="relative">
            <button
              type="button"
              class="btn btn-sm btn-ghost"
              data-testid="header-support-btn"
              aria-haspopup="menu"
              :aria-expanded="showSupportMenu"
              :aria-label="t('support.menuLabel')"
              @click.stop="showSupportMenu = !showSupportMenu"
            >
              <svg
                class="size-3.5 text-purple-400/80"
                viewBox="0 0 24 24"
                fill="currentColor"
                aria-hidden="true"
              >
                <path d="M12 21.35l-1.45-1.32C5.4 15.36 2 12.28 2 8.5 2 5.42 4.42 3 7.5 3c1.74 0 3.41.81 4.5 2.09C13.09 3.81 14.76 3 16.5 3 19.58 3 22 5.42 22 8.5c0 3.78-3.4 6.86-8.55 11.54L12 21.35z" />
              </svg>
              <span class="hidden sm:inline">{{ t('support.headerBtn') }}</span>
            </button>

            <div
              v-if="showSupportMenu"
              role="menu"
              data-testid="header-support-menu"
              class="panel absolute right-0 mt-1.5 z-40 w-48 bg-zinc-900/95 p-1.5 shadow-xl flex flex-col gap-0.5"
            >
              <button
                type="button"
                role="menuitem"
                class="w-full rounded px-2.5 py-1.5 text-left text-xs text-zinc-200 hover:bg-zinc-800/80 cursor-pointer"
                @click="handleSupportLinkClick(SUPPORT_LINKS.kofi)"
              >
                {{ t('support.kofi') }}
              </button>
              <button
                type="button"
                role="menuitem"
                class="w-full rounded px-2.5 py-1.5 text-left text-xs text-zinc-200 hover:bg-zinc-800/80 cursor-pointer"
                @click="handleSupportLinkClick(SUPPORT_LINKS.githubSponsors)"
              >
                {{ t('support.githubSponsors') }}
              </button>
              <button
                type="button"
                role="menuitem"
                class="w-full rounded px-2.5 py-1.5 text-left text-xs text-zinc-200 hover:bg-zinc-800/80 cursor-pointer"
                @click="handleSupportLinkClick(SUPPORT_LINKS.itchIo)"
              >
                {{ t('support.itchIo') }}
              </button>
            </div>
          </div>

          <button
            type="button"
            class="btn btn-sm btn-ghost"
            @click="showAbout = true"
          >
            {{ t('app.about') }}
          </button>
        </div>
      </div>
    </header>

    <div
      class="w-full px-4"
      :class="currentScreen === 'scanner' ? 'max-w-3xl pt-8 pb-10' : 'my-auto max-w-5xl py-3'"
    >
      <div
        v-if="dropNotice"
        class="mb-4 rounded-control border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-300"
      >
        {{ dropNotice }}
      </div>

      <LibraryScanner
        ref="scannerRef"
        v-if="currentScreen === 'scanner'"
        @select="handleSelectSeries"
        @check-integrity="handleCheckIntegrity"
      />

      <ComicInfoForm
        v-else-if="currentScreen === 'editor'"
        :series="selectedSeries"
        @back="handleBack"
        @saved="handleSaved"
      />

      <DuplicateFinder v-else-if="currentScreen === 'duplicates'" />

      <IntegrityChecker v-else />
    </div>

    <div
      v-if="isDraggingOver"
      class="fixed inset-0 z-40 flex items-center justify-center bg-zinc-950/80 backdrop-blur-sm pointer-events-none"
    >
      <div class="modal-panel max-w-md text-center border-dashed border-2 border-accent">
        <p class="text-base font-semibold text-accent-soft">{{ t('dragDrop.overlayTitle') }}</p>
        <p class="mt-1 text-xs text-zinc-400">
          {{
            currentScreen === 'duplicates'
              ? t('dragDrop.overlayDuplicates')
              : currentScreen === 'integrity'
                ? t('dragDrop.overlayIntegrity')
                : t('dragDrop.overlayScanner')
          }}
        </p>
      </div>
    </div>

    <AboutModal v-if="showAbout" @close="showAbout = false" />
    <SettingsModal v-if="showSettings" @close="showSettings = false" />
    <LogViewerModal v-if="showLogs" @close="showLogs = false" />
    <ShortcutsModal v-if="showShortcuts" @close="showShortcuts = false" />
  </div>
</template>
