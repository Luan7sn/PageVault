import type { AppSettings, CustomPreset } from '../composables/useSettings'
import type { MessageKey } from '../i18n/en'

export type DevicePresetId = 'tablet-1080p' | 'smartphone-hidpi' | 'original' | 'ereader'

export interface DevicePreset {
  id: DevicePresetId
  labelKey: MessageKey
  maxWidth: number
  grayscale: boolean
}

export const DEVICE_PRESETS: readonly DevicePreset[] = [
  {
    id: 'tablet-1080p',
    labelKey: 'scanner.presets.tablet1080p',
    maxWidth: 1600,
    grayscale: false
  },
  {
    id: 'smartphone-hidpi',
    labelKey: 'scanner.presets.smartphoneHidpi',
    maxWidth: 2400,
    grayscale: false
  },
  {
    id: 'original',
    labelKey: 'scanner.presets.original',
    maxWidth: 0,
    grayscale: false
  },
  {
    id: 'ereader',
    labelKey: 'scanner.presets.ereader',
    maxWidth: 1440,
    grayscale: true
  }
]

export function applyDevicePreset(settings: AppSettings, preset: DevicePreset): AppSettings {
  return {
    ...settings,
    maxWidth: preset.maxWidth,
    grayscale: preset.grayscale
  }
}

export function matchesDevicePreset(settings: AppSettings, preset: DevicePreset): boolean {
  return settings.maxWidth === preset.maxWidth && settings.grayscale === preset.grayscale
}

export function createCustomPreset(name: string, settings: AppSettings): CustomPreset {
  const trimmed = name.trim()
  const id = `preset-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`
  return {
    id,
    name: trimmed,
    outputFormat: settings.outputFormat,
    maxWidth: settings.maxWidth,
    webpQuality: settings.webpQuality,
    webpMethod: settings.webpMethod,
    avifQuality: settings.avifQuality,
    avifSpeed: settings.avifSpeed,
    jxlQuality: settings.jxlQuality,
    jxlEffort: settings.jxlEffort,
    jxlLosslessJpeg: settings.jxlLosslessJpeg,
    grayscale: settings.grayscale,
    compactCbz: settings.compactCbz
  }
}

export function applyCustomPreset(settings: AppSettings, preset: CustomPreset): AppSettings {
  return {
    ...settings,
    outputFormat: preset.outputFormat,
    maxWidth: preset.maxWidth,
    webpQuality: preset.webpQuality,
    webpMethod: preset.webpMethod,
    avifQuality: preset.avifQuality,
    avifSpeed: preset.avifSpeed,
    jxlQuality: preset.jxlQuality,
    jxlEffort: preset.jxlEffort,
    jxlLosslessJpeg: preset.jxlLosslessJpeg,
    grayscale: preset.grayscale,
    compactCbz: preset.compactCbz
  }
}

export function matchesCustomPreset(settings: AppSettings, preset: CustomPreset): boolean {
  return (
    settings.outputFormat === preset.outputFormat &&
    settings.maxWidth === preset.maxWidth &&
    settings.webpQuality === preset.webpQuality &&
    settings.webpMethod === preset.webpMethod &&
    settings.avifQuality === preset.avifQuality &&
    settings.avifSpeed === preset.avifSpeed &&
    settings.jxlQuality === preset.jxlQuality &&
    settings.jxlEffort === preset.jxlEffort &&
    settings.jxlLosslessJpeg === preset.jxlLosslessJpeg &&
    settings.grayscale === preset.grayscale &&
    settings.compactCbz === preset.compactCbz
  )
}
