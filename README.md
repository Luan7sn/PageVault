# PageVault

**Local-first Windows (x64) desktop suite to audit, organize, clean, tag, and optimize manga & comic libraries.**

[![License: GPL-3.0](https://img.shields.io/badge/License-GPL--3.0-purple.svg)](LICENSE)
[![Platform: Windows x64](https://img.shields.io/badge/Platform-Windows%20x64-blue.svg)](https://github.com/Luan7sn/PageVault/releases)
[![CI](https://github.com/Luan7sn/PageVault/actions/workflows/ci.yml/badge.svg)](https://github.com/Luan7sn/PageVault/actions/workflows/ci.yml)
[![Release](https://github.com/Luan7sn/PageVault/actions/workflows/release.yml/badge.svg)](https://github.com/Luan7sn/PageVault/actions/workflows/release.yml)
[![Ko-fi](https://img.shields.io/badge/Support-Ko--fi-ff5e5b.svg)](https://ko-fi.com/luan7sn)
[![GitHub Sponsors](https://img.shields.io/badge/Sponsor-GitHub-ea4aaa.svg)](https://github.com/sponsors/Luan7sn)

[🇧🇷 Resumo em Português (PT-BR)](#-resumo-em-português-pt-br)

---

PageVault is built with **Tauri 2 + Rust + Vue 3 + TypeScript** for collectors, self-hosters, and readers using **Mihon / Aniyomi**, **Komga**, **Kavita**, **Suwayomi**, e-readers, and `.cbz` apps.

- **100% Free & Open-Source (GNU GPL-3.0):** No DRM, no paywalls, no feature locks, no telemetry.
- **100% Offline & Local-First:** All scanning, hashing, extraction, optimization, and `.cbz` packing run locally on your machine. Network requests occur only when you explicitly click a metadata lookup button.
- **Non-Destructive by Design:** Your original `Library` folder is never overwritten; optimized output goes to a separate `Optimized` folder, and user-initiated cleanups default to the **Windows Recycle Bin**.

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

Additional or specialized metadata extractors live outside the core app as optional declarative plugins in `%APPDATA%\PageVault\plugins` (each in its own subfolder with a `manifest.json`) and can be toggled on/off under **Settings → Modules**.

---

## Installation & Verification (Windows x64)

Download the latest release from **[GitHub Releases](https://github.com/Luan7sn/PageVault/releases)** or **[itch.io ($0+)](https://luan7sn.itch.io/pagevault)**:

1. **NSIS Installer (`PageVault_*_x64-setup.exe`)** — Standard per-user Windows installer (English & Portuguese BR).
2. **MSI Installer (`PageVault_*_x64_en-US.msi`)** — Windows Installer package.
3. **Portable (`PageVault-v1.0.0-windows-x64-portable.zip`)** — Extract anywhere and run `pagevault.exe` (`avifenc.exe` and `cjxl.exe` are included alongside it).

### Verify Download Integrity (`SHA256SUMS.txt`)

```powershell
Get-FileHash .\PageVault-v1.0.0-windows-x64-portable.zip -Algorithm SHA256
```

Compare the output against the corresponding entry in `SHA256SUMS.txt` attached to the GitHub Release.

### Windows SmartScreen Notice

`v1.0.0` is an unsigned, community-built open-source release. On first launch or install, **Windows Defender SmartScreen** may show a *"Windows protected your PC"* prompt — click **More info → Run anyway** after verifying the file hash against `SHA256SUMS.txt` from the official GitHub Release.

### Default Folders

| Folder | Default Path |
|---|---|
| **Inbox** | `Documents\PageVault\Inbox` |
| **Library** | `Documents\PageVault\Library` |
| **Optimized** | `Documents\PageVault\Optimized` |
| **Settings** | `%APPDATA%\com.luans.pagevault\settings.json` |
| **Logs** | `%LOCALAPPDATA%\com.luans.pagevault\logs` |

---

## Building from Source

### Prerequisites

- **Node.js** 20+
- **Rust** 1.95+ (`rustup default stable`)
- **MSVC Build Tools** (Visual Studio Build Tools with C++ workload)
- **WebView2** (pre-installed on Windows 10/11)

### Commands

```powershell
npm install
npm run tauri dev                  # Start Vite + Tauri dev window
npm run tauri build                # Build release binary + NSIS/MSI installers
powershell -ExecutionPolicy Bypass -File scripts/build-portable.ps1
```

---

## Voluntary Support

PageVault is **100% Free & Open-Source under GNU GPL-3.0**. There are no locked features, subscriptions, or telemetry. If PageVault saved you gigabytes of storage or hours of manual work and you'd like to support maintenance:

- **Ko-fi:** https://ko-fi.com/luan7sn
- **GitHub Sponsors:** https://github.com/sponsors/Luan7sn
- **itch.io (Pay-What-You-Want `$0+`):** https://luan7sn.itch.io/pagevault

*(You can hide all support links from the UI at any time in **Settings → General → Hide voluntary support links**.)*

---

## Contributing, Security & License

- Contributions are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md).
- To report a security issue, see [SECURITY.md](SECURITY.md).
- Release history is tracked in [CHANGELOG.md](CHANGELOG.md).
- Licensed under **GNU GPL-3.0 (`GPL-3.0-only`)** — see [LICENSE](LICENSE) and [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

---

## 🇧🇷 Resumo em Português (PT-BR)

O **PageVault** é uma suíte desktop *local-first* para **Windows (x64)** que audita, organiza, edita metadados e otimiza bibliotecas locais de mangás e quadrinhos para **Mihon / Aniyomi**, **Komga**, **Kavita**, **Suwayomi** e leitores de `.cbz`.

### Fluxo Principal

`Scan → Extrair (.zip/.cbz) → Organizar (Dry-Run) → Otimizar (WebP/AVIF/JXL) → Exportar .cbz`

- **100% Gratuito e Open-Source (GNU GPL-3.0):** sem paywalls, DRM ou telemetria.
- **100% Offline:** todo processamento ocorre localmente; requisições de rede só acontecem quando você solicita busca de metadados (**AniList**, **MangaDex**, **MangaUpdates**).
- **Segurança:** arquivos originais na pasta `Library` nunca são sobrescritos, exclusões no **Extrator** e **Duplicate Finder** vão para a **Lixeira do Windows**, e há modo **Simulação (Dry-Run)**.
- **Compatibilidade com Leitores:** escolha em **Configurações** entre `Mihon / Aniyomi` (`ComicInfo.xml` na pasta da série), `Komga / Kavita` (`ComicInfo.xml` embutido em cada `.cbz`) ou `Híbrido`. Também é possível exportar `.cbz` diretamente sem re-codificação ou redimensionamento.
- **Presets & Simulador:** presets de 1 clique (`1600px Tablet`, `2400px Smartphone HiDPI`, `1440px E-Reader` com escala de cinza 8-bit, `Original`) e **Simulador de Economia** de 1 capítulo antes de converter a biblioteca inteira.
- **Instalação:** baixe o instalador **NSIS** (`.exe` com suporte a Inglês e Português BR), **MSI** ou o pacote **Portable (`.zip`)** em [GitHub Releases](https://github.com/Luan7sn/PageVault/releases) ou [itch.io ($0+)](https://luan7sn.itch.io/pagevault). Por ser um binário open-source sem assinatura paga, o **Windows SmartScreen** pode exibir um aviso na primeira execução (*Mais informações → Executar assim mesmo*); confira o hash em `SHA256SUMS.txt`.
