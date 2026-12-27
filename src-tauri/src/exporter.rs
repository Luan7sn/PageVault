use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use rayon::prelude::*;
use tauri::AppHandle;

use crate::archive::{
    cbz_has_comic_info, embed_comic_info_in_cbz, enrich_comic_info_for_chapter,
    read_series_comic_info, write_archive_with_metadata,
};
use crate::commands::{emit_progress, emit_progress_done};
use crate::fs_utils::{
    create_folder, directory_entries, folder_name, format_duration, has_extension, is_page,
    natural_cmp, COMIC_INFO_FILE,
};
use crate::policy::{DONE_FILE, POLICY_FILE};
use crate::settings::{self, MetadataTarget};

const EXPORT_EVENT: &str = "export-progress";
const PROGRESS_INTERVAL_MS: u64 = 100;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportCbzCount {
    pub series_count: usize,
    pub chapter_count: usize,
    pub existing_cbz_count: usize,
    pub already_exported_count: usize,
    pub path_overlap: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExportSummary {
    pub(crate) packed: usize,
    pub(crate) copied_cbz: usize,
    pub(crate) skipped: usize,
    pub(crate) failed: usize,
    pub(crate) cancelled: bool,
    pub(crate) series_count: usize,
    pub(crate) total_chapters: usize,
    pub(crate) elapsed_ms: u128,
}

enum ChapterTaskKind {
    PackFolder {
        source_folder: PathBuf,
    },
    PackLoosePages {
        chapter_name: String,
        pages: Vec<PathBuf>,
    },
    CopyCbz {
        source_cbz: PathBuf,
    },
}

struct ChapterTask {
    dest_cbz: PathBuf,
    series_xml: Option<String>,
    kind: ChapterTaskKind,
}

struct SeriesExtras {
    dest_series_dir: PathBuf,
    covers: Vec<PathBuf>,
    xml_path: Option<PathBuf>,
    has_tasks: bool,
}

fn normalize_for_overlap(path: &Path) -> PathBuf {
    let mut existing_prefix: Option<PathBuf> = None;
    let mut tail: Vec<Component<'_>> = Vec::new();

    for ancestor in path.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        if let Ok(canon) = fs::canonicalize(ancestor) {
            existing_prefix = Some(canon);
            if let Ok(rel) = path.strip_prefix(ancestor) {
                tail = rel.components().collect();
            }
            break;
        }
    }

    let (mut normalized, components): (PathBuf, Vec<Component<'_>>) = match existing_prefix {
        Some(prefix) => (prefix, tail),
        None => (PathBuf::from("."), path.components().collect()),
    };

    for comp in components {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Normal(part) => normalized.push(part),
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(Component::RootDir.as_os_str()),
        }
    }

    normalized
}

fn path_components_for_compare(path: &Path) -> Vec<String> {
    let norm = normalize_for_overlap(path);
    norm.components()
        .filter_map(|c| {
            let s = c.as_os_str().to_string_lossy();
            if s.is_empty() {
                return None;
            }
            #[cfg(target_os = "windows")]
            {
                let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
                Some(stripped.to_ascii_lowercase())
            }
            #[cfg(not(target_os = "windows"))]
            {
                Some(s.into_owned())
            }
        })
        .collect()
}

pub(crate) fn paths_overlap(a: &Path, b: &Path) -> bool {
    let comps_a = path_components_for_compare(a);
    let comps_b = path_components_for_compare(b);

    if comps_a.is_empty() || comps_b.is_empty() {
        return false;
    }

    comps_a.starts_with(&comps_b) || comps_b.starts_with(&comps_a)
}

fn is_cover_file(path: &Path) -> bool {
    path.file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|stem| stem.eq_ignore_ascii_case("cover"))
}

