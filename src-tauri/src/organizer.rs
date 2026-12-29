use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use tauri::AppHandle;

use crate::commands::{emit_progress, emit_progress_done};
use crate::fs_utils::{directory_entries, folder_name, is_page, natural_cmp};
use crate::settings;

const ORGANIZE_EVENT: &str = "organize-progress";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChapterNamingMode {
    #[default]
    Smart,
    Replace,
    Keep,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrganizeOptions {
    #[serde(default)]
    pub default_mode: ChapterNamingMode,
    #[serde(default)]
    pub series_modes: HashMap<String, ChapterNamingMode>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OrganizeSeriesKind {
    Single,
    Multi,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrganizeChapterPreview {
    pub source_name: String,
    pub smart_name: String,
    pub replace_name: String,
    pub page_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OrganizePreviewStatus {
    Ready,
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrganizePreviewItem {
    pub source_name: String,
    pub source_path: String,
    pub destination_name: String,
    pub destination_path: String,
    pub kind: OrganizeSeriesKind,
    pub chapter_count: usize,
    pub chapters: Vec<OrganizeChapterPreview>,
    pub empty_subfolders_ignored: usize,
    pub page_count: usize,
    pub will_create_cover: bool,
    pub cover_source_name: Option<String>,
    pub renamed_on_conflict: bool,
    pub status: OrganizePreviewStatus,
    pub issue: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrganizePreview {
    pub inbox_path: String,
    pub library_path: String,
    pub ready_count: usize,
    pub skipped_count: usize,
    pub items: Vec<OrganizePreviewItem>,
}

#[derive(Clone, Debug)]
struct ChapterFolder {
    name: String,
    images: Vec<PathBuf>,
}

enum InboxFolderInspection {
    Single {
        images: Vec<PathBuf>,
        cover_exists: bool,
        empty_subfolders_ignored: usize,
    },
    Multi {
        chapters: Vec<ChapterFolder>,
        cover_exists: bool,
        empty_subfolders_ignored: usize,
        occupied_other_names: HashSet<String>,
    },
}

pub(crate) fn organize(app: AppHandle, options: OrganizeOptions) -> Result<String, String> {
    let settings = settings::load(&app);
    let organizer_path = PathBuf::from(&settings.organizer_path);
    let library_path = PathBuf::from(&settings.library_path);

    if !organizer_path.exists() {
        return Err(format!(
            "The inbox folder does not exist: {}",
            organizer_path.display()
        ));
    }

    fs::create_dir_all(&library_path)
        .map_err(|e| format!("Failed to create '{}': {}", library_path.display(), e))?;

    let entries = directory_entries(&organizer_path)?;
    let total = entries.len();

    if total == 0 {
        return Err("No folders found in the inbox folder.".to_string());
    }

    let mut organized = 0usize;
    let mut failures: Vec<String> = Vec::new();

    for (index, folder_path) in entries.iter().enumerate() {
        let name = folder_name(folder_path);
        let mode = options
            .series_modes
            .get(&name)
            .copied()
            .unwrap_or(options.default_mode);

        emit_progress(
            &app,
            ORGANIZE_EVENT,
            index + 1,
            total,
            &format!("Organizing: {} ({}/{})", name, index + 1, total),
        );

        if let Err(error) = organize_series_folder(folder_path, mode) {
            failures.push(format!("{} ({})", name, error));
            continue;
        }

        let destination = unique_destination(&library_path, &name);

        if let Err(error) = move_folder(folder_path, &destination) {
            failures.push(format!(
                "{} (failed to move it to '{}': {})",
                name,
                destination.display(),
                error
            ));
            continue;
        }

        organized += 1;
    }

    let summary = summarize_organize(organized, &failures);
    emit_progress_done(&app, ORGANIZE_EVENT, total, total, &summary);

    Ok(summary)
}

/// Recursively copies `source` into `destination`, creating directories as needed.
fn copy_dir_all(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::create_dir_all(destination)?;

    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());

        if entry.file_type()?.is_dir() {
            copy_dir_all(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }

    Ok(())
}

fn is_cross_device_error(error: &std::io::Error) -> bool {
    if error.kind() == std::io::ErrorKind::CrossesDevices {
        return true;
    }
    // Windows ERROR_NOT_SAME_DEVICE is 17; on Linux 17 is EEXIST.
    #[cfg(windows)]
    {
        error.raw_os_error() == Some(17)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Moves a folder, falling back to recursive copy + delete when `source` and
/// `destination` live on different drives or filesystems.
fn move_folder(source: &Path, destination: &Path) -> std::io::Result<()> {
    match fs::rename(source, destination) {
        Ok(()) => Ok(()),
        Err(error) if is_cross_device_error(&error) => {
            if let Err(copy_error) = copy_dir_all(source, destination) {
                let _ = fs::remove_dir_all(destination);
                return Err(copy_error);
            }

            fs::remove_dir_all(source)
        }
        Err(error) => Err(error),
    }
}

/// Never overwrites an existing folder: reuses "name (2)", "name (3)" and so on.
fn unique_destination(library_path: &Path, name: &str) -> PathBuf {
    let mut candidate = library_path.join(name);
    let mut suffix = 2;

    while candidate.exists() {
        candidate = library_path.join(format!("{} ({})", name, suffix));
        suffix += 1;
    }

    candidate
}

fn summarize_organize(organized: usize, failures: &[String]) -> String {
    if failures.is_empty() {
        return format!("Done! {} series organized successfully.", organized);
    }

    format!(
        "Done! {} series organized successfully.\n\n{} folder(s) could not be moved:\n{}",
        organized,
        failures.len(),
        failures.join("\n")
    )
}

const SMART_CHAPTER_PREFIXES: [&str; 6] =
    ["chapter", "capítulo", "capitulo", "chap", "cap", "ch"];
const SMART_SEPARATORS: [char; 7] = ['.', '-', '–', '—', ':', '_', ')'];

fn strip_prefix_case_insensitive<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let mut input_chars = input.char_indices();
    let mut prefix_chars = prefix.chars();

    loop {
        match prefix_chars.next() {
            None => {
                let byte_pos = input_chars.next().map(|(i, _)| i).unwrap_or(input.len());
                return Some(&input[byte_pos..]);
            }
            Some(pc) => {
                let (_, ic) = input_chars.next()?;
                if !ic.to_lowercase().eq(pc.to_lowercase()) {
                    return None;
                }
            }
        }
    }
}

fn parse_leading_number(s: &str) -> Option<(String, &str)> {
    let bytes = s.as_bytes();
    let mut int_end = 0usize;
    while int_end < bytes.len() && bytes[int_end].is_ascii_digit() {
        int_end += 1;
    }

    if int_end == 0 {
        return None;
    }

    let int_part = &s[..int_end];
    let trimmed_int = int_part.trim_start_matches('0');
    let normalized_int = if trimmed_int.is_empty() {
        "0"
    } else {
        trimmed_int
    };

    if int_end + 1 < bytes.len()
        && bytes[int_end] == b'.'
        && bytes[int_end + 1].is_ascii_digit()
    {
        let mut dec_end = int_end + 1;
        while dec_end < bytes.len() && bytes[dec_end].is_ascii_digit() {
            dec_end += 1;
        }
        let frac_part = &s[int_end + 1..dec_end];
        return Some((format!("{}.{}", normalized_int, frac_part), &s[dec_end..]));
    }

    Some((normalized_int.to_string(), &s[int_end..]))
}

fn is_separator_or_ws(c: char) -> bool {
    c.is_whitespace() || SMART_SEPARATORS.contains(&c)
}

fn strip_leading_separators(s: &str) -> &str {
    s.trim_start_matches(is_separator_or_ws)
}

pub(crate) fn compute_smart_chapter_name(raw_name: &str, fallback_seq: usize) -> String {
    let trimmed = raw_name.trim();

    // 1. Existing chapter prefix (e.g., "Chapter 01", "Ch. 2 - Title", "Capítulo 3")
    for prefix in SMART_CHAPTER_PREFIXES {
        if let Some(after_prefix) = strip_prefix_case_insensitive(trimmed, prefix) {
            let valid_boundary = after_prefix.chars().next().is_some_and(|c| {
                c == '.' || c.is_whitespace() || c == '-' || c == '_' || c.is_ascii_digit()
            });
            if !valid_boundary {
                continue;
            }

            let after_sep = after_prefix.trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, '.' | '-' | '–' | '—' | '_')
            });

            if let Some((num, rest)) = parse_leading_number(after_sep) {
                if rest.trim().is_empty() {
                    return format!("Chapter {}", num);
                }
                if rest
                    .chars()
                    .next()
                    .is_some_and(is_separator_or_ws)
                {
                    let title = strip_leading_separators(rest).trim();
                    if title.is_empty() {
                        return format!("Chapter {}", num);
                    }
                    return format!("Chapter {} - {}", num, title);
                }
            }
        }
    }

    // 2. Pure number (e.g., "1", "02", "2.5", "15")
    if let Some((num, rest)) = parse_leading_number(trimmed) {
        if rest.trim().is_empty() {
            return format!("Chapter {}", num);
        }

        // 3. Leading number + explicit separator + title (e.g., "1. Title", "02 - Battle")
        let after_ws = rest.trim_start();
        if after_ws
            .chars()
            .next()
            .is_some_and(|c| SMART_SEPARATORS.contains(&c))
        {
            let title = strip_leading_separators(after_ws).trim();
            if title.is_empty() {
                return format!("Chapter {}", num);
            }
            return format!("Chapter {} - {}", num, title);
        }
    }

    // 4. Fallback: pure text, number inside/at end of text, or leading number without separator
    format!("Chapter {} - {}", fallback_seq, trimmed)
}

fn plan_chapter_names(
    chapters: &[ChapterFolder],
    mode: ChapterNamingMode,
    occupied_other_names: &HashSet<String>,
) -> Vec<String> {
    if mode == ChapterNamingMode::Keep {
        return chapters.iter().map(|c| c.name.clone()).collect();
    }

    let mut used: HashSet<String> = occupied_other_names.clone();
    let mut planned = Vec::with_capacity(chapters.len());

    for (idx, chapter) in chapters.iter().enumerate() {
        let base = match mode {
            ChapterNamingMode::Replace => format!("Chapter {}", idx + 1),
            ChapterNamingMode::Smart => compute_smart_chapter_name(&chapter.name, idx + 1),
            ChapterNamingMode::Keep => unreachable!(),
        };

        let mut candidate = base.clone();
        let mut suffix = 2usize;
        while used.contains(&candidate.to_lowercase()) {
            candidate = format!("{} ({})", base, suffix);
            suffix += 1;
        }

        used.insert(candidate.to_lowercase());
        planned.push(candidate);
    }

    planned
}

/// Safely renames chapter folders in two phases (source -> temp -> target) so
/// overlapping swaps (e.g., "1" and "Chapter 1") and Windows NTFS case-only
/// renames ("chapter 1" -> "Chapter 1") never collide or lose data.
fn rename_chapter_folders(series_path: &Path, renames: &[(String, String)]) -> Result<(), String> {
    let pending: Vec<(&str, &str)> = renames
        .iter()
        .filter(|(src, dst)| src != dst)
        .map(|(src, dst)| (src.as_str(), dst.as_str()))
        .collect();

    if pending.is_empty() {
        return Ok(());
    }

    let mut staged: Vec<(&str, String, &str)> = Vec::with_capacity(pending.len());

    // Phase 1: move every changing folder to a unique temporary name.
    for (idx, &(src, dst)) in pending.iter().enumerate() {
        let mut attempt = 0usize;
        let tmp_name = loop {
            let candidate = format!(".__pv_tmp_rename_{}_{}", idx, attempt);
            if !series_path.join(&candidate).exists() {
                break candidate;
            }
            attempt += 1;
        };

        if let Err(err) = fs::rename(series_path.join(src), series_path.join(&tmp_name)) {
            for (orig_src, orig_tmp, _) in staged.into_iter().rev() {
                let _ = fs::rename(series_path.join(&orig_tmp), series_path.join(orig_src));
            }
            return Err(format!("failed to stage rename for '{}': {}", src, err));
        }

        staged.push((src, tmp_name, dst));
    }

    // Phase 2: move every staged folder to its final target name.
    let mut completed: Vec<(&str, &str)> = Vec::with_capacity(staged.len());
    for idx in 0..staged.len() {
        let (src, ref tmp_name, dst) = staged[idx];
        if let Err(err) = fs::rename(series_path.join(tmp_name), series_path.join(dst)) {
            for (orig_src, orig_tmp, _) in staged[idx..].iter() {
                let _ = fs::rename(series_path.join(orig_tmp), series_path.join(orig_src));
            }
            for (orig_src, done_dst) in completed.into_iter().rev() {
                let _ = fs::rename(series_path.join(done_dst), series_path.join(orig_src));
            }
            return Err(format!(
                "failed to rename '{}' to '{}': {}",
                src, dst, err
            ));
        }
        completed.push((src, dst));
    }

    Ok(())
}

/// Inspects an inbox series folder without modifying anything on disk.
fn inspect_inbox_folder(folder_path: &Path) -> Result<InboxFolderInspection, String> {
    let mut loose_images: Vec<PathBuf> = Vec::new();
    let mut cover_exists = false;
    let mut subdirs: Vec<PathBuf> = Vec::new();
    let mut occupied_other_names: HashSet<String> = HashSet::new();

    let entries = fs::read_dir(folder_path)
        .map_err(|e| format!("failed to read the folder: {}", e))?;

    for entry in entries {
        let entry = entry.map_err(|e| format!("failed to read an entry: {}", e))?;
        let path = entry.path();
        let name = folder_name(&path);
        let file_type = entry
            .file_type()
            .map_err(|e| format!("failed to inspect '{}': {}", name, e))?;

        if file_type.is_dir() {
            subdirs.push(path);
        } else if file_type.is_file() {
            occupied_other_names.insert(name.to_lowercase());
            if !is_page(&path) {
                continue;
            }
            if name.to_lowercase().starts_with("cover") {
                cover_exists = true;
            } else {
                loose_images.push(path);
            }
        }
    }

    subdirs.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));

    let mut chapters: Vec<ChapterFolder> = Vec::new();
    let mut empty_subfolders_ignored = 0usize;
    let mut nested_only_subdirs = 0usize;

    for subdir in subdirs {
        let sub_name = folder_name(&subdir);
        let sub_entries = fs::read_dir(&subdir)
            .map_err(|e| format!("failed to read subfolder '{}': {}", sub_name, e))?;

        let mut sub_images: Vec<PathBuf> = Vec::new();
        let mut has_nested_dirs = false;

        for sub_entry in sub_entries {
            let sub_entry = sub_entry
                .map_err(|e| format!("failed to read an entry in '{}': {}", sub_name, e))?;
            let sub_path = sub_entry.path();
            let sub_type = sub_entry
                .file_type()
                .map_err(|e| format!("failed to inspect entry in '{}': {}", sub_name, e))?;

            if sub_type.is_dir() {
                has_nested_dirs = true;
            } else if sub_type.is_file() && is_page(&sub_path) {
                sub_images.push(sub_path);
            }
        }

        if !sub_images.is_empty() {
            sub_images.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));
            chapters.push(ChapterFolder {
                name: sub_name,
                images: sub_images,
            });
        } else {
            occupied_other_names.insert(sub_name.to_lowercase());
            if has_nested_dirs {
                nested_only_subdirs += 1;
            } else {
                empty_subfolders_ignored += 1;
            }
        }
    }

    if chapters.is_empty() && !loose_images.is_empty() {
        loose_images.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));
        return Ok(InboxFolderInspection::Single {
            images: loose_images,
            cover_exists,
            empty_subfolders_ignored,
        });
    }

    if !chapters.is_empty() && loose_images.is_empty() {
        return Ok(InboxFolderInspection::Multi {
            chapters,
            cover_exists,
            empty_subfolders_ignored,
            occupied_other_names,
        });
    }

    if !chapters.is_empty() && !loose_images.is_empty() {
        return Err("contains both loose images and chapter subfolders".to_string());
    }

    if nested_only_subdirs > 0 {
        return Err(
            "nested subfolders (more than one level deep) are not supported yet".to_string(),
        );
    }

    Err("no images found".to_string())
}

