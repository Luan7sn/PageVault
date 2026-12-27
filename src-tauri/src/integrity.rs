use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use rayon::prelude::*;
use tauri::AppHandle;
use zip::ZipArchive;

use crate::commands::{emit_progress, emit_progress_done};
use crate::duplicates::decode_image_bytes;
use crate::extractor::{sanitize_archive_path, ARCHIVE_EXTENSIONS};
use crate::fs_utils::{folder_name, has_any_extension, is_page, natural_cmp};

const INTEGRITY_EVENT: &str = "integrity-progress";
const PROGRESS_INTERVAL_MS: u64 = 100;
const MAX_ARCHIVE_IMAGE_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum IntegrityIssueKind {
    CorruptArchive,
    ZeroByteImage,
    CorruptImage,
    EmptyChapter,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityIssue {
    pub kind: IntegrityIssueKind,
    pub path: String,
    pub relative_path: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityReport {
    pub target_path: String,
    pub scanned_images: usize,
    pub scanned_archives: usize,
    pub scanned_chapters: usize,
    pub corrupt_archives: usize,
    pub zero_byte_images: usize,
    pub corrupt_images: usize,
    pub empty_chapters: usize,
    pub issues: Vec<IntegrityIssue>,
    pub duration_ms: u64,
    pub cancelled: bool,
    pub deep_check: bool,
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with('.'))
}

fn rel_path_string(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel.to_string_lossy().replace('\\', "/"),
        _ => folder_name(path),
    }
}

fn dir_has_content_recursive(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if is_hidden(&path) {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_file() && (is_page(&path) || has_any_extension(&path, &ARCHIVE_EXTENSIONS)) {
            return true;
        }
        if ft.is_dir() && dir_has_content_recursive(&path) {
            return true;
        }
    }
    false
}

struct IntegrityTargets {
    images: Vec<PathBuf>,
    archives: Vec<PathBuf>,
    empty_chapters: Vec<PathBuf>,
    scanned_chapters: usize,
}

fn collect_targets(root: &Path) -> Result<IntegrityTargets, String> {
    let mut images = Vec::new();
    let mut archives = Vec::new();
    let mut empty_chapters = Vec::new();
    let mut scanned_chapters = 0usize;

    fn walk(
        current: &Path,
        images: &mut Vec<PathBuf>,
        archives: &mut Vec<PathBuf>,
    ) -> Result<(), String> {
        let entries = fs::read_dir(current)
            .map_err(|e| format!("Failed to read '{}': {}", current.display(), e))?;
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if is_hidden(&path) {
                continue;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                walk(&path, images, archives)?;
            } else if ft.is_file() {
                if is_page(&path) {
                    images.push(path);
                } else if has_any_extension(&path, &ARCHIVE_EXTENSIONS) {
                    archives.push(path);
                }
            }
        }
        Ok(())
    }

    walk(root, &mut images, &mut archives)?;

    // Detect empty chapters/series in direct child folders of root.
    if let Ok(top_entries) = fs::read_dir(root) {
        for entry in top_entries.filter_map(Result::ok) {
            let series_path = entry.path();
            if is_hidden(&series_path)
                || !entry.file_type().map(|k| k.is_dir()).unwrap_or(false)
            {
                continue;
            }

            let Ok(series_children) = fs::read_dir(&series_path) else {
                continue;
            };

            let mut subdirs = Vec::new();
            let mut has_direct_content = false;

            for child in series_children.filter_map(Result::ok) {
                let child_path = child.path();
                if is_hidden(&child_path) {
                    continue;
                }
                let Ok(ft) = child.file_type() else {
                    continue;
                };
                if ft.is_dir() {
                    subdirs.push(child_path);
                } else if ft.is_file()
                    && (is_page(&child_path) || has_any_extension(&child_path, &ARCHIVE_EXTENSIONS))
                {
                    has_direct_content = true;
                }
            }

            if subdirs.is_empty() {
                scanned_chapters += 1;
                if !has_direct_content {
                    empty_chapters.push(series_path);
                }
            } else {
                for chapter_dir in subdirs {
                    scanned_chapters += 1;
                    if !dir_has_content_recursive(&chapter_dir) {
                        empty_chapters.push(chapter_dir);
                    }
                }
            }
        }
    }

    Ok(IntegrityTargets {
        images,
        archives,
        empty_chapters,
        scanned_chapters,
    })
}