fn collect_series_tasks(
    dir: &Path,
    series_dir: &Path,
    dest_dir: &Path,
    series_xml: &Option<String>,
    tasks: &mut Vec<ChapterTask>,
) -> Result<(), String> {
    let Ok(read) = fs::read_dir(dir) else {
        return Err(format!("Failed to read '{}'", dir.display()));
    };

    let mut subdirs = Vec::new();
    let mut cbz_files = Vec::new();
    let mut has_pages = false;

    for entry in read.filter_map(Result::ok) {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if ft.is_dir() {
            subdirs.push(path);
        } else if ft.is_file() {
            if has_extension(&path, "cbz") {
                cbz_files.push(path);
            } else if is_page(&path) {
                has_pages = true;
            }
        }
    }

    subdirs.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));
    cbz_files.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));

    for cbz in &cbz_files {
        tasks.push(ChapterTask {
            dest_cbz: dest_dir.join(folder_name(cbz)),
            series_xml: series_xml.clone(),
            kind: ChapterTaskKind::CopyCbz {
                source_cbz: cbz.clone(),
            },
        });
    }

    if subdirs.is_empty() {
        if dir != series_dir && cbz_files.is_empty() && has_pages {
            let parent_dest = dest_dir.parent().unwrap_or(dest_dir);
            tasks.push(ChapterTask {
                dest_cbz: parent_dest.join(format!("{}.cbz", folder_name(dir))),
                series_xml: series_xml.clone(),
                kind: ChapterTaskKind::PackFolder {
                    source_folder: dir.to_path_buf(),
                },
            });
        }
        return Ok(());
    }

    for sub in subdirs {
        let sub_dest = dest_dir.join(folder_name(&sub));
        collect_series_tasks(&sub, series_dir, &sub_dest, series_xml, tasks)?;
    }

    Ok(())
}

fn collect_export_plan(
    source_dir: &Path,
    destination_dir: &Path,
) -> Result<(Vec<SeriesExtras>, Vec<ChapterTask>), String> {
    let series_dirs = directory_entries(source_dir)?;
    let mut extras_list = Vec::with_capacity(series_dirs.len());
    let mut tasks = Vec::new();

    for series_dir in series_dirs {
        let series_name = folder_name(&series_dir);
        let dest_series_dir = destination_dir.join(&series_name);
        let series_xml_pair = read_series_comic_info(&series_dir);
        let series_xml_content = series_xml_pair.as_ref().map(|(_, xml)| xml.clone());
        let xml_path = series_xml_pair.map(|(p, _)| p);

        let mut covers = Vec::new();
        let mut loose_pages = Vec::new();

        if let Ok(entries) = fs::read_dir(&series_dir) {
            for entry in entries.filter_map(Result::ok) {
                if !entry.file_type().map(|k| k.is_file()).unwrap_or(false) {
                    continue;
                }
                let path = entry.path();
                if is_cover_file(&path) && is_page(&path) {
                    covers.push(path);
                } else if is_page(&path) {
                    loose_pages.push(path);
                }
            }
        }

        covers.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));
        loose_pages.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));

        let start_len = tasks.len();
        collect_series_tasks(
            &series_dir,
            &series_dir,
            &dest_series_dir,
            &series_xml_content,
            &mut tasks,
        )?;

        if tasks.len() == start_len && !loose_pages.is_empty() {
            tasks.push(ChapterTask {
                dest_cbz: dest_series_dir.join("Chapter 1.cbz"),
                series_xml: series_xml_content,
                kind: ChapterTaskKind::PackLoosePages {
                    chapter_name: "Chapter 1".to_string(),
                    pages: loose_pages,
                },
            });
        }

        let has_tasks = tasks.len() > start_len;
        extras_list.push(SeriesExtras {
            dest_series_dir,
            covers,
            xml_path,
            has_tasks,
        });
    }

    Ok((extras_list, tasks))
}

pub(crate) fn count_exportable_cbz(
    source_dir: &Path,
    destination_dir: &Path,
) -> Result<ExportCbzCount, String> {
    if paths_overlap(source_dir, destination_dir) {
        return Ok(ExportCbzCount {
            path_overlap: true,
            ..Default::default()
        });
    }

    if !source_dir.is_dir() {
        return Ok(ExportCbzCount::default());
    }

    let (extras_list, tasks) = collect_export_plan(source_dir, destination_dir)?;
    let series_count = extras_list.iter().filter(|e| e.has_tasks).count();
    let chapter_count = tasks.len();
    let existing_cbz_count = tasks
        .iter()
        .filter(|t| matches!(t.kind, ChapterTaskKind::CopyCbz { .. }))
        .count();
    let already_exported_count = tasks.iter().filter(|t| t.dest_cbz.is_file()).count();

    Ok(ExportCbzCount {
        series_count,
        chapter_count,
        existing_cbz_count,
        already_exported_count,
        path_overlap: false,
    })
}

