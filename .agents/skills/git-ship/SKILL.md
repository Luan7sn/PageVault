---
name: git-ship
description: Use when the user asks to review changes, stage, commit, tag, or push work to Git safely without leaving modified or untracked files behind.
---

# Git Ship Workflow

Prevent partial commits (such as committing new modules without the modified files that wire them up) by auditing the entire working tree before committing.

## Steps

1. **Audit Working Tree:** Run `git status --short` and `git diff --stat`. Inspect both **modified** and **untracked** files to ensure related changes are not left behind.
2. **Check Hygiene:** Ensure no build artifacts (`src-tauri/target/`, `dist/`), local logs, secrets, or personal filesystem paths are staged.
3. **Verify QA:** Confirm `qa-verify` passed against the current working tree state.
4. **Stage Explicitly:** Stage intended files explicitly by path (avoid blind `git add -A` when untracked scratch files exist), then review `git diff --cached --stat`.
5. **Commit:** Write a concise commit message following [commit-conventions.md](./references/commit-conventions.md).
6. **Push / Tag Only on Request:** Never run `git push` or create release tags unless explicitly requested by the user.