fn validate_image_bytes(path_hint: &Path, bytes: &[u8]) -> Option<(IntegrityIssueKind, String)> {
    if bytes.is_empty() {
        return Some((
            IntegrityIssueKind::ZeroByteImage,
            "Image file is 0 bytes".to_string(),
        ));
    }

    match decode_image_bytes(path_hint, bytes) {
        Ok((_, format_name)) => {
            if format_name == "JPEG"
                && bytes.len() >= 4
                && !bytes[2..].windows(2).any(|w| w == [0xFF, 0xD9])
            {
                return Some((
                    IntegrityIssueKind::CorruptImage,
                    "Truncated JPEG stream (missing EOI marker)".to_string(),
                ));
            }
            if format_name == "PNG" && !bytes.windows(4).any(|w| w == b"IEND") {
                return Some((
                    IntegrityIssueKind::CorruptImage,
                    "Truncated PNG stream (missing IEND chunk)".to_string(),
                ));
            }
            None
        }
        Err(reason) => Some((IntegrityIssueKind::CorruptImage, reason)),
    }
}

fn verify_archive(
    root: &Path,
    archive_path: &Path,
    deep_check: bool,
    cancel: &AtomicBool,
    buf: &mut Vec<u8>,
) -> (usize, Vec<IntegrityIssue>) {
    let archive_path_str = archive_path.to_string_lossy().to_string();
    let archive_rel = rel_path_string(root, archive_path);

    let file = match File::open(archive_path) {
        Ok(f) => f,
        Err(e) => {
            return (
                0,
                vec![IntegrityIssue {
                    kind: IntegrityIssueKind::CorruptArchive,
                    path: archive_path_str,
                    relative_path: archive_rel,
                    detail: format!("Unable to open archive: {}", e),
                }],
            );
        }
    };

    let mut archive = match ZipArchive::new(BufReader::new(file)) {
        Ok(a) => a,
        Err(e) => {
            return (
                0,
                vec![IntegrityIssue {
                    kind: IntegrityIssueKind::CorruptArchive,
                    path: archive_path_str,
                    relative_path: archive_rel,
                    detail: format!("Invalid ZIP/CBZ header: {}", e),
                }],
            );
        }
    };

    let mut page_entries = 0usize;
    let mut decoded_pages = 0usize;
    let mut issues = Vec::new();

    for idx in 0..archive.len() {
        if cancel.load(Ordering::Relaxed) {
            return (decoded_pages, issues);
        }

        let mut entry = match archive.by_index(idx) {
            Ok(e) => e,
            Err(e) => {
                issues.push(IntegrityIssue {
                    kind: IntegrityIssueKind::CorruptArchive,
                    path: archive_path_str,
                    relative_path: archive_rel,
                    detail: format!("Corrupted archive entry #{}: {}", idx, e),
                });
                return (decoded_pages, issues);
            }
        };

        let entry_rel = match sanitize_archive_path(entry.name()) {
            Ok(Some(segments)) => segments.join("/"),
            Ok(None) => continue,
            Err(reason) => {
                issues.push(IntegrityIssue {
                    kind: IntegrityIssueKind::CorruptArchive,
                    path: archive_path_str,
                    relative_path: archive_rel,
                    detail: reason,
                });
                return (decoded_pages, issues);
            }
        };

        if entry.is_dir() {
            continue;
        }

        let entry_is_page = is_page(Path::new(&entry_rel));
        if entry_is_page {
            page_entries += 1;
            if deep_check {
                decoded_pages += 1;
                if entry.size() > MAX_ARCHIVE_IMAGE_BYTES {
                    issues.push(IntegrityIssue {
                        kind: IntegrityIssueKind::CorruptImage,
                        path: archive_path_str.clone(),
                        relative_path: format!("{} :: {}", archive_rel, entry_rel),
                        detail: format!(
                            "Embedded image '{}' exceeds maximum allowed size ({} bytes)",
                            entry_rel, MAX_ARCHIVE_IMAGE_BYTES
                        ),
                    });
                    continue;
                }

                buf.clear();
                if let Err(e) = (&mut entry)
                    .take(MAX_ARCHIVE_IMAGE_BYTES + 1)
                    .read_to_end(buf)
                {
                    issues.push(IntegrityIssue {
                        kind: IntegrityIssueKind::CorruptArchive,
                        path: archive_path_str,
                        relative_path: archive_rel,
                        detail: format!("Corrupted stream in '{}': {}", entry_rel, e),
                    });
                    return (decoded_pages, issues);
                }

                if buf.len() as u64 > MAX_ARCHIVE_IMAGE_BYTES {
                    issues.push(IntegrityIssue {
                        kind: IntegrityIssueKind::CorruptImage,
                        path: archive_path_str.clone(),
                        relative_path: format!("{} :: {}", archive_rel, entry_rel),
                        detail: format!(
                            "Embedded image '{}' exceeds maximum allowed size ({} bytes)",
                            entry_rel, MAX_ARCHIVE_IMAGE_BYTES
                        ),
                    });
                    continue;
                }

                if let Some((kind, detail)) = validate_image_bytes(Path::new(&entry_rel), buf) {
                    issues.push(IntegrityIssue {
                        kind,
                        path: archive_path_str.clone(),
                        relative_path: format!("{} :: {}", archive_rel, entry_rel),
                        detail,
                    });
                }
            } else if let Err(e) = std::io::copy(&mut entry, &mut std::io::sink()) {
                issues.push(IntegrityIssue {
                    kind: IntegrityIssueKind::CorruptArchive,
                    path: archive_path_str,
                    relative_path: archive_rel,
                    detail: format!("Corrupted stream in '{}': {}", entry_rel, e),
                });
                return (decoded_pages, issues);
            }
        } else if let Err(e) = std::io::copy(&mut entry, &mut std::io::sink()) {
            issues.push(IntegrityIssue {
                kind: IntegrityIssueKind::CorruptArchive,
                path: archive_path_str,
                relative_path: archive_rel,
                detail: format!("Corrupted stream in '{}': {}", entry_rel, e),
            });
            return (decoded_pages, issues);
        }
    }

    if !cancel.load(Ordering::Relaxed) && page_entries == 0 {
        issues.push(IntegrityIssue {
            kind: IntegrityIssueKind::EmptyChapter,
            path: archive_path_str,
            relative_path: archive_rel,
            detail: "Archive contains 0 image pages".to_string(),
        });
    }

    (decoded_pages, issues)
}

