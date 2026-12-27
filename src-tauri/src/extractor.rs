use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use rayon::prelude::*;
use tauri::AppHandle;

use crate::commands::{emit_progress, emit_progress_done};
use crate::fs_utils::{folder_name, format_duration, has_any_extension, has_extension, natural_cmp};
use crate::settings;

const EXTRACT_EVENT: &str = "extract-progress";
const PROGRESS_INTERVAL_MS: u64 = 100;

pub(crate) const ARCHIVE_EXTENSIONS: [&str; 2] = ["zip", "cbz"];

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractCount {
    pub count: usize,
    pub zip_count: usize,
    pub cbz_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExtractFailure {
    pub archive_name: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExtractReport {
    pub total: usize,
    pub extracted: usize,
    pub flattened: usize,
    pub trashed: usize,
    pub failures: Vec<ExtractFailure>,
    pub trash_failures: Vec<ExtractFailure>,
}

/// Lists direct child `.zip` and `.cbz` files in `dir`, sorted naturally.
/// A missing directory returns an empty list rather than an error.
pub(crate) fn list_archives(dir: &Path) -> Result<Vec<PathBuf>, String> {
    if !dir.exists() {
        return Ok(Vec::new());
    }

    let mut archives: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read '{}': {}", dir.display(), e))?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_type()
                .map(|kind| kind.is_file())
                .unwrap_or(false)
                && has_any_extension(&entry.path(), &ARCHIVE_EXTENSIONS)
        })
        .map(|entry| entry.path())
        .collect();

    archives.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));
    Ok(archives)
}

/// Counts `.zip` and `.cbz` archives in `dir`.
pub(crate) fn count_archives(dir: &Path) -> Result<ExtractCount, String> {
    let archives = list_archives(dir)?;
    let mut zip_count = 0usize;
    let mut cbz_count = 0usize;

    for archive in &archives {
        if has_extension(archive, "zip") {
            zip_count += 1;
        } else if has_extension(archive, "cbz") {
            cbz_count += 1;
        }
    }

    Ok(ExtractCount {
        count: archives.len(),
        zip_count,
        cbz_count,
    })
}

/// Validates an archive entry path against Zip Slip (path traversal), drive
/// letters, NUL bytes, and skips macOS `__MACOSX` metadata entries.
pub(crate) fn sanitize_archive_path(raw_name: &str) -> Result<Option<Vec<String>>, String> {
    if raw_name.contains('\0') || raw_name.starts_with('/') || raw_name.starts_with('\\') {
        return Err(format!(
            "unsafe path traversal (Zip Slip) detected in entry '{}'",
            raw_name
        ));
    }

    let mut segments: Vec<String> = Vec::new();

    for part in raw_name.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }

        if part == ".." || part.contains(':') {
            return Err(format!(
                "unsafe path traversal (Zip Slip) detected in entry '{}'",
                raw_name
            ));
        }

        let mut components = Path::new(part).components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(_)), None) => segments.push(part.to_string()),
            _ => {
                return Err(format!(
                    "unsafe path traversal (Zip Slip) detected in entry '{}'",
                    raw_name
                ));
            }
        }
    }

    if segments.is_empty() {
        return Ok(None);
    }

    if segments[0] == "__MACOSX" {
        return Ok(None);
    }

    Ok(Some(segments))
}

/// Detects when every file in an archive sits inside a single redundant top-level
/// directory (e.g. `Title/01.jpg` or `Title/Chapter 1/01.jpg`), returning that
/// single root segment so extraction can flatten `Title/Title/01.jpg` into `Title/01.jpg`.
pub(crate) fn detect_redundant_root(entries: &[(Vec<String>, bool)]) -> Option<String> {
    let mut root: Option<&str> = None;
    let mut has_file = false;

    for (segments, is_dir) in entries {
        if segments.is_empty() {
            return None;
        }

        if !*is_dir {
            has_file = true;
            if segments.len() < 2 {
                return None;
            }
        }

        match root {
            None => root = Some(&segments[0]),
            Some(existing) if existing != segments[0] => return None,
            Some(_) => {}
        }
    }

    if !has_file {
        return None;
    }

    root.map(str::to_string)
}

