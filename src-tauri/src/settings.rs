use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};
use tauri::{AppHandle, Manager};

/// Root folder, inside the user documents directory, that holds every library.
const ROOT_FOLDER: &str = "PageVault";
const ORGANIZER_FOLDER: &str = "Inbox";
const LIBRARY_FOLDER: &str = "Library";
const OPTIMIZED_FOLDER: &str = "Optimized";
const SETTINGS_FILE: &str = "settings.json";

/// Target image format produced by the optimizer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    #[default]
    Webp,
    Avif,
    Jxl,
}

impl OutputFormat {
    pub fn extension(self) -> &'static str {
        match self {
            OutputFormat::Webp => "webp",
            OutputFormat::Avif => "avif",
            OutputFormat::Jxl => "jxl",
        }
    }

    pub fn signature_tag(self) -> &'static str {
        self.extension()
    }

    pub fn display_name(self) -> &'static str {
        match self {
            OutputFormat::Webp => "WebP",
            OutputFormat::Avif => "AVIF",
            OutputFormat::Jxl => "JPEG XL",
        }
    }
}

pub const DEFAULT_OUTPUT_FORMAT: OutputFormat = OutputFormat::Webp;

/// Default policy of the optimizer: the values the original Python script used,
/// which is what a fresh install reproduces.
pub const DEFAULT_MAX_WIDTH: u32 = 1600;
pub const ORIGINAL_MAX_WIDTH: u32 = 0;
pub const DEFAULT_WEBP_QUALITY: f32 = 75.0;
pub const DEFAULT_WEBP_METHOD: i32 = 6;

pub const DEFAULT_AVIF_QUALITY: f32 = 68.0;
pub const DEFAULT_AVIF_SPEED: u8 = 4;

pub const DEFAULT_JXL_QUALITY: f32 = 78.0;
pub const DEFAULT_JXL_EFFORT: u8 = 7;
pub const DEFAULT_JXL_LOSSLESS_JPEG: bool = true;
pub const DEFAULT_GRAYSCALE: bool = false;
pub const DEFAULT_LANGUAGE: &str = "en";
const MAX_CUSTOM_PRESETS: usize = 32;
const MAX_ENABLED_MODULES: usize = 64;

/// UI color theme preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

/// Destination format for generated `ComicInfo.xml` metadata.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MetadataTarget {
    /// Writes `ComicInfo.xml` in the series root folder (Mihon / Aniyomi).
    #[default]
    Mihon,
    /// Embeds `ComicInfo.xml` inside each `.cbz` chapter archive (Komga / Kavita).
    Komga,
    /// Writes both the series root `ComicInfo.xml` and inside each `.cbz`.
    Hybrid,
}

pub const DEFAULT_THEME: ThemeMode = ThemeMode::Dark;
pub const DEFAULT_METADATA_TARGET: MetadataTarget = MetadataTarget::Mihon;

/// Packs every chapter folder of the optimized library into a `.cbz`, which is
/// what the original script did at the end of a run.
pub const DEFAULT_COMPACT_CBZ: bool = true;

/// Accepted ranges for the policy settings.
const MIN_MAX_WIDTH: u32 = 480;
const MAX_MAX_WIDTH: u32 = 4800;
const MIN_WEBP_QUALITY: f32 = 40.0;
const MAX_WEBP_QUALITY: f32 = 100.0;
const MIN_WEBP_METHOD: i32 = 0;
const MAX_WEBP_METHOD: i32 = 6;

const MIN_AVIF_QUALITY: f32 = 20.0;
const MAX_AVIF_QUALITY: f32 = 100.0;
const MIN_AVIF_SPEED: u8 = 0;
const MAX_AVIF_SPEED: u8 = 10;

const MIN_JXL_QUALITY: f32 = 30.0;
const MAX_JXL_QUALITY: f32 = 100.0;
const MIN_JXL_EFFORT: u8 = 1;
const MAX_JXL_EFFORT: u8 = 9;