fn verify_image(root: &Path, image_path: &Path) -> Option<IntegrityIssue> {
    let meta = match fs::metadata(image_path) {
        Ok(m) => m,
        Err(e) => {
            return Some(IntegrityIssue {
                kind: IntegrityIssueKind::CorruptImage,
                path: image_path.to_string_lossy().to_string(),
                relative_path: rel_path_string(root, image_path),
                detail: format!("Failed to read file metadata: {}", e),
            });
        }
    };

    if meta.len() == 0 {
        return Some(IntegrityIssue {
            kind: IntegrityIssueKind::ZeroByteImage,
            path: image_path.to_string_lossy().to_string(),
            relative_path: rel_path_string(root, image_path),
            detail: "Image file is 0 bytes".to_string(),
        });
    }

    let bytes = match fs::read(image_path) {
        Ok(b) => b,
        Err(e) => {
            return Some(IntegrityIssue {
                kind: IntegrityIssueKind::CorruptImage,
                path: image_path.to_string_lossy().to_string(),
                relative_path: rel_path_string(root, image_path),
                detail: format!("Failed to read image bytes: {}", e),
            });
        }
    };

    validate_image_bytes(image_path, &bytes).map(|(kind, detail)| IntegrityIssue {
        kind,
        path: image_path.to_string_lossy().to_string(),
        relative_path: rel_path_string(root, image_path),
        detail,
    })
}