/// Pre-allocates unique destination folders sequentially before parallel
/// extraction so two archives with the same stem (e.g. `Book.zip` and `Book.cbz`)
/// or an existing folder never collide.
fn plan_destinations(dir: &Path, archives: &[PathBuf]) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let mut occupied: HashSet<String> = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read '{}': {}", dir.display(), e))?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().to_lowercase())
        .collect();

    let mut planned = Vec::with_capacity(archives.len());

    for archive in archives {
        let stem = archive
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| folder_name(archive));

        let mut candidate_name = stem.clone();
        let mut suffix = 2usize;

        while occupied.contains(&candidate_name.to_lowercase()) {
            candidate_name = format!("{} ({})", stem, suffix);
            suffix += 1;
        }

        occupied.insert(candidate_name.to_lowercase());
        planned.push((archive.clone(), dir.join(candidate_name)));
    }

    Ok(planned)
}

struct ValidatedEntry {
    index: usize,
    segments: Vec<String>,
    is_dir: bool,
}

/// Extracts a single `.zip` or `.cbz` archive into `destination`, returning
/// `Ok(true)` if a redundant root folder was flattened.
pub(crate) fn extract_single_archive(
    archive_path: &Path,
    destination: &Path,
) -> Result<bool, String> {
    let file = fs::File::open(archive_path)
        .map_err(|e| format!("failed to open archive: {}", e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("corrupted or invalid archive: {}", e))?;

    let mut validated: Vec<ValidatedEntry> = Vec::with_capacity(archive.len());

    // Pre-validate every entry before creating or writing anything on disk.
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|e| format!("corrupted or invalid archive entry: {}", e))?;
        let raw_name = entry.name().to_string();
        let is_dir = entry.is_dir();
        let enclosed_ok = entry.enclosed_name().is_some();
        drop(entry);

        let Some(segments) = sanitize_archive_path(&raw_name)? else {
            continue;
        };

        if !enclosed_ok {
            return Err(format!(
                "unsafe path traversal (Zip Slip) detected in entry '{}'",
                raw_name
            ));
        }

        validated.push(ValidatedEntry {
            index,
            segments,
            is_dir,
        });
    }

    let root_check_input: Vec<(Vec<String>, bool)> = validated
        .iter()
        .map(|entry| (entry.segments.clone(), entry.is_dir))
        .collect();

    if !root_check_input.iter().any(|(_, is_dir)| !*is_dir) {
        return Err("archive contains no files".to_string());
    }

    let redundant_root = detect_redundant_root(&root_check_input);
    let was_flattened = redundant_root.is_some();

    let write_result = (|| -> Result<(), String> {
        fs::create_dir_all(destination)
            .map_err(|e| format!("failed to create '{}': {}", destination.display(), e))?;

        for entry_meta in &validated {
            let rel_segments = if was_flattened {
                &entry_meta.segments[1..]
            } else {
                &entry_meta.segments[..]
            };

            if rel_segments.is_empty() {
                continue;
            }

            let mut target = destination.to_path_buf();
            for seg in rel_segments {
                target.push(seg);
            }

            if entry_meta.is_dir {
                fs::create_dir_all(&target).map_err(|e| {
                    format!("failed to create folder '{}': {}", target.display(), e)
                })?;
                continue;
            }

            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("failed to create folder '{}': {}", parent.display(), e)
                })?;
            }

            let mut zip_entry = archive
                .by_index(entry_meta.index)
                .map_err(|e| format!("corrupted or invalid archive entry: {}", e))?;
            let mut out_file = fs::File::create(&target)
                .map_err(|e| format!("failed to create '{}': {}", target.display(), e))?;

            std::io::copy(&mut zip_entry, &mut out_file).map_err(|e| {
                format!("failed to extract '{}': {}", target.display(), e)
            })?;
        }

        Ok(())
    })();

    // Ensure the archive handle is closed before returning so Windows Recycle Bin
    // deletion never hits ERROR_SHARING_VIOLATION.
    drop(archive);

    if let Err(err) = write_result {
        let _ = fs::remove_dir_all(destination);
        return Err(err);
    }

    Ok(was_flattened)
}

