use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Extensions the organizer treats as a loose page, and the ones the library
/// scanner counts. Single source of truth shared by the organizer and scanner.
pub(crate) const PAGE_EXTENSIONS: [&str; 10] = [
    "jpg", "jpeg", "png", "bmp", "webp", "gif", "tif", "tiff", "avif", "jxl",
];

/// Metadata file read and written for each series in the library.
pub(crate) const COMIC_INFO_FILE: &str = "ComicInfo.xml";

/// Zero-allocation extension extraction for ASCII case-insensitive matching.
pub(crate) fn extension_str(path: &Path) -> Option<&str> {
    path.extension().and_then(|ext| ext.to_str())
}

pub(crate) fn has_extension(path: &Path, expected: &str) -> bool {
    extension_str(path).is_some_and(|ext| ext.eq_ignore_ascii_case(expected))
}

pub(crate) fn has_any_extension(path: &Path, allowed: &[&str]) -> bool {
    extension_str(path)
        .is_some_and(|ext| allowed.iter().any(|candidate| ext.eq_ignore_ascii_case(candidate)))
}

/// True when a loose file is a page the organizer has to move into the chapter
/// folder, i.e. every format the reader opens.
pub(crate) fn is_page(path: &Path) -> bool {
    has_any_extension(path, &PAGE_EXTENSIONS)
}

pub(crate) fn folder_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().to_string()
}

/// Natural comparison for file and folder names so `2.jpg` comes before `10.jpg`
/// regardless of zero-padding, matching the frontend scanner.
pub(crate) fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut i, mut j) = (0usize, 0usize);
    let (ab, bb) = (a.as_bytes(), b.as_bytes());

    while i < ab.len() && j < bb.len() {
        if ab[i].is_ascii_digit() && bb[j].is_ascii_digit() {
            let (mut end_i, mut end_j) = (i, j);
            while end_i < ab.len() && ab[end_i].is_ascii_digit() {
                end_i += 1;
            }
            while end_j < bb.len() && bb[end_j].is_ascii_digit() {
                end_j += 1;
            }

            let num_a = &ab[i..end_i];
            let num_b = &bb[j..end_j];
            let trimmed_a = &num_a[num_a.iter().position(|&c| c != b'0').unwrap_or(num_a.len())..];
            let trimmed_b = &num_b[num_b.iter().position(|&c| c != b'0').unwrap_or(num_b.len())..];

            let ord = trimmed_a
                .len()
                .cmp(&trimmed_b.len())
                .then_with(|| trimmed_a.cmp(trimmed_b))
                .then_with(|| num_a.len().cmp(&num_b.len()));

            if ord != std::cmp::Ordering::Equal {
                return ord;
            }

            i = end_i;
            j = end_j;
        } else {
            let ord = ab[i]
                .to_ascii_lowercase()
                .cmp(&bb[j].to_ascii_lowercase());

            if ord != std::cmp::Ordering::Equal {
                return ord;
            }

            i += 1;
            j += 1;
        }
    }

    ab.len().cmp(&bb.len()).then_with(|| a.cmp(b))
}

/// Lists the sub folders of a directory in a deterministic order.
/// A missing directory is not an error: it simply has no entries.
pub(crate) fn directory_entries(path: &Path) -> Result<Vec<PathBuf>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }

    let mut entries: Vec<PathBuf> = fs::read_dir(path)
        .map_err(|e| format!("Failed to read '{}': {}", path.display(), e))?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false))
        .map(|entry| entry.path())
        .collect();

    entries.sort();
    Ok(entries)
}

pub(crate) fn existing_folder_names(path: &Path) -> Result<HashSet<String>, String> {
    Ok(directory_entries(path)?
        .into_iter()
        .map(|entry| folder_name(&entry).to_lowercase())
        .collect())
}

/// Creates a folder only when it is missing: every file of a series shares the
/// same destination folder, so the recursive creation is needed once at most.
pub(crate) fn create_folder(folder: &Path) -> Result<(), String> {
    if folder.exists() {
        return Ok(());
    }

    fs::create_dir_all(folder)
        .map_err(|e| format!("failed to create '{}': {}", folder.display(), e))
}

/// Ensures `dir` exists and opens it in the host OS file manager.
pub(crate) fn open_directory_in_file_manager(dir: &Path, label: &str) -> Result<String, String> {
    fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create {} directory: {}", label, e))?;

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("explorer")
            .arg(dir)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to open {} folder: {}", label, e))?;
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("Failed to open {} folder: {}", label, e))?;
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("Failed to open {} folder: {}", label, e))?;
    }

    Ok(dir.to_string_lossy().to_string())
}

