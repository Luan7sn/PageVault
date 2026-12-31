# Changelog

All notable changes to **PageVault** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.0.1] - 2026-12-31

### Added
- **Linux x86_64 Packaging & CI:** Automated GitHub Actions builds for `.AppImage`, `.deb`, and `.rpm` with bundled static `avifenc` and `cjxl` sidecars (`scripts/fetch-linux-sidecars.sh`), unified cross-platform `SHA256SUMS.txt`, and cross-platform CI checks.
- **First-Launch Default Folders:** Automatically creates `Inbox`, `Library`, and `Optimized` folders on startup when using default paths.
- **Documentation & Showcase:** Added UI screenshots and direct Download CTA buttons to `README.md`.

### Changed
- **Support Links:** Removed GitHub Sponsors links and updated Ko-fi and itch.io links across the UI and documentation.

### Fixed
- **Cross-Platform Metadata & Build:** Normalized `ComicInfo.xml` line endings to LF across platforms and resolved a non-Windows `unused_mut` compiler warning in `optimizer.rs`.
- **Duplicate Finder UI:** Widened the `Hash algorithm` dropdown so `pHash (DCT perceptual)` is no longer clipped.

## [1.0.0] - 2026-12-27

### Added
- **PageVault Identity & GPL-3.0 Licensing:** Rebranded to PageVault under `GPL-3.0-only`, added `THIRD_PARTY_LICENSES.md`, `About & Licenses` modal, and default folders under `Documents\PageVault\{Inbox, Library, Optimized}`.
- **Device Presets & E-Reader Mode:** One-click presets (`1600px Tablet / 1080p`, `2400px Smartphone HiDPI`, `1440px E-Reader` with 8-bit grayscale, `Original`) plus custom user-saved presets.
- **Multi-Codec Optimizer:** Parallel Rust optimization pipeline for **WebP** (`libwebp`), **AVIF** (`avifenc` sidecar + pure-Rust `ravif` fallback), and **JPEG XL** (`cjxl` sidecar + lossless JPEG transcoding), with resumable progress and `.cbz` packing.
- **Direct `.cbz` Export (No Optimization):** Pack chapter folders (or copy existing `.cbz` chapters) directly into Stored `.cbz` archives with zero re-encoding or resizing, supporting the default `Optimized` folder or a custom destination, overwrite/skip toggle, source/destination overlap protection, cooperative cancellation, Batch Queue integration, and `ComicInfo.xml` target handling (`Mihon / Aniyomi`, `Komga / Kavita`, `Hybrid`).
- **Built-in Extractor:** Native Rust `.zip` / `.cbz` extractor with Zip Slip protection, redundant root-folder flattening, and optional Windows Recycle Bin cleanup.
- **Organize Dry-Run Preview:** Preview folder moves, cover generation, and conflict renames before modifying the library.
- **Duplicate Finder & Integrity Checker:** Parallel perceptual hashing (pHash/dHash) with Compare 2 Folders and Internal Duplicates modes, side-by-side comparison, smart auto-select, Recycle Bin deletion, and `.cbz`/image integrity auditing.
- **Mainstream Metadata & Reader Compatibility:** Built-in **AniList**, **MangaDex**, and **MangaUpdates** lookups, `View Tags` alphabetical grid modal, batch metadata editing, and `ComicInfo.xml` target selection (`Mihon / Aniyomi`, `Komga / Kavita`, `Hybrid`).
- **Optional Plugin Architecture:** Declarative metadata plugin loader from `%APPDATA%\PageVault\plugins` with UI toggles under **Settings → Modules**.
- **Dashboard, Simulator & Productivity UX:** Library Health Dashboard, 1-Chapter Savings Simulator, Batch Queue & Profiles, drag-and-drop folders/archives, keyboard shortcuts (`?`), Light/Dark themes, EN/PT-BR i18n, and integrated Execution Log Viewer.
- **Windows Packaging & Voluntary Support:** Automated GitHub Actions CI/Release workflows (NSIS, MSI, Portable `.zip`, `SHA256SUMS.txt`) and discreet, hideable Ko-fi / itch.io links.