/// User-saved optimizer profile that can be applied in one click.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CustomPreset {
    pub id: String,
    pub name: String,
    #[serde(
        default = "output_format_default",
        deserialize_with = "deserialize_output_format"
    )]
    pub output_format: OutputFormat,
    pub max_width: u32,
    pub webp_quality: f32,
    pub webp_method: i32,
    pub avif_quality: f32,
    pub avif_speed: u8,
    pub jxl_quality: f32,
    pub jxl_effort: u8,
    pub jxl_lossless_jpeg: bool,
    pub grayscale: bool,
    pub compact_cbz: bool,
}

impl Default for CustomPreset {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            output_format: DEFAULT_OUTPUT_FORMAT,
            max_width: DEFAULT_MAX_WIDTH,
            webp_quality: DEFAULT_WEBP_QUALITY,
            webp_method: DEFAULT_WEBP_METHOD,
            avif_quality: DEFAULT_AVIF_QUALITY,
            avif_speed: DEFAULT_AVIF_SPEED,
            jxl_quality: DEFAULT_JXL_QUALITY,
            jxl_effort: DEFAULT_JXL_EFFORT,
            jxl_lossless_jpeg: DEFAULT_JXL_LOSSLESS_JPEG,
            grayscale: DEFAULT_GRAYSCALE,
            compact_cbz: DEFAULT_COMPACT_CBZ,
        }
    }
}

/// Folders used by the organizer and the optimizer, plus the policy of the
/// optimizer itself.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub organizer_path: String,
    pub library_path: String,
    pub optimized_path: String,
    /// Target image codec produced by the optimizer (`webp`, `avif`, `jxl`).
    #[serde(
        default = "output_format_default",
        deserialize_with = "deserialize_output_format"
    )]
    pub output_format: OutputFormat,
    /// Pages wider than this are resized before being encoded (`0` keeps original width).
    pub max_width: u32,
    /// WebP quality used by the optimizer.
    pub webp_quality: f32,
    /// Effort of the lossy WebP encoder, from 0 (fastest) to 6 (slowest and smallest).
    #[serde(default = "webp_method_default")]
    pub webp_method: i32,
    /// AVIF quality (20..=100).
    #[serde(default = "avif_quality_default")]
    pub avif_quality: f32,
    /// AVIF encoder speed preset (0..=10).
    #[serde(default = "avif_speed_default")]
    pub avif_speed: u8,
    /// JPEG XL quality (30..=100).
    #[serde(default = "jxl_quality_default")]
    pub jxl_quality: f32,
    /// JPEG XL encoder effort (1..=9).
    #[serde(default = "jxl_effort_default")]
    pub jxl_effort: u8,
    /// Transcodes unresized JPEGs losslessly when targeting JPEG XL.
    #[serde(default = "jxl_lossless_jpeg_default")]
    pub jxl_lossless_jpeg: bool,
    /// Converts pages to 8-bit grayscale (ideal for B&W manga on e-readers).
    #[serde(default)]
    pub grayscale: bool,
    /// Packs every chapter folder of the optimized library into a `.cbz`.
    #[serde(default = "compact_cbz_default")]
    pub compact_cbz: bool,
    /// Saved custom device/optimizer presets.
    #[serde(default)]
    pub custom_presets: Vec<CustomPreset>,
    /// UI language (`en` or `pt-BR`).
    #[serde(default = "language_default")]
    pub language: String,
    /// UI color theme (`dark` or `light`).
    #[serde(
        default = "theme_default",
        deserialize_with = "deserialize_theme_mode"
    )]
    pub theme: ThemeMode,
    /// Target reader layout for `ComicInfo.xml` (`mihon`, `komga`, or `hybrid`).
    #[serde(
        default = "metadata_target_default",
        deserialize_with = "deserialize_metadata_target"
    )]
    pub metadata_target: MetadataTarget,
    /// Enabled optional plugin IDs from `%APPDATA%\PageVault\plugins`.
    #[serde(default)]
    pub enabled_modules: Vec<String>,
    /// Hides optional Ko-fi / GitHub Sponsors links and post-optimization gratitude prompts.
    #[serde(default)]
    pub hide_support_links: bool,
}