/// Formats an elapsed time the way the script printed it at the end of a run.
pub(crate) fn format_duration(elapsed: std::time::Duration) -> String {
    let total = elapsed.as_secs();
    let (hours, rest) = (total / 3600, total % 3600);
    let (minutes, seconds) = (rest / 60, rest % 60);

    if hours > 0 {
        format!("{}h {}m {}s", hours, minutes, seconds)
    } else if minutes > 0 {
        format!("{}m {}s", minutes, seconds)
    } else {
        format!("{:.2}s", elapsed.as_secs_f64())
    }
}

/// Creates an empty source folder inside the temporary directory for tests.
#[cfg(test)]
pub(crate) fn fixture(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join("pagevault-optimize").join(name);

    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("source")).unwrap();

    root.join("source")
}

/// Recursively sums the byte size of all regular files inside `path` without
/// following symlinks. Returns `0` if `path` does not exist or cannot be read.
pub(crate) fn recursive_dir_size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };

    if meta.file_type().is_symlink() {
        return 0;
    }

    if meta.is_file() {
        return meta.len();
    }

    if !meta.is_dir() {
        return 0;
    }

    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };

    let mut total = 0u64;
    for entry in entries.filter_map(Result::ok) {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            total = total.saturating_add(recursive_dir_size(&entry.path()));
        } else if file_type.is_file() {
            total = total.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
        }
    }

    total
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DroppedPathInfo {
    pub path: String,
    pub target_dir: String,
    pub is_dir: bool,
    pub is_archive_file: bool,
    pub archive_count: usize,
    pub series_count: usize,
}

/// Inspects a folder or archive dropped onto the application window to route
/// it to the right workflow (library scan, extractor, or audit target).
pub(crate) fn inspect_dropped_path(path: &Path) -> Result<DroppedPathInfo, String> {
    if !path.exists() {
        return Err(format!("Dropped path does not exist: {}", path.display()));
    }

    if path.is_file() {
        if has_any_extension(path, &["zip", "cbz"]) {
            let target_dir = path
                .parent()
                .unwrap_or(path)
                .to_string_lossy()
                .to_string();
            return Ok(DroppedPathInfo {
                path: path.to_string_lossy().to_string(),
                target_dir,
                is_dir: false,
                is_archive_file: true,
                archive_count: 1,
                series_count: 0,
            });
        }
        return Err(
            "Unsupported dropped file. Drop a folder or a .zip/.cbz archive.".to_string(),
        );
    }

    if path.is_dir() {
        let archive_count = crate::extractor::count_archives(path)
            .map(|c| c.count)
            .unwrap_or(0);
        let series_count = crate::scanner::scan_library_dir(path)
            .map(|v| v.len())
            .unwrap_or(0);
        let path_str = path.to_string_lossy().to_string();

        return Ok(DroppedPathInfo {
            path: path_str.clone(),
            target_dir: path_str,
            is_dir: true,
            is_archive_file: false,
            archive_count,
            series_count,
        });
    }

    Err("Unsupported dropped path.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recursive_dir_size_sums_nested_files_and_handles_missing_paths() {
        let root = fixture("fs-utils-dir-size");
        assert_eq!(recursive_dir_size(&root.join("missing")), 0);

        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("a.bin"), vec![1u8; 100]).unwrap();
        fs::write(root.join("sub").join("b.bin"), vec![2u8; 250]).unwrap();

        assert_eq!(recursive_dir_size(&root), 350);
        assert_eq!(recursive_dir_size(&root.join("a.bin")), 100);
    }

    #[test]
    fn inspect_dropped_path_classifies_folders_archives_and_invalid_inputs() {
        let root = fixture("fs-utils-drop");
        assert!(inspect_dropped_path(&root.join("missing")).is_err());

        let txt = root.join("notes.txt");
        fs::write(&txt, b"hello").unwrap();
        assert!(inspect_dropped_path(&txt).is_err());

        let cbz = root.join("Chapter 1.cbz");
        fs::write(&cbz, b"zip").unwrap();
        let cbz_info = inspect_dropped_path(&cbz).unwrap();
        assert!(!cbz_info.is_dir);
        assert!(cbz_info.is_archive_file);
        assert_eq!(cbz_info.archive_count, 1);
        assert_eq!(cbz_info.target_dir, root.to_string_lossy());

        let series = root.join("Series A");
        fs::create_dir_all(series.join("Chapter 1")).unwrap();
        fs::write(series.join("Chapter 1").join("01.jpg"), b"img").unwrap();

        let dir_info = inspect_dropped_path(&root).unwrap();
        assert!(dir_info.is_dir);
        assert!(!dir_info.is_archive_file);
        assert_eq!(dir_info.archive_count, 1);
        assert_eq!(dir_info.series_count, 1);
    }
}
