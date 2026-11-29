use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use rayon::prelude::*;

use crate::fs_utils::{folder_name, has_any_extension, has_extension, natural_cmp};

/// Extensions that make a folder a chapter when the packing phase decides whether
/// it has anything to archive.
const CHAPTER_PAGE_EXTENSIONS: [&str; 6] = ["webp", "jpg", "jpeg", "png", "avif", "jxl"];

/// What the packing phase did, which is what the summary reports.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Compaction {
    pub(crate) packed: usize,
    pub(crate) failed: usize,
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

/// Packs every chapter folder of the optimized library into a `.cbz` next to it,
/// exactly like `converter_pastas_para_cbz` did: a folder that holds sub folders
/// is a series and is left alone, while a folder full of pages and without
/// children becomes `Folder.cbz` and the folder itself is deleted.
pub(crate) fn compact_chapters(optimized_path: &Path) -> Compaction {
    let folders = chapter_folders(optimized_path);

    if folders.is_empty() {
        return Compaction::default();
    }

    // Deflate is CPU bound and the folders are leaves, so no two of them touch
    // the same files and they can be packed in parallel.
    let packed = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);

    folders.par_iter().for_each(|folder| match pack_folder(folder) {
        Ok(()) => {
            packed.fetch_add(1, Ordering::Relaxed);
        }
        Err(error) => {
            failed.fetch_add(1, Ordering::Relaxed);
            log::error!("{}", error);
        }
    });

    Compaction {
        packed: packed.load(Ordering::Relaxed),
        failed: failed.load(Ordering::Relaxed),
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
fn pack_folder(folder: &Path) -> Result<(), String> {
    let name = folder_name(folder);
    let parent = folder
        .parent()
        .ok_or_else(|| format!("'{}' has no parent folder", folder.display()))?;
    let archive = parent.join(format!("{}.cbz", name));
    let staging = parent.join(format!("{}.zip", name));

    // The archive is written under its `.zip` name first, so a failure in the
    // middle cannot destroy the `.cbz` a previous run left behind.
    write_archive(folder, &staging)?;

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
fn write_archive(folder: &Path, path: &Path) -> Result<(), String> {
    let file = fs::File::create(path)
        .map_err(|e| format!("failed to create '{}': {}", path.display(), e))?;
    let mut writer = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored);

    let entries = fs::read_dir(folder)
        .map_err(|e| format!("failed to read '{}': {}", folder.display(), e))?;

    let mut files: Vec<PathBuf> = Vec::new();

    for entry in entries {
        let entry = entry.map_err(|e| format!("failed to read an entry: {}", e))?;

        if entry.file_type().map(|kind| kind.is_file()).unwrap_or(false) {
            files.push(entry.path());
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
}
