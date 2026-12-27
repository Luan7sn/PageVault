use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::archive::{self, MetadataWriteResult};
use crate::duplicates::{self, DuplicateScanRequest, DuplicateScanResult, DuplicateTrashResult};
use crate::exporter::{self, ExportCbzCount};
use crate::extractor::{self, ExtractCount};
use crate::fs_utils::{self, directory_entries, DroppedPathInfo};
use crate::integrity::{self, IntegrityReport};
use crate::logs::{self, LogViewerPayload};
use crate::optimizer;
use crate::organizer::{self, OrganizeOptions, OrganizePreview};
use crate::plugins::{self, PluginsState};
use crate::policy::{self, OptimizationSavingsSummary};
use crate::scanner::{self, SeriesInfo};
use crate::settings::{self, MetadataTarget};
use crate::simulator::{self, SimulationRequest, SimulationResult};

#[derive(Clone, serde::Serialize)]
pub struct ProgressEvent {
    pub current: usize,
    pub total: usize,
    pub message: String,
    pub done: bool,
}

#[derive(Clone, serde::Serialize)]
pub struct OrganizerCount {
    pub count: usize,
}

#[derive(Clone, serde::Serialize)]
pub struct OptimizeCount {
    pub pending: usize,
    pub total: usize,
}

/// Shared execution guard and cooperative cancellation flag for long-running
/// organizer/optimizer jobs.
#[derive(Default)]
pub struct OperationState {
    running: AtomicBool,
    cancel_optimize: Arc<AtomicBool>,
    cancel_export: Arc<AtomicBool>,
    cancel_audit: Arc<AtomicBool>,
    cancel_simulation: Arc<AtomicBool>,
}

struct OperationGuard<'a> {
    running: &'a AtomicBool,
}

impl Drop for OperationGuard<'_> {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

impl OperationState {
    fn try_acquire(&self) -> Result<OperationGuard<'_>, String> {
        self.running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map(|_| OperationGuard {
                running: &self.running,
            })
            .map_err(|_| {
                "Another extract, organize, optimize, or export operation is already running."
                    .to_string()
            })
    }
}

pub(crate) fn emit_progress(
    app: &AppHandle,
    event: &str,
    current: usize,
    total: usize,
    message: &str,
) {
    let _ = app.emit(
        event,
        ProgressEvent {
            current,
            total,
            message: message.to_string(),
            done: false,
        },
    );
}

pub(crate) fn emit_progress_done(
    app: &AppHandle,
    event: &str,
    current: usize,
    total: usize,
    message: &str,
) {
    let _ = app.emit(
        event,
        ProgressEvent {
            current,
            total,
            message: message.to_string(),
            done: true,
        },
    );
}

#[tauri::command]
pub async fn scan_library(path: String) -> Result<Vec<SeriesInfo>, String> {
    tauri::async_runtime::spawn_blocking(move || scanner::scan_library_dir(Path::new(&path)))
        .await
        .map_err(|e| format!("The library scan task failed: {}", e))?
}

#[tauri::command]
pub async fn scan_series(path: String) -> Result<Option<SeriesInfo>, String> {
    tauri::async_runtime::spawn_blocking(move || scanner::scan_series_dir(Path::new(&path)))
        .await
        .map_err(|e| format!("The entry scan task failed: {}", e))
}

#[tauri::command]
pub fn read_comic_info(path: String) -> Result<String, String> {
    scanner::read_comic_info_file(Path::new(&path))
}

#[tauri::command]
pub fn write_comic_info(path: String, content: String) -> Result<(), String> {
    scanner::write_comic_info_file(Path::new(&path), &content)
}

#[tauri::command]
pub async fn write_series_metadata(
    series_path: String,
    content: String,
    target: MetadataTarget,
) -> Result<MetadataWriteResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        archive::write_series_metadata_files(Path::new(&series_path), &content, target)
    })
    .await
    .map_err(|e| format!("The metadata write task failed: {}", e))?
}

