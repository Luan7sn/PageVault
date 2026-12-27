# PageVault Optional Plugins

This directory contains optional, community-maintained declarative metadata plugins for **PageVault**. Keeping these integrations out of the PageVault core keeps the official application neutral, mainstream-focused, and easy to extend.

## Installation

1. Open **Settings** (gear icon) -> **Modules** in PageVault and click **Open Plugins Folder** (or navigate to `%APPDATA%\PageVault\plugins` on Windows).
2. Copy the desired plugin folder (for example `nsfw-metadata/`) into `%APPDATA%\PageVault\plugins\`.
3. Click **Reload Modules** in Settings and toggle the module **On**.

## Manifest Schema (`manifest.json`)

Each plugin lives in its own subfolder containing a `manifest.json`:

- `id` (`string`, `[a-z0-9_-]`): unique plugin identifier.
- `name`, `version`, `description`, `category`: display metadata shown in Settings -> Modules.
- `providers` (`array`): declarative HTTPS API providers with `hosts`, `urlPattern`, `request` (`method`, `url`, `headers`, `bodyTemplate`, `batchLimit`, `batchField`, `responseRoot`), and `mapping`.
- `tagRules` (`object`, optional): relative paths (`validTagsFile`, `invalidTagsFile`, `substitutionsFile`) inside the plugin folder.