/// Computes a read-only Dry-Run preview of what `organize` will do for every
/// subfolder in `organizer_path`.
pub(crate) fn preview_organize_dirs(
    organizer_path: &Path,
    library_path: &Path,
) -> Result<OrganizePreview, String> {
    let entries = directory_entries(organizer_path)?;
    let mut occupied: HashSet<String> = if library_path.exists() {
        fs::read_dir(library_path)
            .map_err(|e| format!("Failed to read '{}': {}", library_path.display(), e))?
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().to_lowercase())
            .collect()
    } else {
        HashSet::new()
    };

    let mut items = Vec::with_capacity(entries.len());
    let mut ready_count = 0usize;
    let mut skipped_count = 0usize;

    for folder_path in entries {
        let source_name = folder_name(&folder_path);
        let source_path = folder_path.to_string_lossy().to_string();

        match inspect_inbox_folder(&folder_path) {
            Ok(inspection) => {
                let mut destination_name = source_name.clone();
                let mut suffix = 2usize;

                while occupied.contains(&destination_name.to_lowercase()) {
                    destination_name = format!("{} ({})", source_name, suffix);
                    suffix += 1;
                }

                occupied.insert(destination_name.to_lowercase());
                let destination_path = library_path
                    .join(&destination_name)
                    .to_string_lossy()
                    .to_string();
                let renamed_on_conflict = destination_name != source_name;

                let (
                    kind,
                    chapter_count,
                    chapters,
                    empty_subfolders_ignored,
                    page_count,
                    will_create_cover,
                    cover_source_name,
                ) = match inspection {
                    InboxFolderInspection::Single {
                        images,
                        cover_exists,
                        empty_subfolders_ignored,
                    } => {
                        let will_create_cover = !cover_exists;
                        let cover_source_name = if will_create_cover {
                            Some(folder_name(&images[0]))
                        } else {
                            None
                        };
                        (
                            OrganizeSeriesKind::Single,
                            1,
                            Vec::new(),
                            empty_subfolders_ignored,
                            images.len(),
                            will_create_cover,
                            cover_source_name,
                        )
                    }
                    InboxFolderInspection::Multi {
                        chapters,
                        cover_exists,
                        empty_subfolders_ignored,
                        occupied_other_names,
                    } => {
                        let smart_names = plan_chapter_names(
                            &chapters,
                            ChapterNamingMode::Smart,
                            &occupied_other_names,
                        );
                        let replace_names = plan_chapter_names(
                            &chapters,
                            ChapterNamingMode::Replace,
                            &occupied_other_names,
                        );
                        let total_pages: usize = chapters.iter().map(|c| c.images.len()).sum();
                        let will_create_cover = !cover_exists;
                        let cover_source_name = if will_create_cover {
                            Some(format!(
                                "{}/{}",
                                chapters[0].name,
                                folder_name(&chapters[0].images[0])
                            ))
                        } else {
                            None
                        };

                        let chapter_previews: Vec<OrganizeChapterPreview> = chapters
                            .iter()
                            .enumerate()
                            .map(|(idx, ch)| OrganizeChapterPreview {
                                source_name: ch.name.clone(),
                                smart_name: smart_names[idx].clone(),
                                replace_name: replace_names[idx].clone(),
                                page_count: ch.images.len(),
                            })
                            .collect();

                        (
                            OrganizeSeriesKind::Multi,
                            chapter_previews.len(),
                            chapter_previews,
                            empty_subfolders_ignored,
                            total_pages,
                            will_create_cover,
                            cover_source_name,
                        )
                    }
                };

                ready_count += 1;
                items.push(OrganizePreviewItem {
                    source_name,
                    source_path,
                    destination_name,
                    destination_path,
                    kind,
                    chapter_count,
                    chapters,
                    empty_subfolders_ignored,
                    page_count,
                    will_create_cover,
                    cover_source_name,
                    renamed_on_conflict,
                    status: OrganizePreviewStatus::Ready,
                    issue: None,
                });
            }
            Err(issue) => {
                skipped_count += 1;
                items.push(OrganizePreviewItem {
                    source_name,
                    source_path,
                    destination_name: String::new(),
                    destination_path: String::new(),
                    kind: OrganizeSeriesKind::Single,
                    chapter_count: 0,
                    chapters: Vec::new(),
                    empty_subfolders_ignored: 0,
                    page_count: 0,
                    will_create_cover: false,
                    cover_source_name: None,
                    renamed_on_conflict: false,
                    status: OrganizePreviewStatus::Skipped,
                    issue: Some(issue),
                });
            }
        }
    }

    Ok(OrganizePreview {
        inbox_path: organizer_path.to_string_lossy().to_string(),
        library_path: library_path.to_string_lossy().to_string(),
        ready_count,
        skipped_count,
        items,
    })
}

