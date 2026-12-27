# Security Policy

## Supported Versions

| Version | Supported |
|---|---|
| `1.0.x` | Yes |
| `< 1.0.0` | No |

## Security & Privacy Guarantees

PageVault is designed as a **100% local-first, offline** desktop application:

- **No Telemetry:** PageVault collects zero usage data, analytics, or crash reports.
- **Strict Network Allowlist:** Network access is disabled by default and occurs only on explicit user action for mainstream metadata providers (`graphql.anilist.co`, `api.mangadex.org`, `api.mangaupdates.com`) defined in `src-tauri/capabilities/default.json` or explicitly enabled local plugins.
- **Zip Slip Protection:** Archive extraction (`src-tauri/src/extractor.rs`) validates every entry path to prevent directory traversal outside the target extraction folder.
- **Safe Deletion:** Destructive cleanups (extracted source archives, duplicate files) default to the **Windows Recycle Bin** (`trash` crate).
- **External URL Allowlist:** External browser links opened from the UI are validated in Rust against an HTTPS allowlist before launching.
- **Verified Releases:** Every Windows release includes `SHA256SUMS.txt` so you can verify installer and portable archive integrity.

## Reporting a Vulnerability

If you discover a security vulnerability in PageVault, **please do not open a public GitHub issue**.

Instead, report it privately via:
- **GitHub Security Advisories:** Use the *"Report a vulnerability"* button in the repository's **Security** tab (`https://github.com/Luan7sn/PageVault/security/advisories/new`).

Please include:
- A clear description of the issue and potential impact.
- Steps to reproduce or a minimal proof-of-concept.
- The affected PageVault version and Windows version.

We will acknowledge receipt and work on a fix as quickly as possible.
