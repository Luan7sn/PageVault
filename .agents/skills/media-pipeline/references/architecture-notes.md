# PageVault Media & Archive Architecture Notes

## Optimizer (`optimizer.rs`, `policy.rs`, `archive.rs`)
- **Resize:** Width-capped (`CatmullRom` via `fast_image_resize`), never enlarges narrower pages.
- **B&W Optimization:** Detects achromatic pages and strips chroma noise (or encodes monochrome YUV 4:0:0 for AVIF).
- **Size Guard:** Skips re-encoding already-compressed formats (`jpg`, `jpeg`, `webp`, `avif`, `jxl`) when savings are below `5%`.
- **Packing:** Chapter folders are zipped into `<folder>.cbz` using **stored** entries (zero deflation overhead on already-compressed pages).
- **Resume:** `.optimize-policy` records the active policy signature; `.optimize-done` tracks finished folders for safe resumption.

## Windows Sidecars (`src-tauri/binaries/`)
- `avifenc-x86_64-pc-windows-msvc.exe` (falls back to pure-Rust `ravif`/`rav1e` if absent).
- `cjxl-x86_64-pc-windows-msvc.exe` (uses `jxl-oxide` for inspection/decoding; supports `--lossless_jpeg=1` when not resized).

## Extractor (`legacy/Extrator.py` → `extractor.rs`)
- Extracts `.zip` and `.cbz` (requires `deflate` feature on `zip` crate).
- Must guard against *Zip Slip* path traversal, flatten redundant single root folders (`Title/Title/01.jpg` → `Title/01.jpg`), report corrupt archives, and move originals to Recycle Bin (`trash`) only when requested.

## Duplicate Finder (`legacy/Check Images.py` → `duplicates.rs`)
- Parallelized via `rayon`: fast exact-hash prefilter + perceptual hash (pHash/dHash) with configurable Hamming distance (`0..=10`, default `5`).
- Two modes: **Compare 2 Folders** (New vs Reference) and **Internal Duplicates**.
- Supports Dry-Run simulation and Recycle Bin (`trash`) deletion.

## Metadata & Reader Compatibility
- **Mihon / Aniyomi:** `ComicInfo.xml` in the series root folder.
- **Komga / Kavita:** `ComicInfo.xml` embedded inside each `.cbz` (plus hybrid mode).
- **Sources:** Mainstream providers (AniList, MangaDex, MangaUpdates) in core; extra/community sources (E-Hentai, niyaniya.moe) isolated into optional external plugins (`%APPDATA%\PageVault\plugins`).