#[tauri::command]
pub async fn list_metadata_plugins(app: AppHandle) -> Result<PluginsState, String> {
    let plugins_dir = plugins::resolve_plugins_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let loaded = plugins::load_plugins_from_dir(&plugins_dir);
        Ok(PluginsState {
            plugins_dir: plugins_dir.to_string_lossy().to_string(),
            plugins: loaded,
        })
    })
    .await
    .map_err(|e| format!("The plugin scan task failed: {}", e))?
}

#[tauri::command]
pub async fn fetch_plugin_metadata(
    app: AppHandle,
    plugin_id: String,
    provider_id: String,
    captures: Vec<Vec<String>>,
) -> Result<Vec<serde_json::Value>, String> {
    let plugins_dir = plugins::resolve_plugins_dir(&app)?;
    let enabled_modules = settings::load(&app).enabled_modules;
    plugins::fetch_plugin_metadata_from_dir(
        &plugins_dir,
        &enabled_modules,
        &plugin_id,
        &provider_id,
        &captures,
    )
    .await
}

#[tauri::command]
pub fn open_plugins_folder(app: AppHandle) -> Result<String, String> {
    let plugins_dir = plugins::resolve_plugins_dir(&app)?;
    plugins::open_plugins_directory(&plugins_dir)
}

#[tauri::command]
pub fn count_organizer_folders(app: AppHandle) -> Result<OrganizerCount, String> {
    let settings = settings::load(&app);
    let count = directory_entries(Path::new(&settings.organizer_path))?.len();

    Ok(OrganizerCount { count })
}

#[tauri::command]
pub fn count_pending_optimizations(app: AppHandle) -> Result<OptimizeCount, String> {
    let settings = settings::load(&app);
    let library_entries: Vec<PathBuf> = directory_entries(Path::new(&settings.library_path))?;

    Ok(OptimizeCount {
        total: library_entries.len(),
        pending: policy::pending_folders(&settings, &library_entries).len(),
    })
}

#[tauri::command]
pub fn count_extractable_archives(
    app: AppHandle,
    path: Option<String>,
) -> Result<ExtractCount, String> {
    let target = match path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => PathBuf::from(settings::load(&app).organizer_path),
    };

    extractor::count_archives(&target)
}

#[tauri::command]
pub async fn run_extract(
    app: AppHandle,
    state: State<'_, OperationState>,
    target_path: Option<String>,
    move_to_trash: bool,
) -> Result<String, String> {
    let _guard = state.try_acquire()?;
    let handle = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        extractor::extract(handle, target_path, move_to_trash)
    })
    .await
    .map_err(|e| format!("The extractor task failed: {}", e))?
}

#[tauri::command]
pub async fn preview_organize(app: AppHandle) -> Result<OrganizePreview, String> {
    tauri::async_runtime::spawn_blocking(move || organizer::preview_organize(app))
        .await
        .map_err(|e| format!("The organize preview task failed: {}", e))?
}

#[tauri::command]
pub async fn run_organize(
    app: AppHandle,
    state: State<'_, OperationState>,
    options: Option<OrganizeOptions>,
) -> Result<String, String> {
    let _guard = state.try_acquire()?;
    let handle = app.clone();
    let opts = options.unwrap_or_default();

    tauri::async_runtime::spawn_blocking(move || organizer::organize(handle, opts))
        .await
        .map_err(|e| format!("The organizer task failed: {}", e))?
}

#[tauri::command]
pub async fn run_optimize(
    app: AppHandle,
    state: State<'_, OperationState>,
) -> Result<String, String> {
    let _guard = state.try_acquire()?;
    state.cancel_optimize.store(false, Ordering::SeqCst);

    let handle = app.clone();
    let cancel = Arc::clone(&state.cancel_optimize);

    tauri::async_runtime::spawn_blocking(move || optimizer::optimize(handle, cancel))
        .await
        .map_err(|e| format!("The optimizer task failed: {}", e))?
}

#[tauri::command]
pub fn cancel_optimize(state: State<'_, OperationState>) {
    state.cancel_optimize.store(true, Ordering::SeqCst);
}

