# PageVault

**Local-first Windows (x64) & Linux (x86_64) desktop suite to audit, organize, clean, tag, and optimize manga & comic libraries.**

[![License: GPL-3.0](https://img.shields.io/badge/License-GPL--3.0-purple.svg)](LICENSE)
[![Platforms: Windows x64 | Linux x86_64](https://img.shields.io/badge/Platforms-Windows%20x64%20%7C%20Linux%20x86__64-blue.svg)](https://github.com/Luan7sn/PageVault/releases)
[![CI](https://github.com/Luan7sn/PageVault/actions/workflows/ci.yml/badge.svg)](https://github.com/Luan7sn/PageVault/actions/workflows/ci.yml)
[![Release](https://github.com/Luan7sn/PageVault/actions/workflows/release.yml/badge.svg)](https://github.com/Luan7sn/PageVault/actions/workflows/release.yml)
[![Ko-fi](https://img.shields.io/badge/Support-Ko--fi-ff5e5b.svg)](https://ko-fi.com/mirror7)

<p align="center">
  <a href="https://github.com/Luan7sn/PageVault/releases/latest">
    <img src="https://img.shields.io/badge/Download_Latest-Windows_%26_Linux-a855f7?style=for-the-badge&logo=github&logoColor=white" alt="Download Latest Release (Windows & Linux)" />
  </a>
  <a href="https://mirror7.itch.io/pagevault">
    <img src="https://img.shields.io/badge/itch.io-Download_%28%240%2B%29-fa5c5c?style=for-the-badge&logo=itch.io&logoColor=white" alt="Download on itch.io ($0+)" />
  </a>
</p>

---

PageVault is built with **Tauri 2 + Rust + Vue 3 + TypeScript** for collectors, self-hosters, and readers using **Mihon / Aniyomi**, **Komga**, **Kavita**, **Suwayomi**, e-readers, and `.cbz` apps.

- **100% Free & Open-Source (GNU GPL-3.0):** No DRM, no paywalls, no feature locks, no telemetry.
- **100% Offline & Local-First:** All scanning, hashing, extraction, optimization, and `.cbz` packing run locally on your machine. Network requests occur only when you explicitly click a metadata lookup button.
- **Non-Destructive by Design:** Your original `Library` folder is never overwritten; optimized output goes to a separate `Optimized` folder, and user-initiated cleanups default to the **system Recycle Bin / Trash**.

<p align="center">
  <img src="docs/assets/library-scanner.png" alt="PageVault Library Scanner & Health Dashboard" width="860" />
</p>

---

## Core Workflow

```text
Scan  ──▶  Extract (.zip/.cbz)  ──▶  Organize (Dry-Run)  ──▶  Optimize (WebP/AVIF/JXL)  ──▶  Export .cbz
```

### Key Features

- **Library Scanner & Health Dashboard:** Live KPI cards (series, chapters, pages, disk usage, space saved) with clickable alerts for missing covers, missing `ComicInfo.xml`, and integrity issues.
- **Built-in Extractor (`.zip` / `.cbz`):** Parallel Rust extractor with Zip Slip protection, redundant root-folder flattening, and optional safe Recycle Bin cleanup of source archives.
- **Safe Organizer with Dry-Run Preview:** Generates `cover.<ext>`, moves loose pages into `Chapter 1`, and moves series into `Library` with conflict-safe naming (`Series (2)`).
- **Multi-Codec Image Optimizer:** Parallel Rust pipeline supporting **WebP**, **AVIF** (`avifenc` + pure-Rust fallback), and **JPEG XL** (`cjxl` + lossless JPEG transcoding), with resumable progress (`.optimize-done`) and cooperative cancellation.
- **Direct `.cbz` Export (No Optimization):** Pack original chapter folders (or copy existing `.cbz` chapters) directly into Stored `.cbz` archives without re-encoding or resizing, exporting to `Optimized` or a custom folder with skip/overwrite control, `ComicInfo.xml` embedding per reader target, and Batch Queue support.
- **1-Chapter Savings Simulator:** Benchmark **Original vs WebP vs AVIF vs JPEG XL** on a single chapter and estimate full-library size and conversion time before committing.
- **Duplicate Finder:** Parallel perceptual hashing (pHash/dHash) + exact hash matching with **Compare 2 Folders** (Inbox vs Library) and **Internal Duplicates** modes, side-by-side preview, smart auto-selection, Dry-Run, and Recycle Bin deletion.
- **Integrity Checker:** Detects corrupted `.cbz`/`.zip` archives, truncated/0-byte images, and empty chapters before long batch runs.
- **Metadata Editor & Batch Edit:** Fetch from **AniList**, **MangaDex**, or **MangaUpdates**, inspect tags alphabetically in **View Tags**, and batch-edit multiple series at once.
- **Productivity & Polish:** Batch Queue & Profiles, drag-and-drop folders/archives, Light/Dark themes, **EN / PT-BR** UI, keyboard shortcuts (`?`), and an integrated Execution Log Viewer.

---

## Screenshots

| | |
|---|---|
| ![1-Chapter Savings Simulator](docs/assets/savings-simulator.png)<br>**1-Chapter Savings Simulator** — Compare Original vs WebP / AVIF / JPEG XL before committing | ![Optimizer Settings & Device Presets](docs/assets/optimizer.png)<br>**Presets, Codecs & Optimizer Settings** — Device presets, quality, grayscale, and `.cbz` target |
| ![Duplicate Finder](docs/assets/duplicate-finder.png)<br>**Duplicate Finder** — Perceptual hashing (pHash/dHash), side-by-side comparison & Dry-Run | ![Metadata Editor](docs/assets/metadata-editor.png)<br>**Metadata Editor** — Fetch from AniList, MangaDex, or MangaUpdates & manage tags |
| ![Organize Dry-Run Preview](docs/assets/organizer.png)<br>**Organize Dry-Run Preview** — Preview folder moves and cover generation safely | ![Library Integrity Checker](docs/assets/integrity-checker.png)<br>**Library Integrity Checker** — Catch corrupted `.cbz`/`.zip` archives and 0-byte pages |

---

## Reader Compatibility Guide

Configure your metadata output format in **Settings → Metadata & Reader Compatibility**:

| Reader / Server | Recommended Target | How PageVault Prepares Your Library |
|---|---|---|
| **Mihon / Aniyomi / Suwayomi** | `Mihon / Aniyomi` | Writes `ComicInfo.xml` in the series root folder alongside `cover.<ext>` and chapter `.cbz` files. |
| **Komga / Kavita** | `Komga / Kavita` | Embeds `ComicInfo.xml` directly inside each chapter `.cbz` archive. |
| **Mixed Setup** | `Hybrid` | Writes `ComicInfo.xml` both in the series root folder and inside every chapter `.cbz`. |
| **Kindle / Kobo / Boox** | `1440px — E-Reader` preset | Caps width to `1440px` and enables **8-bit grayscale** for crisp e-ink and smaller files. |

---

## Codecs & Device Presets

### Built-in Device Presets

| Preset | Max Width | Color Mode | Target Use |
|---|---|---|---|
| **Tablet / 1080p** | `1600px` | Color | Balanced size and sharpness for tablets and desktop monitors |
| **Smartphone Landscape / HiDPI** | `2400px` | Color | High-DPI phones and wide landscape reading |
| **E-Reader (Kindle / Kobo / Boox)** | `1440px` | 8-bit Grayscale | Crisp B&W manga on e-ink displays |
| **Original** | `0` (no resize) | Color | Keep native resolution while re-encoding or packing `.cbz` |

You can also save and reuse your own **Custom Presets** directly in the Scanner settings panel.

### Supported Codecs

| Codec | Encoder | Highlights |
|---|---|---|
| **WebP** | `libwebp` | Fast encoding, broad reader compatibility, effort `0..=6` |
| **AVIF** | `avifenc` (`libaom`) + `ravif` fallback | High compression efficiency, native monochrome YUV `4:0:0` for grayscale |
| **JPEG XL** | `cjxl` (`libjxl`) | High visual quality and **lossless JPEG transcoding** when unresized |

---

## Mainstream Metadata & Optional Plugins

Out of the box, PageVault includes only mainstream metadata providers:
- **AniList** (GraphQL)
- **MangaDex** (REST)
- **MangaUpdates**

Additional or specialized metadata extractors live outside the core app as optional declarative plugins (`%APPDATA%\PageVault\plugins` on Windows, `~/.local/share/PageVault/plugins` on Linux; each in its own subfolder with a `manifest.json`) and can be toggled on/off under **Settings → Modules**.

---

## Installation & Verification (Windows x64 & Linux x86_64)

Download the latest release from **[GitHub Releases](https://github.com/Luan7sn/PageVault/releases)** or **[itch.io ($0+)](https://mirror7.itch.io/pagevault)**:

### Windows (x64)

1. **NSIS Installer (`PageVault_*_x64-setup.exe`)** — Standard per-user Windows installer (English & Portuguese BR).
2. **MSI Installer (`PageVault_*_x64_en-US.msi`)** — Windows Installer package.
3. **Portable (`PageVault-v1.0.1-windows-x64-portable.zip`)** — Extract anywhere and run `pagevault.exe` (`avifenc.exe` and `cjxl.exe` are included alongside it).

### Linux (x86_64)

1. **AppImage (`PageVault_*.AppImage`)** — Portable Linux bundle (`avifenc` and `cjxl` included):
   ```bash
   chmod +x PageVault_*.AppImage
   ./PageVault_*.AppImage
   ```
2. **Debian / Ubuntu (`.deb`)** — `sudo apt install ./PageVault_*_amd64.deb`
3. **Fedora / openSUSE / RHEL (`.rpm`)** — `sudo dnf install ./PageVault-*.x86_64.rpm`

> **Linux Wayland + Nvidia note:** If the WebKitGTK window renders blank on some Nvidia/Wayland setups, launch with `WEBKIT_DISABLE_DMABUF_RENDERER=1 ./PageVault_*.AppImage` (or `pagevault`).

### Verify Download Integrity (`SHA256SUMS.txt`)

**Windows (PowerShell):**
```powershell
Get-FileHash .\PageVault-v1.0.1-windows-x64-portable.zip -Algorithm SHA256
```

**Linux (bash):**
```bash
sha256sum -c SHA256SUMS.txt --ignore-missing
```

Compare the output against the corresponding entry in `SHA256SUMS.txt` attached to the GitHub Release.

### Windows SmartScreen Notice

PageVault releases are currently unsigned, community-built open-source builds. On first launch or install, **Windows Defender SmartScreen** may show a *"Windows protected your PC"* prompt — click **More info → Run anyway** after verifying the file hash against `SHA256SUMS.txt` from the official GitHub Release.

### Default Folders

| Folder | Windows | Linux |
|---|---|---|
| **Inbox** | `Documents\PageVault\Inbox` | `~/Documents/PageVault/Inbox` |
| **Library** | `Documents\PageVault\Library` | `~/Documents/PageVault/Library` |
| **Optimized** | `Documents\PageVault\Optimized` | `~/Documents/PageVault/Optimized` |
| **Settings** | `%APPDATA%\com.luans.pagevault\settings.json` | `~/.config/com.luans.pagevault/settings.json` |
| **Logs** | `%LOCALAPPDATA%\com.luans.pagevault\logs` | `~/.local/share/com.luans.pagevault/logs` |

The default `Inbox`, `Library`, and `Optimized` folders are created automatically on first launch unless customized in Settings.

---

## Building from Source

### Prerequisites

- **Node.js** 20+
- **Rust** 1.95+ (`rustup default stable`)
- **Windows:** MSVC Build Tools (Visual Studio Build Tools with C++ workload) and WebView2 (pre-installed on Windows 10/11)
- **Linux (Ubuntu/Debian):** `libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev patchelf build-essential libssl-dev pkg-config curl jq unzip lzip cmake ninja-build nasm`

### Commands

**Windows (PowerShell):**
```powershell
npm install
npm run tauri dev                  # Start Vite + Tauri dev window
npm run tauri build                # Build release binary + NSIS/MSI installers
powershell -ExecutionPolicy Bypass -File scripts/build-portable.ps1
```

**Linux (bash):**
```bash
npm install
bash scripts/fetch-linux-sidecars.sh   # Fetch/build static cjxl & avifenc sidecars
npm run tauri dev                      # Start Vite + Tauri dev window
npm run tauri build -- --bundles deb,rpm,appimage
```

---

## Voluntary Support

PageVault is **100% Free & Open-Source under GNU GPL-3.0**. There are no locked features, subscriptions, or telemetry. If PageVault saved you gigabytes of storage or hours of manual work and you'd like to support maintenance:

- **Ko-fi:** https://ko-fi.com/mirror7
- **itch.io (Pay-What-You-Want `$0+`):** https://mirror7.itch.io/pagevault

*(You can hide all support links from the UI at any time in **Settings → General → Hide voluntary support links**.)*

---

## Contributing, Security & License

- Contributions are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md).
- To report a security issue, see [SECURITY.md](SECURITY.md).
- Release history is tracked in [CHANGELOG.md](CHANGELOG.md).
- Licensed under **GNU GPL-3.0 (`GPL-3.0-only`)** — see [LICENSE](LICENSE) and [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