fn output_format_default() -> OutputFormat {
    DEFAULT_OUTPUT_FORMAT
}

fn deserialize_output_format<'de, D>(deserializer: D) -> Result<OutputFormat, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(match raw.as_deref().map(str::trim) {
        Some(value) if value.eq_ignore_ascii_case("avif") => OutputFormat::Avif,
        Some(value) if value.eq_ignore_ascii_case("jxl") => OutputFormat::Jxl,
        _ => OutputFormat::Webp,
    })
}

fn compact_cbz_default() -> bool {
    DEFAULT_COMPACT_CBZ
}

fn webp_method_default() -> i32 {
    DEFAULT_WEBP_METHOD
}

fn avif_quality_default() -> f32 {
    DEFAULT_AVIF_QUALITY
}

fn avif_speed_default() -> u8 {
    DEFAULT_AVIF_SPEED
}

fn jxl_quality_default() -> f32 {
    DEFAULT_JXL_QUALITY
}

fn jxl_effort_default() -> u8 {
    DEFAULT_JXL_EFFORT
}

fn jxl_lossless_jpeg_default() -> bool {
    DEFAULT_JXL_LOSSLESS_JPEG
}

fn language_default() -> String {
    DEFAULT_LANGUAGE.to_string()
}

fn theme_default() -> ThemeMode {
    DEFAULT_THEME
}

fn deserialize_theme_mode<'de, D>(deserializer: D) -> Result<ThemeMode, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(match raw.as_deref().map(str::trim) {
        Some(value) if value.eq_ignore_ascii_case("light") => ThemeMode::Light,
        _ => ThemeMode::Dark,
    })
}

fn metadata_target_default() -> MetadataTarget {
    DEFAULT_METADATA_TARGET
}

fn deserialize_metadata_target<'de, D>(deserializer: D) -> Result<MetadataTarget, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(match raw.as_deref().map(str::trim) {
        Some(value) if value.eq_ignore_ascii_case("komga") => MetadataTarget::Komga,
        Some(value) if value.eq_ignore_ascii_case("hybrid") => MetadataTarget::Hybrid,
        _ => MetadataTarget::Mihon,
    })
}

fn sanitize_enabled_modules(modules: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut sanitized = Vec::new();

    for raw in modules {
        let id = raw.trim().to_ascii_lowercase();
        if id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        {
            continue;
        }
        if seen.insert(id.clone()) {
            sanitized.push(id);
            if sanitized.len() >= MAX_ENABLED_MODULES {
                break;
            }
        }
    }

    sanitized
}

fn sanitize_language(value: &str) -> String {
    if value.trim().eq_ignore_ascii_case("pt-br") {
        "pt-BR".to_string()
    } else {
        DEFAULT_LANGUAGE.to_string()
    }
}

fn sanitize_max_width(value: u32) -> u32 {
    if value == ORIGINAL_MAX_WIDTH || (MIN_MAX_WIDTH..=MAX_MAX_WIDTH).contains(&value) {
        value
    } else {
        DEFAULT_MAX_WIDTH
    }
}

fn sanitize_webp_quality(value: f32) -> f32 {
    if value.is_finite() && (MIN_WEBP_QUALITY..=MAX_WEBP_QUALITY).contains(&value) {
        value
    } else {
        DEFAULT_WEBP_QUALITY
    }
}

fn sanitize_webp_method(value: i32) -> i32 {
    if (MIN_WEBP_METHOD..=MAX_WEBP_METHOD).contains(&value) {
        value
    } else {
        DEFAULT_WEBP_METHOD
    }
}

fn sanitize_avif_quality(value: f32) -> f32 {
    if value.is_finite() && (MIN_AVIF_QUALITY..=MAX_AVIF_QUALITY).contains(&value) {
        value
    } else {
        DEFAULT_AVIF_QUALITY
    }
}

