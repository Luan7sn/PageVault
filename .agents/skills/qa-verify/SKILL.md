---
name: qa-verify
description: Use before finishing a task, phase, or commit to run scoped or full Rust, Vue, TypeScript, and build verification checks on Windows.
---

# QA Verification Workflow

Choose the minimum sufficient check set during iteration, and run the **Full Suite** before completing a phase or committing.

## Scoped Decision Matrix
- **Frontend only (`src/`):** run Frontend Checks (`npm test` and `npm run build`).
- **Backend only (`src-tauri/`):** run Backend Checks (`cargo test` and `cargo clippy`).
- **Cross-stack, Phase completion, or Pre-commit:** run the Full Suite.

## PowerShell 5.1 Rule
- Never use `&&` or `||` in Windows PowerShell 5.1. Separate commands with `;` and check `$LASTEXITCODE`.

## Reference
- Exact commands, flags, optional `#[ignore]` benchmarks, and Windows release smoke checks: [checks.md](./references/checks.md)
