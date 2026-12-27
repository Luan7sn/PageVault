# Third-Party Licenses & Attributions

PageVault is licensed under the **GNU General Public License v3.0 (GPL-3.0-only)** — see [LICENSE](LICENSE).
It builds upon the following open-source libraries, codecs, and tools:

## Bundled Sidecar Encoders

| Component | License | Source / Role |
|---|---|---|
| `libavif` / `avifenc` | BSD-2-Clause | [AOMediaCodec/libavif](https://github.com/AOMediaCodec/libavif) — AVIF encoder sidecar |
| `libaom` | BSD-2-Clause / AOM Patent License 1.0 | [aomedia.googlesource.com/aom](https://aomedia.googlesource.com/aom/) — AV1 video/image codec used by `avifenc` |
| `libjxl` / `cjxl` | BSD-3-Clause | [libjxl/libjxl](https://github.com/libjxl/libjxl) — JPEG XL encoder sidecar |

## Rust Backend Dependencies (`src-tauri/Cargo.toml`)

| Crate | License | Role |
|---|---|---|
| `webp` (`libwebp`) | BSD-3-Clause / MIT / Apache-2.0 | WebP encoding and decoding |
| `image` | MIT / Apache-2.0 | Image decoding (JPEG, PNG, WebP, BMP, GIF, TIFF) |
| `fast_image_resize` | MIT / Apache-2.0 | SIMD image downscaling |
| `ravif` / `rav1e` / `avif-serialize` | BSD-2-Clause / BSD-3-Clause | Pure-Rust AVIF encoding fallback |
| `zenavif` / `zenpixels-convert` | MIT / Apache-2.0 | AVIF decoding & pixel format conversion |
| `jxl-oxide` | MIT / Apache-2.0 | JPEG XL decoding |
| `zip` | MIT | `.cbz` / `.zip` archive creation and extraction |
| `trash` | MIT | Safe deletion to the OS Recycle Bin |
| `rayon` | MIT / Apache-2.0 | Parallel image & library processing |
| `rgb` | MIT | RGB/RGBA pixel slice types |
| `serde` / `serde_json` / `log` | MIT / Apache-2.0 | Serialization and logging |
| `tauri` & plugins (`dialog`, `http`, `log`) | MIT / Apache-2.0 | Desktop application framework |

## Frontend Dependencies (`package.json`)

| Package | License | Role |
|---|---|---|
| `vue` | MIT | Reactive UI framework |
| `tailwindcss` | MIT | Utility-first styling |
| `@fontsource-variable/inter` | SIL Open Font License 1.1 | Bundled UI typeface |
| `@tauri-apps/api` & plugins (`dialog`, `http`) | MIT / Apache-2.0 | Tauri frontend bindings |
