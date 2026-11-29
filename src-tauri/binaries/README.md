# Sidecar Binaries

This directory holds platform-specific external binaries bundled by Tauri (`bundle.externalBin` in `src-tauri/tauri.conf.json`).

## JPEG XL Encoder (`cjxl`)

- **Binary:** `cjxl-x86_64-pc-windows-msvc.exe`
- **Source:** Official static Windows x64 release from [libjxl/libjxl](https://github.com/libjxl/libjxl/releases) (`jxl-x64-windows-static.zip`).
- **Naming convention:** Tauri requires `<name>-<target-triple>[.exe]` (e.g., `cjxl-x86_64-pc-windows-msvc.exe` on Windows x64).

## AVIF Encoder (`avifenc`)

- **Binary:** `avifenc-x86_64-pc-windows-msvc.exe` (v1.4.2)
- **Source:** Official static Windows x64 release from [AOMediaCodec/libavif](https://github.com/AOMediaCodec/libavif/releases) (`windows-artifacts.zip`).
- **Naming convention:** Tauri requires `<name>-<target-triple>[.exe]` (e.g., `avifenc-x86_64-pc-windows-msvc.exe` on Windows x64).
