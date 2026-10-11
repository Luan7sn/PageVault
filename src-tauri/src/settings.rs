use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

/// Root folder, inside the user documents directory, that holds every library.
const ROOT_FOLDER: &str = "Mihon Room";
const ORGANIZER_FOLDER: &str = "Organizer";
const LIBRARY_FOLDER: &str = "Biblioteca";
const OPTIMIZED_FOLDER: &str = "Biblioteca_Otimizada";
const SETTINGS_FILE: &str = "settings.json";

/// Default policy of the optimizer: the values the original Python script used,
/// which is what a fresh install reproduces.
///
/// The width, not the height, is what has to be capped: Aniyomi/Mihon draw every
/// page fit to the width of the screen in the long strip viewer
/// (`SCALE_TYPE_FIT_WIDTH`), so a page narrower than the screen is enlarged on
/// the phone and every pixel below the screen width shows up as blur. Capping the
/// height instead shrinks a portrait page to `max_height / aspect` of width, which
/// is what turned a 2255x3200 page into a 761 px wide one (a 3.16x enlargement).
///
/// 1600 keeps a run as fast and as small as the script was. The long side of the
/// screen (2408 on a Galaxy M53 read in landscape) is the sharper setting, at the
/// price of 1.3-2.25x more pixels per page and a proportionally longer run.
pub const DEFAULT_MAX_WIDTH: u32 = 1600;
pub const DEFAULT_WEBP_QUALITY: f32 = 75.0;

/// Effort of the lossy encoder: 6 is the slowest and the smallest, which is what the
/// original script used and therefore the default.
///
/// 4 is measured at ~40% of the encoding time for +0.4% of the bytes and the same
/// quality on a real library, and that is why it can be chosen.
pub const DEFAULT_WEBP_METHOD: i32 = 6;

/// Packs every chapter folder of the optimized library into a `.cbz`, which is
/// what the original script did at the end of a run. A fresh install therefore
/// behaves like the script; turning it off keeps the pages as folders.
pub const DEFAULT_COMPACT_CBZ: bool = true;

/// Accepted ranges for the policy settings. A value outside them (a hand edited
/// `settings.json`, a file written by another version) falls back to the default
/// instead of producing a broken or oversized optimized folder.
const MIN_MAX_WIDTH: u32 = 480;
const MAX_MAX_WIDTH: u32 = 4800;
const MIN_WEBP_QUALITY: f32 = 40.0;
const MAX_WEBP_QUALITY: f32 = 100.0;
/// The range libwebp accepts (`WebPValidateConfig` refuses anything else), so a
/// hand edited `settings.json` can never reach the encoder with a broken value.
const MIN_WEBP_METHOD: i32 = 0;
const MAX_WEBP_METHOD: i32 = 6;

/// Folders used by the organizer and the optimizer, plus the policy of the
/// optimizer itself.
/// Stored in the app config directory so the frontend and the Rust commands
/// always read the same values.
///
/// The policy field was called `max_height` while the height was the capped
/// dimension. A `settings.json` written by that version is still readable (the
/// unknown key is ignored) and the width falls back to its default.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub organizer_path: String,
    pub library_path: String,
    pub optimized_path: String,
    /// Pages wider than this are resized before being encoded.
    pub max_width: u32,
    /// WebP quality used by the optimizer.
    pub webp_quality: f32,
    /// Effort of the lossy encoder, from 0 (fastest) to 6 (slowest and smallest).
    ///
    /// Field level default, like `compact_cbz`: a `settings.json` written before
    /// this option existed has no key for it, and the value it has to come back
    /// with is the one of the script.
    #[serde(default = "webp_method_default")]
    pub webp_method: i32,
    /// Packs every chapter folder of the optimized library into a `.cbz`.
    ///
    /// The field level default is what a `settings.json` written before this
    /// option existed needs: it has no key for it, and the behaviour it should
    /// get is the one of the script, which always packed the chapters.
    #[serde(default = "compact_cbz_default")]
    pub compact_cbz: bool,
}

