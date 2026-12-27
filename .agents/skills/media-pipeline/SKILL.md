---
name: media-pipeline
description: Use when working on PageVault image optimization codecs (WebP, AVIF, JPEG XL), .cbz packing/extraction, Duplicate Finder perceptual hashing, or ComicInfo.xml compatibility (Mihon, Komga, Kavita).
---

# Media & Archive Pipeline Workflow

1. **Read Reference First:** Consult [architecture-notes.md](./references/architecture-notes.md) before opening large files like `src-tauri/src/optimizer.rs` or `benchmarks.rs`.
2. **Preserve Policy & Resume Integrity:**
   - Bump `POLICY_VERSION` or update `OptimizeOptions::signature` in `policy.rs` whenever encoder defaults or output behavior change.
   - Never break `.optimize-done` resume tracking or `.optimize-policy` validation.
3. **Protect Originals & Sidecars:**
   - Keep `.cbz` packing as **stored** (no deflate) for already-compressed images; enable `deflate` only for archive **extraction** (`extractor.rs`).
   - Spawn Windows sidecars (`avifenc`, `cjxl`) with `CREATE_NO_WINDOW` and handle missing binaries gracefully.
   - Default destructive actions (Extractor cleanup, Duplicate Finder) to the Windows Recycle Bin (`trash`).
4. **Verify:** Run Rust tests + clippy (and frontend checks if UI settings/formats changed).
