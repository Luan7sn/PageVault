---
trigger: model_decision
description: Apply when creating, editing, styling, or testing Vue 3 components, TypeScript composables, services, utils, or CSS under src/.
---

# Vue Frontend Rules (`src/`)

## Stack & Structure
- Use Vue 3 `<script setup lang="ts">` with strict TypeScript.
- Keep state and IPC orchestration in `src/composables/`, pure helpers and XML/URL parsers in `src/utils/`, and network calls in `src/services/`.

## IPC & State Management
- Communicate with the filesystem and backend via Tauri `invoke` commands (never reintroduce `tauri-plugin-fs` direct file access).
- Sync local draft state with backend-sanitized responses after saving settings.
- Disable action buttons and show loading indicators while async operations run to prevent duplicate requests or concurrent runs.

## Design System (`src/index.pcss`)
- Follow the dark-first palette: `zinc-950` / `zinc-900` surfaces, translucent `.panel` / `.panel-inset`, thin borders, single purple accent (`#a855f7`), and `font-mono` / `tabular-nums` for counters and metrics.
- Reuse semantic classes from `src/index.pcss` instead of duplicating inline color utilities.

## UX, Accessibility & i18n
- Interactive list items must be keyboard-accessible (`<button type="button">` with visible focus rings).
- Preserve `content-visibility: auto` on large lists (`.row-card`).
- Keep UI copy neutral (`Series / Chapters / Library`) and i18n-ready (English default, PT-BR supported from Phase 1); never include personal device notes.

## Verification
- Add or update Vitest specs (`*.spec.ts`) alongside modified components, composables, and utils.
- Verify with `npm test` and `npm run build` (`vue-tsc --noEmit && vite build`).
