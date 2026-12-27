use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

const DEFAULT_MAX_LINES: usize = 500;
const MAX_ALLOWED_LINES: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub timestamp: String,
    pub level: String,
    pub target: String,
    pub message: String,
    pub raw: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogViewerPayload {
    pub log_dir: String,
    pub log_file_path: Option<String>,
    pub total_lines: usize,
    pub error_count: usize,
    pub warn_count: usize,
    pub entries: Vec<LogEntry>,
}

fn is_log_level(token: &str) -> bool {
    matches!(token, "ERROR" | "WARN" | "INFO" | "DEBUG" | "TRACE")
}

/// Parses a single `tauri-plugin-log` line (`[YYYY-MM-DD][HH:MM:SS][target][LEVEL] msg`
/// or `[YYYY-MM-DD][HH:MM:SS][LEVEL][target] msg`) with a safe fallback for
/// unstructured lines.
pub(crate) fn parse_log_line(line: &str) -> LogEntry {
    let trimmed = line.trim_end_matches(['\r', '\n']);

    let mut rest = trimmed;
    let mut brackets: Vec<&str> = Vec::with_capacity(4);
    while brackets.len() < 4 && rest.starts_with('[') {
        let Some(end) = rest.find(']') else {
            break;
        };
        brackets.push(&rest[1..end]);
        rest = &rest[end + 1..];
    }

    if brackets.len() == 4 {
        let timestamp = format!("{} {}", brackets[0], brackets[1]);
        let (target, level) = if is_log_level(brackets[3]) {
            (brackets[2].to_string(), brackets[3].to_string())
        } else if is_log_level(brackets[2]) {
            (brackets[3].to_string(), brackets[2].to_string())
        } else {
            (brackets[2].to_string(), "INFO".to_string())
        };

        return LogEntry {
            timestamp,
            level,
            target,
            message: rest.trim_start().to_string(),
            raw: trimmed.to_string(),
        };
    }

    let inferred_level = if trimmed.contains("[ERROR]") || trimmed.starts_with("ERROR") {
        "ERROR"
    } else if trimmed.contains("[WARN]") || trimmed.starts_with("WARN") {
        "WARN"
    } else {
        "INFO"
    };

    LogEntry {
        timestamp: String::new(),
        level: inferred_level.to_string(),
        target: String::new(),
        message: trimmed.to_string(),
        raw: trimmed.to_string(),
    }
}

pub(crate) fn find_latest_log_file(log_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(log_dir).ok()?;
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();

    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if !entry.file_type().map(|k| k.is_file()).unwrap_or(false) {
            continue;
        }
        let is_log = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("log"));
        if !is_log {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        candidates.push((modified, path));
    }

    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    candidates.into_iter().next().map(|(_, path)| path)
}

pub(crate) fn read_logs_from_dir(
    log_dir: &Path,
    max_lines: usize,
    level_filter: Option<&str>,
) -> Result<LogViewerPayload, String> {
    let log_dir_str = log_dir.to_string_lossy().to_string();
    let limit = if max_lines == 0 {
        DEFAULT_MAX_LINES
    } else {
        max_lines.min(MAX_ALLOWED_LINES)
    };

    let Some(log_file) = find_latest_log_file(log_dir) else {
        return Ok(LogViewerPayload {
            log_dir: log_dir_str,
            log_file_path: None,
            total_lines: 0,
            error_count: 0,
            warn_count: 0,
            entries: Vec::new(),
        });
    };

    let bytes = fs::read(&log_file)
        .map_err(|e| format!("Failed to read '{}': {}", log_file.display(), e))?;
    let text = String::from_utf8_lossy(&bytes);

    let mut error_count = 0usize;
    let mut warn_count = 0usize;
    let mut parsed: Vec<LogEntry> = Vec::new();
    let mut total_lines = 0usize;

    let normalized_filter = level_filter
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
        .map(|s| s.to_ascii_uppercase());

    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        total_lines += 1;
        let entry = parse_log_line(line);
        if entry.level == "ERROR" {
            error_count += 1;
        } else if entry.level == "WARN" {
            warn_count += 1;
        }

        if let Some(ref wanted) = normalized_filter {
            if entry.level != *wanted {
                continue;
            }
        }
        parsed.push(entry);
    }

    // Keep the newest lines and present newest-first.
    if parsed.len() > limit {
        let start = parsed.len() - limit;
        parsed.drain(0..start);
    }
    parsed.reverse();

    Ok(LogViewerPayload {
        log_dir: log_dir_str,
        log_file_path: Some(log_file.to_string_lossy().to_string()),
        total_lines,
        error_count,
        warn_count,
        entries: parsed,
    })
}

