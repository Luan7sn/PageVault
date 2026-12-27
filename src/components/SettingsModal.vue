<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { AVAILABLE_LOCALES, useI18n, type Locale } from '../composables/useI18n'
import { useTheme, type ThemeMode } from '../composables/useTheme'
import {
  metadataTargetOptions,
  useSettings,
  type AppSettings,
  type MetadataTarget
} from '../composables/useSettings'
import { usePlugins } from '../composables/usePlugins'

const emit = defineEmits<{
  (e: 'close'): void
}>()

const { locale, setLocale, t } = useI18n()
const { theme, setTheme } = useTheme()
const { settings, loadSettings, saveSettings } = useSettings()
const { plugins, pluginsDir, isLoading: isLoadingPlugins, loadPlugins, openPluginsFolder } = usePlugins()

const closeButton = ref<HTMLButtonElement | null>(null)
const isSaving = ref(false)
let previouslyFocused: HTMLElement | null = null

const hideSupportLinks = computed(() => settings.value?.hideSupportLinks ?? false)

const currentTarget = computed<MetadataTarget>(() => settings.value?.metadataTarget ?? 'mihon')
const currentTargetHintKey = computed(
  () => metadataTargetOptions.find(opt => opt.value === currentTarget.value)?.hintKey ?? 'settings.metadata.mihonHint'
)

function isModuleEnabled(id: string): boolean {
  return (settings.value?.enabledModules ?? []).some(m => m.toLowerCase() === id.toLowerCase())
}

async function persistPatch(patch: Partial<AppSettings>): Promise<void> {
  isSaving.value = true
  try {
    const current = settings.value ?? await loadSettings()
    await saveSettings({ ...current, ...patch })
  } catch (err) {
    console.error('Error saving settings:', err)
  } finally {
    isSaving.value = false
  }
}

async function handleLanguageChange(event: Event) {
  const next = (event.target as HTMLSelectElement).value as Locale
  setLocale(next)
  await persistPatch({ language: next })
}

async function handleThemeSelect(next: ThemeMode) {
  setTheme(next)
  await persistPatch({ theme: next })
}

async function handleToggleHideSupportLinks() {
  await persistPatch({ hideSupportLinks: !hideSupportLinks.value })
}

async function handleMetadataTargetChange(event: Event) {
  const next = (event.target as HTMLSelectElement).value as MetadataTarget
  await persistPatch({ metadataTarget: next })
}

async function handleToggleModule(id: string) {
  const current = settings.value ?? await loadSettings()
  const enabled = isModuleEnabled(id)
  const nextModules = enabled
    ? current.enabledModules.filter(m => m.toLowerCase() !== id.toLowerCase())
    : [...current.enabledModules, id]

  await persistPatch({ enabledModules: nextModules })
}

async function handleOpenPluginsFolder() {
  try {
    await openPluginsFolder()
  } catch (err) {
    console.error('Error opening plugins folder:', err)
  }
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') emit('close')
}