fn sanitize_avif_speed(value: u8) -> u8 {
    if (MIN_AVIF_SPEED..=MAX_AVIF_SPEED).contains(&value) {
        value
    } else {
        DEFAULT_AVIF_SPEED
    }
}

fn sanitize_jxl_quality(value: f32) -> f32 {
    if value.is_finite() && (MIN_JXL_QUALITY..=MAX_JXL_QUALITY).contains(&value) {
        value
    } else {
        DEFAULT_JXL_QUALITY
    }
}

fn sanitize_jxl_effort(value: u8) -> u8 {
    if (MIN_JXL_EFFORT..=MAX_JXL_EFFORT).contains(&value) {
        value
    } else {
        DEFAULT_JXL_EFFORT
    }
}

fn sanitize_custom_presets(presets: Vec<CustomPreset>) -> Vec<CustomPreset> {
    let mut seen_ids = std::collections::HashSet::new();
    let mut sanitized = Vec::new();

    for preset in presets {
        let id = preset.id.trim().to_string();
        let name = preset.name.trim().to_string();
        if id.is_empty() || name.is_empty() || !seen_ids.insert(id.clone()) {
            continue;
        }

        sanitized.push(CustomPreset {
            id,
            name,
            output_format: preset.output_format,
            max_width: sanitize_max_width(preset.max_width),
            webp_quality: sanitize_webp_quality(preset.webp_quality),
            webp_method: sanitize_webp_method(preset.webp_method),
            avif_quality: sanitize_avif_quality(preset.avif_quality),
            avif_speed: sanitize_avif_speed(preset.avif_speed),
            jxl_quality: sanitize_jxl_quality(preset.jxl_quality),
            jxl_effort: sanitize_jxl_effort(preset.jxl_effort),
            jxl_lossless_jpeg: preset.jxl_lossless_jpeg,
            grayscale: preset.grayscale,
            compact_cbz: preset.compact_cbz,
        });

        if sanitized.len() >= MAX_CUSTOM_PRESETS {
            break;
        }
    }

    sanitized
}

fn default_root(app: &AppHandle) -> PathBuf {
    app.path()
        .document_dir()
        .or_else(|_| app.path().home_dir())
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(ROOT_FOLDER)
}

pub fn default_settings(app: &AppHandle) -> Settings {
    let root = default_root(app);

    Settings {
        organizer_path: root.join(ORGANIZER_FOLDER).to_string_lossy().to_string(),
        library_path: root.join(LIBRARY_FOLDER).to_string_lossy().to_string(),
        optimized_path: root.join(OPTIMIZED_FOLDER).to_string_lossy().to_string(),
        output_format: DEFAULT_OUTPUT_FORMAT,
        max_width: DEFAULT_MAX_WIDTH,
        webp_quality: DEFAULT_WEBP_QUALITY,
        webp_method: DEFAULT_WEBP_METHOD,
        avif_quality: DEFAULT_AVIF_QUALITY,
        avif_speed: DEFAULT_AVIF_SPEED,
        jxl_quality: DEFAULT_JXL_QUALITY,
        jxl_effort: DEFAULT_JXL_EFFORT,
        jxl_lossless_jpeg: DEFAULT_JXL_LOSSLESS_JPEG,
        grayscale: DEFAULT_GRAYSCALE,
        compact_cbz: DEFAULT_COMPACT_CBZ,
        custom_presets: Vec::new(),
        language: language_default(),
        theme: DEFAULT_THEME,
        metadata_target: DEFAULT_METADATA_TARGET,
        enabled_modules: Vec::new(),
        hide_support_links: false,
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
            output_format: stored.output_format,
            max_width: sanitize_max_width(stored.max_width),
            webp_quality: sanitize_webp_quality(stored.webp_quality),
            webp_method: sanitize_webp_method(stored.webp_method),
            avif_quality: sanitize_avif_quality(stored.avif_quality),
            avif_speed: sanitize_avif_speed(stored.avif_speed),
            jxl_quality: sanitize_jxl_quality(stored.jxl_quality),
            jxl_effort: sanitize_jxl_effort(stored.jxl_effort),
            jxl_lossless_jpeg: stored.jxl_lossless_jpeg,
            grayscale: stored.grayscale,
            compact_cbz: stored.compact_cbz,
            custom_presets: sanitize_custom_presets(stored.custom_presets),
            language: sanitize_language(&stored.language),
            theme: stored.theme,
            metadata_target: stored.metadata_target,
            enabled_modules: sanitize_enabled_modules(stored.enabled_modules),
            hide_support_links: stored.hide_support_links,
        },
        Err(_) => defaults,
    }
}

