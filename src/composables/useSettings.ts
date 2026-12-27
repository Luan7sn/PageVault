import { ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import type { Locale } from './useI18n'
import type { ThemeMode } from './useTheme'
import type { MessageKey } from '../i18n/en'

export type OutputFormat = 'webp' | 'avif' | 'jxl'
export type MetadataTarget = 'mihon' | 'komga' | 'hybrid'

export const metadataTargetOptions: { value: MetadataTarget; labelKey: MessageKey; hintKey: MessageKey }[] = [
  { value: 'mihon', labelKey: 'settings.metadata.mihonLabel', hintKey: 'settings.metadata.mihonHint' },
  { value: 'komga', labelKey: 'settings.metadata.komgaLabel', hintKey: 'settings.metadata.komgaHint' },
  { value: 'hybrid', labelKey: 'settings.metadata.hybridLabel', hintKey: 'settings.metadata.hybridHint' }
]

export const outputFormatOptions: { value: OutputFormat; label: string; hint: string; hintKey: MessageKey }[] = [
  { value: 'webp', label: 'WebP', hint: 'Fast encoding, broad reader compatibility', hintKey: 'scanner.format.webpHint' },
  { value: 'avif', label: 'AVIF', hint: 'Smaller files, native monochrome YUV 4:0:0 for B&W', hintKey: 'scanner.format.avifHint' },
  { value: 'jxl', label: 'JPEG XL', hint: 'High quality, supports lossless JPEG transcoding', hintKey: 'scanner.format.jxlHint' }
]

export interface CustomPreset {
  id: string
  name: string
  outputFormat: OutputFormat
  maxWidth: number
  webpQuality: number
  webpMethod: number
  avifQuality: number
  avifSpeed: number
  jxlQuality: number
  jxlEffort: number
  jxlLosslessJpeg: boolean
  grayscale: boolean
  compactCbz: boolean
}

/**
 * Folders and optimizer policy. The Rust side owns this data (it lives in the
 * app config directory), so the paths written here are the same ones the
 * organizer and the optimizer read.
 */
export interface AppSettings {
  organizerPath: string
  libraryPath: string
  optimizedPath: string
  outputFormat: OutputFormat
  /** Pages wider than this are resized before being encoded (`0` keeps original width). */
  maxWidth: number
  /** WebP quality used by the optimizer. */
  webpQuality: number
  /** Effort of the lossy WebP encoder, 0 (fastest) to 6 (slowest and smallest). */
  webpMethod: number
  /** AVIF quality (20..100). */
  avifQuality: number
  /** AVIF encoder speed preset (0..10). */
  avifSpeed: number
  /** JPEG XL quality (30..100). */
  jxlQuality: number
  /** JPEG XL encoder effort (1..9). */
  jxlEffort: number
  /** Transcodes unresized JPEGs losslessly when targeting JPEG XL. */
  jxlLosslessJpeg: boolean
  /** Converts pages to 8-bit grayscale (ideal for B&W manga on e-readers). */
  grayscale: boolean
  /** Packs every chapter folder of the optimized library into a `.cbz`. */
  compactCbz: boolean
  /** User-saved optimizer presets. */
  customPresets: CustomPreset[]
  /** Preferred UI language. */
  language: Locale
  /** UI color theme (`dark` or `light`). */
  theme: ThemeMode
  /** Target reader layout for `ComicInfo.xml` (`mihon`, `komga`, or `hybrid`). */
  metadataTarget: MetadataTarget
  /** Enabled optional plugin IDs from `%APPDATA%\PageVault\plugins`. */
  enabledModules: string[]
  /** Hides voluntary support links and post-optimization gratitude prompts. */
  hideSupportLinks: boolean
}

/** Keys of `AppSettings` that hold a folder path. */
export type PathKey = 'organizerPath' | 'libraryPath' | 'optimizedPath'

export type NumericPolicyKey =
  | 'maxWidth'
  | 'webpQuality'
  | 'webpMethod'
  | 'avifQuality'
  | 'avifSpeed'
  | 'jxlQuality'
  | 'jxlEffort'

export interface NumberField {
  key: NumericPolicyKey
  label: string
  labelKey: MessageKey
  hint: string
  hintKey: MessageKey
  min: number
  max: number
  step: number
  format?: OutputFormat
}

/**
 * Numeric settings, with the range the app accepts. The Rust side clamps them
 * again, so a hand edited `settings.json` cannot reach the encoder with a value
 * it would refuse.
 */
export const numberFields: NumberField[] = [
  {
    key: 'maxWidth',
    label: 'Max width',
    labelKey: 'scanner.field.maxWidth.label',
    hint: 'px — wider pages are resized before encoding (0 = keep original width)',
    hintKey: 'scanner.field.maxWidth.hint',
    min: 0,
    max: 4800,
    step: 120
  },
  {
    key: 'webpQuality',
    label: 'WebP quality',
    labelKey: 'scanner.field.webpQuality.label',
    hint: 'higher keeps more detail and uses more bytes',
    hintKey: 'scanner.field.webpQuality.hint',
    min: 40,
    max: 100,
    step: 1,
    format: 'webp'
  },
  {
    key: 'webpMethod',
    label: 'Encoder effort',
    labelKey: 'scanner.field.webpMethod.label',
    hint: '0 = fastest · 4 = ~2.5x faster for +0.4% bytes · 6 = slowest and smallest',
    hintKey: 'scanner.field.webpMethod.hint',
    min: 0,
    max: 6,
    step: 1,
    format: 'webp'
  },
  {
    key: 'avifQuality',
    label: 'AVIF quality',
    labelKey: 'scanner.field.avifQuality.label',
    hint: '20..100 (100 = lossless)',
    hintKey: 'scanner.field.avifQuality.hint',
    min: 20,
    max: 100,
    step: 1,
    format: 'avif'
  },
  {
    key: 'avifSpeed',
    label: 'AVIF speed',
    labelKey: 'scanner.field.avifSpeed.label',
    hint: '0 = slowest/smallest · 4 = balanced · 10 = fastest',
    hintKey: 'scanner.field.avifSpeed.hint',
    min: 0,
    max: 10,
    step: 1,
    format: 'avif'
  },
  {
    key: 'jxlQuality',
    label: 'JXL quality',
    labelKey: 'scanner.field.jxlQuality.label',
    hint: '30..100 (100 = lossless)',
    hintKey: 'scanner.field.jxlQuality.hint',
    min: 30,
    max: 100,
    step: 1,
    format: 'jxl'
  },
  {
    key: 'jxlEffort',
    label: 'JXL effort',
    labelKey: 'scanner.field.jxlEffort.label',
    hint: '1 = fastest · 7 = default · 9 = slowest/smallest',
    hintKey: 'scanner.field.jxlEffort.hint',
    min: 1,
    max: 9,
    step: 1,
    format: 'jxl'
  }
]

/** Clamps a numeric policy input to the range accepted by the backend. */
export function clampPolicyNumber(key: NumericPolicyKey, parsed: number): number {
  const field = numberFields.find(candidate => candidate.key === key)
  if (!field) return parsed

  if (key === 'maxWidth') {
    if (parsed <= 0) return 0
    return Math.min(field.max, Math.max(480, parsed))
  }

  return Math.min(field.max, Math.max(field.min, parsed))
}

/**
 * Loaded once per session: the settings change rarely and the screens read them
 * every time they mount, so keeping the last answer around avoids a round trip
 * to the backend on every mount.
 */
const settings = ref<AppSettings | null>(null)

export function useSettings() {
  async function loadSettings(): Promise<AppSettings> {
    if (!settings.value) settings.value = await invoke<AppSettings>('get_settings')
    return settings.value
  }

  async function saveSettings(next: AppSettings): Promise<AppSettings> {
    const saved = await invoke<AppSettings>('save_settings', { settings: next })
    settings.value = saved
    return saved
  }

  return {
    settings,
    loadSettings,
    saveSettings
  }
}
