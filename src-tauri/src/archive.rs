use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use rayon::prelude::*;

use crate::fs_utils::{
    folder_name, has_any_extension, has_extension, is_page, natural_cmp, COMIC_INFO_FILE,
};
use crate::settings::MetadataTarget;

/// Extensions that make a folder a chapter when the packing phase decides whether
/// it has anything to archive.
const CHAPTER_PAGE_EXTENSIONS: [&str; 6] = ["webp", "jpg", "jpeg", "png", "avif", "jxl"];

/// What the packing phase did, which is what the summary reports.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Compaction {
    pub(crate) packed: usize,
    pub(crate) failed: usize,
}

/// Result of writing `ComicInfo.xml` for a series according to `MetadataTarget`.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataWriteResult {
    pub wrote_series_xml: bool,
    pub series_xml_path: Option<String>,
    pub updated_cbz_count: usize,
    pub failed_cbz: Vec<String>,
}

fn is_comic_info_entry_name(name: &str) -> bool {
    let trimmed = name.trim_end_matches(['/', '\\']);
    let file_name = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    file_name.eq_ignore_ascii_case(COMIC_INFO_FILE)
}

fn escape_xml_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Extracts the first numeric token from a chapter folder/archive name
/// (e.g. `"Chapter 012.5"` -> `"12.5"`, `"Cap 003"` -> `"3"`).
pub(crate) fn extract_chapter_number(chapter_name: &str) -> Option<String> {
    let bytes = chapter_name.as_bytes();
    let start = bytes.iter().position(|b| b.is_ascii_digit())?;
    let mut end = start;
    let mut seen_dot = false;

    while end < bytes.len() {
        let b = bytes[end];
        if b.is_ascii_digit() {
            end += 1;
        } else if b == b'.'
            && !seen_dot
            && end + 1 < bytes.len()
            && bytes[end + 1].is_ascii_digit()
        {
            seen_dot = true;
            end += 1;
        } else {
            break;
        }
    }

    let raw = &chapter_name[start..end];
    if let Some((int_part, frac_part)) = raw.split_once('.') {
        let trimmed = int_part.trim_start_matches('0');
        let normalized_int = if trimmed.is_empty() { "0" } else { trimmed };
        Some(format!("{}.{}", normalized_int, frac_part))
    } else {
        let trimmed = raw.trim_start_matches('0');
        Some(if trimmed.is_empty() {
            "0".to_string()
        } else {
            trimmed.to_string()
        })
    }
}

fn contains_xml_tag(xml: &str, tag_lower: &str) -> bool {
    let lower = xml.to_ascii_lowercase();
    lower.contains(&format!("<{}>", tag_lower)) || lower.contains(&format!("<{} ", tag_lower))
}

/// Enriches a series-level `ComicInfo.xml` with chapter-specific `<Title>`,
/// `<Number>`, and `<PageCount>` fields when missing, for Komga/Kavita `.cbz`
/// compatibility.
pub(crate) fn enrich_comic_info_for_chapter(
    series_xml: &str,
    chapter_name: &str,
    page_count: usize,
) -> String {
    let newline = if series_xml.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    let mut additions = Vec::new();
    let trimmed_chapter = chapter_name.trim();
    if !trimmed_chapter.is_empty() && !contains_xml_tag(series_xml, "title") {
        additions.push(format!("  <Title>{}</Title>", escape_xml_text(trimmed_chapter)));
    }
    if !contains_xml_tag(series_xml, "number") {
        if let Some(num) = extract_chapter_number(trimmed_chapter) {
            additions.push(format!("  <Number>{}</Number>", num));
        }
    }
    if page_count > 0 && !contains_xml_tag(series_xml, "pagecount") {
        additions.push(format!("  <PageCount>{}</PageCount>", page_count));
    }

    if additions.is_empty() {
        return series_xml.to_string();
    }

    let closing_tag = "</ComicInfo>";
    if let Some(close_idx) = series_xml.rfind(closing_tag) {
        let (before, after) = series_xml.split_at(close_idx);
        let mut result = String::with_capacity(series_xml.len() + 128);
        result.push_str(before);
        if !before.ends_with('\n') {
            result.push_str(newline);
        }
        result.push_str(&additions.join(newline));
        result.push_str(newline);
        result.push_str(after);
        return result;
    }

    if let Some(open_idx) = series_xml.find("<ComicInfo") {
        if let Some(rel_self_close) = series_xml[open_idx..].find("/>") {
            let self_close_idx = open_idx + rel_self_close;
            let open_tag_prefix = series_xml[..self_close_idx].trim_end();
            let trailing = &series_xml[self_close_idx + 2..];
            return format!(
                "{}>{}{}{}{}{}{}",
                open_tag_prefix,
                newline,
                additions.join(newline),
                newline,
                closing_tag,
                trailing,
                ""
            );
        }
    }

    series_xml.to_string()
}

