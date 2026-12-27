---
trigger: model_decision
description: Apply when creating, editing, refactoring, or debugging Rust backend code, Tauri commands, Cargo.toml, or capabilities under src-tauri/.
---

# Rust Backend Rules (`src-tauri/`)

## Architecture & Boundaries
- Keep `src-tauri/src/commands.rs` as a thin Tauri IPC orchestration layer.
- Place domain logic in dedicated modules: `scanner.rs`, `organizer.rs`, `optimizer.rs`, `archive.rs`, `policy.rs`, `fs_utils.rs`, and upcoming `extractor.rs`, `duplicates.rs`.
- Prefer dedicated Rust commands (`read_comic_info`, `write_comic_info`, `scan_library`) over broad `tauri-plugin-fs` scopes.

## Concurrency & Performance
- Run heavy I/O or CPU work inside `tauri::async_runtime::spawn_blocking` with `rayon` parallelism.
- Guard mutually exclusive operations (e.g., `organize` vs `optimize`) with managed `AtomicBool` state; support cooperative cancellation (`AtomicBool`) and throttled progress events (~100ms).
- Reuse per-worker buffers (`par_iter().for_each_init(...)`), prefer zero-allocation extension checks (`eq_ignore_ascii_case`), inspect file headers before full-file decodes, and keep `opt-level = 3` for `[profile.dev.package."*"]`.

## Filesystem, Archives & Security
- Use natural sorting (`natural_cmp`) for chapters, pages, covers, and `.cbz` entries.
- Handle cross-device folder moves with a copy + remove fallback.
- Protect archive extraction against *Zip Slip* (path traversal) and default user-initiated deletions to the Windows Recycle Bin (`trash`).
- Spawn Windows sidecars (`avifenc`, `cjxl`) with `CREATE_NO_WINDOW` (`0x0800_0000`) to prevent flashing console windows.

## Verification
- Every Rust change must pass:
  - `cargo test --manifest-path src-tauri/Cargo.toml`
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`
