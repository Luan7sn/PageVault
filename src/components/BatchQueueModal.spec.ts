import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { useBatchQueue } from '../composables/useBatchQueue'
import { useI18n } from '../composables/useI18n'
import BatchQueueModal from './BatchQueueModal.vue'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))

describe('BatchQueueModal', () => {
  beforeEach(() => {
    useI18n().setLocale('en')
    useBatchQueue().resetQueue()
    invoke.mockReset().mockResolvedValue('OK')
  })

  it('queues full pipeline, runs it, and emits completed', async () => {
    const wrapper = mount(BatchQueueModal, {
      global: { stubs: { Teleport: true } }
    })

    await wrapper.get('[data-testid="queue-add-pipeline"]').trigger('click')
    expect(wrapper.text()).toContain('Extract Inbox')
    expect(wrapper.text()).toContain('Organize Series')
    expect(wrapper.text()).toContain('Optimize Library')

    await wrapper.get('[data-testid="queue-run-btn"]').trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('Done')
    expect(wrapper.emitted('completed')).toHaveLength(1)
  })
})