/// Reads an embedded `ComicInfo.xml` from inside a `.cbz` archive.
pub(crate) fn read_comic_info_from_cbz(cbz_path: &Path) -> Result<String, String> {
    let file = fs::File::open(cbz_path)
        .map_err(|e| format!("Failed to open '{}': {}", cbz_path.display(), e))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file))
        .map_err(|e| format!("Failed to read archive '{}': {}", cbz_path.display(), e))?;

    for idx in 0..zip.len() {
        let mut entry = zip
            .by_index(idx)
            .map_err(|e| format!("Failed to read entry {} in '{}': {}", idx, cbz_path.display(), e))?;
        if !entry.is_dir() && is_comic_info_entry_name(entry.name()) {
            let mut content = String::new();
            entry
                .read_to_string(&mut content)
                .map_err(|e| format!("Failed to read ComicInfo.xml in '{}': {}", cbz_path.display(), e))?;
            return Ok(content);
        }
    }

    Err(format!("No ComicInfo.xml found inside '{}'.", cbz_path.display()))
}

/// Rewrites an existing `.cbz` archive via a staging sibling file to embed or
/// update `ComicInfo.xml` (enriched for the chapter).
pub(crate) fn embed_comic_info_in_cbz(cbz_path: &Path, series_xml: &str) -> Result<(), String> {
    let file = fs::File::open(cbz_path)
        .map_err(|e| format!("Failed to open '{}': {}", cbz_path.display(), e))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file))
        .map_err(|e| format!("Failed to read archive '{}': {}", cbz_path.display(), e))?;

    let mut page_count = 0usize;
    for idx in 0..zip.len() {
        if let Ok(entry) = zip.by_index(idx) {
            if !entry.is_dir() && is_page(Path::new(entry.name())) {
                page_count += 1;
            }
        }
    }

    let chapter_name = cbz_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Chapter");
    let enriched_xml = enrich_comic_info_for_chapter(series_xml, chapter_name, page_count);

    let parent = cbz_path
        .parent()
        .ok_or_else(|| format!("'{}' has no parent folder", cbz_path.display()))?;
    let stem = cbz_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("chapter");
    let staging = parent.join(format!(".{}.cbz.tmp", stem));

    let write_result = (|| -> Result<(), String> {
        let out_file = fs::File::create(&staging)
            .map_err(|e| format!("Failed to create '{}': {}", staging.display(), e))?;
        let mut writer = zip::ZipWriter::new(std::io::BufWriter::new(out_file));

        for idx in 0..zip.len() {
            let mut entry = zip
                .by_index(idx)
                .map_err(|e| format!("Failed to read entry {} in '{}': {}", idx, cbz_path.display(), e))?;
            if entry.is_dir() || is_comic_info_entry_name(entry.name()) {
                continue;
            }

            let options = zip::write::SimpleFileOptions::default()
                .compression_method(entry.compression());
            writer
                .start_file(entry.name().to_string(), options)
                .map_err(|e| format!("Failed to write '{}': {}", entry.name(), e))?;
            std::io::copy(&mut entry, &mut writer)
                .map_err(|e| format!("Failed to copy '{}': {}", entry.name(), e))?;
        }

        let xml_options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        writer
            .start_file(COMIC_INFO_FILE, xml_options)
            .map_err(|e| format!("Failed to add {}: {}", COMIC_INFO_FILE, e))?;
        writer
            .write_all(enriched_xml.as_bytes())
            .map_err(|e| format!("Failed to write {}: {}", COMIC_INFO_FILE, e))?;
        writer
            .finish()
            .map_err(|e| format!("Failed to close '{}': {}", staging.display(), e))?;
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = fs::remove_file(&staging);
        return Err(err);
    }

    drop(zip);
    if cbz_path.exists() {
        fs::remove_file(cbz_path).map_err(|e| {
            let _ = fs::remove_file(&staging);
            format!("Failed to replace '{}': {}", cbz_path.display(), e)
        })?;
    }
    fs::rename(&staging, cbz_path).map_err(|e| {
        let _ = fs::remove_file(&staging);
        format!("Failed to rename '{}' to '{}': {}", staging.display(), cbz_path.display(), e)
    })
}