fn replace_file_from_staging(staging: &Path, dest: &Path) -> Result<(), String> {
    if dest.exists() {
        fs::remove_file(dest).map_err(|e| {
            let _ = fs::remove_file(staging);
            format!("Failed to replace '{}': {}", dest.display(), e)
        })?;
    }

    fs::rename(staging, dest).map_err(|e| {
        let _ = fs::remove_file(staging);
        format!(
            "Failed to rename '{}' to '{}': {}",
            staging.display(),
            dest.display(),
            e
        )
    })
}

fn write_loose_pages_archive(
    pages: &[PathBuf],
    chapter_name: &str,
    staging: &Path,
    series_xml: Option<&str>,
) -> Result<(), String> {
    let file = fs::File::create(staging)
        .map_err(|e| format!("Failed to create '{}': {}", staging.display(), e))?;
    let mut writer = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored);

    for page_path in pages {
        writer
            .start_file(folder_name(page_path), options)
            .map_err(|e| {
                format!(
                    "Failed to add '{}' to the archive: {}",
                    page_path.display(),
                    e
                )
            })?;
        let mut page = fs::File::open(page_path)
            .map_err(|e| format!("Failed to open '{}': {}", page_path.display(), e))?;
        std::io::copy(&mut page, &mut writer).map_err(|e| {
            format!(
                "Failed to write '{}' into the archive: {}",
                page_path.display(),
                e
            )
        })?;
    }

    if let Some(xml) = series_xml {
        let enriched = enrich_comic_info_for_chapter(xml, chapter_name, pages.len());
        writer.start_file(COMIC_INFO_FILE, options).map_err(|e| {
            format!("Failed to add {}: {}", COMIC_INFO_FILE, e)
        })?;
        writer
            .write_all(enriched.as_bytes())
            .map_err(|e| format!("Failed to write {}: {}", COMIC_INFO_FILE, e))?;
    }

    writer
        .finish()
        .map_err(|e| format!("Failed to close '{}': {}", staging.display(), e))?;
    Ok(())
}

fn execute_chapter_task(
    task: &ChapterTask,
    metadata_target: MetadataTarget,
    overwrite_existing: bool,
) -> Result<TaskOutcome, String> {
    if task.dest_cbz.exists() && !overwrite_existing {
        return Ok(TaskOutcome::Skipped);
    }

    let parent = task
        .dest_cbz
        .parent()
        .ok_or_else(|| format!("'{}' has no parent folder", task.dest_cbz.display()))?;
    create_folder(parent)?;

    let stem = task
        .dest_cbz
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("chapter");
    let staging = parent.join(format!(".{}.cbz.tmp", stem));

    let embed_xml = if matches!(metadata_target, MetadataTarget::Komga | MetadataTarget::Hybrid) {
        task.series_xml.as_deref()
    } else {
        None
    };

    match &task.kind {
        ChapterTaskKind::PackFolder { source_folder } => {
            if let Err(err) = write_archive_with_metadata(source_folder, &staging, embed_xml) {
                let _ = fs::remove_file(&staging);
                return Err(err);
            }
            replace_file_from_staging(&staging, &task.dest_cbz)?;
            Ok(TaskOutcome::Packed)
        }
        ChapterTaskKind::PackLoosePages {
            chapter_name,
            pages,
        } => {
            if let Err(err) = write_loose_pages_archive(pages, chapter_name, &staging, embed_xml) {
                let _ = fs::remove_file(&staging);
                return Err(err);
            }
            replace_file_from_staging(&staging, &task.dest_cbz)?;
            Ok(TaskOutcome::Packed)
        }
        ChapterTaskKind::CopyCbz { source_cbz } => {
            if let Err(err) = fs::copy(source_cbz, &staging) {
                let _ = fs::remove_file(&staging);
                return Err(format!(
                    "Failed to copy '{}' to '{}': {}",
                    source_cbz.display(),
                    staging.display(),
                    err
                ));
            }
            if let Some(xml) = embed_xml {
                if !cbz_has_comic_info(&staging) {
                    if let Err(err) = embed_comic_info_in_cbz(&staging, xml) {
                        let _ = fs::remove_file(&staging);
                        return Err(err);
                    }
                }
            }
            replace_file_from_staging(&staging, &task.dest_cbz)?;
            Ok(TaskOutcome::CopiedCbz)
        }
    }
}

