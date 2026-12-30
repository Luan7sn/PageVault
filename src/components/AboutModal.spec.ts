import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { useI18n } from '../composables/useI18n'
import { useSettings } from '../composables/useSettings'
import AboutModal from './AboutModal.vue'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invoke(...args)
}))

describe('AboutModal', () => {
  beforeEach(() => {
    localStorage.clear()
    useI18n().setLocale('en')
    useSettings().settings.value = null
    invoke.mockReset().mockResolvedValue(null)
  })

  it('renders PageVault GPL-3.0 license and third-party attributions', () => {
    const wrapper = mount(AboutModal, {
      global: {
        stubs: { Teleport: true }
      }
    })

    expect(wrapper.text()).toContain('PageVault')
    expect(wrapper.text()).toContain('GNU GPL-3.0 (GPL-3.0-only)')
    expect(wrapper.text()).toContain('libwebp / webp')
    expect(wrapper.text()).toContain('libavif / avifenc')
    expect(wrapper.text()).toContain('libjxl / cjxl')
  })

  it('localizes to PT-BR and emits close on Escape', async () => {
    useI18n().setLocale('pt-BR')
    const wrapper = mount(AboutModal, {
      global: {
        stubs: { Teleport: true }
      }
    })

    expect(wrapper.text()).toContain('Sobre e Licenças')
    expect(wrapper.text()).toContain('Bibliotecas Open-Source de Terceiros')

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    expect(wrapper.emitted('close')).toHaveLength(1)
  })

  it('shows voluntary support links by default, opens URL via backend, and hides when disabled', async () => {
    const wrapper = mount(AboutModal, {
      global: {
        stubs: { Teleport: true }
      }
    })

    const supportSection = wrapper.get('[data-testid="about-support-section"]')
    expect(supportSection.text()).toContain('itch.io ($0+)')
    expect(supportSection.text()).not.toContain('GitHub Sponsors')
    const kofiBtn = supportSection.findAll('button').find(b => b.text() === 'Ko-fi')
    await kofiBtn?.trigger('click')
    expect(invoke).toHaveBeenCalledWith('open_external_url', { url: 'https://ko-fi.com/mirror7' })

    useSettings().settings.value = {
      organizerPath: '',
      libraryPath: '',
      optimizedPath: '',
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
      hideSupportLinks: true
    }

    const hiddenWrapper = mount(AboutModal, {
      global: {
        stubs: { Teleport: true }
      }
    })
    expect(hiddenWrapper.find('[data-testid="about-support-section"]').exists()).toBe(false)
  })
})