pub(crate) fn check_directory_with_progress<P>(
    target: &Path,
    deep_check: bool,
    cancel: &AtomicBool,
    on_progress: P,
) -> Result<IntegrityReport, String>
where
    P: Fn(usize, usize, &str) + Sync,
{
    let started = Instant::now();
    if !target.is_dir() {
        return Err(format!("Target directory does not exist: {}", target.display()));
    }

    let IntegrityTargets {
        images,
        archives,
        empty_chapters: empty_dirs,
        scanned_chapters,
    } = collect_targets(target)?;
    let loose_images_count = images.len();
    let scanned_archives = archives.len();
    let total_work = loose_images_count + scanned_archives;

    on_progress(0, total_work, "Starting integrity check...");

    let processed = AtomicUsize::new(0);
    let last_emit_ms = AtomicU64::new(0);

    let emit_step = |path: &Path| {
        let done = processed.fetch_add(1, Ordering::Relaxed) + 1;
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let prev_ms = last_emit_ms.load(Ordering::Relaxed);
        if elapsed_ms.saturating_sub(prev_ms) >= PROGRESS_INTERVAL_MS
            && last_emit_ms
                .compare_exchange(prev_ms, elapsed_ms, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            on_progress(done.min(total_work), total_work, &folder_name(path));
        }
    };

    let archive_results: Vec<(usize, Vec<IntegrityIssue>)> = archives
        .par_iter()
        .map_init(Vec::new, |buf, archive_path| {
            if cancel.load(Ordering::Relaxed) {
                return (0, Vec::new());
            }
            let res = verify_archive(target, archive_path, deep_check, cancel, buf);
            emit_step(archive_path);
            res
        })
        .collect();

    let mut archive_decoded_pages = 0usize;
    let mut archive_issues = Vec::new();
    for (decoded, issues) in archive_results {
        archive_decoded_pages += decoded;
        archive_issues.extend(issues);
    }

    let image_issues: Vec<IntegrityIssue> = images
        .par_iter()
        .filter_map(|image_path| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let issue = verify_image(target, image_path);
            emit_step(image_path);
            issue
        })
        .collect();

    let mut issues = Vec::new();
    issues.extend(archive_issues);
    issues.extend(image_issues);
    for dir in empty_dirs {
        issues.push(IntegrityIssue {
            kind: IntegrityIssueKind::EmptyChapter,
            path: dir.to_string_lossy().to_string(),
            relative_path: rel_path_string(target, &dir),
            detail: "Chapter folder contains no pages or archives".to_string(),
        });
    }

    issues.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| natural_cmp(&a.relative_path, &b.relative_path))
    });

    let mut corrupt_archives = 0usize;
    let mut zero_byte_images = 0usize;
    let mut corrupt_images = 0usize;
    let mut empty_chapters = 0usize;

    for issue in &issues {
        match issue.kind {
            IntegrityIssueKind::CorruptArchive => corrupt_archives += 1,
            IntegrityIssueKind::ZeroByteImage => zero_byte_images += 1,
            IntegrityIssueKind::CorruptImage => corrupt_images += 1,
            IntegrityIssueKind::EmptyChapter => empty_chapters += 1,
        }
    }

    Ok(IntegrityReport {
        target_path: target.to_string_lossy().to_string(),
        scanned_images: loose_images_count + archive_decoded_pages,
        scanned_archives,
        scanned_chapters,
        corrupt_archives,
        zero_byte_images,
        corrupt_images,
        empty_chapters,
        issues,
        duration_ms: started.elapsed().as_millis() as u64,
        cancelled: cancel.load(Ordering::Relaxed),
        deep_check,
    })
}

