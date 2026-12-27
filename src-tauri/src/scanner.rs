use std::fs;
use std::path::{Path, PathBuf};

use rayon::prelude::*;

use crate::archive;
use crate::fs_utils::{folder_name, has_extension, is_page, natural_cmp, COMIC_INFO_FILE};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterInfo {
    pub name: String,
    pub path: String,
    pub page_count: usize,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesInfo {
    pub name: String,
    pub path: String,
    pub chapters: Vec<ChapterInfo>,
    pub cover_path: Option<String>,
    pub total_pages: usize,
    pub total_bytes: u64,
    pub has_existing_xml: bool,
    pub existing_xml_path: Option<String>,
}

fn is_cover_file(path: &Path, name: &str) -> bool {
    name.as_bytes()
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"cover"))
        && is_page(path)
}

fn is_comic_info_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(COMIC_INFO_FILE))
}

fn scan_cbz_chapter(cbz_path: &Path) -> Option<(ChapterInfo, bool)> {
    let size_bytes = fs::metadata(cbz_path).map(|m| m.len()).unwrap_or(0);
    let file = fs::File::open(cbz_path).ok()?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).ok()?;
    let mut page_count = 0usize;
    let mut has_xml = false;

    for idx in 0..zip.len() {
        let Ok(entry) = zip.by_index(idx) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let name = entry.name();
        let file_name = name.rsplit(['/', '\\']).next().unwrap_or(name);
        if file_name.eq_ignore_ascii_case(COMIC_INFO_FILE) {
            has_xml = true;
        } else if is_page(Path::new(name)) {
            page_count += 1;
        }
    }

    let chapter_name = cbz_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| folder_name(cbz_path));

    Some((
        ChapterInfo {
            name: chapter_name,
            path: cbz_path.to_string_lossy().to_string(),
            page_count,
            size_bytes,
        },
        has_xml,
    ))
}
fn scan_chapter_dir(chapter_path: &Path) -> Option<ChapterInfo> {
    let entries = match fs::read_dir(chapter_path) {
        Ok(entries) => entries,
        Err(error) => {
            log::error!("Error scanning chapter '{}': {}", chapter_path.display(), error);
            return None;
        }
    };

    let mut page_count = 0usize;
    let mut size_bytes = 0u64;
    for entry in entries.filter_map(Result::ok) {
        if entry.file_type().map(|kind| kind.is_file()).unwrap_or(false) {
            size_bytes = size_bytes.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
            if is_page(&entry.path()) {
                page_count += 1;
            }
        }
    }

    Some(ChapterInfo {
        name: folder_name(chapter_path),
        path: chapter_path.to_string_lossy().to_string(),
        page_count,
        size_bytes,
    })
}

pub(crate) fn scan_series_dir(series_path: &Path) -> Option<SeriesInfo> {
    let entries = match fs::read_dir(series_path) {
        Ok(entries) => entries,
        Err(error) => {
            log::error!(
                "Error scanning series '{}': {}",
                series_path.display(),
                error
            );
            return None;
        }
    };

    let mut total_pages = 0usize;
    let mut total_bytes = 0u64;
    let mut cover_path: Option<String> = None;
    let mut chapters: Vec<ChapterInfo> = Vec::new();
    let mut has_existing_xml = false;
    let mut existing_xml_path: Option<String> = None;
    let mut cbz_xml_candidates: Vec<String> = Vec::new();

    for entry in entries.filter_map(Result::ok) {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let entry_path = entry.path();

        if kind.is_dir() {
            if let Some(chapter) = scan_chapter_dir(&entry_path) {
                total_pages += chapter.page_count;
                total_bytes = total_bytes.saturating_add(chapter.size_bytes);
                chapters.push(chapter);
            }
        } else if kind.is_file() {
            let name = folder_name(&entry_path);

            if is_cover_file(&entry_path, &name) {
                let candidate = entry_path.to_string_lossy().to_string();
                let replace = cover_path
                    .as_ref()
                    .is_none_or(|current| natural_cmp(&candidate, current) == std::cmp::Ordering::Less);
                if replace {
                    cover_path = Some(candidate);
                }
            }

            if name.eq_ignore_ascii_case(COMIC_INFO_FILE) {
                has_existing_xml = true;
                existing_xml_path = Some(entry_path.to_string_lossy().to_string());
                total_bytes = total_bytes.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
            } else if has_extension(&entry_path, "cbz") {
                if let Some((chapter, cbz_has_xml)) = scan_cbz_chapter(&entry_path) {
                    total_pages += chapter.page_count;
                    total_bytes = total_bytes.saturating_add(chapter.size_bytes);
                    if cbz_has_xml {
                        cbz_xml_candidates.push(chapter.path.clone());
                    }
                    chapters.push(chapter);
                }
            } else {
                total_bytes = total_bytes.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
            }
        }
    }

    if !has_existing_xml && !cbz_xml_candidates.is_empty() {
        cbz_xml_candidates.sort_by(|a, b| natural_cmp(a, b));
        has_existing_xml = true;
        existing_xml_path = cbz_xml_candidates.into_iter().next();
    }

    if chapters.is_empty() {
        log::warn!("No chapters found in: {}", series_path.display());
        return None;
    }

    chapters.sort_by(|a, b| natural_cmp(&a.name, &b.name));

    Some(SeriesInfo {
        name: folder_name(series_path),
        path: series_path.to_string_lossy().to_string(),
        chapters,
        cover_path,
        total_pages,
        total_bytes,
        has_existing_xml,
        existing_xml_path,
    })
}

