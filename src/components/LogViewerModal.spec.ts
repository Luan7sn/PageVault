import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { useExecutionLogs } from '../composables/useExecutionLogs'
import { useI18n } from '../composables/useI18n'
import LogViewerModal from './LogViewerModal.vue'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }))

describe('LogViewerModal', () => {
  beforeEach(() => {
    useI18n().setLocale('en')
    useExecutionLogs().resetLogsState()
    invoke.mockReset().mockImplementation((cmd: string) => {
      if (cmd === 'read_app_logs') {
        return Promise.resolve({
          logDir: 'C:/Logs',
          logFilePath: 'C:/Logs/pagevault.log',
          totalLines: 2,
          errorCount: 1,
          warnCount: 0,
          entries: [
            {
              timestamp: '2026-12-23 23:00:00',
              level: 'ERROR',
              target: 'optimizer',
              message: 'Corrupt PNG stream',
              raw: '[2026-12-23][23:00:00][optimizer][ERROR] Corrupt PNG stream'
            },
            {
              timestamp: '2026-12-23 22:59:00',
              level: 'INFO',
              target: 'scanner',
              message: 'Scanned 10 series',
              raw: '[2026-12-23][22:59:00][scanner][INFO] Scanned 10 series'
            }
          ]
        })
      }
      if (cmd === 'clear_app_logs') return Promise.resolve()
      return Promise.resolve(null)
    })
  })

  it('loads, filters, and clears execution logs', async () => {
    const wrapper = mount(LogViewerModal, {
      global: { stubs: { Teleport: true } }
    })
    await flushPromises()

    expect(wrapper.text()).toContain('Corrupt PNG stream')
    expect(wrapper.text()).toContain('Scanned 10 series')

    const errorsBtn = wrapper.findAll('button').find(b => b.text().includes('Errors'))
    await errorsBtn?.trigger('click')
    expect(wrapper.text()).toContain('Corrupt PNG stream')
    expect(wrapper.text()).not.toContain('Scanned 10 series')

    await wrapper.get('[data-testid="logs-clear-btn"]').trigger('click')
    await flushPromises()
    expect(invoke).toHaveBeenCalledWith('clear_app_logs')
  })
})