fn find_cbz_children(series_path: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(series_path)
        .map_err(|e| format!("Failed to read '{}': {}", series_path.display(), e))?;

    let mut cbz_files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry.file_type().map(|k| k.is_file()).unwrap_or(false)
                && has_extension(&entry.path(), "cbz")
        })
        .map(|entry| entry.path())
        .collect();

    cbz_files.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));
    Ok(cbz_files)
}

/// Writes `ComicInfo.xml` for a series according to the configured reader
/// target (`Mihon`, `Komga`, or `Hybrid`).
pub(crate) fn write_series_metadata_files(
    series_path: &Path,
    content: &str,
    target: MetadataTarget,
) -> Result<MetadataWriteResult, String> {
    if !series_path.is_dir() {
        return Err(format!("Series folder does not exist: {}", series_path.display()));
    }

    let cbz_files = find_cbz_children(series_path)?;
    let mut result = MetadataWriteResult::default();

    let write_root_xml = match target {
        MetadataTarget::Mihon | MetadataTarget::Hybrid => true,
        // Keep root ComicInfo.xml as staging if no .cbz files exist yet.
        MetadataTarget::Komga => cbz_files.is_empty(),
    };

    if write_root_xml {
        let xml_path = series_path.join(COMIC_INFO_FILE);
        fs::write(&xml_path, content)
            .map_err(|e| format!("Failed to write '{}': {}", xml_path.display(), e))?;
        result.wrote_series_xml = true;
        result.series_xml_path = Some(xml_path.to_string_lossy().to_string());
    }

    if matches!(target, MetadataTarget::Komga | MetadataTarget::Hybrid) && !cbz_files.is_empty() {
        for cbz in &cbz_files {
            match embed_comic_info_in_cbz(cbz, content) {
                Ok(()) => result.updated_cbz_count += 1,
                Err(err) => {
                    log::error!("{}", err);
                    result.failed_cbz.push(folder_name(cbz));
                }
            }
        }
    }

    Ok(result)
}

/// True when a folder holds at least one page, i.e. when packing it into a
/// `.cbz` makes sense.
fn holds_pages(entries: &[fs::DirEntry]) -> bool {
    entries.iter().any(|entry| {
        entry.file_type().map(|kind| kind.is_file()).unwrap_or(false)
            && has_any_extension(&entry.path(), &CHAPTER_PAGE_EXTENSIONS)
    })
}

/// True when a folder holds a `.cbz`, which means an earlier run already packed a
/// chapter inside it. Such a folder is a series and is never packed itself: that
/// is what keeps a second run from turning `<series>/cover.webp` into a nested
/// `<series>.cbz`, the way the `topdown=False` walk of the original script did.
fn holds_archive(entries: &[fs::DirEntry]) -> bool {
    entries.iter().any(|entry| has_extension(&entry.path(), "cbz"))
}