fn create_matching_default_folders(
    settings: &Settings,
    defaults: &Settings,
) -> Vec<(PathBuf, String)> {
    let mut failures = Vec::new();
    let pairs = [
        (&settings.organizer_path, &defaults.organizer_path),
        (&settings.library_path, &defaults.library_path),
        (&settings.optimized_path, &defaults.optimized_path),
    ];

    for (configured, default) in pairs {
        let configured = configured.trim();
        let default = default.trim();
        if default.is_empty() || !configured.eq_ignore_ascii_case(default) {
            continue;
        }

        let path = Path::new(default);
        if let Err(err) = fs::create_dir_all(path) {
            failures.push((path.to_path_buf(), err.to_string()));
        }
    }

    failures
}

/// Ensures the default `Documents/PageVault/{Inbox, Library, Optimized}` folders
/// exist on disk when the user's settings still point to those default paths.
/// Errors are logged and never abort app startup (e.g. Controlled Folder Access).
pub fn ensure_default_folders(app: &AppHandle) {
    let defaults = default_settings(app);
    let current = load(app);

    for (path, err) in create_matching_default_folders(&current, &defaults) {
        log::warn!(
            "Failed to create default folder '{}': {}",
            path.display(),
            err
        );
    }
}

/// Writes the settings to disk, returning the normalized values.
pub fn save(app: &AppHandle, settings: Settings) -> Result<Settings, String> {
    let defaults = default_settings(app);
    let normalized = Settings {
        organizer_path: replace_empty(settings.organizer_path, defaults.organizer_path),
        library_path: replace_empty(settings.library_path, defaults.library_path),
        optimized_path: replace_empty(settings.optimized_path, defaults.optimized_path),
        output_format: settings.output_format,
        max_width: sanitize_max_width(settings.max_width),
        webp_quality: sanitize_webp_quality(settings.webp_quality),
        webp_method: sanitize_webp_method(settings.webp_method),
        avif_quality: sanitize_avif_quality(settings.avif_quality),
        avif_speed: sanitize_avif_speed(settings.avif_speed),
        jxl_quality: sanitize_jxl_quality(settings.jxl_quality),
        jxl_effort: sanitize_jxl_effort(settings.jxl_effort),
        jxl_lossless_jpeg: settings.jxl_lossless_jpeg,
        grayscale: settings.grayscale,
        compact_cbz: settings.compact_cbz,
        custom_presets: sanitize_custom_presets(settings.custom_presets),
        language: sanitize_language(&settings.language),
        theme: settings.theme,
        metadata_target: settings.metadata_target,
        enabled_modules: sanitize_enabled_modules(settings.enabled_modules),
        hide_support_links: settings.hide_support_links,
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

    fn default_settings_fields() -> Settings {
        Settings {
            output_format: DEFAULT_OUTPUT_FORMAT,
            max_width: DEFAULT_MAX_WIDTH,
            webp_quality: DEFAULT_WEBP_QUALITY,
            webp_method: DEFAULT_WEBP_METHOD,
            avif_quality: DEFAULT_AVIF_QUALITY,
            avif_speed: DEFAULT_AVIF_SPEED,
            jxl_quality: DEFAULT_JXL_QUALITY,
            jxl_effort: DEFAULT_JXL_EFFORT,
            jxl_lossless_jpeg: DEFAULT_JXL_LOSSLESS_JPEG,
            grayscale: DEFAULT_GRAYSCALE,
            compact_cbz: DEFAULT_COMPACT_CBZ,
            custom_presets: Vec::new(),
            language: language_default(),
            theme: DEFAULT_THEME,
            metadata_target: DEFAULT_METADATA_TARGET,
            enabled_modules: Vec::new(),
            hide_support_links: false,
            ..Settings::default()
        }
    }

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
        assert_eq!(stored.output_format, OutputFormat::Webp);
        assert_eq!(stored.avif_quality, DEFAULT_AVIF_QUALITY);
        assert_eq!(stored.avif_speed, DEFAULT_AVIF_SPEED);
        assert_eq!(stored.jxl_quality, DEFAULT_JXL_QUALITY);
        assert_eq!(stored.jxl_effort, DEFAULT_JXL_EFFORT);
        assert_eq!(stored.jxl_lossless_jpeg, DEFAULT_JXL_LOSSLESS_JPEG);
    }

    #[test]
    fn an_explicit_packing_key_is_honoured() {
        let stored: Settings = serde_json::from_str(r#"{"compactCbz":false}"#).unwrap();

        assert!(!stored.compact_cbz);
    }

    #[test]
    fn the_packing_key_is_serialized_in_camel_case() {
        let serialized = serde_json::to_string(&default_settings_fields()).unwrap();

        assert!(serialized.contains("\"compactCbz\":true"));
        assert!(serialized.contains("\"outputFormat\":\"webp\""));
        assert!(serialized.contains(&format!("\"avifQuality\":{}", DEFAULT_AVIF_QUALITY)));
        assert!(serialized.contains(&format!("\"avifSpeed\":{}", DEFAULT_AVIF_SPEED)));
        assert!(serialized.contains(&format!("\"jxlQuality\":{}", DEFAULT_JXL_QUALITY)));
        assert!(serialized.contains(&format!("\"jxlEffort\":{}", DEFAULT_JXL_EFFORT)));
        assert!(serialized.contains(&format!("\"jxlLosslessJpeg\":{}", DEFAULT_JXL_LOSSLESS_JPEG)));
    }

    #[test]
    fn the_method_key_is_serialized_in_camel_case() {
        let serialized = serde_json::to_string(&default_settings_fields()).unwrap();

        assert!(serialized.contains(&format!("\"webpMethod\":{}", DEFAULT_WEBP_METHOD)));
    }

    #[test]
    fn a_settings_file_without_the_method_key_keeps_the_script_method() {
        let stored: Settings =
            serde_json::from_str(r#"{"maxWidth":1600,"webpQuality":75,"compactCbz":true}"#)
                .unwrap();

        assert_eq!(stored.webp_method, DEFAULT_WEBP_METHOD);
    }

    #[test]
    fn unknown_output_format_falls_back_to_webp_without_discarding_other_fields() {
        let stored: Settings = serde_json::from_str(
            r#"{"organizerPath":"custom-org","outputFormat":"png","avifQuality":60}"#,
        )
        .unwrap();

        assert_eq!(stored.output_format, OutputFormat::Webp);
        assert_eq!(stored.organizer_path, "custom-org");
        assert_eq!(stored.avif_quality, 60.0);
    }

    #[test]
    fn a_method_outside_the_accepted_range_falls_back_to_the_default() {
        assert_eq!(sanitize_webp_method(-1), DEFAULT_WEBP_METHOD);
        assert_eq!(sanitize_webp_method(7), DEFAULT_WEBP_METHOD);
        assert_eq!(sanitize_webp_method(4), 4);
        assert_eq!(sanitize_webp_method(MIN_WEBP_METHOD), MIN_WEBP_METHOD);
        assert_eq!(sanitize_webp_method(MAX_WEBP_METHOD), MAX_WEBP_METHOD);
    }

    #[test]
    fn avif_and_jxl_settings_outside_accepted_ranges_fall_back_to_defaults() {
        assert_eq!(sanitize_avif_quality(19.0), DEFAULT_AVIF_QUALITY);
        assert_eq!(sanitize_avif_quality(101.0), DEFAULT_AVIF_QUALITY);
        assert_eq!(sanitize_avif_quality(f32::NAN), DEFAULT_AVIF_QUALITY);
        assert_eq!(sanitize_avif_quality(72.0), 72.0);

        assert_eq!(sanitize_avif_speed(11), DEFAULT_AVIF_SPEED);
        assert_eq!(sanitize_avif_speed(0), 0);
        assert_eq!(sanitize_avif_speed(10), 10);

        assert_eq!(sanitize_jxl_quality(29.0), DEFAULT_JXL_QUALITY);
        assert_eq!(sanitize_jxl_quality(101.0), DEFAULT_JXL_QUALITY);
        assert_eq!(sanitize_jxl_quality(85.0), 85.0);

        assert_eq!(sanitize_jxl_effort(0), DEFAULT_JXL_EFFORT);
        assert_eq!(sanitize_jxl_effort(10), DEFAULT_JXL_EFFORT);
        assert_eq!(sanitize_jxl_effort(1), 1);
        assert_eq!(sanitize_jxl_effort(9), 9);
    }

    #[test]
    fn max_width_accepts_zero_for_original_and_clamps_invalid_values() {
        assert_eq!(sanitize_max_width(0), ORIGINAL_MAX_WIDTH);
        assert_eq!(sanitize_max_width(479), DEFAULT_MAX_WIDTH);
        assert_eq!(sanitize_max_width(1440), 1440);
        assert_eq!(sanitize_max_width(2400), 2400);
        assert_eq!(sanitize_max_width(4801), DEFAULT_MAX_WIDTH);
    }

    #[test]
    fn language_sanitizes_to_supported_locales() {
        assert_eq!(sanitize_language("en"), "en");
        assert_eq!(sanitize_language("pt-BR"), "pt-BR");
        assert_eq!(sanitize_language(" pt-br "), "pt-BR");
        assert_eq!(sanitize_language("es"), "en");
        assert_eq!(sanitize_language(""), "en");
    }

    #[test]
    fn custom_presets_are_sanitized_deduplicated_and_serialized_in_camel_case() {
        let presets = vec![
            CustomPreset {
                id: " p1 ".to_string(),
                name: " My Kindle ".to_string(),
                output_format: OutputFormat::Avif,
                max_width: 1440,
                avif_quality: 10.0,
                grayscale: true,
                ..CustomPreset::default()
            },
            CustomPreset {
                id: "p1".to_string(),
                name: "Duplicate ID".to_string(),
                ..CustomPreset::default()
            },
            CustomPreset {
                id: " ".to_string(),
                name: "Missing ID".to_string(),
                ..CustomPreset::default()
            },
        ];

        let sanitized = sanitize_custom_presets(presets);
        assert_eq!(sanitized.len(), 1);
        assert_eq!(sanitized[0].id, "p1");
        assert_eq!(sanitized[0].name, "My Kindle");
        assert_eq!(sanitized[0].avif_quality, DEFAULT_AVIF_QUALITY);
        assert!(sanitized[0].grayscale);

        let json = serde_json::to_string(&sanitized[0]).unwrap();
        assert!(json.contains("\"maxWidth\":1440"));
        assert!(json.contains("\"grayscale\":true"));
        assert!(json.contains("\"outputFormat\":\"avif\""));
    }

    #[test]
    fn legacy_settings_file_defaults_new_fields_cleanly() {
        let stored: Settings = serde_json::from_str(r#"{"maxWidth":1600}"#).unwrap();

        assert!(!stored.grayscale);
        assert!(stored.custom_presets.is_empty());
        assert_eq!(stored.language, "en");
        assert_eq!(stored.theme, ThemeMode::Dark);
        assert_eq!(stored.metadata_target, MetadataTarget::Mihon);
        assert!(stored.enabled_modules.is_empty());
        assert!(!stored.hide_support_links);
    }

    #[test]
    fn hide_support_links_serializes_in_camel_case_and_deserializes() {
        let mut s = default_settings_fields();
        s.hide_support_links = true;

        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("\"hideSupportLinks\":true"));

        let parsed: Settings = serde_json::from_str(&json).unwrap();
        assert!(parsed.hide_support_links);
    }

    #[test]
    fn theme_metadata_target_and_enabled_modules_serialize_and_sanitize() {
        let mut s = default_settings_fields();
        s.theme = ThemeMode::Light;
        s.metadata_target = MetadataTarget::Hybrid;
        s.enabled_modules = vec!["community-metadata".to_string()];

        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("\"theme\":\"light\""));
        assert!(json.contains("\"metadataTarget\":\"hybrid\""));
        assert!(json.contains("\"enabledModules\":[\"community-metadata\"]"));

        let fallback: Settings = serde_json::from_str(
            r#"{"theme":"sepia","metadataTarget":"calibre","enabledModules":[" Community-Metadata ","bad/id","community-metadata",""]}"#,
        )
        .unwrap();
        assert_eq!(fallback.theme, ThemeMode::Dark);
        assert_eq!(fallback.metadata_target, MetadataTarget::Mihon);
        assert_eq!(
            sanitize_enabled_modules(fallback.enabled_modules),
            vec!["community-metadata".to_string()]
        );
    }

    #[test]
    fn creates_all_default_folders_when_settings_match_defaults() {
        let root = std::env::temp_dir()
            .join("pagevault-settings-tests")
            .join("creates_all_default_folders");
        let _ = fs::remove_dir_all(&root);

        let defaults = Settings {
            organizer_path: root.join("Inbox").to_string_lossy().to_string(),
            library_path: root.join("Library").to_string_lossy().to_string(),
            optimized_path: root.join("Optimized").to_string_lossy().to_string(),
            ..default_settings_fields()
        };

        let failures = create_matching_default_folders(&defaults, &defaults);
        assert!(failures.is_empty());
        assert!(root.join("Inbox").is_dir());
        assert!(root.join("Library").is_dir());
        assert!(root.join("Optimized").is_dir());

        // Second call is idempotent.
        let second = create_matching_default_folders(&defaults, &defaults);
        assert!(second.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn skips_customized_paths_without_recreating_unused_defaults() {
        let root = std::env::temp_dir()
            .join("pagevault-settings-tests")
            .join("skips_customized_paths");
        let _ = fs::remove_dir_all(&root);

        let defaults = Settings {
            organizer_path: root.join("Inbox").to_string_lossy().to_string(),
            library_path: root.join("Library").to_string_lossy().to_string(),
            optimized_path: root.join("Optimized").to_string_lossy().to_string(),
            ..default_settings_fields()
        };

        let current = Settings {
            library_path: root.join("CustomLibrary").to_string_lossy().to_string(),
            ..defaults.clone()
        };

        let failures = create_matching_default_folders(&current, &defaults);
        assert!(failures.is_empty());
        assert!(root.join("Inbox").is_dir());
        assert!(root.join("Optimized").is_dir());
        assert!(!root.join("Library").exists());
        assert!(!root.join("CustomLibrary").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reports_error_when_default_folder_cannot_be_created() {
        let root = std::env::temp_dir()
            .join("pagevault-settings-tests")
            .join("reports_error");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let blocking_file = root.join("Inbox");
        fs::write(&blocking_file, b"not a directory").unwrap();

        let defaults = Settings {
            organizer_path: blocking_file.to_string_lossy().to_string(),
            library_path: root.join("Library").to_string_lossy().to_string(),
            optimized_path: root.join("Optimized").to_string_lossy().to_string(),
            ..default_settings_fields()
        };

        let failures = create_matching_default_folders(&defaults, &defaults);
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].0, blocking_file);
        assert!(root.join("Library").is_dir());
        assert!(root.join("Optimized").is_dir());

        let _ = fs::remove_dir_all(&root);
    }
}
