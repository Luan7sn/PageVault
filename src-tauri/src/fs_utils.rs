use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Extensions the organizer treats as a loose page, and the ones the library
/// scanner counts. Single source of truth shared by the organizer and scanner.
pub(crate) const PAGE_EXTENSIONS: [&str; 10] = [
    "jpg", "jpeg", "png", "bmp", "webp", "gif", "tif", "tiff", "avif", "jxl",
];

/// Metadata file read and written for each doujinshi in the library.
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

/// Creates a folder only when it is missing: every file of a doujinshi shares the
/// same destination folder, so the recursive creation is needed once at most.
pub(crate) fn create_folder(folder: &Path) -> Result<(), String> {
    if folder.exists() {
        return Ok(());
    }

    fs::create_dir_all(folder)
        .map_err(|e| format!("failed to create '{}': {}", folder.display(), e))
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
    let root = std::env::temp_dir().join("mihon-manager-optimize").join(name);

    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("source")).unwrap();

    root.join("source")
}