pub(crate) fn check_directory(
    app: AppHandle,
    target: &Path,
    deep_check: bool,
    cancel: &AtomicBool,
) -> Result<IntegrityReport, String> {
    let report =
        check_directory_with_progress(target, deep_check, cancel, |current, total, message| {
            emit_progress(&app, INTEGRITY_EVENT, current, total, message);
        })?;

    let total = report.scanned_images + report.scanned_archives;
    emit_progress_done(&app, INTEGRITY_EVENT, total, total, "Done");

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_utils::fixture;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn write_valid_png(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let img = image::RgbImage::from_fn(32, 32, |x, y| image::Rgb([x as u8 * 4, y as u8 * 4, 120]));
        image::DynamicImage::ImageRgb8(img)
            .save_with_format(path, image::ImageFormat::Png)
            .unwrap();
    }

    fn write_valid_jpeg(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let img = image::RgbImage::from_fn(32, 32, |x, y| image::Rgb([x as u8 * 4, y as u8 * 4, 200]));
        let mut out = File::create(path).unwrap();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut out, image::ImageFormat::Jpeg)
            .unwrap();
    }

    fn write_valid_cbz(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let file = File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("01.png", SimpleFileOptions::default()).unwrap();
        zip.write_all(b"dummy-page-bytes").unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn clean_library_passes_with_zero_issues() {
        let dir = fixture("integrity-clean");
        write_valid_png(&dir.join("Series A/Chapter 1/01.png"));
        write_valid_jpeg(&dir.join("Series A/Chapter 1/02.jpg"));
        write_valid_cbz(&dir.join("Series B/Chapter 1.cbz"));

        let cancel = AtomicBool::new(false);
        let report = check_directory_with_progress(&dir, false, &cancel, |_, _, _| {}).unwrap();

        assert_eq!(report.scanned_images, 2);
        assert_eq!(report.scanned_archives, 1);
        assert_eq!(report.corrupt_archives, 0);
        assert_eq!(report.zero_byte_images, 0);
        assert_eq!(report.corrupt_images, 0);
        assert_eq!(report.empty_chapters, 0);
        assert!(!report.deep_check);
        assert!(report.issues.is_empty());
    }

    #[test]
    fn detects_corrupt_archives_zero_byte_truncated_images_and_empty_chapters() {
        let dir = fixture("integrity-issues");

        // 1. Corrupt archive (garbage bytes)
        let bad_cbz = dir.join("Series A/Chapter 1.cbz");
        fs::create_dir_all(bad_cbz.parent().unwrap()).unwrap();
        fs::write(&bad_cbz, b"not-a-zip-file").unwrap();

        // 2. Zero-byte image
        let zero_png = dir.join("Series A/Chapter 2/00.png");
        fs::create_dir_all(zero_png.parent().unwrap()).unwrap();
        fs::write(&zero_png, b"").unwrap();

        // 3. Truncated PNG (missing IEND)
        let trunc_png = dir.join("Series A/Chapter 2/01_trunc.png");
        write_valid_png(&trunc_png);
        let mut png_bytes = fs::read(&trunc_png).unwrap();
        png_bytes.truncate(png_bytes.len().saturating_sub(12));
        fs::write(&trunc_png, png_bytes).unwrap();

        // 4. Truncated JPEG (missing EOI 0xFF 0xD9)
        let trunc_jpg = dir.join("Series A/Chapter 2/02_trunc.jpg");
        write_valid_jpeg(&trunc_jpg);
        let mut jpg_bytes = fs::read(&trunc_jpg).unwrap();
        jpg_bytes.truncate(jpg_bytes.len().saturating_sub(4));
        fs::write(&trunc_jpg, jpg_bytes).unwrap();

        // 5. Empty chapter directory
        let empty_dir = dir.join("Series B/Chapter 1");
        fs::create_dir_all(&empty_dir).unwrap();

        let cancel = AtomicBool::new(false);
        let report = check_directory_with_progress(&dir, false, &cancel, |_, _, _| {}).unwrap();

        assert_eq!(report.corrupt_archives, 1);
        assert_eq!(report.zero_byte_images, 1);
        assert_eq!(report.corrupt_images, 2);
        assert_eq!(report.empty_chapters, 1);
        assert_eq!(report.issues.len(), 5);
    }

    #[test]
    fn fast_mode_skips_archive_image_decoding_while_deep_mode_catches_inner_issues() {
        let dir = fixture("integrity-deep-archive");
        let tmp_dir = dir.join("_tmp");
        let valid_png_path = tmp_dir.join("valid.png");
        let valid_jpg_path = tmp_dir.join("valid.jpg");
        write_valid_png(&valid_png_path);
        write_valid_jpeg(&valid_jpg_path);

        let valid_png = fs::read(&valid_png_path).unwrap();
        let mut trunc_jpg = fs::read(&valid_jpg_path).unwrap();
        trunc_jpg.truncate(trunc_jpg.len().saturating_sub(4));
        fs::remove_dir_all(&tmp_dir).unwrap();

        let cbz_path = dir.join("Series A/Chapter 1.cbz");
        fs::create_dir_all(cbz_path.parent().unwrap()).unwrap();
        {
            let file = File::create(&cbz_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            zip.start_file("01_ok.png", SimpleFileOptions::default()).unwrap();
            zip.write_all(&valid_png).unwrap();
            zip.start_file("02_zero.png", SimpleFileOptions::default()).unwrap();
            zip.write_all(b"").unwrap();
            zip.start_file("03_trunc.jpg", SimpleFileOptions::default()).unwrap();
            zip.write_all(&trunc_jpg).unwrap();
            zip.start_file("04_garbage.png", SimpleFileOptions::default()).unwrap();
            zip.write_all(b"<html>404</html>").unwrap();
            zip.start_file("ComicInfo.xml", SimpleFileOptions::default()).unwrap();
            zip.write_all(b"<ComicInfo />").unwrap();
            zip.start_file("__MACOSX/._01_ok.png", SimpleFileOptions::default()).unwrap();
            zip.write_all(b"appledouble").unwrap();
            zip.finish().unwrap();
        }

        let cancel = AtomicBool::new(false);

        let fast_report = check_directory_with_progress(&dir, false, &cancel, |_, _, _| {}).unwrap();
        assert!(!fast_report.deep_check);
        assert_eq!(fast_report.scanned_archives, 1);
        assert_eq!(fast_report.scanned_images, 0);
        assert!(fast_report.issues.is_empty());

        let deep_report = check_directory_with_progress(&dir, true, &cancel, |_, _, _| {}).unwrap();
        assert!(deep_report.deep_check);
        assert_eq!(deep_report.scanned_archives, 1);
        assert_eq!(deep_report.scanned_images, 4);
        assert_eq!(deep_report.zero_byte_images, 1);
        assert_eq!(deep_report.corrupt_images, 2);
        assert_eq!(deep_report.empty_chapters, 0);
        assert_eq!(deep_report.issues.len(), 3);
        assert!(deep_report
            .issues
            .iter()
            .any(|i| i.relative_path == "Series A/Chapter 1.cbz :: 02_zero.png"));
        assert!(deep_report
            .issues
            .iter()
            .any(|i| i.relative_path == "Series A/Chapter 1.cbz :: 03_trunc.jpg"));
        assert!(deep_report
            .issues
            .iter()
            .any(|i| i.relative_path == "Series A/Chapter 1.cbz :: 04_garbage.png"));
    }

    #[test]
    fn archive_with_only_metadata_is_flagged_as_empty_chapter() {
        let dir = fixture("integrity-empty-meta-cbz");
        let cbz_path = dir.join("Series A/Chapter 1.cbz");
        fs::create_dir_all(cbz_path.parent().unwrap()).unwrap();
        {
            let file = File::create(&cbz_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            zip.start_file("ComicInfo.xml", SimpleFileOptions::default()).unwrap();
            zip.write_all(b"<ComicInfo />").unwrap();
            zip.start_file("__MACOSX/._01.png", SimpleFileOptions::default()).unwrap();
            zip.write_all(b"appledouble").unwrap();
            zip.finish().unwrap();
        }

        let cancel = AtomicBool::new(false);
        let fast_report = check_directory_with_progress(&dir, false, &cancel, |_, _, _| {}).unwrap();
        assert_eq!(fast_report.empty_chapters, 1);

        let deep_report = check_directory_with_progress(&dir, true, &cancel, |_, _, _| {}).unwrap();
        assert_eq!(deep_report.empty_chapters, 1);
    }
}
