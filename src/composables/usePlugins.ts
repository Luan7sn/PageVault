import { computed, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { useSettings } from './useSettings'
import type { LoadedPlugin, LoadedTagRules, PluginsState } from '../utils/pluginMetadata'

const plugins = ref<LoadedPlugin[]>([])
const pluginsDir = ref('')
const isLoading = ref(false)
const loadError = ref<string | null>(null)

export function usePlugins() {
  const { settings } = useSettings()

  const enabledPlugins = computed<LoadedPlugin[]>(() => {
    const enabled = new Set((settings.value?.enabledModules ?? []).map(id => id.toLowerCase()))
    return plugins.value.filter(p => enabled.has(p.manifest.id.toLowerCase()))
  })

  const activeTagRules = computed<LoadedTagRules | null>(() => {
    const validTags: string[] = []
    const invalidTags: string[] = []
    const substitutions: [string, string][] = []
    let hasAny = false

    for (const plugin of enabledPlugins.value) {
      if (!plugin.tagRules) continue
      hasAny = true
      validTags.push(...plugin.tagRules.validTags)
      invalidTags.push(...plugin.tagRules.invalidTags)
      substitutions.push(...plugin.tagRules.substitutions)
    }

    return hasAny ? { validTags, invalidTags, substitutions } : null
  })

  async function loadPlugins(): Promise<PluginsState> {
    isLoading.value = true
    loadError.value = null
    try {
      const state = await invoke<PluginsState>('list_metadata_plugins')
      pluginsDir.value = state.pluginsDir
      plugins.value = state.plugins
      return state
    } catch (err) {
      loadError.value = err instanceof Error ? err.message : String(err)
      return { pluginsDir: pluginsDir.value, plugins: [] }
    } finally {
      isLoading.value = false
    }
  }

  async function openPluginsFolder(): Promise<string> {
    return await invoke<string>('open_plugins_folder')
  }

  return {
    plugins,
    pluginsDir,
    isLoading,
    loadError,
    enabledPlugins,
    activeTagRules,
    loadPlugins,
    openPluginsFolder
  }
}