pub(crate) fn extract_directory_with_trash<F, P>(
    dir: &Path,
    move_to_trash: bool,
    trash_fn: F,
    on_progress: P,
) -> Result<ExtractReport, String>
where
    F: Fn(&Path) -> Result<(), String> + Sync,
    P: Fn(usize, usize, &str) + Sync,
{
    if !dir.exists() || !dir.is_dir() {
        return Err(format!("The selected folder does not exist: {}", dir.display()));
    }

    let archives = list_archives(dir)?;
    if archives.is_empty() {
        return Err("No .zip or .cbz archives found in the selected folder.".to_string());
    }

    let planned = plan_destinations(dir, &archives)?;
    let total = planned.len();
    let processed = AtomicUsize::new(0);

    struct ArchiveOutcome {
        name: String,
        extract_res: Result<bool, String>,
        trash_res: Option<Result<(), String>>,
    }

    let outcomes: Vec<ArchiveOutcome> = planned
        .par_iter()
        .map(|(archive_path, destination)| {
            let name = folder_name(archive_path);
            let extract_res = extract_single_archive(archive_path, destination);
            let trash_res = if move_to_trash && extract_res.is_ok() {
                Some(trash_fn(archive_path))
            } else {
                None
            };

            let done = processed.fetch_add(1, Ordering::Relaxed) + 1;
            on_progress(done, total, &name);

            ArchiveOutcome {
                name,
                extract_res,
                trash_res,
            }
        })
        .collect();

    let mut report = ExtractReport {
        total,
        ..Default::default()
    };

    for ArchiveOutcome {
        name,
        extract_res,
        trash_res,
    } in outcomes
    {
        match extract_res {
            Ok(flattened) => {
                report.extracted += 1;
                if flattened {
                    report.flattened += 1;
                }
                if let Some(res) = trash_res {
                    match res {
                        Ok(()) => report.trashed += 1,
                        Err(reason) => report.trash_failures.push(ExtractFailure {
                            archive_name: name,
                            reason,
                        }),
                    }
                }
            }
            Err(reason) => {
                report.failures.push(ExtractFailure {
                    archive_name: name,
                    reason,
                });
            }
        }
    }

    report
        .failures
        .sort_by(|a, b| natural_cmp(&a.archive_name, &b.archive_name));
    report
        .trash_failures
        .sort_by(|a, b| natural_cmp(&a.archive_name, &b.archive_name));

    Ok(report)
}

fn summarize_extract(report: &ExtractReport, elapsed: std::time::Duration) -> String {
    let mut lines = vec![format!(
        "Done! Extracted {}/{} archive(s) in {}.",
        report.extracted,
        report.total,
        format_duration(elapsed)
    )];

    if report.flattened > 0 {
        lines.push(format!(
            "Flattened redundant root folder in {} archive(s).",
            report.flattened
        ));
    }

    if report.trashed > 0 {
        lines.push(format!(
            "Moved {} original archive(s) to the Recycle Bin.",
            report.trashed
        ));
    }

    if !report.trash_failures.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "{} archive(s) could not be moved to the Recycle Bin:",
            report.trash_failures.len()
        ));
        for failure in &report.trash_failures {
            lines.push(format!("• {} ({})", failure.archive_name, failure.reason));
        }
    }

    if !report.failures.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "{} archive(s) failed to extract:",
            report.failures.len()
        ));
        for failure in &report.failures {
            lines.push(format!("• {} ({})", failure.archive_name, failure.reason));
        }
    }

    lines.join("\n")
}