/// Packs every chapter folder of the optimized library into a `.cbz` next to it
/// using the default Mihon layout.
#[allow(dead_code)]
pub(crate) fn compact_chapters(optimized_path: &Path) -> Compaction {
    compact_chapters_with_metadata(optimized_path, MetadataTarget::Mihon)
}

/// Packs every chapter folder of the optimized library into a `.cbz` next to it,
/// optionally embedding `ComicInfo.xml` inside each `.cbz` for Komga/Kavita.
pub(crate) fn compact_chapters_with_metadata(
    optimized_path: &Path,
    metadata_target: MetadataTarget,
) -> Compaction {
    let folders = chapter_folders(optimized_path);
    let packed = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);

    if !folders.is_empty() {
        // Deflate is CPU bound and the folders are leaves, so no two of them touch
        // the same files and they can be packed in parallel.
        folders.par_iter().for_each(|folder| match pack_folder(folder, metadata_target) {
            Ok(()) => {
                packed.fetch_add(1, Ordering::Relaxed);
            }
            Err(error) => {
                failed.fetch_add(1, Ordering::Relaxed);
                log::error!("{}", error);
            }
        });
    }

    if matches!(metadata_target, MetadataTarget::Komga | MetadataTarget::Hybrid) {
        sync_existing_cbz_metadata(optimized_path, metadata_target);
    }

    Compaction {
        packed: packed.load(Ordering::Relaxed),
        failed: failed.load(Ordering::Relaxed),
    }
}

pub(crate) fn read_series_comic_info(series_dir: &Path) -> Option<(PathBuf, String)> {
    let entries = fs::read_dir(series_dir).ok()?;
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if entry.file_type().map(|k| k.is_file()).unwrap_or(false)
            && folder_name(&path).eq_ignore_ascii_case(COMIC_INFO_FILE)
        {
            if let Ok(content) = fs::read_to_string(&path) {
                return Some((path, content));
            }
        }
    }
    None
}

pub(crate) fn cbz_has_comic_info(cbz_path: &Path) -> bool {
    let Ok(file) = fs::File::open(cbz_path) else {
        return false;
    };
    let Ok(mut zip) = zip::ZipArchive::new(std::io::BufReader::new(file)) else {
        return false;
    };
    for idx in 0..zip.len() {
        if let Ok(entry) = zip.by_index(idx) {
            if !entry.is_dir() && is_comic_info_entry_name(entry.name()) {
                return true;
            }
        }
    }
    false
}

fn sync_existing_cbz_metadata(optimized_path: &Path, metadata_target: MetadataTarget) {
    let Ok(series_entries) = fs::read_dir(optimized_path) else {
        return;
    };

    for series_entry in series_entries.filter_map(Result::ok) {
        let series_dir = series_entry.path();
        if !series_entry.file_type().map(|k| k.is_dir()).unwrap_or(false) {
            continue;
        }

        let Some((xml_path, series_xml)) = read_series_comic_info(&series_dir) else {
            continue;
        };

        let Ok(children) = fs::read_dir(&series_dir) else {
            continue;
        };

        let mut cbz_files = Vec::new();
        let mut has_subfolders = false;
        for child in children.filter_map(Result::ok) {
            let Ok(kind) = child.file_type() else {
                continue;
            };
            if kind.is_dir() {
                has_subfolders = true;
            } else if kind.is_file() && has_extension(&child.path(), "cbz") {
                cbz_files.push(child.path());
            }
        }

        for cbz in &cbz_files {
            if !cbz_has_comic_info(cbz) {
                if let Err(err) = embed_comic_info_in_cbz(cbz, &series_xml) {
                    log::error!("{}", err);
                }
            }
        }

        if metadata_target == MetadataTarget::Komga && !cbz_files.is_empty() && !has_subfolders {
            let _ = fs::remove_file(&xml_path);
        }
    }
}