pub(crate) fn scan_library_dir(dir_path: &Path) -> Result<Vec<SeriesInfo>, String> {
    let entries = fs::read_dir(dir_path)
        .map_err(|e| format!("Failed to read '{}': {}", dir_path.display(), e))?;

    let subfolders: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false))
        .map(|entry| entry.path())
        .collect();

    let mut series: Vec<SeriesInfo> = subfolders
        .par_iter()
        .filter_map(|folder| scan_series_dir(folder))
        .collect();

    series.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    Ok(series)
}

pub(crate) fn read_comic_info_file(path: &Path) -> Result<String, String> {
    if has_extension(path, "cbz") {
        return archive::read_comic_info_from_cbz(path);
    }

    if !is_comic_info_path(path) {
        return Err("Only ComicInfo.xml files can be read.".to_string());
    }

    fs::read_to_string(path).map_err(|e| format!("Failed to read '{}': {}", path.display(), e))
}

pub(crate) fn write_comic_info_file(path: &Path, content: &str) -> Result<(), String> {
    if !is_comic_info_path(path) {
        return Err("Only ComicInfo.xml files can be written.".to_string());
    }

    fs::write(path, content).map_err(|e| format!("Failed to write '{}': {}", path.display(), e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_utils::fixture;

    #[test]
    fn scans_library_in_parallel_with_natural_order_and_all_page_extensions() {
        let library = fixture("scan-library-parallel");

        // Series 10 (1 chapter, 2 pages: .avif and .PNG, no cover, no xml)
        let series10 = library.join("Series 10");
        fs::create_dir_all(series10.join("Chapter 1")).unwrap();
        fs::write(series10.join("Chapter 1").join("01.avif"), b"a").unwrap();
        fs::write(series10.join("Chapter 1").join("02.PNG"), b"p").unwrap();
        fs::write(series10.join("Chapter 1").join("notes.txt"), b"ignore").unwrap();

        // Series 2 (2 chapters in reverse numeric order, cover + case-insensitive ComicInfo)
        let series2 = library.join("Series 2");
        fs::create_dir_all(series2.join("Chapter 10")).unwrap();
        fs::create_dir_all(series2.join("Chapter 2")).unwrap();
        fs::write(series2.join("Chapter 2").join("1.jxl"), b"j").unwrap();
        fs::write(series2.join("Chapter 10").join("1.webp"), b"w").unwrap();
        fs::write(series2.join("Chapter 10").join("2.jpg"), b"k").unwrap();
        fs::write(series2.join("cover.webp"), b"cover").unwrap();
        fs::write(series2.join("comicinfo.xml"), b"<ComicInfo/>").unwrap();

        // Folder without chapter subdirectories must be skipped, and Unicode cover prefix is safe.
        let empty_series = library.join("Empty Series");
        fs::create_dir_all(&empty_series).unwrap();
        fs::write(empty_series.join("cover.jpg"), b"c").unwrap();
        fs::write(empty_series.join("日本語カバー.jpg"), b"u").unwrap();

        let scanned = scan_library_dir(&library).unwrap();
        assert_eq!(scanned.len(), 2);

        assert_eq!(scanned[0].name, "Series 2");
        assert_eq!(scanned[0].total_pages, 3);
        assert!(scanned[0].has_existing_xml);
        assert!(scanned[0].existing_xml_path.is_some());
        assert!(scanned[0].cover_path.as_deref().is_some_and(|p| p.ends_with("cover.webp")));
        assert_eq!(
            scanned[0].chapters.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            vec!["Chapter 2", "Chapter 10"]
        );
        assert_eq!(scanned[0].chapters[0].page_count, 1);
        assert_eq!(scanned[0].chapters[0].size_bytes, 1);
        assert_eq!(scanned[0].chapters[1].page_count, 2);
        assert_eq!(scanned[0].chapters[1].size_bytes, 2);
        // 3 pages (3 bytes) + cover.webp (5 bytes) + comicinfo.xml (12 bytes)
        assert_eq!(scanned[0].total_bytes, 20);

        assert_eq!(scanned[1].name, "Series 10");
        assert_eq!(scanned[1].total_pages, 2);
        assert_eq!(scanned[1].total_bytes, 8);
        assert!(!scanned[1].has_existing_xml);
        assert_eq!(scanned[1].cover_path, None);

        let missing = library.join("does-not-exist");
        assert!(scan_library_dir(&missing).is_err());
    }

    #[test]
    fn scans_single_series_and_handles_missing_chapters() {
        let root = fixture("scan-single-series");
        let entry = root.join("Single Entry");
        fs::create_dir_all(entry.join("Chapter 1")).unwrap();
        fs::write(entry.join("Chapter 1").join("01.webp"), b"w").unwrap();

        let initial = scan_series_dir(&entry).unwrap();
        assert!(!initial.has_existing_xml);
        assert_eq!(initial.total_pages, 1);

        fs::write(entry.join("ComicInfo.xml"), b"<ComicInfo/>").unwrap();
        let updated = scan_series_dir(&entry).unwrap();
        assert!(updated.has_existing_xml);

        let no_chapters = root.join("No Chapters");
        fs::create_dir_all(&no_chapters).unwrap();
        assert!(scan_series_dir(&no_chapters).is_none());
    }

    #[test]
    fn reads_and_writes_comic_info_and_rejects_other_files() {
        let root = fixture("comic-info-io");
        let xml_path = root.join("ComicInfo.xml");
        let lower_xml_path = root.join("comicinfo.xml");
        let other_path = root.join("notes.txt");
        let sample = "<?xml version='1.0' encoding='UTF-8'?>\r\n<ComicInfo><Series>Teste 日本語</Series></ComicInfo>";

        write_comic_info_file(&xml_path, sample).unwrap();
        assert_eq!(read_comic_info_file(&xml_path).unwrap(), sample);

        write_comic_info_file(&lower_xml_path, sample).unwrap();
        assert_eq!(read_comic_info_file(&lower_xml_path).unwrap(), sample);

        assert!(write_comic_info_file(&other_path, "nope").is_err());
        assert!(read_comic_info_file(&other_path).is_err());
    }

    #[test]
    fn scans_komga_cbz_only_series_and_reads_embedded_comic_info() {
        use std::io::Write;
        let root = fixture("scan-komga-cbz");
        let series = root.join("Komga Series");
        fs::create_dir_all(&series).unwrap();

        let cbz_path = series.join("Chapter 1.cbz");
        let file = fs::File::create(&cbz_path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file("01.webp", opts).unwrap();
        zip.write_all(b"page1").unwrap();
        zip.start_file("02.webp", opts).unwrap();
        zip.write_all(b"page2").unwrap();
        zip.start_file("ComicInfo.xml", opts).unwrap();
        zip.write_all(b"<ComicInfo><Series>Komga Series</Series></ComicInfo>")
            .unwrap();
        zip.finish().unwrap();

        let scanned = scan_series_dir(&series).unwrap();
        assert_eq!(scanned.chapters.len(), 1);
        assert_eq!(scanned.chapters[0].name, "Chapter 1");
        assert_eq!(scanned.total_pages, 2);
        assert!(scanned.chapters[0].size_bytes > 0);
        assert_eq!(scanned.total_bytes, scanned.chapters[0].size_bytes);
        assert!(scanned.has_existing_xml);
        assert_eq!(
            scanned.existing_xml_path.as_deref(),
            Some(cbz_path.to_string_lossy().as_ref())
        );

        let xml = read_comic_info_file(&cbz_path).unwrap();
        assert!(xml.contains("<Series>Komga Series</Series>"));
    }
}