pub(crate) fn extract(
    app: AppHandle,
    target_path: Option<String>,
    move_to_trash: bool,
) -> Result<String, String> {
    let started = Instant::now();
    let dir = match target_path {
        Some(path) if !path.trim().is_empty() => PathBuf::from(path),
        _ => PathBuf::from(settings::load(&app).organizer_path),
    };

    let archives = list_archives(&dir)?;
    let total = archives.len();
    emit_progress(
        &app,
        EXTRACT_EVENT,
        0,
        total,
        &format!("Preparing to extract {} archive(s)...", total),
    );

    let last_emit = AtomicU64::new(0);

    let report = extract_directory_with_trash(
        &dir,
        move_to_trash,
        |path| trash::delete(path).map_err(|e| e.to_string()),
        |done, total_count, name| {
            let elapsed_ms = started.elapsed().as_millis() as u64;
            let reported_ms = last_emit.load(Ordering::Relaxed);
            let should_emit = if done >= total_count {
                true
            } else {
                elapsed_ms.saturating_sub(reported_ms) >= PROGRESS_INTERVAL_MS
                    && last_emit
                        .compare_exchange(
                            reported_ms,
                            elapsed_ms,
                            Ordering::Relaxed,
                            Ordering::Relaxed,
                        )
                        .is_ok()
            };

            if should_emit {
                emit_progress(
                    &app,
                    EXTRACT_EVENT,
                    done,
                    total_count,
                    &format!("Extracting: {} ({}/{})", name, done, total_count),
                );
            }
        },
    )?;

    let summary = summarize_extract(&report, started.elapsed());
    emit_progress_done(&app, EXTRACT_EVENT, report.total, report.total, &summary);

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_utils::fixture;
    use std::io::Write;
    use std::sync::Mutex;
    use zip::write::SimpleFileOptions;
    use zip::CompressionMethod;

    fn create_test_archive(path: &Path, method: CompressionMethod, entries: &[(&str, &[u8])]) {
        let file = fs::File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(method);

        for (name, data) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }

        writer.finish().unwrap();
    }

    #[test]
    fn extracts_deflated_zip_and_cbz_archives() {
        let dir = fixture("extract-zip-cbz");
        create_test_archive(
            &dir.join("Alpha.zip"),
            CompressionMethod::Deflated,
            &[("01.jpg", b"alpha-page-1"), ("02.jpg", b"alpha-page-2")],
        );
        create_test_archive(
            &dir.join("Beta.cbz"),
            CompressionMethod::Stored,
            &[("01.webp", b"beta-page-1")],
        );

        let report =
            extract_directory_with_trash(&dir, false, |_| Ok(()), |_, _, _| {}).unwrap();

        assert_eq!(report.total, 2);
        assert_eq!(report.extracted, 2);
        assert_eq!(report.flattened, 0);
        assert_eq!(report.trashed, 0);
        assert!(report.failures.is_empty());

        assert_eq!(
            fs::read(dir.join("Alpha").join("01.jpg")).unwrap(),
            b"alpha-page-1"
        );
        assert_eq!(
            fs::read(dir.join("Alpha").join("02.jpg")).unwrap(),
            b"alpha-page-2"
        );
        assert_eq!(
            fs::read(dir.join("Beta").join("01.webp")).unwrap(),
            b"beta-page-1"
        );
    }

    #[test]
    fn flattens_redundant_single_root_folder_and_preserves_nested_chapters() {
        let dir = fixture("extract-flatten");
        create_test_archive(
            &dir.join("SeriesA.zip"),
            CompressionMethod::Deflated,
            &[
                ("SeriesA/01.jpg", b"a1"),
                ("SeriesA/02.jpg", b"a2"),
                ("__MACOSX/SeriesA/._01.jpg", b"mac"),
            ],
        );
        create_test_archive(
            &dir.join("SeriesB.zip"),
            CompressionMethod::Deflated,
            &[("SeriesB/Chapter 1/01.jpg", b"b1")],
        );
        create_test_archive(
            &dir.join("SeriesC.zip"),
            CompressionMethod::Deflated,
            &[("cover.jpg", b"cover"), ("Chapter 1/01.jpg", b"c1")],
        );

        let report =
            extract_directory_with_trash(&dir, false, |_| Ok(()), |_, _, _| {}).unwrap();

        assert_eq!(report.extracted, 3);
        assert_eq!(report.flattened, 2);

        // Flattened: no SeriesA/SeriesA/01.jpg
        assert_eq!(
            fs::read(dir.join("SeriesA").join("01.jpg")).unwrap(),
            b"a1"
        );
        assert!(!dir.join("SeriesA").join("SeriesA").exists());
        assert!(!dir.join("SeriesA").join("__MACOSX").exists());

        // Flattened top-level SeriesB, preserved Chapter 1
        assert_eq!(
            fs::read(dir.join("SeriesB").join("Chapter 1").join("01.jpg")).unwrap(),
            b"b1"
        );
        assert!(!dir.join("SeriesB").join("SeriesB").exists());

        // SeriesC had root cover.jpg so it was not flattened
        assert_eq!(
            fs::read(dir.join("SeriesC").join("cover.jpg")).unwrap(),
            b"cover"
        );
        assert_eq!(
            fs::read(dir.join("SeriesC").join("Chapter 1").join("01.jpg")).unwrap(),
            b"c1"
        );
    }

    #[test]
    fn blocks_zip_slip_unix_and_windows_paths() {
        let dir = fixture("extract-zip-slip");
        let parent = dir.parent().unwrap();

        create_test_archive(
            &dir.join("UnixEvil.zip"),
            CompressionMethod::Stored,
            &[("../escape.txt", b"evil"), ("01.jpg", b"ok")],
        );
        create_test_archive(
            &dir.join("WinEvil.cbz"),
            CompressionMethod::Stored,
            &[(r"..\escape.txt", b"evil"), ("C:\\evil.txt", b"evil")],
        );

        let trashed = Mutex::new(Vec::new());
        let report = extract_directory_with_trash(
            &dir,
            true,
            |path| {
                trashed.lock().unwrap().push(path.to_path_buf());
                Ok(())
            },
            |_, _, _| {},
        )
        .unwrap();

        assert_eq!(report.total, 2);
        assert_eq!(report.extracted, 0);
        assert_eq!(report.failures.len(), 2);
        assert!(report
            .failures
            .iter()
            .all(|f| f.reason.contains("Zip Slip")));
        assert!(!parent.join("escape.txt").exists());
        assert!(!dir.join("UnixEvil").exists());
        assert!(!dir.join("WinEvil").exists());
        assert!(trashed.lock().unwrap().is_empty());
    }

    #[test]
    fn reports_corrupted_archive_without_stopping_batch_or_trashing_it() {
        let dir = fixture("extract-corrupt");
        create_test_archive(
            &dir.join("Good.zip"),
            CompressionMethod::Deflated,
            &[("01.jpg", b"good")],
        );
        fs::write(dir.join("Broken.zip"), b"not-a-valid-zip-file").unwrap();

        let trashed = Mutex::new(Vec::new());
        let report = extract_directory_with_trash(
            &dir,
            true,
            |path| {
                trashed.lock().unwrap().push(folder_name(path));
                Ok(())
            },
            |_, _, _| {},
        )
        .unwrap();

        assert_eq!(report.total, 2);
        assert_eq!(report.extracted, 1);
        assert_eq!(report.trashed, 1);
        assert_eq!(report.failures.len(), 1);
        assert_eq!(report.failures[0].archive_name, "Broken.zip");
        assert!(dir.join("Broken.zip").exists());
        assert_eq!(trashed.lock().unwrap().as_slice(), &["Good.zip"]);
    }

    #[test]
    fn avoids_destination_collisions_between_zip_cbz_and_existing_folders() {
        let dir = fixture("extract-collisions");
        fs::create_dir_all(dir.join("Book")).unwrap();
        fs::write(dir.join("Book").join("existing.txt"), b"keep").unwrap();

        create_test_archive(
            &dir.join("Book.zip"),
            CompressionMethod::Stored,
            &[("01.jpg", b"from-zip")],
        );
        create_test_archive(
            &dir.join("Book.cbz"),
            CompressionMethod::Stored,
            &[("01.jpg", b"from-cbz")],
        );

        let report =
            extract_directory_with_trash(&dir, false, |_| Ok(()), |_, _, _| {}).unwrap();

        assert_eq!(report.extracted, 2);
        assert_eq!(
            fs::read(dir.join("Book").join("existing.txt")).unwrap(),
            b"keep"
        );
        assert_eq!(
            fs::read(dir.join("Book (2)").join("01.jpg")).unwrap(),
            b"from-cbz"
        );
        assert_eq!(
            fs::read(dir.join("Book (3)").join("01.jpg")).unwrap(),
            b"from-zip"
        );
    }

    #[test]
    fn respects_move_to_trash_flag() {
        let dir = fixture("extract-trash-flag");
        create_test_archive(
            &dir.join("One.zip"),
            CompressionMethod::Stored,
            &[("01.jpg", b"one")],
        );

        let calls_when_false = Mutex::new(0usize);
        let report_false = extract_directory_with_trash(
            &dir,
            false,
            |_| {
                *calls_when_false.lock().unwrap() += 1;
                Ok(())
            },
            |_, _, _| {},
        )
        .unwrap();

        assert_eq!(report_false.extracted, 1);
        assert_eq!(report_false.trashed, 0);
        assert_eq!(*calls_when_false.lock().unwrap(), 0);

        let calls_when_true = Mutex::new(0usize);
        let report_true = extract_directory_with_trash(
            &dir,
            true,
            |_| {
                *calls_when_true.lock().unwrap() += 1;
                Ok(())
            },
            |_, _, _| {},
        )
        .unwrap();

        assert_eq!(report_true.extracted, 1);
        assert_eq!(report_true.trashed, 1);
        assert_eq!(*calls_when_true.lock().unwrap(), 1);
    }
}