#[tauri::command]
pub async fn count_exportable_cbz(
    app: AppHandle,
    source_path: Option<String>,
    destination_path: Option<String>,
) -> Result<ExportCbzCount, String> {
    let settings = settings::load(&app);
    let source_dir = match source_path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p.trim()),
        _ => PathBuf::from(settings.library_path),
    };
    let destination_dir = match destination_path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p.trim()),
        _ => PathBuf::from(settings.optimized_path),
    };

    tauri::async_runtime::spawn_blocking(move || {
        exporter::count_exportable_cbz(&source_dir, &destination_dir)
    })
    .await
    .map_err(|e| format!("The export count task failed: {}", e))?
}

#[tauri::command]
pub async fn run_export_cbz(
    app: AppHandle,
    state: State<'_, OperationState>,
    destination_path: Option<String>,
    overwrite_existing: bool,
    source_path: Option<String>,
) -> Result<String, String> {
    let _guard = state.try_acquire()?;
    state.cancel_export.store(false, Ordering::SeqCst);

    let handle = app.clone();
    let cancel = Arc::clone(&state.cancel_export);

    tauri::async_runtime::spawn_blocking(move || {
        exporter::export_cbz(
            handle,
            destination_path,
            overwrite_existing,
            source_path,
            cancel,
        )
    })
    .await
    .map_err(|e| format!("The export task failed: {}", e))?
}

#[tauri::command]
pub fn cancel_export_cbz(state: State<'_, OperationState>) {
    state.cancel_export.store(true, Ordering::SeqCst);
}

#[tauri::command]
pub fn check_jxl_available(app: AppHandle) -> bool {
    optimizer::resolve_verified_cjxl_path(Some(&app)).is_ok()
}

#[tauri::command]
pub async fn run_duplicate_scan(
    app: AppHandle,
    state: State<'_, OperationState>,
    request: DuplicateScanRequest,
) -> Result<DuplicateScanResult, String> {
    let _guard = state.try_acquire()?;
    state.cancel_audit.store(false, Ordering::SeqCst);

    let handle = app.clone();
    let cancel = Arc::clone(&state.cancel_audit);

    tauri::async_runtime::spawn_blocking(move || {
        duplicates::scan_duplicates(handle, request, &cancel)
    })
    .await
    .map_err(|e| format!("The duplicate scan task failed: {}", e))?
}

#[tauri::command]
pub fn cancel_audit(state: State<'_, OperationState>) {
    state.cancel_audit.store(true, Ordering::SeqCst);
}

#[tauri::command]
pub async fn get_image_thumbnail(path: String, max_dim: Option<u32>) -> Result<String, String> {
    let dim = max_dim.unwrap_or(duplicates::DEFAULT_THUMB_DIM);
    tauri::async_runtime::spawn_blocking(move || {
        duplicates::generate_thumbnail_data_url(Path::new(&path), dim)
    })
    .await
    .map_err(|e| format!("The thumbnail task failed: {}", e))?
}

#[tauri::command]
pub async fn trash_duplicate_files(
    state: State<'_, OperationState>,
    paths: Vec<String>,
    dry_run: bool,
    protected_root: Option<String>,
) -> Result<DuplicateTrashResult, String> {
    let _guard = state.try_acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        duplicates::trash_duplicate_paths(
            &paths,
            dry_run,
            protected_root.as_deref().map(Path::new),
        )
    })
    .await
    .map_err(|e| format!("The duplicate cleanup task failed: {}", e))?
}

#[tauri::command]
pub async fn run_integrity_check(
    app: AppHandle,
    state: State<'_, OperationState>,
    target_path: Option<String>,
    deep_check: Option<bool>,
) -> Result<IntegrityReport, String> {
    let _guard = state.try_acquire()?;
    state.cancel_audit.store(false, Ordering::SeqCst);

    let resolved_path = match target_path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => PathBuf::from(settings::load(&app).library_path),
    };
    let deep = deep_check.unwrap_or(false);
    let handle = app.clone();
    let cancel = Arc::clone(&state.cancel_audit);

    tauri::async_runtime::spawn_blocking(move || {
        integrity::check_directory(handle, &resolved_path, deep, &cancel)
    })
    .await
    .map_err(|e| format!("The integrity check task failed: {}", e))?
}