enum TaskOutcome {
    Packed,
    CopiedCbz,
    Skipped,
}

fn copy_series_extras(
    extras: &SeriesExtras,
    metadata_target: MetadataTarget,
    overwrite_existing: bool,
) {
    if !extras.has_tasks || !extras.dest_series_dir.is_dir() {
        return;
    }

    for cover in &extras.covers {
        let dest = extras.dest_series_dir.join(folder_name(cover));
        if overwrite_existing || !dest.exists() {
            if let Err(err) = fs::copy(cover, &dest) {
                log::error!("Failed to copy cover '{}': {}", cover.display(), err);
            }
        }
    }

    if matches!(metadata_target, MetadataTarget::Mihon | MetadataTarget::Hybrid) {
        if let Some(xml_path) = &extras.xml_path {
            let dest = extras.dest_series_dir.join(COMIC_INFO_FILE);
            if overwrite_existing || !dest.exists() {
                if let Err(err) = fs::copy(xml_path, &dest) {
                    log::error!(
                        "Failed to copy metadata '{}': {}",
                        xml_path.display(),
                        err
                    );
                }
            }
        }
    }
}

fn remove_file_if_present(path: &Path) {
    if let Err(err) = fs::remove_file(path) {
        if err.kind() != std::io::ErrorKind::NotFound {
            log::error!("Failed to remove '{}': {}", path.display(), err);
        }
    }
}

pub(crate) fn export_cbz_dirs<F>(
    source_dir: &Path,
    destination_dir: &Path,
    metadata_target: MetadataTarget,
    overwrite_existing: bool,
    cancel: &AtomicBool,
    on_progress: F,
) -> Result<ExportSummary, String>
where
    F: Fn(usize, usize, &str) + Sync,
{
    let started = Instant::now();

    if !source_dir.is_dir() {
        return Err(format!(
            "The library folder does not exist: {}",
            source_dir.display()
        ));
    }

    if paths_overlap(source_dir, destination_dir) {
        return Err(
            "Destination folder cannot be the same as or overlap with the Library folder."
                .to_string(),
        );
    }

    let (extras_list, tasks) = collect_export_plan(source_dir, destination_dir)?;
    let series_count = extras_list.iter().filter(|e| e.has_tasks).count();
    let total_tasks = tasks.len();

    if total_tasks == 0 {
        return Err("No exportable chapters found in the library folder.".to_string());
    }

    create_folder(destination_dir)?;
    on_progress(0, total_tasks, &format!("Exporting {} chapter(s)...", total_tasks));

    let packed = AtomicUsize::new(0);
    let copied_cbz = AtomicUsize::new(0);
    let skipped = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let processed = AtomicUsize::new(0);
    let last_emit_ms = AtomicU64::new(0);

    tasks.par_iter().for_each(|task| {
        if cancel.load(Ordering::Relaxed) {
            return;
        }

        match execute_chapter_task(task, metadata_target, overwrite_existing) {
            Ok(TaskOutcome::Packed) => {
                packed.fetch_add(1, Ordering::Relaxed);
            }
            Ok(TaskOutcome::CopiedCbz) => {
                copied_cbz.fetch_add(1, Ordering::Relaxed);
            }
            Ok(TaskOutcome::Skipped) => {
                skipped.fetch_add(1, Ordering::Relaxed);
            }
            Err(err) => {
                failed.fetch_add(1, Ordering::Relaxed);
                log::error!("{}", err);
            }
        }

        let done = processed.fetch_add(1, Ordering::Relaxed) + 1;
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let prev = last_emit_ms.load(Ordering::Relaxed);
        if done == total_tasks
            || (elapsed_ms.saturating_sub(prev) >= PROGRESS_INTERVAL_MS
                && last_emit_ms
                    .compare_exchange(prev, elapsed_ms, Ordering::Relaxed, Ordering::Relaxed)
                    .is_ok())
        {
            on_progress(
                done,
                total_tasks,
                &format!("Exported {}/{} chapter(s)...", done, total_tasks),
            );
        }
    });

    for extras in &extras_list {
        copy_series_extras(extras, metadata_target, overwrite_existing);
    }

    let packed_count = packed.load(Ordering::Relaxed);
    let copied_count = copied_cbz.load(Ordering::Relaxed);
    let skipped_count = skipped.load(Ordering::Relaxed);
    let failed_count = failed.load(Ordering::Relaxed);

    if packed_count > 0 || copied_count > 0 {
        remove_file_if_present(&destination_dir.join(POLICY_FILE));
        remove_file_if_present(&destination_dir.join(DONE_FILE));
    }

    Ok(ExportSummary {
        packed: packed_count,
        copied_cbz: copied_count,
        skipped: skipped_count,
        failed: failed_count,
        cancelled: cancel.load(Ordering::Relaxed),
        series_count,
        total_chapters: total_tasks,
        elapsed_ms: started.elapsed().as_millis(),
    })
}