pub(crate) fn clear_logs_in_dir(log_dir: &Path) -> Result<(), String> {
    if !log_dir.exists() {
        return Ok(());
    }

    let entries = fs::read_dir(log_dir)
        .map_err(|e| format!("Failed to read '{}': {}", log_dir.display(), e))?;

    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if entry.file_type().map(|k| k.is_file()).unwrap_or(false)
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("log"))
        {
            fs::write(&path, b"")
                .map_err(|e| format!("Failed to clear '{}': {}", path.display(), e))?;
        }
    }

    Ok(())
}

pub(crate) fn open_logs_directory(log_dir: &Path) -> Result<String, String> {
    fs::create_dir_all(log_dir)
        .map_err(|e| format!("Failed to create logs directory: {}", e))?;

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("explorer")
            .arg(log_dir)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to open logs folder: {}", e))?;
    }

    Ok(log_dir.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_utils::fixture;

    #[test]
    fn parses_tauri_plugin_log_lines_and_fallbacks() {
        let standard = "[2026-12-23][23:15:01][pagevault_lib::optimizer][ERROR] failed to decode page.png";
        let parsed = parse_log_line(standard);
        assert_eq!(parsed.timestamp, "2026-12-23 23:15:01");
        assert_eq!(parsed.level, "ERROR");
        assert_eq!(parsed.target, "pagevault_lib::optimizer");
        assert_eq!(parsed.message, "failed to decode page.png");

        let swapped = "[2026-12-23][23:15:02][WARN][scanner] empty series";
        let parsed_swapped = parse_log_line(swapped);
        assert_eq!(parsed_swapped.level, "WARN");
        assert_eq!(parsed_swapped.target, "scanner");
        assert_eq!(parsed_swapped.message, "empty series");

        let fallback = "plain log message";
        let parsed_fallback = parse_log_line(fallback);
        assert_eq!(parsed_fallback.level, "INFO");
        assert_eq!(parsed_fallback.message, "plain log message");
    }

    #[test]
    fn reads_filters_truncates_and_clears_logs() {
        let dir = fixture("logs-reader");
        let empty = read_logs_from_dir(&dir.join("missing"), 100, None).unwrap();
        assert_eq!(empty.total_lines, 0);
        assert!(empty.entries.is_empty());

        let log_file = dir.join("pagevault.log");
        fs::write(
            &log_file,
            concat!(
                "[2026-12-23][10:00:00][app][INFO] started\n",
                "[2026-12-23][10:00:01][opt][WARN] slow disk\n",
                "[2026-12-23][10:00:02][opt][ERROR] bad image 1\n",
                "[2026-12-23][10:00:03][opt][ERROR] bad image 2\n"
            ),
        )
        .unwrap();

        let all = read_logs_from_dir(&dir, 100, None).unwrap();
        assert_eq!(all.total_lines, 4);
        assert_eq!(all.error_count, 2);
        assert_eq!(all.warn_count, 1);
        assert_eq!(all.entries.len(), 4);
        // Newest-first
        assert_eq!(all.entries[0].message, "bad image 2");

        let errors_only = read_logs_from_dir(&dir, 1, Some("error")).unwrap();
        assert_eq!(errors_only.total_lines, 4);
        assert_eq!(errors_only.error_count, 2);
        assert_eq!(errors_only.entries.len(), 1);
        assert_eq!(errors_only.entries[0].message, "bad image 2");

        clear_logs_in_dir(&dir).unwrap();
        let after_clear = read_logs_from_dir(&dir, 100, None).unwrap();
        assert_eq!(after_clear.total_lines, 0);
        assert!(after_clear.entries.is_empty());
    }
}
