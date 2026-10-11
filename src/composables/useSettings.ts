import { ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'

/**
 * Folders and optimizer policy. The Rust side owns this data (it lives in the
 * app config directory), so the paths written here are the same ones the
 * organizer and the optimizer read.
 */
export interface AppSettings {
  organizerPath: string
  libraryPath: string
  optimizedPath: string
  /** Pages wider than this are resized before being encoded. */
  maxWidth: number
  /** WebP quality used by the optimizer. */
  webpQuality: number
  /** Effort of the lossy encoder, 0 (fastest) to 6 (slowest and smallest). */
  webpMethod: number
  /** Packs every chapter folder of the optimized library into a `.cbz`. */
  compactCbz: boolean
}

/** Keys of `AppSettings` that hold a folder path. */
export type PathKey = 'organizerPath' | 'libraryPath' | 'optimizedPath'

interface NumberField {
  key: 'maxWidth' | 'webpQuality' | 'webpMethod'
  label: string
  hint: string
  min: number
  max: number
  step: number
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
    hint: 'px — wider pages are resized before being encoded (2408 = a Galaxy M53 in landscape)',
    min: 480,
    max: 4800,
    step: 120
  },
  {
    key: 'webpQuality',
    label: 'WebP quality',
    hint: 'higher keeps more detail and uses more bytes',
    min: 40,
    max: 100,
    step: 1
  },
  {
    key: 'webpMethod',
    label: 'Encoder effort',
    hint: '4 = about 2.5x faster for +0.4% of bytes · 6 = slowest and smallest',
    min: 4,
    max: 6,
    step: 1
  }
]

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

  async function saveSettings(next: AppSettings): Promise<void> {
    settings.value = await invoke<AppSettings>('save_settings', { settings: next })
  }

  return {
    settings,
    loadSettings,
    saveSettings
  }
}