fn format_export_summary(summary: &ExportSummary, destination_dir: &Path) -> String {
    let duration = format_duration(std::time::Duration::from_millis(summary.elapsed_ms as u64));

    if summary.cancelled {
        return format!(
            "Export cancelled after {}: {} chapter(s) packed, {} .cbz copied.",
            duration, summary.packed, summary.copied_cbz
        );
    }

    if summary.packed == 0 && summary.copied_cbz == 0 && summary.skipped > 0 && summary.failed == 0 {
        return format!(
            "Nothing to export: all {} chapter(s) already exist as .cbz in '{}'.",
            summary.skipped,
            destination_dir.display()
        );
    }

    let mut parts = Vec::new();
    if summary.packed > 0 {
        parts.push(format!("{} chapter(s) packed into .cbz", summary.packed));
    }
    if summary.copied_cbz > 0 {
        parts.push(format!("{} existing .cbz copied", summary.copied_cbz));
    }
    if summary.skipped > 0 {
        parts.push(format!("{} skipped (already exist)", summary.skipped));
    }

    let mut text = format!(
        "Done! Exported {} series without optimization ({}) to '{}' in {}.",
        summary.series_count,
        parts.join(", "),
        destination_dir.display(),
        duration
    );

    if summary.failed > 0 {
        text.push_str(&format!(
            "\n\n{} chapter(s) could not be exported, check the log for details.",
            summary.failed
        ));
    }

    text
}

