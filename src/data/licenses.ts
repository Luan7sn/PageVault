export interface ThirdPartyLicense {
  name: string
  license: string
  role: string
}

export const APP_VERSION = '1.0.1'
export const APP_LICENSE = 'GNU GPL-3.0 (GPL-3.0-only)'

export const THIRD_PARTY_LICENSES: readonly ThirdPartyLicense[] = [
  { name: 'libwebp / webp', license: 'BSD-3-Clause / MIT / Apache-2.0', role: 'WebP encoding & decoding' },
  { name: 'libavif / avifenc', license: 'BSD-2-Clause', role: 'AVIF encoder sidecar' },
  { name: 'libaom', license: 'BSD-2-Clause / AOM Patent License 1.0', role: 'AV1 codec used by avifenc' },
  { name: 'libjxl / cjxl', license: 'BSD-3-Clause', role: 'JPEG XL encoder sidecar' },
  { name: 'image', license: 'MIT / Apache-2.0', role: 'Image decoding' },
  { name: 'fast_image_resize', license: 'MIT / Apache-2.0', role: 'SIMD image downscaling' },
  { name: 'rav1e / ravif / avif-serialize', license: 'BSD-2-Clause / BSD-3-Clause', role: 'Pure-Rust AVIF fallback' },
  { name: 'jxl-oxide', license: 'MIT / Apache-2.0', role: 'JPEG XL decoding' },
  { name: 'zip', license: 'MIT', role: '.cbz / .zip archive creation and extraction' },
  { name: 'trash', license: 'MIT', role: 'Safe deletion to the OS Recycle Bin' },
  { name: 'rayon', license: 'MIT / Apache-2.0', role: 'Parallel library processing' },
  { name: 'Tauri', license: 'MIT / Apache-2.0', role: 'Desktop application framework' },
  { name: 'Vue 3', license: 'MIT', role: 'Reactive UI framework' },
  { name: 'Tailwind CSS', license: 'MIT', role: 'Utility-first styling' },
  { name: 'Inter Variable', license: 'SIL OFL 1.1', role: 'Bundled UI typeface' }
]
