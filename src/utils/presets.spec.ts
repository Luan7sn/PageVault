import { describe, expect, it } from 'vitest'
import type { AppSettings } from '../composables/useSettings'
import {
  DEVICE_PRESETS,
  applyCustomPreset,
  applyDevicePreset,
  createCustomPreset,
  matchesCustomPreset,
  matchesDevicePreset
} from './presets'

const baseSettings: AppSettings = {
  organizerPath: 'C:/PageVault/Inbox',
  libraryPath: 'C:/PageVault/Library',
  optimizedPath: 'C:/PageVault/Optimized',
  outputFormat: 'avif',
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

describe('presets', () => {
  it('applies all built-in device presets while preserving codec settings', () => {
    const ereader = DEVICE_PRESETS.find(p => p.id === 'ereader')!
    const afterEreader = applyDevicePreset(baseSettings, ereader)
    expect(afterEreader.maxWidth).toBe(1440)
    expect(afterEreader.grayscale).toBe(true)
    expect(afterEreader.outputFormat).toBe('avif')
    expect(matchesDevicePreset(afterEreader, ereader)).toBe(true)

    const original = DEVICE_PRESETS.find(p => p.id === 'original')!
    const afterOriginal = applyDevicePreset(afterEreader, original)
    expect(afterOriginal.maxWidth).toBe(0)
    expect(afterOriginal.grayscale).toBe(false)
    expect(matchesDevicePreset(afterOriginal, original)).toBe(true)

    const hidpi = DEVICE_PRESETS.find(p => p.id === 'smartphone-hidpi')!
    const afterHidpi = applyDevicePreset(afterOriginal, hidpi)
    expect(afterHidpi.maxWidth).toBe(2400)
    expect(afterHidpi.grayscale).toBe(false)
  })

  it('creates, matches, and applies custom presets', () => {
    const custom = createCustomPreset('  Kindle AVIF  ', {
      ...baseSettings,
      maxWidth: 1440,
      grayscale: true,
      avifQuality: 60
    })

    expect(custom.name).toBe('Kindle AVIF')
    expect(custom.maxWidth).toBe(1440)
    expect(custom.grayscale).toBe(true)
    expect(custom.avifQuality).toBe(60)

    const applied = applyCustomPreset(baseSettings, custom)
    expect(matchesCustomPreset(applied, custom)).toBe(true)
    expect(matchesCustomPreset(baseSettings, custom)).toBe(false)
  })
})
