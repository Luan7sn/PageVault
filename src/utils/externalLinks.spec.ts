import { beforeEach, describe, expect, it, vi } from 'vitest'
import { openExternalUrl } from './externalLinks'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invoke(...args)
}))

describe('openExternalUrl', () => {
  beforeEach(() => {
    invoke.mockReset().mockResolvedValue(null)
  })

  it('invokes open_external_url with the target URL', async () => {
    await openExternalUrl('https://ko-fi.com/luan7sn')
    expect(invoke).toHaveBeenCalledWith('open_external_url', {
      url: 'https://ko-fi.com/luan7sn'
    })
  })
})