/// Default of [`Settings::compact_cbz`], used by serde for a missing key.
fn compact_cbz_default() -> bool {
    DEFAULT_COMPACT_CBZ
}

/// Default of [`Settings::webp_method`], used by serde for a missing key.
fn webp_method_default() -> i32 {
    DEFAULT_WEBP_METHOD
}

/// Keeps the stored width usable, so the optimizer can never be asked for a
/// thumbnail or for a page too large to be worth encoding.
fn sanitize_max_width(value: u32) -> u32 {
    if (MIN_MAX_WIDTH..=MAX_MAX_WIDTH).contains(&value) {
        value
    } else {
        DEFAULT_MAX_WIDTH
    }
}

/// Keeps the stored quality inside the range libwebp accepts.
fn sanitize_webp_quality(value: f32) -> f32 {
    if value.is_finite() && (MIN_WEBP_QUALITY..=MAX_WEBP_QUALITY).contains(&value) {
        value
    } else {
        DEFAULT_WEBP_QUALITY
    }
}

/// Keeps the stored encoder effort inside the range libwebp accepts, so the encoder
/// is never asked for a method it would refuse.
fn sanitize_webp_method(value: i32) -> i32 {
    if (MIN_WEBP_METHOD..=MAX_WEBP_METHOD).contains(&value) {
        value
    } else {
        DEFAULT_WEBP_METHOD
    }
}

fn default_root(app: &AppHandle) -> PathBuf {
    app.path()
        .document_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(ROOT_FOLDER)
}

pub fn default_settings(app: &AppHandle) -> Settings {
    let root = default_root(app);

    Settings {
        organizer_path: root.join(ORGANIZER_FOLDER).to_string_lossy().to_string(),
        library_path: root.join(LIBRARY_FOLDER).to_string_lossy().to_string(),
        optimized_path: root.join(OPTIMIZED_FOLDER).to_string_lossy().to_string(),
        max_width: DEFAULT_MAX_WIDTH,
        webp_quality: DEFAULT_WEBP_QUALITY,
        webp_method: DEFAULT_WEBP_METHOD,
        compact_cbz: DEFAULT_COMPACT_CBZ,
    }
}

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    let directory = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("Failed to resolve the config directory: {}", e))?;

    fs::create_dir_all(&directory)
        .map_err(|e| format!("Failed to create the config directory: {}", e))?;

    Ok(directory.join(SETTINGS_FILE))
}

fn replace_empty(value: String, fallback: String) -> String {
    let trimmed = value.trim();

    if trimmed.is_empty() {
        fallback
    } else {
        trimmed.to_string()
    }
}

/// Reads the stored settings, filling the missing paths with the defaults.
pub fn load(app: &AppHandle) -> Settings {
    let defaults = default_settings(app);

    let stored = settings_file(app)
        .and_then(|path| fs::read_to_string(&path).map_err(|e| e.to_string()))
        .and_then(|content| serde_json::from_str::<Settings>(&content).map_err(|e| e.to_string()));

    match stored {
        Ok(stored) => Settings {
            organizer_path: replace_empty(stored.organizer_path, defaults.organizer_path),
            library_path: replace_empty(stored.library_path, defaults.library_path),
            optimized_path: replace_empty(stored.optimized_path, defaults.optimized_path),
            max_width: sanitize_max_width(stored.max_width),
            webp_quality: sanitize_webp_quality(stored.webp_quality),
            webp_method: sanitize_webp_method(stored.webp_method),
            compact_cbz: stored.compact_cbz,
        },
        Err(_) => defaults,
    }
}

