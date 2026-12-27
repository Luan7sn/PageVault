import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { useI18n } from '../composables/useI18n'
import ExtractModal from './ExtractModal.vue'

const invoke = vi.fn()
const open = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: (...args: unknown[]) => open(...args) }))

describe('ExtractModal', () => {
  beforeEach(() => {
    invoke.mockReset()
    open.mockReset()
    useI18n().setLocale('en')
  })

  it('loads inbox archive counts, toggles Recycle Bin option, and emits confirm payload', async () => {
    invoke.mockResolvedValue({ count: 3, zipCount: 2, cbzCount: 1 })

    const wrapper = mount(ExtractModal, {
      props: { inboxPath: 'C:/PageVault/Inbox' },
      global: { stubs: { Teleport: true } }
    })
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('count_extractable_archives', { path: null })
    expect(wrapper.text()).toContain('Found 3 archive(s): 2 .zip, 1 .cbz.')

    const checkbox = wrapper.get<HTMLInputElement>('input[type="checkbox"]')
    expect(checkbox.element.checked).toBe(false)
    await checkbox.setValue(true)

    const confirmBtn = wrapper.findAll('button').find(b => b.text() === 'Extract (3)')
    await confirmBtn?.trigger('click')

    expect(wrapper.emitted('confirm')?.[0][0]).toEqual({
      targetPath: null,
      moveToTrash: true
    })
  })

  it('switches to custom folder via dialog and disables confirm when 0 archives found', async () => {
    invoke.mockImplementation((_cmd: string, args?: { path: string | null }) => {
      if (args?.path === 'C:/Custom') return Promise.resolve({ count: 0, zipCount: 0, cbzCount: 0 })
      return Promise.resolve({ count: 1, zipCount: 1, cbzCount: 0 })
    })
    open.mockResolvedValue('C:/Custom')

    const wrapper = mount(ExtractModal, {
      props: { inboxPath: 'C:/PageVault/Inbox' },
      global: { stubs: { Teleport: true } }
    })
    await flushPromises()

    const customModeBtn = wrapper.findAll('button').find(b => b.text() === 'Custom folder')
    await customModeBtn?.trigger('click')
    await flushPromises()

    const chooseBtn = wrapper.findAll('button').find(b => b.text() === 'Choose folder')
    await chooseBtn?.trigger('click')
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('count_extractable_archives', { path: 'C:/Custom' })
    expect(wrapper.text()).toContain('No .zip or .cbz archives found in this folder.')

    const confirmBtn = wrapper.findAll('button').find(b => b.text() === 'Extract (0)')
    expect(confirmBtn?.attributes('disabled')).toBeDefined()
  })
})
