## Summary

Describe what this PR changes and why.

## Checklist

- [ ] Keeps core terminology neutral (`Series / Titles / Chapters / Library`) with no personal device notes
- [ ] Preserves offline-first behavior and Recycle Bin safety defaults
- [ ] Updated `src/i18n/en.ts` and `src/i18n/ptBR.ts` for any new UI strings
- [ ] Added/updated unit tests (`*.spec.ts` / Rust `#[cfg(test)]`)
- [ ] Verified locally on Windows PowerShell 5.1:
  - `npm test`
  - `npm run build`
  - `cargo test --manifest-path src-tauri/Cargo.toml`
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`