#[tauri::command]
pub async fn get_optimization_savings(
    app: AppHandle,
) -> Result<OptimizationSavingsSummary, String> {
    let settings = settings::load(&app);
    tauri::async_runtime::spawn_blocking(move || policy::compute_optimization_savings(&settings))
        .await
        .map_err(|e| format!("The savings summary task failed: {}", e))
}

#[tauri::command]
pub async fn inspect_dropped_path(path: String) -> Result<DroppedPathInfo, String> {
    tauri::async_runtime::spawn_blocking(move || fs_utils::inspect_dropped_path(Path::new(&path)))
        .await
        .map_err(|e| format!("The dropped path inspection failed: {}", e))?
}

#[tauri::command]
pub async fn run_savings_simulation(
    app: AppHandle,
    state: State<'_, OperationState>,
    request: SimulationRequest,
) -> Result<SimulationResult, String> {
    let _guard = state.try_acquire()?;
    state.cancel_simulation.store(false, Ordering::SeqCst);

    let handle = app.clone();
    let cancel = Arc::clone(&state.cancel_simulation);

    tauri::async_runtime::spawn_blocking(move || {
        simulator::run_simulation(handle, request, &cancel)
    })
    .await
    .map_err(|e| format!("The savings simulation task failed: {}", e))?
}

#[tauri::command]
pub fn cancel_simulation(state: State<'_, OperationState>) {
    state.cancel_simulation.store(true, Ordering::SeqCst);
}

#[tauri::command]
pub async fn read_app_logs(
    app: AppHandle,
    max_lines: Option<usize>,
    level_filter: Option<String>,
) -> Result<LogViewerPayload, String> {
    let log_dir = app
        .path()
        .app_log_dir()
        .map_err(|e| format!("Failed to resolve log directory: {}", e))?;
    let limit = max_lines.unwrap_or(500);
    tauri::async_runtime::spawn_blocking(move || {
        logs::read_logs_from_dir(&log_dir, limit, level_filter.as_deref())
    })
    .await
    .map_err(|e| format!("The log reader task failed: {}", e))?
}

#[tauri::command]
pub async fn clear_app_logs(app: AppHandle) -> Result<(), String> {
    let log_dir = app
        .path()
        .app_log_dir()
        .map_err(|e| format!("Failed to resolve log directory: {}", e))?;
    tauri::async_runtime::spawn_blocking(move || logs::clear_logs_in_dir(&log_dir))
        .await
        .map_err(|e| format!("The log clear task failed: {}", e))?
}

#[tauri::command]
pub fn open_logs_folder(app: AppHandle) -> Result<String, String> {
    let log_dir = app
        .path()
        .app_log_dir()
        .map_err(|e| format!("Failed to resolve log directory: {}", e))?;
    logs::open_logs_directory(&log_dir)
}

fn is_allowed_external_host(host: &str) -> bool {
    if matches!(
        host,
        "ko-fi.com" | "www.ko-fi.com" | "github.com" | "www.github.com" | "itch.io"
    ) {
        return true;
    }

    if let Some(subdomain) = host.strip_suffix(".itch.io") {
        return !subdomain.is_empty()
            && !subdomain.contains('.')
            && !subdomain.starts_with('-')
            && !subdomain.ends_with('-')
            && subdomain
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    }

    false
}

