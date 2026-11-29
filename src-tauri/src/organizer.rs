use std::fs;
use std::path::{Path, PathBuf};

use tauri::AppHandle;

use crate::commands::{emit_progress, emit_progress_done};
use crate::fs_utils::{directory_entries, folder_name, is_page, natural_cmp};
use crate::settings;

const ORGANIZE_EVENT: &str = "organize-progress";

pub(crate) fn organize(app: AppHandle) -> Result<String, String> {
    let settings = settings::load(&app);
    let organizer_path = PathBuf::from(&settings.organizer_path);
    let library_path = PathBuf::from(&settings.library_path);

    if !organizer_path.exists() {
        return Err(format!(
            "The organizer folder does not exist: {}",
            organizer_path.display()
        ));
    }

    fs::create_dir_all(&library_path)
        .map_err(|e| format!("Failed to create '{}': {}", library_path.display(), e))?;

    let entries = directory_entries(&organizer_path)?;
    let total = entries.len();

    if total == 0 {
        return Err("No folders found in the organizer folder.".to_string());
    }

    let mut organized = 0usize;
    let mut failures: Vec<String> = Vec::new();

    for (index, folder_path) in entries.iter().enumerate() {
        let name = folder_name(folder_path);

        emit_progress(
            &app,
            ORGANIZE_EVENT,
            index + 1,
            total,
            &format!("Organizing: {} ({}/{})", name, index + 1, total),
        );

        if let Err(error) = organize_single_folder(folder_path) {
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

/// Moves a folder, falling back to recursive copy + delete when `source` and
/// `destination` live on different drives or filesystems.
fn move_folder(source: &Path, destination: &Path) -> std::io::Result<()> {
    match fs::rename(source, destination) {
        Ok(()) => Ok(()),
        Err(error)
            if error.kind() == std::io::ErrorKind::CrossesDevices
                || error.raw_os_error() == Some(17) =>
        {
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
        return format!("Done! {} doujinshi organized successfully.", organized);
    }

    format!(
        "Done! {} doujinshi organized successfully.\n\n{} folder(s) could not be moved:\n{}",
        organized,
        failures.len(),
        failures.join("\n")
    )
}

/// Creates the cover and the "Chapter 1" folder of a single doujinshi, then
/// moves the loose images into the chapter folder.
fn organize_single_folder(folder_path: &Path) -> Result<(), String> {
    let mut images: Vec<PathBuf> = Vec::new();
    let mut cover_exists = false;

    let entries = fs::read_dir(folder_path)
        .map_err(|e| format!("failed to read the folder: {}", e))?;

    for entry in entries {
        let entry = entry.map_err(|e| format!("failed to read an entry: {}", e))?;
        let path = entry.path();

        if !path.is_file() || !is_page(&path) {
            continue;
        }

        if folder_name(&path).to_lowercase().starts_with("cover") {
            cover_exists = true;
            continue;
        }

        images.push(path);
    }

    if images.is_empty() {
        return Err("no images found".to_string());
    }

    images.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));

    if !cover_exists {
        let first_image = &images[0];
        let extension = first_image.extension().unwrap_or_default().to_string_lossy().to_string();
        let cover_path = folder_path.join(format!("cover.{}", extension));

        fs::copy(first_image, &cover_path)
            .map_err(|e| format!("failed to create the cover: {}", e))?;
    }

    let chapter_path = folder_path.join("Chapter 1");
    fs::create_dir_all(&chapter_path)
        .map_err(|e| format!("failed to create the 'Chapter 1' folder: {}", e))?;

    for image_path in &images {
        let file_name = image_path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let destination = chapter_path.join(&file_name);

        if destination.exists() {
            continue;
        }

        fs::rename(image_path, &destination)
            .map_err(|e| format!("failed to move '{}': {}", file_name, e))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_utils::fixture;

    #[test]
    fn natural_sort_picks_page_2_before_page_10_as_cover() {
        let source = fixture("natural-cover");

        fs::write(source.join("10.jpg"), b"page-ten").unwrap();
        fs::write(source.join("2.jpg"), b"page-two").unwrap();

        organize_single_folder(&source).unwrap();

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
}