pub(crate) fn preview_organize(app: AppHandle) -> Result<OrganizePreview, String> {
    let settings = settings::load(&app);
    preview_organize_dirs(
        Path::new(&settings.organizer_path),
        Path::new(&settings.library_path),
    )
}

fn create_cover_from(folder_path: &Path, first_image: &Path) -> Result<(), String> {
    let extension = first_image
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let cover_path = folder_path.join(format!("cover.{}", extension));

    fs::copy(first_image, &cover_path)
        .map_err(|e| format!("failed to create the cover: {}", e))?;

    Ok(())
}

/// Organizes a single series folder (either loose pages -> `Chapter 1`, or
/// multi-chapter subfolders -> renamed/kept chapters + generated cover).
fn organize_series_folder(folder_path: &Path, mode: ChapterNamingMode) -> Result<(), String> {
    match inspect_inbox_folder(folder_path)? {
        InboxFolderInspection::Single {
            images,
            cover_exists,
            ..
        } => {
            if !cover_exists {
                create_cover_from(folder_path, &images[0])?;
            }

            let chapter_path = folder_path.join("Chapter 1");
            fs::create_dir_all(&chapter_path)
                .map_err(|e| format!("failed to create the 'Chapter 1' folder: {}", e))?;

            for image_path in &images {
                let file_name = image_path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                let destination = chapter_path.join(&file_name);

                if destination.exists() {
                    continue;
                }

                fs::rename(image_path, &destination)
                    .map_err(|e| format!("failed to move '{}': {}", file_name, e))?;
            }

            Ok(())
        }
        InboxFolderInspection::Multi {
            chapters,
            cover_exists,
            occupied_other_names,
            ..
        } => {
            if !cover_exists {
                create_cover_from(folder_path, &chapters[0].images[0])?;
            }

            let planned = plan_chapter_names(&chapters, mode, &occupied_other_names);
            let pairs: Vec<(String, String)> = chapters
                .iter()
                .zip(planned)
                .map(|(ch, target)| (ch.name.clone(), target))
                .collect();

            rename_chapter_folders(folder_path, &pairs)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_utils::fixture;

    #[test]
    fn detects_cross_device_errors_safely_across_platforms() {
        let cross_dev = std::io::Error::from(std::io::ErrorKind::CrossesDevices);
        assert!(is_cross_device_error(&cross_dev));

        let already_exists = std::io::Error::from(std::io::ErrorKind::AlreadyExists);
        assert!(!is_cross_device_error(&already_exists));
    }

    #[test]
    fn natural_sort_picks_page_2_before_page_10_as_cover() {
        let source = fixture("natural-cover");

        fs::write(source.join("10.jpg"), b"page-ten").unwrap();
        fs::write(source.join("2.jpg"), b"page-two").unwrap();

        organize_series_folder(&source, ChapterNamingMode::Smart).unwrap();

        assert_eq!(fs::read(source.join("cover.jpg")).unwrap(), b"page-two");
        assert!(source.join("Chapter 1").join("2.jpg").is_file());
        assert!(source.join("Chapter 1").join("10.jpg").is_file());
    }

    #[test]
    fn copy_dir_all_and_move_folder_preserve_nested_structure() {
        let source = fixture("move-folder");
        let root = source.parent().unwrap();
        let nested = source.join("Chapter 1");
        fs::create_dir_all(&nested).unwrap();
        fs::write(source.join("cover.jpg"), b"cover").unwrap();
        fs::write(nested.join("1.jpg"), b"page").unwrap();

        let copied = root.join("copied");
        copy_dir_all(&source, &copied).unwrap();
        assert_eq!(fs::read(copied.join("cover.jpg")).unwrap(), b"cover");
        assert_eq!(
            fs::read(copied.join("Chapter 1").join("1.jpg")).unwrap(),
            b"page"
        );

        let moved = root.join("moved");
        move_folder(&copied, &moved).unwrap();
        assert!(!copied.exists());
        assert_eq!(fs::read(moved.join("cover.jpg")).unwrap(), b"cover");
        assert_eq!(
            fs::read(moved.join("Chapter 1").join("1.jpg")).unwrap(),
            b"page"
        );
    }

    #[test]
    fn smart_naming_handles_numbers_titles_prefixes_and_fallbacks() {
        assert_eq!(compute_smart_chapter_name("1", 1), "Chapter 1");
        assert_eq!(compute_smart_chapter_name("02", 2), "Chapter 2");
        assert_eq!(compute_smart_chapter_name("2.5", 3), "Chapter 2.5");
        assert_eq!(compute_smart_chapter_name("15", 4), "Chapter 15");

        assert_eq!(
            compute_smart_chapter_name("1. Inicio da Aventura", 1),
            "Chapter 1 - Inicio da Aventura"
        );
        assert_eq!(
            compute_smart_chapter_name("02 - A Batalha", 2),
            "Chapter 2 - A Batalha"
        );
        assert_eq!(
            compute_smart_chapter_name("2.5: Extra", 3),
            "Chapter 2.5 - Extra"
        );
        assert_eq!(
            compute_smart_chapter_name("3) Final", 4),
            "Chapter 3 - Final"
        );
        assert_eq!(
            compute_smart_chapter_name("04_Epilogue", 5),
            "Chapter 4 - Epilogue"
        );

        // Leading number without explicit separator falls back to sequential numbering
        assert_eq!(
            compute_smart_chapter_name("100 Dias na Ilha", 1),
            "Chapter 1 - 100 Dias na Ilha"
        );

        // Pure text and numbers inside/at end of text
        assert_eq!(
            compute_smart_chapter_name("Prólogo", 1),
            "Chapter 1 - Prólogo"
        );
        assert_eq!(
            compute_smart_chapter_name("Os 7 caminhos", 2),
            "Chapter 2 - Os 7 caminhos"
        );
        assert_eq!(
            compute_smart_chapter_name("Parte 2", 3),
            "Chapter 3 - Parte 2"
        );

        // Existing chapter prefixes
        assert_eq!(compute_smart_chapter_name("Chapter 01", 1), "Chapter 1");
        assert_eq!(
            compute_smart_chapter_name("Ch. 2 - O Começo", 2),
            "Chapter 2 - O Começo"
        );
        assert_eq!(compute_smart_chapter_name("Capítulo 3", 3), "Chapter 3");
        assert_eq!(
            compute_smart_chapter_name("Cap 04 - Fim", 4),
            "Chapter 4 - Fim"
        );
        assert_eq!(compute_smart_chapter_name("Ch5", 5), "Chapter 5");

        // Words starting with prefix letters must not be stripped
        assert_eq!(
            compute_smart_chapter_name("Champions", 1),
            "Chapter 1 - Champions"
        );
        assert_eq!(
            compute_smart_chapter_name("Chapter One", 2),
            "Chapter 2 - Chapter One"
        );
    }

    #[test]
    fn plan_chapter_names_deduplicates_collisions_and_respects_modes() {
        let chapters = vec![
            ChapterFolder {
                name: "01".to_string(),
                images: vec![],
            },
            ChapterFolder {
                name: "1".to_string(),
                images: vec![],
            },
            ChapterFolder {
                name: "Extra".to_string(),
                images: vec![],
            },
        ];
        let occupied = HashSet::new();

        assert_eq!(
            plan_chapter_names(&chapters, ChapterNamingMode::Smart, &occupied),
            vec!["Chapter 1", "Chapter 1 (2)", "Chapter 3 - Extra"]
        );
        assert_eq!(
            plan_chapter_names(&chapters, ChapterNamingMode::Replace, &occupied),
            vec!["Chapter 1", "Chapter 2", "Chapter 3"]
        );
        assert_eq!(
            plan_chapter_names(&chapters, ChapterNamingMode::Keep, &occupied),
            vec!["01", "1", "Extra"]
        );
    }

    #[test]
    fn multi_chapter_organize_creates_cover_and_handles_overlapping_and_case_renames() {
        let source = fixture("multi-chapter-smart");
        fs::create_dir_all(source.join("Chapter 1")).unwrap();
        fs::write(source.join("Chapter 1").join("1.jpg"), b"ch1-p1").unwrap();

        fs::create_dir_all(source.join("1")).unwrap();
        fs::write(source.join("1").join("10.jpg"), b"one-p10").unwrap();
        fs::write(source.join("1").join("2.jpg"), b"one-p2").unwrap();

        fs::create_dir_all(source.join("Os 7 caminhos")).unwrap();
        fs::write(source.join("Os 7 caminhos").join("1.png"), b"p1").unwrap();

        organize_series_folder(&source, ChapterNamingMode::Smart).unwrap();

        // Natural order puts "1" before "Chapter 1" and "Os 7 caminhos", and "2.jpg" before "10.jpg"
        assert_eq!(fs::read(source.join("cover.jpg")).unwrap(), b"one-p2");
        assert!(source.join("Chapter 1").join("2.jpg").is_file());
        assert!(source.join("Chapter 1 (2)").join("1.jpg").is_file());
        assert!(source.join("Chapter 3 - Os 7 caminhos").join("1.png").is_file());
    }

    #[test]
    fn multi_chapter_keep_mode_preserves_folder_names_and_creates_cover() {
        let source = fixture("multi-chapter-keep");
        fs::create_dir_all(source.join("Arc 1")).unwrap();
        fs::write(source.join("Arc 1").join("2.png"), b"arc1-p2").unwrap();
        fs::write(source.join("Arc 1").join("10.png"), b"arc1-p10").unwrap();

        fs::create_dir_all(source.join("Arc 2")).unwrap();
        fs::write(source.join("Arc 2").join("1.png"), b"arc2-p1").unwrap();

        organize_series_folder(&source, ChapterNamingMode::Keep).unwrap();

        assert_eq!(fs::read(source.join("cover.png")).unwrap(), b"arc1-p2");
        assert!(source.join("Arc 1").join("2.png").is_file());
        assert!(source.join("Arc 2").join("1.png").is_file());
    }

    #[test]
    fn preview_organize_lists_ready_conflicts_and_skipped_without_modifying_disk() {
        let root = fixture("preview-organize");
        let inbox = root.join("Inbox");
        let library = root.join("Library");

        fs::create_dir_all(inbox.join("Series A")).unwrap();
        fs::write(inbox.join("Series A").join("10.jpg"), b"p10").unwrap();
        fs::write(inbox.join("Series A").join("2.jpg"), b"p2").unwrap();

        fs::create_dir_all(inbox.join("Series B")).unwrap();
        fs::write(inbox.join("Series B").join("cover.png"), b"cov").unwrap();
        fs::write(inbox.join("Series B").join("1.png"), b"p1").unwrap();

        fs::create_dir_all(inbox.join("Empty Folder")).unwrap();
        fs::write(inbox.join("Empty Folder").join("notes.txt"), b"txt").unwrap();

        fs::create_dir_all(inbox.join("Multi Manga").join("1. Inicio")).unwrap();
        fs::write(inbox.join("Multi Manga").join("1. Inicio").join("2.jpg"), b"m2").unwrap();
        fs::write(inbox.join("Multi Manga").join("1. Inicio").join("10.jpg"), b"m10").unwrap();
        fs::create_dir_all(inbox.join("Multi Manga").join("Os 7 caminhos")).unwrap();
        fs::write(inbox.join("Multi Manga").join("Os 7 caminhos").join("1.jpg"), b"m1").unwrap();
        fs::create_dir_all(inbox.join("Multi Manga").join("EmptyCh")).unwrap();

        fs::create_dir_all(inbox.join("Mixed Manga").join("Ch 1")).unwrap();
        fs::write(inbox.join("Mixed Manga").join("Ch 1").join("1.jpg"), b"p1").unwrap();
        fs::write(inbox.join("Mixed Manga").join("loose.jpg"), b"loose").unwrap();

        fs::create_dir_all(inbox.join("Nested Manga").join("Vol 1").join("Ch 1")).unwrap();
        fs::write(inbox.join("Nested Manga").join("Vol 1").join("Ch 1").join("1.jpg"), b"p1").unwrap();

        fs::create_dir_all(library.join("Series A")).unwrap();

        let preview = preview_organize_dirs(&inbox, &library).unwrap();

        assert_eq!(preview.ready_count, 3);
        assert_eq!(preview.skipped_count, 3);
        assert_eq!(preview.items.len(), 6);

        let empty = preview
            .items
            .iter()
            .find(|i| i.source_name == "Empty Folder")
            .unwrap();
        assert_eq!(empty.status, OrganizePreviewStatus::Skipped);
        assert_eq!(empty.issue.as_deref(), Some("no images found"));

        let mixed = preview
            .items
            .iter()
            .find(|i| i.source_name == "Mixed Manga")
            .unwrap();
        assert_eq!(mixed.status, OrganizePreviewStatus::Skipped);
        assert_eq!(
            mixed.issue.as_deref(),
            Some("contains both loose images and chapter subfolders")
        );

        let nested = preview
            .items
            .iter()
            .find(|i| i.source_name == "Nested Manga")
            .unwrap();
        assert_eq!(nested.status, OrganizePreviewStatus::Skipped);
        assert_eq!(
            nested.issue.as_deref(),
            Some("nested subfolders (more than one level deep) are not supported yet")
        );

        let series_a = preview
            .items
            .iter()
            .find(|i| i.source_name == "Series A")
            .unwrap();
        assert_eq!(series_a.status, OrganizePreviewStatus::Ready);
        assert_eq!(series_a.kind, OrganizeSeriesKind::Single);
        assert_eq!(series_a.destination_name, "Series A (2)");
        assert!(series_a.renamed_on_conflict);
        assert_eq!(series_a.page_count, 2);
        assert!(series_a.will_create_cover);
        assert_eq!(series_a.cover_source_name.as_deref(), Some("2.jpg"));

        let series_b = preview
            .items
            .iter()
            .find(|i| i.source_name == "Series B")
            .unwrap();
        assert_eq!(series_b.status, OrganizePreviewStatus::Ready);
        assert_eq!(series_b.kind, OrganizeSeriesKind::Single);
        assert_eq!(series_b.destination_name, "Series B");
        assert!(!series_b.renamed_on_conflict);
        assert!(!series_b.will_create_cover);
        assert_eq!(series_b.cover_source_name, None);

        let multi = preview
            .items
            .iter()
            .find(|i| i.source_name == "Multi Manga")
            .unwrap();
        assert_eq!(multi.status, OrganizePreviewStatus::Ready);
        assert_eq!(multi.kind, OrganizeSeriesKind::Multi);
        assert_eq!(multi.chapter_count, 2);
        assert_eq!(multi.page_count, 3);
        assert_eq!(multi.empty_subfolders_ignored, 1);
        assert!(multi.will_create_cover);
        assert_eq!(multi.cover_source_name.as_deref(), Some("1. Inicio/2.jpg"));
        assert_eq!(multi.chapters[0].source_name, "1. Inicio");
        assert_eq!(multi.chapters[0].smart_name, "Chapter 1 - Inicio");
        assert_eq!(multi.chapters[0].replace_name, "Chapter 1");
        assert_eq!(multi.chapters[1].source_name, "Os 7 caminhos");
        assert_eq!(multi.chapters[1].smart_name, "Chapter 2 - Os 7 caminhos");
        assert_eq!(multi.chapters[1].replace_name, "Chapter 2");

        // Disk was not modified by preview
        assert!(!inbox.join("Series A").join("cover.jpg").exists());
        assert!(!inbox.join("Series A").join("Chapter 1").exists());
        assert!(!inbox.join("Multi Manga").join("cover.jpg").exists());
        assert!(!inbox.join("Multi Manga").join("Chapter 1 - Inicio").exists());
        assert!(!library.join("Series A (2)").exists());
        assert!(!library.join("Series B").exists());
        assert!(!library.join("Multi Manga").exists());
    }
}