/// Validates an external URL against a strict HTTPS allowlist before opening it in the OS browser.
pub(crate) fn validate_external_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("External URL cannot be empty.".to_string());
    }

    let rest = trimmed
        .strip_prefix("https://")
        .ok_or_else(|| "Only https:// URLs are allowed.".to_string())?;

    if trimmed.chars().any(|c| {
        c.is_control() || c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '<' | '>')
    }) {
        return Err("External URL contains disallowed characters.".to_string());
    }

    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return Err("External URL host is invalid.".to_string());
    }

    let host = authority.to_ascii_lowercase();
    if !is_allowed_external_host(&host) {
        return Err(format!("Host '{}' is not in the external URL allowlist.", host));
    }

    Ok(trimmed.to_string())
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    let validated = validate_external_url(&url)?;

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &validated])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to open external URL: {}", e))?;
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&validated)
            .spawn()
            .map_err(|e| format!("Failed to open external URL: {}", e))?;
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&validated)
            .spawn()
            .map_err(|e| format!("Failed to open external URL: {}", e))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operation_state_rejects_concurrent_acquire_until_guard_drops() {
        let state = OperationState::default();

        let guard = state.try_acquire().unwrap();
        assert!(state.try_acquire().is_err());

        drop(guard);
        assert!(state.try_acquire().is_ok());
    }

    #[test]
    fn operation_state_tracks_and_resets_cancel_flag() {
        let state = OperationState::default();
        assert!(!state.cancel_optimize.load(Ordering::SeqCst));

        state.cancel_optimize.store(true, Ordering::SeqCst);
        assert!(state.cancel_optimize.load(Ordering::SeqCst));

        state.cancel_optimize.store(false, Ordering::SeqCst);
        assert!(!state.cancel_optimize.load(Ordering::SeqCst));
    }

    #[test]
    fn operation_state_tracks_and_resets_audit_cancel_flag() {
        let state = OperationState::default();
        assert!(!state.cancel_audit.load(Ordering::SeqCst));

        state.cancel_audit.store(true, Ordering::SeqCst);
        assert!(state.cancel_audit.load(Ordering::SeqCst));

        state.cancel_audit.store(false, Ordering::SeqCst);
        assert!(!state.cancel_audit.load(Ordering::SeqCst));
    }

    #[test]
    fn operation_state_tracks_and_resets_simulation_cancel_flag() {
        let state = OperationState::default();
        assert!(!state.cancel_simulation.load(Ordering::SeqCst));

        state.cancel_simulation.store(true, Ordering::SeqCst);
        assert!(state.cancel_simulation.load(Ordering::SeqCst));

        state.cancel_simulation.store(false, Ordering::SeqCst);
        assert!(!state.cancel_simulation.load(Ordering::SeqCst));
    }

    #[test]
    fn operation_state_tracks_and_resets_export_cancel_flag() {
        let state = OperationState::default();
        assert!(!state.cancel_export.load(Ordering::SeqCst));

        state.cancel_export.store(true, Ordering::SeqCst);
        assert!(state.cancel_export.load(Ordering::SeqCst));

        state.cancel_export.store(false, Ordering::SeqCst);
        assert!(!state.cancel_export.load(Ordering::SeqCst));
    }

    #[test]
    fn validate_external_url_accepts_allowlisted_https_urls() {
        assert_eq!(
            validate_external_url("https://ko-fi.com/luan7sn").unwrap(),
            "https://ko-fi.com/luan7sn"
        );
        assert_eq!(
            validate_external_url("https://github.com/sponsors/Luan7sn").unwrap(),
            "https://github.com/sponsors/Luan7sn"
        );
        assert_eq!(
            validate_external_url("https://github.com/Luan7sn/PageVault").unwrap(),
            "https://github.com/Luan7sn/PageVault"
        );
        assert_eq!(
            validate_external_url("https://luan7sn.itch.io/pagevault").unwrap(),
            "https://luan7sn.itch.io/pagevault"
        );
    }

    #[test]
    fn validate_external_url_rejects_disallowed_schemes_hosts_and_chars() {
        assert!(validate_external_url("").is_err());
        assert!(validate_external_url("http://ko-fi.com/luan7sn").is_err());
        assert!(validate_external_url("file:///C:/Windows/win.ini").is_err());
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("https://evil.com").is_err());
        assert!(validate_external_url("https://ko-fi.com.evil.com").is_err());
        assert!(validate_external_url("https://ko-fi.com/a\"b").is_err());
        assert!(validate_external_url("https://ko-fi.com/a b").is_err());
        assert!(validate_external_url("https://user@github.com/foo").is_err());
    }
}
