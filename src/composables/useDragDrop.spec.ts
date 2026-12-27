import { defineComponent } from 'vue'
import { describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { useDragDrop } from './useDragDrop'

type DragCallback = (event: { payload: { type: string; paths?: string[] } }) => void

let registeredCallback: DragCallback | null = null
const unlisten = vi.fn()

vi.mock('@tauri-apps/api/webview', () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: vi.fn((cb: DragCallback) => {
      registeredCallback = cb
      return Promise.resolve(unlisten)
    })
  })
}))

describe('useDragDrop', () => {
  it('tracks drag hover state and forwards dropped paths', async () => {
    const onDrop = vi.fn()
    const Host = defineComponent({
      setup() {
        return useDragDrop(onDrop)
      },
      template: '<div>{{ isDraggingOver }}</div>'
    })

    const wrapper = mount(Host)
    await flushPromises()

    expect(wrapper.text()).toBe('false')
    registeredCallback?.({ payload: { type: 'enter', paths: ['C:/Manga'] } })
    await flushPromises()
    expect(wrapper.text()).toBe('true')

    registeredCallback?.({ payload: { type: 'drop', paths: ['C:/Manga'] } })
    await flushPromises()
    expect(wrapper.text()).toBe('false')
    expect(onDrop).toHaveBeenCalledWith(['C:/Manga'])

    wrapper.unmount()
    expect(unlisten).toHaveBeenCalledTimes(1)
  })
})