/// Folders of the optimized library that have to be packed into a `.cbz`.
fn chapter_folders(optimized_path: &Path) -> Vec<PathBuf> {
    let mut folders = Vec::new();

    collect_chapter_folders(optimized_path, &mut folders);

    // The optimized folder itself is never packed: the archive would swallow
    // every series inside it.
    folders.retain(|folder| folder != optimized_path);

    folders
}

/// Walks the tree the way the script did with `os.walk(topdown=False)`: a folder
/// that holds sub folders is a series, so it is not a candidate, while its
/// children are still visited. A folder without children is a candidate when it
/// holds at least one page.
fn collect_chapter_folders(folder: &Path, folders: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };

    let mut pages: Vec<fs::DirEntry> = Vec::new();
    let mut children: Vec<PathBuf> = Vec::new();

    for entry in entries.filter_map(Result::ok) {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => children.push(entry.path()),
            Ok(kind) if kind.is_file() => pages.push(entry),
            _ => {}
        }
    }

    if children.is_empty() {
        if !holds_archive(&pages) && holds_pages(&pages) {
            folders.push(folder.to_path_buf());
        }

        return;
    }

    for child in children {
        collect_chapter_folders(&child, folders);
    }
}

/// Turns one chapter folder into `Folder.cbz`, replacing the `.cbz` of an earlier
/// run and deleting the folder: `make_archive` + `rename` + `rmtree` of the
/// script, in that order.
fn pack_folder(folder: &Path, metadata_target: MetadataTarget) -> Result<(), String> {
    let name = folder_name(folder);
    let parent = folder
        .parent()
        .ok_or_else(|| format!("'{}' has no parent folder", folder.display()))?;
    let archive = parent.join(format!("{}.cbz", name));
    let staging = parent.join(format!("{}.zip", name));

    let extra_comic_info = if matches!(metadata_target, MetadataTarget::Komga | MetadataTarget::Hybrid)
    {
        read_series_comic_info(parent).map(|(_, xml)| xml)
    } else {
        None
    };

    // The archive is written under its `.zip` name first, so a failure in the
    // middle cannot destroy the `.cbz` a previous run left behind.
    write_archive_with_metadata(folder, &staging, extra_comic_info.as_deref())?;

    if archive.exists() {
        fs::remove_file(&archive)
            .map_err(|e| format!("failed to replace '{}': {}", archive.display(), e))?;
    }

    fs::rename(&staging, &archive).map_err(|e| {
        let _ = fs::remove_file(&staging);

        format!(
            "failed to rename '{}' to '{}': {}",
            staging.display(),
            archive.display(),
            e
        )
    })?;

    fs::remove_dir_all(folder)
        .map_err(|e| format!("failed to delete '{}': {}", folder.display(), e))
}

/// Writes every file of `folder` at the root of a new ZIP, the way
/// `shutil.make_archive(base, 'zip', folder)` did: the entries carry the bare
/// file name, so the reader sees the pages and nothing else.
///
/// The entries are stored instead of deflated: the pages are already compressed,
/// so deflating a measured chapter (27 pages, 33 MiB) saved 1 KiB while costing
/// 8.6x the CPU, and a stored archive is cheaper for the phone to read as well.
#[allow(dead_code)]
fn write_archive(folder: &Path, path: &Path) -> Result<(), String> {
    write_archive_with_metadata(folder, path, None)
}

