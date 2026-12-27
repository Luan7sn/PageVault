---
name: roadmap-task
description: Use when starting, continuing, or completing a phase or task from roadmap.md for PageVault.
---

# Roadmap Task Workflow

Follow this procedure when executing work from `roadmap.md`:

1. **Read Only the Active Phase:** Inspect the target phase section and overview table in `roadmap.md`. Do not read `roadmap-archive.md` unless historical context is explicitly needed.
2. **Confirm Incremental Scope:** Focus on one task or cohesive sub-task at a time.
3. **Inspect Targeted Files:** Locate relevant symbols first (`Select-String` / `rg`) and read only the necessary line ranges, applying `rust-backend.md` or `vue-frontend.md` rules as appropriate.
4. **Implement & Test:** Write the implementation together with unit tests covering primary behavior and edge cases.
5. **Verify:** Run the `qa-verify` skill matching the touched scope (or full suite at phase completion).
6. **Update Roadmap:** Mark completed tasks `[x]` and update phase status in `roadmap.md` only after all verification checks pass.
7. **Archive Completed Phases:** When a full phase is done and the user asks to archive it, move the completed phase section to `roadmap-archive.md` and link it from `roadmap.md`.