/// Writes the settings to disk, returning the normalized values.
pub fn save(app: &AppHandle, settings: Settings) -> Result<Settings, String> {
    let defaults = default_settings(app);
    let normalized = Settings {
        organizer_path: replace_empty(settings.organizer_path, defaults.organizer_path),
        library_path: replace_empty(settings.library_path, defaults.library_path),
        optimized_path: replace_empty(settings.optimized_path, defaults.optimized_path),
        max_width: sanitize_max_width(settings.max_width),
        webp_quality: sanitize_webp_quality(settings.webp_quality),
        webp_method: sanitize_webp_method(settings.webp_method),
        compact_cbz: settings.compact_cbz,
    };

    let path = settings_file(app)?;
    let content = serde_json::to_string_pretty(&normalized)
        .map_err(|e| format!("Failed to serialize the settings: {}", e))?;

    fs::write(&path, content).map_err(|e| format!("Failed to write '{}': {}", path.display(), e))?;

    Ok(normalized)
}

#[tauri::command]
pub fn get_settings(app: AppHandle) -> Result<Settings, String> {
    Ok(load(&app))
}

#[tauri::command]
pub fn save_settings(app: AppHandle, settings: Settings) -> Result<Settings, String> {
    save(&app, settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `settings.json` written before the packing option existed has no key
    /// for it, and the value it has to come back with is the one of the script,
    /// which always packed the chapters.
    #[test]
    fn a_settings_file_without_the_packing_key_keeps_packing() {
        let stored: Settings = serde_json::from_str(
            r#"{"organizerPath":"a","libraryPath":"b","optimizedPath":"c",
                "maxWidth":1600,"webpQuality":75}"#,
        )
        .unwrap();

        assert!(stored.compact_cbz);
        assert_eq!(stored.max_width, 1600);
        assert_eq!(stored.webp_quality, 75.0);
    }

    /// The other way around: an explicit `false` in the file is respected.
    #[test]
    fn an_explicit_packing_key_is_honoured() {
        let stored: Settings = serde_json::from_str(r#"{"compactCbz":false}"#).unwrap();

        assert!(!stored.compact_cbz);
    }

    /// The key is written in camelCase, as the frontend reads it.
    #[test]
    fn the_packing_key_is_serialized_in_camel_case() {
        let serialized = serde_json::to_string(&default_settings_fields()).unwrap();

        assert!(serialized.contains("\"compactCbz\":true"));
    }

    /// A `Settings` filled by hand, because `default_settings` needs an app.
    fn default_settings_fields() -> Settings {
        Settings {
            compact_cbz: DEFAULT_COMPACT_CBZ,
            webp_method: DEFAULT_WEBP_METHOD,
            ..Settings::default()
        }
    }

    /// The same for the encoder effort, which the frontend writes as `webpMethod`.
    #[test]
    fn the_method_key_is_serialized_in_camel_case() {
        let serialized = serde_json::to_string(&default_settings_fields()).unwrap();

        assert!(serialized.contains(&format!("\"webpMethod\":{}", DEFAULT_WEBP_METHOD)));
    }

    /// A `settings.json` written before the effort was a setting has no key for it,
    /// and the value it has to come back with is the one of the script.
    #[test]
    fn a_settings_file_without_the_method_key_keeps_the_script_method() {
        let stored: Settings =
            serde_json::from_str(r#"{"maxWidth":1600,"webpQuality":75,"compactCbz":true}"#)
                .unwrap();

        assert_eq!(stored.webp_method, DEFAULT_WEBP_METHOD);
    }

    /// A value the encoder would refuse falls back to the default instead of being
    /// handed over to libwebp.
    #[test]
    fn a_method_outside_the_accepted_range_falls_back_to_the_default() {
        assert_eq!(sanitize_webp_method(-1), DEFAULT_WEBP_METHOD);
        assert_eq!(sanitize_webp_method(7), DEFAULT_WEBP_METHOD);
        assert_eq!(sanitize_webp_method(4), 4);
        assert_eq!(sanitize_webp_method(MIN_WEBP_METHOD), MIN_WEBP_METHOD);
        assert_eq!(sanitize_webp_method(MAX_WEBP_METHOD), MAX_WEBP_METHOD);
    }
}
