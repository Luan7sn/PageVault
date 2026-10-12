import { beforeEach, describe, expect, it, vi } from 'vitest'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invoke(...args)
}))

const stored = {
  organizerPath: 'C:/Mihon Room/Organizer',
  libraryPath: 'C:/Mihon Room/Biblioteca',
  optimizedPath: 'C:/Mihon Room/Biblioteca_Otimizada',
  maxWidth: 1600,
  webpQuality: 75,
  webpMethod: 6,
  compactCbz: true
}

/**
 * The settings live at module level, so every test imports a fresh copy of the
 * module instead of inheriting the cache of the previous one.
 */
async function freshUseSettings() {
  return await import('./useSettings')
}

describe('useSettings', () => {
  beforeEach(() => {
    invoke.mockReset()
    vi.resetModules()
  })

  it('asks the backend once and serves the cached settings afterwards', async () => {
    invoke.mockResolvedValue(stored)
    const { useSettings } = await freshUseSettings()
    const { loadSettings } = useSettings()

    await loadSettings()
    await loadSettings()

    expect(invoke).toHaveBeenCalledTimes(1)
    expect(invoke).toHaveBeenCalledWith('get_settings')
  })

  it('keeps what the backend returned from a save', async () => {
    const saved = { ...stored, maxWidth: 2408 }
    invoke.mockResolvedValueOnce(stored).mockResolvedValueOnce(saved)

    const { useSettings } = await freshUseSettings()
    const { settings, loadSettings, saveSettings } = useSettings()

    await loadSettings()
    await saveSettings(saved)

    expect(invoke).toHaveBeenLastCalledWith('save_settings', { settings: saved })
    expect(settings.value?.maxWidth).toBe(2408)
  })

  it('describes every numeric policy field with a usable range', async () => {
    const { numberFields } = await freshUseSettings()

    expect(numberFields.map(field => field.key)).toEqual(['maxWidth', 'webpQuality', 'webpMethod'])

    for (const field of numberFields) {
      expect(field.label.length).toBeGreaterThan(0)
      expect(field.min).toBeLessThan(field.max)
      expect(field.step).toBeGreaterThan(0)
    }
  })
})
