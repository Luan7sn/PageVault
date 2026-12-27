import { defineComponent } from 'vue'
import { describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { useKeyboardShortcuts } from './useKeyboardShortcuts'

describe('useKeyboardShortcuts', () => {
  it('triggers navigation and tool shortcuts and ignores / or ? inside inputs', () => {
    const handlers = {
      onTabLibrary: vi.fn(),
      onTabDuplicates: vi.fn(),
      onTabIntegrity: vi.fn(),
      onOpenSettings: vi.fn(),
      onOpenLogs: vi.fn(),
      onOpenShortcuts: vi.fn(),
      onFocusSearch: vi.fn(),
      onRescan: vi.fn(),
      onSelectDirectory: vi.fn(),
      onOpenSimulator: vi.fn(),
      onOpenQueue: vi.fn(),
      onEscape: vi.fn()
    }

    const Host = defineComponent({
      setup() {
        useKeyboardShortcuts(handlers)
      },
      template: '<div><input data-testid="box" /></div>'
    })

    const wrapper = mount(Host, { attachTo: document.body })

    window.dispatchEvent(new KeyboardEvent('keydown', { key: '2', ctrlKey: true }))
    expect(handlers.onTabDuplicates).toHaveBeenCalledTimes(1)

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'b', ctrlKey: true }))
    expect(handlers.onOpenSimulator).toHaveBeenCalledTimes(1)

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Q', ctrlKey: true, shiftKey: true }))
    expect(handlers.onOpenQueue).toHaveBeenCalledTimes(1)

    window.dispatchEvent(new KeyboardEvent('keydown', { key: '?' }))
    expect(handlers.onOpenShortcuts).toHaveBeenCalledTimes(1)

    const input = wrapper.get('[data-testid="box"]').element as HTMLInputElement
    input.dispatchEvent(new KeyboardEvent('keydown', { key: '?', bubbles: true }))
    expect(handlers.onOpenShortcuts).toHaveBeenCalledTimes(1)

    wrapper.unmount()
  })
})
