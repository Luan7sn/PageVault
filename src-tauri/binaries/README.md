# Sidecar Binaries

This directory holds platform-specific external binaries bundled by Tauri (`bundle.externalBin` in `src-tauri/tauri.conf.json`).

## JPEG XL Encoder (`cjxl`)

- **Windows x64 Binary (checked in):** `cjxl-x86_64-pc-windows-msvc.exe`
- **Linux x86_64 Binary (gitignored, fetched in CI):** `cjxl-x86_64-unknown-linux-gnu`
- **Source:** Official static releases from [libjxl/libjxl](https://github.com/libjxl/libjxl/releases) (`jxl-x64-windows-static.zip` / `jxl-linux-x86_64-static.tar.lz`).
- **Naming convention:** Tauri requires `<name>-<target-triple>[.exe]` (e.g., `cjxl-x86_64-pc-windows-msvc.exe` on Windows x64, `cjxl-x86_64-unknown-linux-gnu` on Linux x86_64).

## AVIF Encoder (`avifenc`)

- **Windows x64 Binary (checked in):** `avifenc-x86_64-pc-windows-msvc.exe` (v1.4.2)
- **Linux x86_64 Binary (gitignored, fetched/built in CI):** `avifenc-x86_64-unknown-linux-gnu` (v1.4.2)
- **Source:** Official releases from [AOMediaCodec/libavif](https://github.com/AOMediaCodec/libavif/releases) (`windows-artifacts.zip` / `linux-artifacts.zip`, or static build on Ubuntu 22.04 if host glibc differs).
- **Naming convention:** Tauri requires `<name>-<target-triple>[.exe]`.

## Fetching Linux Sidecars Locally

On Linux x86_64, run the helper script before `npm run tauri dev`, `npm run tauri build`, or `cargo test`:

```bash
bash scripts/fetch-linux-sidecars.sh
```