pub(crate) fn write_archive_with_metadata(
    folder: &Path,
    path: &Path,
    series_xml: Option<&str>,
) -> Result<(), String> {
    let file = fs::File::create(path)
        .map_err(|e| format!("failed to create '{}': {}", path.display(), e))?;
    let mut writer = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored);

    let entries = fs::read_dir(folder)
        .map_err(|e| format!("failed to read '{}': {}", folder.display(), e))?;

    let mut files: Vec<PathBuf> = Vec::new();
    let mut has_comic_info = false;
    let mut page_count = 0usize;

    for entry in entries {
        let entry = entry.map_err(|e| format!("failed to read an entry: {}", e))?;

        if entry.file_type().map(|kind| kind.is_file()).unwrap_or(false) {
            let entry_path = entry.path();
            if folder_name(&entry_path).eq_ignore_ascii_case(COMIC_INFO_FILE) {
                has_comic_info = true;
            }
            if is_page(&entry_path) {
                page_count += 1;
            }
            files.push(entry_path);
        }
    }

    files.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));

    for source in files {
        writer.start_file(folder_name(&source), options).map_err(|e| {
            format!("failed to add '{}' to the archive: {}", source.display(), e)
        })?;

        let mut page = fs::File::open(&source)
            .map_err(|e| format!("failed to open '{}': {}", source.display(), e))?;

        std::io::copy(&mut page, &mut writer).map_err(|e| {
            format!(
                "failed to write '{}' into the archive: {}",
                source.display(),
                e
            )
        })?;
    }

    if let Some(xml) = series_xml {
        if !has_comic_info {
            let enriched = enrich_comic_info_for_chapter(xml, &folder_name(folder), page_count);
            writer.start_file(COMIC_INFO_FILE, options).map_err(|e| {
                format!("failed to add {} to the archive: {}", COMIC_INFO_FILE, e)
            })?;
            writer.write_all(enriched.as_bytes()).map_err(|e| {
                format!("failed to write {} into the archive: {}", COMIC_INFO_FILE, e)
            })?;
        }
    }

    writer
        .finish()
        .map_err(|e| format!("failed to close '{}': {}", path.display(), e))?;

    Ok(())
}