onMounted(async () => {
  previouslyFocused = document.activeElement as HTMLElement | null
  closeButton.value?.focus()
  window.addEventListener('keydown', handleKeydown)

  if (!settings.value) {
    try {
      await loadSettings()
    } catch {
      // Ignore load error
    }
  }
  await loadPlugins()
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
        class="modal-panel max-w-2xl max-h-[90vh] overflow-y-auto fade-in"
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-modal-title"
      >
        <div class="mb-4 flex items-center justify-between gap-3">
          <div class="flex items-center gap-2">
            <span class="modal-title-bar"></span>
            <h3 id="settings-modal-title" class="text-lg font-semibold text-zinc-100">
              {{ t('settings.title') }}
            </h3>
          </div>
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            :aria-label="t('settings.close')"
            @click="emit('close')"
          >
            ✕
          </button>
        </div>

        <div class="flex flex-col gap-5">
          <!-- General -->
          <section class="panel-inset flex flex-col gap-3">
            <h4 class="text-xs font-semibold uppercase tracking-wider text-zinc-400">
              {{ t('settings.general.title') }}
            </h4>

            <div class="flex flex-col sm:flex-row sm:items-center justify-between gap-2">
              <label for="settings-language" class="text-sm text-zinc-300">
                {{ t('settings.general.language') }}
              </label>
              <select
                id="settings-language"
                class="sm:w-56"
                :value="locale"
                :disabled="isSaving"
                @change="handleLanguageChange"
              >
                <option
                  v-for="item in AVAILABLE_LOCALES"
                  :key="item.code"
                  :value="item.code"
                  class="custom-option"
                >
                  {{ item.label }}
                </option>
              </select>
            </div>

            <div class="flex flex-col sm:flex-row sm:items-center justify-between gap-2">
              <span class="text-sm text-zinc-300">{{ t('settings.general.theme') }}</span>
              <div
                class="inline-flex rounded-control border border-zinc-800 bg-zinc-900/70 p-0.5"
                role="group"
                :aria-label="t('settings.general.theme')"
              >
                <button
                  type="button"
                  class="rounded px-3 py-1 text-xs font-medium transition-colors cursor-pointer"
                  :class="theme === 'dark' ? 'bg-accent/20 text-accent-soft' : 'text-zinc-400 hover:text-zinc-200'"
                  :disabled="isSaving"
                  @click="handleThemeSelect('dark')"
                >
                  {{ t('settings.general.themeDark') }}
                </button>
                <button
                  type="button"
                  class="rounded px-3 py-1 text-xs font-medium transition-colors cursor-pointer"
                  :class="theme === 'light' ? 'bg-accent/20 text-accent-soft' : 'text-zinc-400 hover:text-zinc-200'"
                  :disabled="isSaving"
                  @click="handleThemeSelect('light')"
                >
                  {{ t('settings.general.themeLight') }}
                </button>
              </div>
            </div>

            <div class="flex flex-col sm:flex-row sm:items-center justify-between gap-2 pt-1 border-t border-zinc-800/50">
              <div>
                <span class="text-sm text-zinc-300">{{ t('settings.general.hideSupportLinks') }}</span>
                <p class="field-hint">{{ t('settings.general.hideSupportLinksHint') }}</p>
              </div>
              <button
                type="button"
                role="switch"
                :aria-checked="hideSupportLinks"
                :aria-label="t('settings.general.hideSupportLinks')"
                data-testid="hide-support-toggle"
                class="btn btn-sm shrink-0 self-start sm:self-center"
                :class="hideSupportLinks ? 'btn-primary' : ''"
                :disabled="isSaving"
                @click="handleToggleHideSupportLinks"
              >
                {{ hideSupportLinks ? t('settings.modules.enabled') : t('settings.modules.disabled') }}
              </button>
            </div>
          </section>

          <!-- Metadata & Reader Compatibility -->
          <section class="panel-inset flex flex-col gap-2.5">
            <h4 class="text-xs font-semibold uppercase tracking-wider text-zinc-400">
              {{ t('settings.metadata.title') }}
            </h4>

            <div class="flex flex-col sm:flex-row sm:items-center justify-between gap-2">
              <label for="settings-metadata-target" class="text-sm text-zinc-300">
                {{ t('settings.metadata.targetLabel') }}
              </label>
              <select
                id="settings-metadata-target"
                class="sm:w-64"
                :value="currentTarget"
                :disabled="isSaving"
                @change="handleMetadataTargetChange"
              >
                <option
                  v-for="option in metadataTargetOptions"
                  :key="option.value"
                  :value="option.value"
                  class="custom-option"
                >
                  {{ t(option.labelKey) }}
                </option>
              </select>
            </div>
            <p class="field-hint">{{ t(currentTargetHintKey) }}</p>
          </section>

          <!-- Modules (Optional Plugins) -->
          <section class="panel-inset flex flex-col gap-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h4 class="text-xs font-semibold uppercase tracking-wider text-zinc-400">
                  {{ t('settings.modules.title') }}
                </h4>
                <p class="mt-0.5 text-xs text-zinc-500">{{ t('settings.modules.subtitle') }}</p>
              </div>
              <div class="flex items-center gap-2">
                <button
                  type="button"
                  class="btn btn-sm"
                  :disabled="isLoadingPlugins"
                  @click="loadPlugins"
                >
                  {{ t('settings.modules.reload') }}
                </button>
                <button
                  type="button"
                  class="btn btn-sm"
                  @click="handleOpenPluginsFolder"
                >
                  {{ t('settings.modules.openFolder') }}
                </button>
              </div>
            </div>

            <div
              v-if="plugins.length === 0"
              class="rounded-control border border-zinc-800/70 bg-zinc-900/50 p-3 text-xs text-zinc-400"
            >
              <p class="font-semibold text-zinc-300">{{ t('settings.modules.emptyTitle') }}</p>
              <p class="mt-1 break-all text-zinc-500">
                {{ t('settings.modules.emptyHint', { dir: pluginsDir || '%APPDATA%\\PageVault\\plugins' }) }}
              </p>
            </div>

            <div v-else class="flex flex-col gap-2">
              <div
                v-for="plugin in plugins"
                :key="plugin.manifest.id"
                class="flex items-center justify-between gap-3 rounded-control border border-zinc-800/80 bg-zinc-900/50 px-3 py-2.5"
              >
                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-center gap-2">
                    <span class="text-sm font-semibold text-zinc-200">{{ plugin.manifest.name }}</span>
                    <span class="badge border-zinc-700 text-zinc-400">v{{ plugin.manifest.version || '1.0.0' }}</span>
                    <span class="badge border-accent/40 bg-accent/10 text-accent-soft">{{ plugin.manifest.category }}</span>
                    <span class="font-mono text-[11px] text-zinc-500">
                      {{ t('settings.modules.providersCount', { count: plugin.manifest.providers.length }) }}
                    </span>
                  </div>
                  <p class="mt-1 text-xs text-zinc-400">{{ plugin.manifest.description }}</p>
                </div>

                <button
                  type="button"
                  role="switch"
                  :aria-checked="isModuleEnabled(plugin.manifest.id)"
                  :aria-label="plugin.manifest.name"
                  class="btn btn-sm shrink-0"
                  :class="isModuleEnabled(plugin.manifest.id) ? 'btn-primary' : ''"
                  :disabled="isSaving"
                  @click="handleToggleModule(plugin.manifest.id)"
                >
                  {{ isModuleEnabled(plugin.manifest.id) ? t('settings.modules.enabled') : t('settings.modules.disabled') }}
                </button>
              </div>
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
            {{ t('settings.close') }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
