import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { useI18n } from './composables/useI18n'
import { useTheme } from './composables/useTheme'
import { useSettings } from './composables/useSettings'
import App from './App.vue'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn().mockResolvedValue(null) }))
vi.mock('@tauri-apps/plugin-http', () => ({ fetch: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))
vi.mock('@tauri-apps/api/webview', () => ({
  getCurrentWebview: () => ({ onDragDropEvent: vi.fn().mockResolvedValue(() => {}) })
}))

const baseSettings = {
  organizerPath: 'C:/PageVault/Inbox',
  libraryPath: 'C:/PageVault/Library',
  optimizedPath: 'C:/PageVault/Optimized',
  outputFormat: 'webp',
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
  language: 'en',
  theme: 'dark',
  metadataTarget: 'mihon',
  enabledModules: [],
  hideSupportLinks: false
}

describe('App', () => {
  beforeEach(() => {
    localStorage.clear()
    useI18n().setLocale('en')
    useTheme().setTheme('dark')
    useSettings().settings.value = null
    invoke.mockReset().mockImplementation((command: string, args?: Record<string, unknown>) => {
      if (command === 'get_settings') return Promise.resolve({ ...baseSettings })
      if (command === 'save_settings') return Promise.resolve(args?.settings ?? baseSettings)
      if (command === 'list_metadata_plugins') return Promise.resolve({ pluginsDir: 'C:/AppData/PageVault/plugins', plugins: [] })
      if (command === 'scan_library') return Promise.resolve([])
      if (command === 'count_extractable_archives') return Promise.resolve({ count: 0, zipCount: 0, cbzCount: 0 })
      if (command === 'count_organizer_folders') return Promise.resolve({ count: 0 })
      if (command === 'count_pending_optimizations') return Promise.resolve({ pending: 0, total: 0 })
      if (command === 'check_jxl_available') return Promise.resolve(true)
      if (command === 'get_optimization_savings') {
        return Promise.resolve({
          originalBytes: 0,
          optimizedBytes: 0,
          savedBytes: 0,
          savedPercent: 0,
          optimizedSeriesCount: 0,
          totalSeriesCount: 0,
          outputFormat: 'webp'
        })
      }
      if (command === 'read_app_logs') {
        return Promise.resolve({
          logDir: 'C:/Logs',
          logFilePath: null,
          totalLines: 0,
          errorCount: 0,
          warnCount: 0,
          entries: []
        })
      }
      return Promise.resolve(null)
    })
  })

  it('renders PageVault header, opens Settings via gear icon, switches language via select, and opens About & Licenses modal', async () => {
    const wrapper = mount(App, {
      global: {
        stubs: { Teleport: true }
      }
    })
    await flushPromises()

    expect(wrapper.text()).toContain('PageVault')
    expect(wrapper.text()).toContain('About & Licenses')

    await wrapper.get('[data-testid="settings-gear-btn"]').trigger('click')
    await flushPromises()

    const langSelect = wrapper.get<HTMLSelectElement>('#settings-language')
    await langSelect.setValue('pt-BR')
    await flushPromises()

    expect(wrapper.text()).toContain('Sobre e Licenças')
    expect(wrapper.text()).toContain('Scanner da Biblioteca')

    await wrapper.get('button[aria-label="Fechar"]').trigger('click')
    await flushPromises()

    const aboutBtn = wrapper.findAll('button').find(b => b.text() === 'Sobre e Licenças')
    await aboutBtn?.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('GNU GPL-3.0 (GPL-3.0-only)')
  })

  it('navigates between Library, Duplicate Finder, and Integrity tabs', async () => {
    const wrapper = mount(App, {
      global: {
        stubs: { Teleport: true }
      }
    })
    await flushPromises()

    const dupTab = wrapper.findAll('button[role="tab"]').find(b => b.text() === 'Duplicate Finder')
    await dupTab?.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Compare 2 Folders')

    const integrityTab = wrapper.findAll('button[role="tab"]').find(b => b.text() === 'Integrity')
    await integrityTab?.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Library Integrity Checker')
  })

  it('opens Logs and Keyboard Shortcuts modals from header buttons', async () => {
    const wrapper = mount(App, {
      global: {
        stubs: { Teleport: true }
      }
    })
    await flushPromises()

    await wrapper.get('[data-testid="logs-btn"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Execution Logs')

    await wrapper.get('[data-testid="shortcuts-btn"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Keyboard Shortcuts')
  })

  it('opens header support menu, invokes open_external_url, and hides when hideSupportLinks is enabled', async () => {
    const wrapper = mount(App, {
      global: {
        stubs: { Teleport: true }
      }
    })
    await flushPromises()

    await wrapper.get('[data-testid="header-support-btn"]').trigger('click')
    await flushPromises()

    expect(wrapper.get('header').classes()).toContain('relative')
    expect(wrapper.get('header').classes()).toContain('z-30')

    const menuText = wrapper.get('[data-testid="header-support-menu"]').text()
    expect(menuText).toContain('itch.io ($0+)')
    expect(menuText).not.toContain('GitHub Sponsors')

    const kofiBtn = wrapper.findAll('[data-testid="header-support-menu"] button').find(b => b.text() === 'Ko-fi')
    await kofiBtn?.trigger('click')
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('open_external_url', { url: 'https://ko-fi.com/mirror7' })

    await wrapper.get('[data-testid="settings-gear-btn"]').trigger('click')
    await flushPromises()
    await wrapper.get('[data-testid="hide-support-toggle"]').trigger('click')
    await flushPromises()

    expect(wrapper.find('[data-testid="header-support-btn"]').exists()).toBe(false)
  })
})