/// Fragment of the summary that reports the packing phase.
pub(crate) fn compaction_summary(compaction: &Compaction) -> String {
    let mut text = String::new();

    if compaction.packed > 0 {
        text.push_str(&format!(
            ", {} chapter folder(s) packed into .cbz",
            compaction.packed
        ));
    }

    if compaction.failed > 0 {
        text.push_str(&format!(
            ", {} chapter folder(s) could not be packed",
            compaction.failed
        ));
    }

    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_utils::fixture;

    /// Builds the shape the packing phase has to handle: a series folder holding a
    /// cover, its metadata and two chapter folders full of pages.
    fn packing_fixture(name: &str) -> PathBuf {
        let source = fixture(name);
        let destination = source.parent().unwrap().join("optimized");
        let series = destination.join("Series");

        fs::create_dir_all(series.join("Chapter 1")).unwrap();
        fs::create_dir_all(series.join("Chapter 2")).unwrap();
        fs::write(series.join("cover.webp"), b"cover").unwrap();
        fs::write(series.join("ComicInfo.xml"), b"<ComicInfo/>").unwrap();
        fs::write(series.join("Chapter 1").join("1.webp"), b"page 1").unwrap();
        fs::write(series.join("Chapter 1").join("2.webp"), b"page 2").unwrap();
        fs::write(series.join("Chapter 2").join("1.jpg"), b"page").unwrap();

        destination
    }

    #[test]
    fn packs_the_chapter_folders_and_keeps_the_series_apart() {
        let destination = packing_fixture("packing");

        assert_eq!(chapter_folders(&destination).len(), 2);

        let report = compact_chapters(&destination);

        assert_eq!(report.packed, 2);
        assert_eq!(report.failed, 0);

        // The series folder stays a folder, with the cover and the metadata in it.
        let series = destination.join("Series");

        assert!(series.is_dir());
        assert!(series.join("cover.webp").is_file());
        assert!(series.join("ComicInfo.xml").is_file());

        // The whole point of the archive guard: no `Series.cbz` swallowing the
        // cover and the `.cbz` of its own chapters.
        assert!(!destination.join("Series.cbz").exists());

        // Both chapters became archives and their folders are gone.
        assert!(!series.join("Chapter 1").exists());
        assert!(!series.join("Chapter 1.zip").exists());
        assert!(!series.join("Chapter 2").exists());

        // The entries carry the bare file name, so the reader sees the pages and
        // nothing else.
        let archive = fs::File::open(series.join("Chapter 1.cbz")).unwrap();
        let mut zip = zip::ZipArchive::new(archive).unwrap();

        assert_eq!(zip.len(), 2);
        assert_eq!(zip.by_name("1.webp").unwrap().size(), 6);
        assert!(zip.by_name("2.webp").is_ok());

        // Stored, not deflated: the pages are compressed already, and deflating
        // them costs CPU without saving bytes.
        assert_eq!(
            zip.by_name("1.webp").unwrap().compression(),
            zip::CompressionMethod::Stored
        );
        assert!(series.join("Chapter 2.cbz").is_file());
    }

    #[test]
    fn packs_a_chapter_again_by_replacing_its_archive() {
        let destination = packing_fixture("repacking");

        assert_eq!(compact_chapters(&destination).packed, 2);

        // A second pass finds nothing to pack: the folders are archives now.
        assert_eq!(compact_chapters(&destination).packed, 0);

        // A chapter that comes back as a folder replaces the archive it had.
        let series = destination.join("Series");
        let chapter = series.join("Chapter 1");

        fs::create_dir_all(&chapter).unwrap();
        fs::write(chapter.join("1.webp"), b"new page").unwrap();

        assert_eq!(compact_chapters(&destination).packed, 1);

        let archive = fs::File::open(series.join("Chapter 1.cbz")).unwrap();
        let mut zip = zip::ZipArchive::new(archive).unwrap();

        assert_eq!(zip.len(), 1);
        assert!(zip.by_name("1.webp").is_ok());
    }

    #[test]
    fn never_packs_the_optimized_folder_itself() {
        // A destination with pages but no series folder inside: packing the root
        // would produce an `optimized.cbz`, which is never what the app wants.
        let source = fixture("flat");
        let destination = source.parent().unwrap().join("optimized");

        fs::create_dir_all(&destination).unwrap();
        fs::write(destination.join("1.webp"), b"page").unwrap();

        assert!(chapter_folders(&destination).is_empty());
        assert_eq!(compact_chapters(&destination).packed, 0);
        assert!(destination.join("1.webp").is_file());
    }

    #[test]
    fn leaves_a_folder_without_pages_alone() {
        let source = fixture("no-pages");
        let destination = source.parent().unwrap().join("optimized");
        let chapter = destination.join("Series").join("Chapter 1");

        fs::create_dir_all(&chapter).unwrap();
        fs::write(chapter.join("notes.txt"), b"nothing to read").unwrap();

        assert!(chapter_folders(&destination).is_empty());
        assert_eq!(compact_chapters(&destination).packed, 0);
        assert!(chapter.is_dir());
    }

    #[test]
    fn write_archive_stores_entries_in_natural_order() {
        let source = fixture("archive-order");
        let chapter = source.join("Chapter 1");
        fs::create_dir_all(&chapter).unwrap();

        fs::write(chapter.join("10.webp"), b"10").unwrap();
        fs::write(chapter.join("2.webp"), b"2").unwrap();
        fs::write(chapter.join("1.webp"), b"1").unwrap();

        let archive_path = source.join("Chapter 1.cbz");
        write_archive(&chapter, &archive_path).unwrap();

        let file = fs::File::open(&archive_path).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let names: Vec<String> = (0..zip.len())
            .map(|index| zip.by_index(index).unwrap().name().to_string())
            .collect();

        assert_eq!(names, vec!["1.webp", "2.webp", "10.webp"]);
    }

    #[test]
    fn packs_avif_and_jxl_chapters_into_cbz() {
        let source = fixture("pack-multi-codec");
        let destination = source.parent().unwrap().join("optimized");
        let series = destination.join("Series");

        fs::create_dir_all(series.join("Chapter 1")).unwrap();
        fs::create_dir_all(series.join("Chapter 2")).unwrap();
        fs::write(series.join("Chapter 1").join("1.avif"), b"avif-page").unwrap();
        fs::write(series.join("Chapter 2").join("1.jxl"), b"jxl-page").unwrap();

        let report = compact_chapters(&destination);
        assert_eq!(report.packed, 2);
        assert_eq!(report.failed, 0);
        assert!(series.join("Chapter 1.cbz").is_file());
        assert!(series.join("Chapter 2.cbz").is_file());
    }

    #[test]
    fn enriches_comic_info_for_chapter_without_duplicating_existing_tags() {
        let base = "<?xml version='1.0' encoding='UTF-8'?>\r\n<ComicInfo>\r\n  <Series>Sample</Series>\r\n</ComicInfo>";
        let enriched = enrich_comic_info_for_chapter(base, "Chapter 012.5 & Extra", 24);
        assert!(enriched.contains("  <Title>Chapter 012.5 &amp; Extra</Title>\r\n"));
        assert!(enriched.contains("  <Number>12.5</Number>\r\n"));
        assert!(enriched.contains("  <PageCount>24</PageCount>\r\n"));

        // Second pass does not duplicate Title/Number/PageCount
        let second = enrich_comic_info_for_chapter(&enriched, "Chapter 99", 10);
        assert_eq!(second, enriched);
    }

    #[test]
    fn embeds_and_reads_comic_info_in_cbz_and_supports_all_metadata_targets() {
        let source = fixture("metadata-targets");
        let series = source.join("My Series");
        fs::create_dir_all(&series).unwrap();

        let xml = "<?xml version='1.0' encoding='UTF-8'?>\n<ComicInfo>\n  <Series>My Series</Series>\n</ComicInfo>";

        // Komga without .cbz writes staging ComicInfo.xml in series folder
        let staging_res =
            write_series_metadata_files(&series, xml, MetadataTarget::Komga).unwrap();
        assert!(staging_res.wrote_series_xml);
        assert_eq!(staging_res.updated_cbz_count, 0);
        assert!(series.join("ComicInfo.xml").is_file());

        // Create two .cbz files
        let ch1_dir = source.join("tmp-ch1");
        let ch2_dir = source.join("tmp-ch2");
        fs::create_dir_all(&ch1_dir).unwrap();
        fs::create_dir_all(&ch2_dir).unwrap();
        fs::write(ch1_dir.join("01.webp"), b"p1").unwrap();
        fs::write(ch1_dir.join("02.webp"), b"p2").unwrap();
        fs::write(ch2_dir.join("01.webp"), b"p3").unwrap();
        write_archive(&ch1_dir, &series.join("Chapter 1.cbz")).unwrap();
        write_archive(&ch2_dir, &series.join("Chapter 2.cbz")).unwrap();

        // Hybrid writes both root XML and embeds inside every .cbz
        let hybrid_res =
            write_series_metadata_files(&series, xml, MetadataTarget::Hybrid).unwrap();
        assert!(hybrid_res.wrote_series_xml);
        assert_eq!(hybrid_res.updated_cbz_count, 2);
        assert!(hybrid_res.failed_cbz.is_empty());

        let embedded = read_comic_info_from_cbz(&series.join("Chapter 1.cbz")).unwrap();
        assert!(embedded.contains("<Series>My Series</Series>"));
        assert!(embedded.contains("<Number>1</Number>"));
        assert!(embedded.contains("<PageCount>2</PageCount>"));
    }

    #[test]
    fn compact_chapters_with_komga_embeds_xml_and_removes_loose_optimized_xml() {
        let destination = packing_fixture("packing-komga");
        let report = compact_chapters_with_metadata(&destination, MetadataTarget::Komga);

        assert_eq!(report.packed, 2);
        assert_eq!(report.failed, 0);

        let series = destination.join("Series");
        assert!(!series.join("ComicInfo.xml").exists());
        let embedded = read_comic_info_from_cbz(&series.join("Chapter 1.cbz")).unwrap();
        assert!(embedded.contains("<Title>Chapter 1</Title>"));
        assert!(embedded.contains("<Number>1</Number>"));
        assert!(embedded.contains("<PageCount>2</PageCount>"));
    }
}
