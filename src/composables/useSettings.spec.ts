import { beforeEach, describe, expect, it, vi } from 'vitest'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invoke(...args)
}))

const stored = {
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

  it('keeps and returns what the backend returned from a save', async () => {
    const saved = { ...stored, maxWidth: 2400, grayscale: true }
    const sanitized = { ...saved, webpMethod: 6 }
    invoke.mockResolvedValueOnce(stored).mockResolvedValueOnce(sanitized)

    const { useSettings } = await freshUseSettings()
    const { settings, loadSettings, saveSettings } = useSettings()

    await loadSettings()
    const result = await saveSettings(saved)

    expect(invoke).toHaveBeenLastCalledWith('save_settings', { settings: saved })
    expect(result).toEqual(sanitized)
    expect(settings.value?.maxWidth).toBe(2400)
    expect(settings.value?.grayscale).toBe(true)
  })

  it('exposes metadataTargetOptions for Mihon, Komga, and Hybrid', async () => {
    const { metadataTargetOptions } = await freshUseSettings()
    expect(metadataTargetOptions.map(o => o.value)).toEqual(['mihon', 'komga', 'hybrid'])
  })

  it('describes every numeric policy field and clamps maxWidth including 0 for Original', async () => {
    const { numberFields, outputFormatOptions, clampPolicyNumber } = await freshUseSettings()

    expect(outputFormatOptions.map(option => option.value)).toEqual(['webp', 'avif', 'jxl'])
    expect(numberFields.map(field => field.key)).toEqual([
      'maxWidth',
      'webpQuality',
      'webpMethod',
      'avifQuality',
      'avifSpeed',
      'jxlQuality',
      'jxlEffort'
    ])

    expect(clampPolicyNumber('maxWidth', 0)).toBe(0)
    expect(clampPolicyNumber('maxWidth', -10)).toBe(0)
    expect(clampPolicyNumber('maxWidth', 200)).toBe(480)
    expect(clampPolicyNumber('maxWidth', 6000)).toBe(4800)
    expect(clampPolicyNumber('webpMethod', 0)).toBe(0)

    for (const field of numberFields) {
      expect(field.label.length).toBeGreaterThan(0)
      expect(field.min).toBeLessThan(field.max)
      expect(field.step).toBeGreaterThan(0)
    }
  })
})
