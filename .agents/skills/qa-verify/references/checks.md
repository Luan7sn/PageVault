# Verification Commands (Windows PowerShell 5.1)

## Frontend Checks
```powershell
npm test; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; npm run build
```
- `npm test`: runs Vitest (`vitest run`).
- `npm run build`: runs `vue-tsc --noEmit` + `vite build`.

## Backend Checks (Rust)
```powershell
cargo test --manifest-path src-tauri/Cargo.toml; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

## Full Suite (Phase Completion / Pre-Commit)
Run Frontend Checks followed by Backend Checks. All tests and clippy lints must pass with zero warnings.

## Optional Benchmarks (On-Demand Only)
Never run during normal QA cycles; these are `#[ignore]`d and require a sample library:
```powershell
cargo test --manifest-path src-tauri/Cargo.toml measures_the_savings_on_a_library_sample -- --ignored --nocapture
cargo test --manifest-path src-tauri/Cargo.toml measures_the_encoder_choices -- --ignored --nocapture
cargo test --manifest-path src-tauri/Cargo.toml measures_the_codec_comparison -- --ignored --nocapture
```

## Windows Release Smoke Checklist (Phase 6+)
- Verify NSIS/MSI installer and Portable `.zip` launch cleanly on a clean Windows profile.
- Confirm `avifenc-x86_64-pc-windows-msvc.exe` and `cjxl-x86_64-pc-windows-msvc.exe` are bundled and `CREATE_NO_WINDOW` suppresses console flashes.
- Verify `SHA256SUMS.txt` matches generated release artifacts.
- Smoke-test `Scan → Extract → Organize → Duplicate Finder → Optimize (WebP/AVIF/JXL) → Export .cbz`.
