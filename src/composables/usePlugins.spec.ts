import { beforeEach, describe, expect, it, vi } from 'vitest'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invoke(...args)
}))

const baseSettings = {
  organizerPath: 'C:/PageVault/Inbox',
  libraryPath: 'C:/PageVault/Library',
  optimizedPath: 'C:/PageVault/Optimized',
  outputFormat: 'webp' as const,
  maxWidth: 1600,
  webpQuality: 75,
  webpMethod: 6,
  avifQuality: 68,
  avifSpeed: 4,
  jxlQuality: 78,
  jxlEffort: 7,
  jxlLosslessJpeg: true,
  grayscale: false,
  compactCbz: true,
  customPresets: [],
  language: 'en' as const,
  theme: 'dark' as const,
  metadataTarget: 'mihon' as const,
  enabledModules: ['community-metadata'],
  hideSupportLinks: false
}

describe('usePlugins', () => {
  beforeEach(() => {
    invoke.mockReset()
    vi.resetModules()
  })

  it('loads plugins and filters enabledPlugins and activeTagRules by settings', async () => {
    invoke.mockImplementation((cmd: string) => {
      if (cmd === 'get_settings') return Promise.resolve({ ...baseSettings })
      if (cmd === 'list_metadata_plugins') {
        return Promise.resolve({
          pluginsDir: 'C:/AppData/PageVault/plugins',
          plugins: [
            {
              manifest: {
                id: 'community-metadata',
                name: 'Community',
                version: '1.0.0',
                description: 'Community plugin',
                category: 'community',
                providers: []
              },
              tagRules: {
                validTags: ['adventure'],
                invalidTags: ['draft'],
                substitutions: [['scifi', 'sci-fi']]
              },
              pluginDir: 'C:/AppData/PageVault/plugins/community-metadata'
            },
            {
              manifest: {
                id: 'other-plugin',
                name: 'Other',
                version: '1.0.0',
                description: 'Other',
                category: 'metadata',
                providers: []
              },
              tagRules: null,
              pluginDir: 'C:/AppData/PageVault/plugins/other-plugin'
            }
          ]
        })
      }
      return Promise.resolve(null)
    })

    const { useSettings } = await import('./useSettings')
    const { usePlugins } = await import('./usePlugins')

    await useSettings().loadSettings()
    const { plugins, enabledPlugins, activeTagRules, loadPlugins } = usePlugins()

    await loadPlugins()

    expect(plugins.value).toHaveLength(2)
    expect(enabledPlugins.value.map(p => p.manifest.id)).toEqual(['community-metadata'])
    expect(activeTagRules.value?.validTags).toEqual(['adventure'])
  })
})
