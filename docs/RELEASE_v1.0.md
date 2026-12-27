# PageVault `v1.0.0` Release & Launch Kit

## 1. Publishing the GitHub Release (`v1.0.0`)

1. Ensure the working tree is clean on `main` and all QA checks pass.
2. Create and push the `v1.0.0` tag:
   ```powershell
   git tag -a v1.0.0 -m "PageVault v1.0.0"
   git push origin main
   git push origin v1.0.0
   ```
3. Wait for `.github/workflows/release.yml` to finish. It will automatically:
   - Run `npm test`, `npm run build`, `cargo test`, and `cargo clippy`;
   - Build the Windows x64 **NSIS** and **MSI** installers;
   - Package `PageVault-v1.0.0-windows-x64-portable.zip` (with `avifenc.exe` and `cjxl.exe`);
   - Generate and verify `SHA256SUMS.txt`;
   - Create the GitHub Release and attach all artifacts.

---

## 2. Clean Windows Smoke-Test Checklist

Before announcing `v1.0.0` publicly, run this checklist on a clean Windows 10/11 x64 environment (or Windows Sandbox):

- [ ] Verify `SHA256SUMS.txt` against downloaded NSIS `.exe`, MSI `.msi`, and Portable `.zip`.
- [ ] Install via **NSIS** (`English` and `PortugueseBR` prompts) and launch cleanly; uninstall cleanly.
- [ ] Install via **MSI** and launch cleanly.
- [ ] Extract **Portable `.zip`** to a fresh folder and launch `pagevault.exe`.
- [ ] Run end-to-end pipeline on a sample library:
  - **Scan** library → verify KPI Dashboard cards & alerts.
  - **Extract** `.zip`/`.cbz` → verify redundant root-folder flattening and Recycle Bin option.
  - **Organize (Dry-Run)** → preview and apply.
  - **Duplicate Finder** → test Compare 2 Folders and Internal Duplicates + Recycle Bin.
  - **Integrity Checker** → verify clean report.
  - **Optimize** → test **WebP**, **AVIF**, and **JPEG XL** (confirm no console windows flash from `avifenc`/`cjxl`) + **Export `.cbz`**.
  - **Metadata** → test AniList / MangaDex lookup, `View Tags`, and Komga/Kavita embedded `ComicInfo.xml` in `.cbz`.
  - **Settings & Support** → test EN/PT-BR switch, Light/Dark theme, and "Hide voluntary support links".

---

## 3. itch.io Page Setup (Pay-What-You-Want `$0+`)

- **Title:** PageVault — Local Manga & Comic Library Suite
- **Kind of project:** Downloadable / Tool (Windows x64)
- **Pricing:** `$0` or donate (**Pay What You Want**, suggested `$5`) — clearly state that PageVault is 100% Free & Open-Source under GNU GPL-3.0 with no locked features.
- **Uploads:**
  - `PageVault-v1.0.0-windows-x64-portable.zip`
  - `PageVault_1.0.0_x64-setup.exe`
  - `SHA256SUMS.txt`
- **Tags:** `manga`, `comics`, `cbz`, `webp`, `avif`, `jpeg-xl`, `open-source`, `windows`, `desktop-app`

---

## 4. Ko-fi Page Description

> **PageVault** is a 100% free, open-source (GNU GPL-3.0), offline-first Windows desktop suite for organizing, auditing, tagging, and optimizing local manga & comic libraries (WebP, AVIF, JPEG XL, `.cbz`, Mihon/Aniyomi, Komga, Kavita).
>
> There are no paywalls, DRM, or telemetry — every feature is free forever. If PageVault saved you gigabytes of disk space or hours of manual library cleanup, a coffee helps keep updates and maintenance going!

---

## 5. Community Launch Posts

### `r/mangacollectors` / Digital Readers
**Title:** `[Release] PageVault v1.0 (Free, Open-Source, Offline) — Organize, deduplicate, tag & optimize local manga/comic libraries for Mihon, Komga, Kavita & E-Readers`

> Hi everyone! I've just released **PageVault v1.0** for Windows x64 — a free, GPL-3.0, 100% local-first desktop app built with Rust + Tauri + Vue 3.
>
> **What it does (`Scan → Extract → Organize → Optimize → Export .cbz`):**
> - **Built-in Extractor & Safe Organizer:** Extracts `.zip`/`.cbz` with Zip Slip protection, flattens redundant folders, and previews moves with Dry-Run before touching your library.
> - **Multi-Codec Optimizer + 1-Chapter Simulator:** Convert pages in parallel to **WebP**, **AVIF**, or **JPEG XL** (including lossless JPEG→JXL transcoding) and pack chapters into `.cbz`. Test 1 chapter first with the Savings Simulator to see exact size/time estimates.
> - **Device Presets:** One-click `1600px Tablet`, `2400px HiDPI`, `Original`, or `1440px E-Reader` with **8-bit grayscale** for Kindle/Kobo/Boox.
> - **Duplicate Finder & Integrity Checker:** Perceptual hashing (pHash/dHash) to catch duplicate/recompressed pages and detect corrupted `.cbz`/images before batch runs.
> - **Metadata & Reader Targets:** Fetch from AniList, MangaDex, or MangaUpdates, and choose whether `ComicInfo.xml` is written for **Mihon/Aniyomi**, embedded inside `.cbz` for **Komga/Kavita**, or **Hybrid**.
>
> **Download & Source:** GitHub Releases / itch.io (`$0+`) — zero telemetry, zero paywalls.

### `r/selfhosted` & `r/DataHoarder`
**Title:** `PageVault v1.0 — Local-first Windows suite to deduplicate, audit integrity, embed ComicInfo.xml, and batch-compress comic/manga libraries (WebP/AVIF/JXL) for Komga & Kavita`

> If you self-host **Komga**, **Kavita**, or **Suwayomi** and want to reclaim storage without ruining line art or losing metadata:
> - **1-Chapter Benchmark Simulator:** Compare Original vs WebP vs AVIF vs JPEG XL on a single chapter before running a multi-hour batch.
> - **Resumable Parallel Pipeline:** Multi-threaded Rust + `avifenc`/`cjxl` sidecars with `.optimize-done` checkpoints and cooperative cancel.
> - **Komga/Kavita Ready:** Embeds `ComicInfo.xml` directly inside each `.cbz` archive (or Hybrid mode alongside series-root XML).
> - **Pre-flight Audits:** Perceptual duplicate detection (with Recycle Bin default) and `.cbz`/image truncation integrity checks.
> - **GPL-3.0, offline-first, SHA256SUMS.txt verified releases.**
