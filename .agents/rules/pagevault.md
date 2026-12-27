---
trigger: always_on
description: Core PageVault identity, architecture invariants, safety rules, and token-efficiency defaults.
---

# PageVault — Core Project Rules

## Product & Licensing
- **Product:** **PageVault** — a local-first Windows (x64) desktop suite (Tauri 2 + Rust + Vue 3 + TypeScript + Tailwind CSS 4) to audit, organize, clean, and optimize local manga and comic libraries for Mihon/Aniyomi, Komga, Kavita, and `.cbz` readers.
- **Core Flow:** `Scan → Organize → Optimize → Export .cbz` (with integrated Extractor pre-Organize and Duplicate Finder tab).
- **License & Distribution:** 100% Free & Open-Source under **GNU GPL-3.0**. Never introduce DRM, paywalls, feature locks, or telemetry. Voluntary support uses Ko-fi, GitHub Sponsors, and itch.io Pay-What-You-Want (`$0+`).

## Safety & Data Invariants
- Never overwrite or silently destroy original library files.
- Destructive user-initiated cleanups (Extractor original archives, Duplicate Finder) must default to the **Windows Recycle Bin** (`trash` crate) and support Dry-Run previews where applicable.
- Keep the core product **neutral and mainstream**: use `Series / Titles / Chapters / Library` terminology. Never hardcode personal device notes (e.g., "Galaxy M53") or adult/NSFW metadata sources in the core; extra sources belong in optional external plugins.
- Keep the app 100% offline/local-first; network requests occur only on explicit user action for allowed metadata APIs.

## Communication & Shell
- Reply to the user in **Portuguese (PT-BR)**.
- Keep code, identifiers, comments, commits, and default UI copy in **English** (PT-BR UI via i18n from Phase 1).
- Shell is **Windows PowerShell 5.1**: never chain commands with `&&` or `||`; use `;` and check `$LASTEXITCODE`.

## Token & Execution Efficiency
- Do not read large files (e.g., `optimizer.rs`, `benchmarks.rs`) in full; search symbols first (`Select-String` / `rg`) and read targeted line ranges.
- During iteration, run scoped checks matching only the touched stack; run full QA before finishing a task or phase.
- **Source of Truth:** `roadmap.md` tracks active phases; `roadmap-archive.md` holds completed legacy history.
