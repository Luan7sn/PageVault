# Contributing to PageVault

Thank you for your interest in contributing to **PageVault**! Every contribution is released under the **GNU GPL-3.0** license.

## Prerequisites (Windows x64)

- **Node.js** 20 or newer
- **Rust** 1.95 or newer (`rustup default stable` with `clippy`)
- **Visual Studio Build Tools** (Desktop development with C++ / MSVC)
- **WebView2 Runtime** (pre-installed on Windows 10/11)

## Project Structure

- `src/` — Vue 3 (`<script setup lang="ts">`) + TypeScript + Tailwind CSS 4 frontend
  - `src/components/` — UI screens and modals
  - `src/composables/` — State and Tauri IPC orchestration
  - `src/utils/` & `src/services/` — Pure helpers, parsers, and metadata providers
  - `src/i18n/` — Localization dictionaries (`en.ts`, `ptBR.ts`)
- `src-tauri/` — Rust backend and Tauri 2 configuration
  - `src-tauri/src/commands.rs` — Thin Tauri IPC command layer
  - `src-tauri/src/*.rs` — Domain modules (`scanner`, `extractor`, `organizer`, `optimizer`, `duplicates`, `integrity`, `simulator`, `archive`, `plugins`, `logs`, `settings`)
  - `src-tauri/binaries/` — Bundled `avifenc` and `cjxl` Windows x64 sidecars
- `pagevault-plugins/` — Optional external declarative metadata plugins

## Development Commands (PowerShell 5.1)

```powershell
npm install
npm run tauri dev
```

Note: In Windows PowerShell 5.1, separate commands with `;` instead of `&&` or `||`.

## Verification Checklist

Before opening a pull request, please run the full verification suite:

```powershell
# Frontend tests and production typecheck/build
npm test; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; npm run build

# Rust tests and strict Clippy lints
cargo test --manifest-path src-tauri/Cargo.toml; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

## Coding & Product Guidelines

1. **Neutral Core:** Keep the core application neutral (`Series / Titles / Chapters / Library`). Specialized or NSFW metadata sources belong in optional external plugins under `pagevault-plugins/`, never in the core.
2. **Safety First:** Never silently overwrite or permanently delete user library files; default user-initiated deletions to the OS Recycle Bin (`trash` crate).
3. **Offline-First:** Do not introduce telemetry, analytics, or unrequested background network calls.
4. **i18n:** Keep default UI copy and code comments in English, and update both `src/i18n/en.ts` and `src/i18n/ptBR.ts` when adding user-facing strings.
5. **Tests:** Add or update Vitest (`*.spec.ts`) and/or Rust `#[cfg(test)]` unit tests alongside your changes.
