import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { useI18n } from '../composables/useI18n'
import { useSettings } from '../composables/useSettings'
import { useTheme } from '../composables/useTheme'
import SettingsModal from './SettingsModal.vue'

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
  enabledModules: [] as string[],
  hideSupportLinks: false
}

describe('SettingsModal', () => {
  beforeEach(() => {
    localStorage.clear()
    useI18n().setLocale('en')
    useTheme().setTheme('dark')
    useSettings().settings.value = null
    invoke.mockReset().mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === 'get_settings') return Promise.resolve({ ...baseSettings })
      if (cmd === 'save_settings') {
        const payload = args?.settings as Record<string, unknown>
        return Promise.resolve({ ...baseSettings, ...payload })
      }
      if (cmd === 'list_metadata_plugins') {
        return Promise.resolve({
          pluginsDir: 'C:/AppData/PageVault/plugins',
          plugins: [
            {
              manifest: {
                id: 'community-metadata',
                name: 'Community Metadata',
                version: '1.0.0',
                description: 'Optional extractors',
                category: 'community',
                providers: [{ id: 'catalog-a', name: 'Catalog A', hosts: [], urlPattern: '', mapping: {} }]
              },
              tagRules: null,
              pluginDir: 'C:/AppData/PageVault/plugins/community-metadata'
            }
          ]
        })
      }
      if (cmd === 'open_plugins_folder') return Promise.resolve('C:/AppData/PageVault/plugins')
      return Promise.resolve(null)
    })
  })

  it('switches language via select, toggles Light/Dark theme, and toggles optional modules', async () => {
    const wrapper = mount(SettingsModal, {
      global: { stubs: { Teleport: true } }
    })
    await flushPromises()

    // Language select -> pt-BR
    const langSelect = wrapper.get<HTMLSelectElement>('#settings-language')
    await langSelect.setValue('pt-BR')
    await flushPromises()
    expect(useI18n().locale.value).toBe('pt-BR')

    // Theme -> Light
    const lightBtn = wrapper.findAll('button').find(b => b.text() === 'Claro')
    await lightBtn?.trigger('click')
    await flushPromises()
    expect(useTheme().theme.value).toBe('light')
    expect(document.documentElement.dataset.theme).toBe('light')

    // Module switch -> enable community-metadata
    const moduleSwitch = wrapper.get('button[role="switch"][aria-label="Community Metadata"]')
    await moduleSwitch.trigger('click')
    await flushPromises()
    expect(invoke).toHaveBeenCalledWith(
      'save_settings',
      expect.objectContaining({
        settings: expect.objectContaining({
          enabledModules: ['community-metadata'],
          theme: 'light',
          language: 'pt-BR'
        })
      })
    )
    expect(wrapper.get('button[role="switch"][aria-label="Community Metadata"]').attributes('aria-checked')).toBe('true')
  })

  it('toggles hideSupportLinks and persists it via save_settings', async () => {
    const wrapper = mount(SettingsModal, {
      global: { stubs: { Teleport: true } }
    })
    await flushPromises()

    const toggle = wrapper.get('[data-testid="hide-support-toggle"]')
    expect(toggle.attributes('aria-checked')).toBe('false')

    await toggle.trigger('click')
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith(
      'save_settings',
      expect.objectContaining({
        settings: expect.objectContaining({
          hideSupportLinks: true
        })
      })
    )
    expect(useSettings().settings.value?.hideSupportLinks).toBe(true)
    expect(wrapper.get('[data-testid="hide-support-toggle"]').attributes('aria-checked')).toBe('true')
  })
})