pub(crate) fn export_cbz(
    app: AppHandle,
    destination_path: Option<String>,
    overwrite_existing: bool,
    source_path: Option<String>,
    cancel: Arc<AtomicBool>,
) -> Result<String, String> {
    let settings = settings::load(&app);
    let source_dir = match source_path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p.trim()),
        _ => PathBuf::from(&settings.library_path),
    };
    let destination_dir = match destination_path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p.trim()),
        _ => PathBuf::from(&settings.optimized_path),
    };

    let summary = export_cbz_dirs(
        &source_dir,
        &destination_dir,
        settings.metadata_target,
        overwrite_existing,
        &cancel,
        |current, total, message| {
            emit_progress(&app, EXPORT_EVENT, current, total, message);
        },
    )?;

    let text = format_export_summary(&summary, &destination_dir);
    let done_count = summary.packed + summary.copied_cbz + summary.skipped;
    emit_progress_done(&app, EXPORT_EVENT, done_count, summary.total_chapters, &text);
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::read_comic_info_from_cbz;
    use crate::fs_utils::fixture;
    use std::io::Read;

    #[test]
    fn packs_chapters_without_modifying_library_and_preserves_original_bytes() {
        let root = fixture("export-preserve-bytes");
        let library = root.join("Library");
        let dest = root.join("Exported");

        let series = library.join("Series A");
        fs::create_dir_all(series.join("Chapter 1")).unwrap();
        fs::create_dir_all(series.join("Chapter 2")).unwrap();

        let page1_bytes = b"raw-bmp-bytes-12345";
        let page2_bytes = b"raw-jpg-bytes-67890";
        let page10_bytes = b"raw-png-bytes-abcde";
        let cover_bytes = b"raw-cover-jpg";
        let xml_bytes = b"<ComicInfo><Series>Series A</Series></ComicInfo>";

        fs::write(series.join("cover.jpg"), cover_bytes).unwrap();
        fs::write(series.join("ComicInfo.xml"), xml_bytes).unwrap();
        fs::write(series.join("Chapter 1").join("10.png"), page10_bytes).unwrap();
        fs::write(series.join("Chapter 1").join("2.jpg"), page2_bytes).unwrap();
        fs::write(series.join("Chapter 1").join("1.bmp"), page1_bytes).unwrap();
        fs::write(series.join("Chapter 2").join("01.jpg"), b"ch2-page1").unwrap();

        let cancel = AtomicBool::new(false);
        let summary = export_cbz_dirs(
            &library,
            &dest,
            MetadataTarget::Mihon,
            false,
            &cancel,
            |_, _, _| {},
        )
        .unwrap();

        assert_eq!(summary.packed, 2);
        assert_eq!(summary.copied_cbz, 0);
        assert_eq!(summary.failed, 0);
        assert_eq!(summary.series_count, 1);

        // Library remains untouched.
        assert!(series.join("Chapter 1").is_dir());
        assert!(series.join("Chapter 1").join("1.bmp").is_file());
        assert!(!series.join("Chapter 1.cbz").exists());

        // Destination has cover, ComicInfo.xml, and Stored .cbz archives.
        let dest_series = dest.join("Series A");
        assert!(dest_series.join("cover.jpg").is_file());
        assert!(dest_series.join("ComicInfo.xml").is_file());

        let cbz_file = fs::File::open(dest_series.join("Chapter 1.cbz")).unwrap();
        let mut zip = zip::ZipArchive::new(cbz_file).unwrap();
        let names: Vec<String> = (0..zip.len())
            .map(|i| zip.by_index(i).unwrap().name().to_string())
            .collect();
        assert_eq!(names, vec!["1.bmp", "2.jpg", "10.png"]);

        let mut entry = zip.by_name("1.bmp").unwrap();
        assert_eq!(entry.compression(), zip::CompressionMethod::Stored);
        let mut out = Vec::new();
        entry.read_to_end(&mut out).unwrap();
        assert_eq!(out, page1_bytes);
    }

    #[test]
    fn respects_komga_and_hybrid_metadata_targets() {
        let root = fixture("export-metadata-targets");
        let library = root.join("Library");
        let dest_komga = root.join("DestKomga");
        let dest_hybrid = root.join("DestHybrid");

        let series = library.join("Series M");
        fs::create_dir_all(series.join("Chapter 05")).unwrap();
        fs::write(
            series.join("ComicInfo.xml"),
            "<ComicInfo>\n  <Series>Series M</Series>\n</ComicInfo>",
        )
        .unwrap();
        fs::write(series.join("Chapter 05").join("01.jpg"), b"page").unwrap();

        let cancel = AtomicBool::new(false);

        export_cbz_dirs(
            &library,
            &dest_komga,
            MetadataTarget::Komga,
            false,
            &cancel,
            |_, _, _| {},
        )
        .unwrap();

        let komga_series = dest_komga.join("Series M");
        assert!(!komga_series.join("ComicInfo.xml").exists());
        let embedded = read_comic_info_from_cbz(&komga_series.join("Chapter 05.cbz")).unwrap();
        assert!(embedded.contains("<Series>Series M</Series>"));
        assert!(embedded.contains("<Number>5</Number>"));
        assert!(embedded.contains("<PageCount>1</PageCount>"));

        export_cbz_dirs(
            &library,
            &dest_hybrid,
            MetadataTarget::Hybrid,
            false,
            &cancel,
            |_, _, _| {},
        )
        .unwrap();

        let hybrid_series = dest_hybrid.join("Series M");
        assert!(hybrid_series.join("ComicInfo.xml").is_file());
        let hybrid_embedded =
            read_comic_info_from_cbz(&hybrid_series.join("Chapter 05.cbz")).unwrap();
        assert!(hybrid_embedded.contains("<Number>5</Number>"));
    }

    #[test]
    fn copies_existing_cbz_chapters_and_embeds_metadata_for_komga_without_touching_source() {
        let root = fixture("export-copy-cbz");
        let library = root.join("Library");
        let dest = root.join("Exported");

        let series = library.join("Series C");
        fs::create_dir_all(&series).unwrap();
        fs::write(
            series.join("ComicInfo.xml"),
            "<ComicInfo>\n  <Series>Series C</Series>\n</ComicInfo>",
        )
        .unwrap();

        let tmp_chapter = root.join("temp_ch");
        fs::create_dir_all(&tmp_chapter).unwrap();
        fs::write(tmp_chapter.join("01.png"), b"png-bytes").unwrap();
        let src_cbz = series.join("Chapter 1.cbz");
        write_archive_with_metadata(&tmp_chapter, &src_cbz, None).unwrap();

        let counts = count_exportable_cbz(&library, &dest).unwrap();
        assert_eq!(counts.series_count, 1);
        assert_eq!(counts.chapter_count, 1);
        assert_eq!(counts.existing_cbz_count, 1);

        let cancel = AtomicBool::new(false);
        let summary = export_cbz_dirs(
            &library,
            &dest,
            MetadataTarget::Komga,
            false,
            &cancel,
            |_, _, _| {},
        )
        .unwrap();

        assert_eq!(summary.copied_cbz, 1);
        assert_eq!(summary.packed, 0);

        // Source .cbz remains without ComicInfo.xml.
        assert!(!cbz_has_comic_info(&src_cbz));

        // Destination .cbz has enriched ComicInfo.xml embedded.
        let dest_cbz = dest.join("Series C").join("Chapter 1.cbz");
        let xml = read_comic_info_from_cbz(&dest_cbz).unwrap();
        assert!(xml.contains("<Series>Series C</Series>"));
        assert!(xml.contains("<Number>1</Number>"));
    }

    #[test]
    fn skips_or_overwrites_existing_cbz_based_on_flag() {
        let root = fixture("export-overwrite");
        let library = root.join("Library");
        let dest = root.join("Exported");

        let ch = library.join("Series O").join("Chapter 1");
        fs::create_dir_all(&ch).unwrap();
        fs::write(ch.join("01.jpg"), b"v1").unwrap();

        let cancel = AtomicBool::new(false);
        let first = export_cbz_dirs(
            &library,
            &dest,
            MetadataTarget::Mihon,
            false,
            &cancel,
            |_, _, _| {},
        )
        .unwrap();
        assert_eq!(first.packed, 1);

        let counts = count_exportable_cbz(&library, &dest).unwrap();
        assert_eq!(counts.already_exported_count, 1);

        fs::write(ch.join("01.jpg"), b"v2-updated").unwrap();

        let skipped = export_cbz_dirs(
            &library,
            &dest,
            MetadataTarget::Mihon,
            false,
            &cancel,
            |_, _, _| {},
        )
        .unwrap();
        assert_eq!(skipped.packed, 0);
        assert_eq!(skipped.skipped, 1);

        let overwritten = export_cbz_dirs(
            &library,
            &dest,
            MetadataTarget::Mihon,
            true,
            &cancel,
            |_, _, _| {},
        )
        .unwrap();
        assert_eq!(overwritten.packed, 1);
        assert_eq!(overwritten.skipped, 0);

        let file = fs::File::open(dest.join("Series O").join("Chapter 1.cbz")).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let mut content = Vec::new();
        zip.by_name("01.jpg")
            .unwrap()
            .read_to_end(&mut content)
            .unwrap();
        assert_eq!(content, b"v2-updated");
    }

    #[test]
    fn packs_loose_pages_series_into_chapter_1_without_swallowing_cover() {
        let root = fixture("export-loose-pages");
        let library = root.join("Library");
        let dest = root.join("Exported");

        let series = library.join("OneShot");
        fs::create_dir_all(&series).unwrap();
        fs::write(series.join("cover.png"), b"cover").unwrap();
        fs::write(series.join("01.png"), b"p1").unwrap();
        fs::write(series.join("02.png"), b"p2").unwrap();

        let cancel = AtomicBool::new(false);
        let summary = export_cbz_dirs(
            &library,
            &dest,
            MetadataTarget::Mihon,
            false,
            &cancel,
            |_, _, _| {},
        )
        .unwrap();

        assert_eq!(summary.packed, 1);
        let dest_series = dest.join("OneShot");
        assert!(dest_series.join("cover.png").is_file());

        let file = fs::File::open(dest_series.join("Chapter 1.cbz")).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let names: Vec<String> = (0..zip.len())
            .map(|i| zip.by_index(i).unwrap().name().to_string())
            .collect();
        assert_eq!(names, vec!["01.png", "02.png"]);
    }

    #[test]
    fn rejects_overlapping_source_and_destination_paths() {
        let root = fixture("export-overlap");
        let library = root.join("Library");
        let sibling = root.join("Library2");
        fs::create_dir_all(library.join("Series A").join("Chapter 1")).unwrap();
        fs::write(library.join("Series A").join("Chapter 1").join("01.jpg"), b"p").unwrap();
        fs::create_dir_all(&sibling).unwrap();

        assert!(paths_overlap(&library, &library));
        assert!(paths_overlap(&library, &library.join("Sub").join("NonExistent")));
        assert!(paths_overlap(&library, &root));
        assert!(!paths_overlap(&library, &sibling));

        let overlap_count = count_exportable_cbz(&library, &library).unwrap();
        assert!(overlap_count.path_overlap);

        let cancel = AtomicBool::new(false);
        assert!(export_cbz_dirs(
            &library,
            &library.join("Sub"),
            MetadataTarget::Mihon,
            false,
            &cancel,
            |_, _, _| {},
        )
        .is_err());
    }

    #[test]
    fn respects_cooperative_cancellation_without_leaving_temp_files() {
        let root = fixture("export-cancel");
        let library = root.join("Library");
        let dest = root.join("Exported");

        let ch = library.join("Series X").join("Chapter 1");
        fs::create_dir_all(&ch).unwrap();
        fs::write(ch.join("01.jpg"), b"p").unwrap();

        let cancel = AtomicBool::new(true);
        let summary = export_cbz_dirs(
            &library,
            &dest,
            MetadataTarget::Mihon,
            false,
            &cancel,
            |_, _, _| {},
        )
        .unwrap();

        assert!(summary.cancelled);
        assert_eq!(summary.packed, 0);
        assert!(!dest.join("Series X").join(".Chapter 1.cbz.tmp").exists());
    }

    #[test]
    fn invalidates_optimize_policy_and_done_markers_when_exporting_into_optimized_dir() {
        let root = fixture("export-policy-invalidation");
        let library = root.join("Library");
        let optimized = root.join("Optimized");

        let ch = library.join("Series P").join("Chapter 1");
        fs::create_dir_all(&ch).unwrap();
        fs::write(ch.join("01.jpg"), b"p").unwrap();

        fs::create_dir_all(&optimized).unwrap();
        fs::write(optimized.join(POLICY_FILE), "v3-webp-w1600-q75-m6").unwrap();
        fs::write(optimized.join(DONE_FILE), "v3-webp-w1600-q75-m6\nSeries P\n").unwrap();

        let cancel = AtomicBool::new(false);
        let summary = export_cbz_dirs(
            &library,
            &optimized,
            MetadataTarget::Mihon,
            false,
            &cancel,
            |_, _, _| {},
        )
        .unwrap();

        assert_eq!(summary.packed, 1);
        assert!(!optimized.join(POLICY_FILE).exists());
        assert!(!optimized.join(DONE_FILE).exists());
    }
}
