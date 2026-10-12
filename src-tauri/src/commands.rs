use std::borrow::Cow;
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use fast_image_resize as fir;
use fast_image_resize::IntoImageView;
use rayon::prelude::*;
use tauri::{AppHandle, Emitter};

use crate::settings;

/// Extensions the optimizer converts, i.e. the list the original script used.
/// Anything else (a GIF, a `.tif`, a `ComicInfo.xml`) is copied with its own
/// name, which is what `processar_uma_imagem` did for a name outside its list.
const CONVERTIBLE_EXTENSIONS: [&str; 6] = ["jpg", "jpeg", "png", "bmp", "tiff", "webp"];
/// Extensions the organizer treats as a loose page, and the ones the library
/// scanner counts. Kept in sync with `IMAGE_EXTENSIONS` in
/// `src/composables/useDirectoryScan.ts`, so the badge the user sees matches the
/// files the organizer moves.
const PAGE_EXTENSIONS: [&str; 8] = ["jpg", "jpeg", "png", "bmp", "webp", "gif", "tif", "tiff"];
/// Extensions that make a folder a chapter when the packing phase decides whether
/// it has anything to archive. Kept exactly as the script had it, so a folder
/// holding only a `.bmp` (or a `.gif`) is left alone.
const CHAPTER_PAGE_EXTENSIONS: [&str; 4] = ["webp", "jpg", "jpeg", "png"];
/// Name of the file written inside the optimized folder with the signature of the
/// policy that produced its contents. A run with different settings (or an older
/// build) sees the mismatch and redoes the folders instead of skipping them.
const POLICY_FILE: &str = ".optimize-policy";
/// Name of the file that records which doujinshi a run has already finished, so a
/// run interrupted halfway can be resumed instead of starting over. Its first line
/// is the policy signature, and the folders of another policy are dropped.
const DONE_FILE: &str = ".optimize-done";
/// Minimum interval between two progress events, to avoid flooding the webview.
const PROGRESS_INTERVAL_MS: u64 = 100;

const ORGANIZE_EVENT: &str = "organize-progress";
const OPTIMIZE_EVENT: &str = "optimize-progress";

#[derive(Clone, serde::Serialize)]
pub struct ProgressEvent {
    pub current: usize,
    pub total: usize,
    pub message: String,
    pub done: bool,
}

#[derive(Clone, serde::Serialize)]
pub struct OrganizerCount {
    pub count: usize,
}

#[derive(Clone, serde::Serialize)]
pub struct OptimizeCount {
    pub pending: usize,
    pub total: usize,
}

/// The files one doujinshi still has to process, under the name of its folder.
type FolderTasks = (String, Vec<(PathBuf, PathBuf)>);

/// Resize and encoder policy of a run, read from the stored settings so the user
/// can retune it without rebuilding the app.
#[derive(Clone, Copy, Debug, PartialEq)]
struct OptimizeOptions {
    max_width: u32,
    quality: f32,
    /// Effort of the lossy encoder, 0 (fastest) to 6 (slowest and smallest).
    ///
    /// It is part of `signature`, because another effort produces another file: the
    /// folders of the optimized library have to be rebuilt for it.
    method: i32,
    /// Packs the chapter folders of the optimized library into `.cbz` archives
    /// after the conversion, which is what the script did unconditionally.
    ///
    /// It is deliberately left out of `signature`: packing only rearranges files
    /// a run already produced, so turning it on or off must not force the pages
    /// to be encoded again.
    compact_cbz: bool,
}

impl OptimizeOptions {
    fn from_settings(settings: &settings::Settings) -> Self {
        Self {
            max_width: settings.max_width,
            quality: settings.webp_quality,
            method: settings.webp_method,
            compact_cbz: settings.compact_cbz,
        }
    }

    /// Identifies the encoder policy in a readable way. The signature is stored in
    /// the optimized folder, so changing the width, the quality or the effort is
    /// enough to have the whole folder rebuilt with the new values.
    fn signature(&self) -> String {
        format!("w{}-q{}-m{}", self.max_width, self.quality, self.method)
    }
}

/// What the optimizer did with one file, which is what the summary counts.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ProcessingOutcome {
    /// The image was encoded to WebP, whatever the size of the result: the
    /// original script always wrote the `.webp` it had just encoded.
    Converted,
    /// A page whose own file was already the better version (a lossy WebP that
    /// the cap would not touch) was copied under its own name, so the second
    /// generation is never paid for.
    Kept,
    /// A file outside the convertible list (`ComicInfo.xml`, a GIF, a `.tif`)
    /// was copied under its own name.
    Copied,
    /// The destination already held that copy.
    Skipped,
}

/// 8-bit pixel buffer in the interleaved layout libwebp expects, plus its
/// dimensions and whether it carries an alpha channel.
struct EncoderInput {
    data: Vec<u8>,
    width: u32,
    height: u32,
    alpha: bool,
}

/// True when the optimizer converts the file, i.e. when its extension is in the
/// list the original script used.
fn is_convertible(path: &Path) -> bool {
    CONVERTIBLE_EXTENSIONS.contains(&lowercase_extension(path).as_str())
}

/// True when a loose file is a page the organizer has to move into the chapter
/// folder, i.e. every format the reader opens.
fn is_page(path: &Path) -> bool {
    PAGE_EXTENSIONS.contains(&lowercase_extension(path).as_str())
}

/// Extension of a path, lowercased, for the checks that only look at the name.
fn lowercase_extension(path: &Path) -> String {
    path.extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_lowercase()
}

/// True when a folder holds at least one page, i.e. when packing it into a
/// `.cbz` makes sense.
fn holds_pages(entries: &[fs::DirEntry]) -> bool {
    entries.iter().any(|entry| {
        entry.file_type().map(|kind| kind.is_file()).unwrap_or(false)
            && CHAPTER_PAGE_EXTENSIONS.contains(&lowercase_extension(&entry.path()).as_str())
    })
}

/// True when a folder holds a `.cbz`, which means an earlier run already packed a
/// chapter inside it. Such a folder is a series and is never packed itself: that
/// is what keeps a second run from turning `<series>/cover.webp` into a nested
/// `<series>.cbz`, the way the `topdown=False` walk of the original script did.
fn holds_archive(entries: &[fs::DirEntry]) -> bool {
    entries
        .iter()
        .any(|entry| lowercase_extension(&entry.path()) == "cbz")
}

fn folder_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().to_string()
}

/// Lists the sub folders of a directory in a deterministic order.
/// A missing directory is not an error: it simply has no entries.
fn directory_entries(path: &Path) -> Result<Vec<PathBuf>, String> {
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

fn existing_folder_names(path: &Path) -> Result<HashSet<String>, String> {
    Ok(directory_entries(path)?
        .into_iter()
        .map(|entry| folder_name(&entry).to_lowercase())
        .collect())
}

fn emit_progress(app: &AppHandle, event: &str, current: usize, total: usize, message: &str) {
    let _ = app.emit(
        event,
        ProgressEvent {
            current,
            total,
            message: message.to_string(),
            done: false,
        },
    );
}

fn emit_progress_done(app: &AppHandle, event: &str, current: usize, total: usize, message: &str) {
    let _ = app.emit(
        event,
        ProgressEvent {
            current,
            total,
            message: message.to_string(),
            done: true,
        },
    );
}

/// Counts the sub folders waiting in the organizer folder.
#[tauri::command]
pub fn count_organizer_folders(app: AppHandle) -> Result<OrganizerCount, String> {
    let settings = settings::load(&app);
    let count = directory_entries(Path::new(&settings.organizer_path))?.len();

    Ok(OrganizerCount { count })
}

/// Counts how many doujinshi still need to be optimized, i.e. the library
/// folders without a counterpart in the optimized folder. When the optimized
/// folder was produced with other settings, every folder counts as pending,
/// because the next run rebuilds all of them.
#[tauri::command]
pub fn count_pending_optimizations(app: AppHandle) -> Result<OptimizeCount, String> {
    let settings = settings::load(&app);
    let library_entries = directory_entries(Path::new(&settings.library_path))?;

    Ok(OptimizeCount {
        total: library_entries.len(),
        pending: pending_folders(&settings, &library_entries).len(),
    })
}

/// Sub folders of `optimized_path` that already hold the output of the current
/// policy. A stale (or missing) policy marker makes the whole folder pending
/// again, so the counter and the next run agree.
fn current_optimized_folders(
    settings: &settings::Settings,
    options: &OptimizeOptions,
) -> Result<HashSet<String>, String> {
    let optimized_path = Path::new(&settings.optimized_path);

    if policy_is_current(optimized_path, options) {
        existing_folder_names(optimized_path)
    } else {
        Ok(HashSet::new())
    }
}

/// Library folders that still have to be processed.
fn pending_folders(settings: &settings::Settings, library_entries: &[PathBuf]) -> Vec<PathBuf> {
    let options = OptimizeOptions::from_settings(settings);
    let already_optimized = current_optimized_folders(settings, &options).unwrap_or_default();

    library_entries
        .iter()
        .filter(|entry| !already_optimized.contains(&folder_name(entry).to_lowercase()))
        .cloned()
        .collect()
}

/// Organizes every folder of the organizer folder and moves it to the library.
/// The heavy file system work runs on a blocking thread so the async runtime and
/// the other commands stay responsive.
#[tauri::command]
pub async fn run_organize(app: AppHandle) -> Result<String, String> {
    let handle = app.clone();

    tauri::async_runtime::spawn_blocking(move || organize(handle))
        .await
        .map_err(|e| format!("The organizer task failed: {}", e))?
}

fn organize(app: AppHandle) -> Result<String, String> {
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

        if let Err(error) = fs::rename(folder_path, &destination) {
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

    images.sort();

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

/// Optimizes every image of the library into the optimized folder, in parallel.
///
/// Folders already present in the optimized folder are skipped, unless the
/// optimized folder was produced with another policy (see `POLICY_FILE`), in
/// which case every folder is rebuilt with the current settings.
#[tauri::command]
pub async fn run_optimize(app: AppHandle) -> Result<String, String> {
    let handle = app.clone();

    tauri::async_runtime::spawn_blocking(move || optimize(handle))
        .await
        .map_err(|e| format!("The optimization task failed: {}", e))?
}

fn optimize(app: AppHandle) -> Result<String, String> {
    // The clock starts before the folders are mapped, the way the script timed a
    // run: mapping a library with tens of thousands of files is not free.
    let started = Instant::now();
    let settings = settings::load(&app);
    let options = OptimizeOptions::from_settings(&settings);
    let library_path = PathBuf::from(&settings.library_path);
    let optimized_path = PathBuf::from(&settings.optimized_path);

    if !library_path.exists() {
        return Err(format!(
            "The library folder does not exist: {}",
            library_path.display()
        ));
    }

    let entries = directory_entries(&library_path)?;
    let total_folders = entries.len();

    if total_folders == 0 {
        return Err("No doujinshi found in the library folder.".to_string());
    }

    let already_optimized = current_optimized_folders(&settings, &options)?;
    // Doujinshi a run that was interrupted had already finished: rebuilding them
    // would throw hours of work away.
    let finished = read_done_folders(&optimized_path, &options);

    // Step 1: collect every file that needs to be copied or converted. The
    // folders are walked in parallel because a single walk is dominated by
    // syscall latency, especially on spinning disks and network shares.
    let folders: Vec<(String, PathBuf, PathBuf)> = entries
        .iter()
        .filter_map(|path| {
            let name = folder_name(path);
            let key = name.to_lowercase();

            if already_optimized.contains(&key) || finished.contains(&key) {
                None
            } else {
                Some((name.clone(), path.clone(), optimized_path.join(name)))
            }
        })
        .collect();

    let skipped_folders = total_folders - folders.len();

    let collected: Result<Vec<FolderTasks>, String> = folders
        .par_iter()
        .map(|(name, source, destination)| {
            collect_tasks(source, destination)
                .map(|tasks| (name.clone(), tasks))
                .map_err(|e| format!("Failed to list the files of '{}': {}", name, e))
        })
        .collect();

    let per_folder = collected?;

    // The tasks stay one flat list, so a thread never sits idle waiting for the
    // smallest folder to end; each task carries the index of its folder, which is
    // what marks the folder as finished once its last file is written.
    let mut tasks: Vec<(usize, PathBuf, PathBuf)> = Vec::new();

    for (index, (_, files)) in per_folder.iter().enumerate() {
        for (file, folder) in files {
            tasks.push((index, file.clone(), folder.clone()));
        }
    }

    if tasks.is_empty() {
        // The pages were already converted by an earlier run, but its chapters
        // may still be folders: packing is idempotent, so it runs whenever the
        // settings ask for it.
        let compaction = pack_when_requested(&app, &optimized_path, &options, 0, 0);

        discard_done_log(&optimized_path);
        write_policy(&optimized_path, &options);

        let summary = format!(
            "Nothing to do: the {} doujinshi in the library are already optimized{}.",
            skipped_folders,
            compaction_summary(&compaction)
        );
        emit_progress_done(&app, OPTIMIZE_EVENT, 0, 0, &summary);
        return Ok(summary);
    }

    // Every destination folder exists before the first page is written, the way
    // the script created them while mapping the library. A folder whose files all
    // fail therefore ends up empty instead of missing.
    create_destination_folders(&tasks);

    let task_total = tasks.len();

    emit_progress(
        &app,
        OPTIMIZE_EVENT,
        0,
        task_total,
        &format!(
            "Processing {} file(s) on {} threads...",
            task_total,
            rayon::current_num_threads()
        ),
    );

    // Step 2: process the files in parallel, reporting the progress at most once
    // every PROGRESS_INTERVAL_MS to keep the webview responsive.
    let converted = AtomicUsize::new(0);
    let kept = AtomicUsize::new(0);
    let copied = AtomicUsize::new(0);
    let skipped = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let processed = AtomicUsize::new(0);
    // Milliseconds elapsed when the last progress event was sent. A plain atomic
    // beats a mutex here: many threads finish at the same time and only the one
    // that wins the compare-and-swap reports.
    let last_emit = AtomicU64::new(0);

    let remaining: Vec<AtomicUsize> = per_folder
        .iter()
        .map(|(_, files)| AtomicUsize::new(files.len()))
        .collect();
    let done_log = open_done_log(&optimized_path, &options)?;

    tasks
        .par_iter()
        .for_each(|(index, source, destination_folder)| {
        match process_file(source, destination_folder, &options) {
            Ok(ProcessingOutcome::Converted) => {
                converted.fetch_add(1, Ordering::Relaxed);
            }
            Ok(ProcessingOutcome::Kept) => {
                kept.fetch_add(1, Ordering::Relaxed);
            }
            Ok(ProcessingOutcome::Copied) => {
                copied.fetch_add(1, Ordering::Relaxed);
            }
            Ok(ProcessingOutcome::Skipped) => {
                skipped.fetch_add(1, Ordering::Relaxed);
            }
            Err(error) => {
                failed.fetch_add(1, Ordering::Relaxed);
                // The summary only counts the failures; the log file is where the
                // reason of each one is kept, which is what the message shown at
                // the end of the run points the user to.
                log::error!("{}", error);
            }
        }

        let done = processed.fetch_add(1, Ordering::Relaxed) + 1;

        let elapsed_ms = started.elapsed().as_millis() as u64;
        let reported_ms = last_emit.load(Ordering::Relaxed);
        let should_emit = elapsed_ms.saturating_sub(reported_ms) >= PROGRESS_INTERVAL_MS
            && last_emit
                .compare_exchange(reported_ms, elapsed_ms, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok();

        if should_emit {
            emit_progress(
                &app,
                OPTIMIZE_EVENT,
                done,
                task_total,
                &format!(
                    "Optimizing: {} ({}/{})",
                    progress_label(source),
                    done,
                    task_total
                ),
            );
        }

        // The last file of a doujinshi marks it as finished: that is the line a run
        // interrupted later on reads before starting over.
        if remaining[*index].fetch_sub(1, Ordering::Relaxed) == 1 {
            done_log.record(&per_folder[*index].0);
        }
    });

    let converted_count = converted.load(Ordering::Relaxed);
    let kept_count = kept.load(Ordering::Relaxed);
    let copied_count = copied.load(Ordering::Relaxed);
    let skipped_count = skipped.load(Ordering::Relaxed);
    let failed_count = failed.load(Ordering::Relaxed);
    let optimized_folders = total_folders - skipped_folders;

    // The chapters are packed after every page was converted, exactly like the
    // script compacted them before printing the total time.
    let compaction = pack_when_requested(&app, &optimized_path, &options, task_total, task_total);

    // Every doujinshi is written and packed, so the resume log has nothing left to
    // say: the policy marker written below is what the next run reads.
    done_log.discard();

    // The optimized folder now holds the output of the policy of this run, which
    // is what the next run reads before skipping a folder.
    write_policy(&optimized_path, &options);

    let mut summary = format!(
        "Done! {} doujinshi optimized: {} image(s) converted to WebP{}",
        optimized_folders,
        converted_count,
        compaction_summary(&compaction)
    );

    if kept_count > 0 {
        summary.push_str(&format!(
            ", {} page(s) kept as they were (re-encoding would pay less than 3%)",
            kept_count
        ));
    }

    if copied_count > 0 {
        summary.push_str(&format!(", {} file(s) copied as they were", copied_count));
    }

    if skipped_count > 0 {
        summary.push_str(&format!(
            ", {} file(s) already in the optimized folder",
            skipped_count
        ));
    }

    if skipped_folders > 0 {
        summary.push_str(&format!(" ({} doujinshi already optimized)", skipped_folders));
    }

    summary.push_str(&format!(" in {}.", format_duration(started.elapsed())));

    if failed_count > 0 {
        summary.push_str(&format!(
            "\n\n{} file(s) could not be processed, check the log for the details.",
            failed_count
        ));
    }

    emit_progress_done(&app, OPTIMIZE_EVENT, task_total, task_total, &summary);

    Ok(summary)
}

/// Lists every file of a folder, recursively, paired with the destination folder
/// that must hold it.
fn collect_tasks(source: &Path, destination: &Path) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let mut tasks: Vec<(PathBuf, PathBuf)> = Vec::new();
    collect_tasks_into(source, destination, &mut tasks)?;

    Ok(tasks)
}

/// Same as [`collect_tasks`], but appending to an already filled list.
fn collect_tasks_into(
    source: &Path,
    destination: &Path,
    tasks: &mut Vec<(PathBuf, PathBuf)>,
) -> Result<(), String> {
    let entries = fs::read_dir(source)
        .map_err(|e| format!("failed to read '{}': {}", source.display(), e))?;

    for entry in entries {
        let entry = entry.map_err(|e| format!("failed to read an entry: {}", e))?;
        let source_path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|e| format!("failed to inspect '{}': {}", source_path.display(), e))?;

        // The kind of a directory entry comes from the listing itself, which
        // saves two metadata calls per file. Symlinks and junctions still have
        // to be followed, so they keep the slower path.
        let (is_dir, is_file) = if file_type.is_symlink() {
            (source_path.is_dir(), source_path.is_file())
        } else {
            (file_type.is_dir(), file_type.is_file())
        };

        if is_dir {
            let sub_destination = destination.join(entry.file_name());
            collect_tasks_into(&source_path, &sub_destination, tasks)?;
        } else if is_file {
            tasks.push((source_path, destination.to_path_buf()));
        }
    }

    Ok(())
}

/// Path the WebP version of `source` gets inside `destination_folder`.
fn webp_destination(source: &Path, destination_folder: &Path) -> PathBuf {
    let stem = source
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    destination_folder.join(format!("{}.webp", stem))
}

/// Copies `source` into the destination folder keeping its original name and
/// extension, which is what every file outside the convertible list gets: an
/// auxiliary file such as `ComicInfo.xml`, a GIF, a `.tif`. Returns `outcome`
/// when the copy really happened and [`ProcessingOutcome::Skipped`] when the file
/// was already there, exactly like the conditional `shutil.copy2` of the script.
fn keep_source(
    source: &Path,
    destination_folder: &Path,
    outcome: ProcessingOutcome,
) -> Result<ProcessingOutcome, String> {
    let file_name = folder_name(source);
    let destination = destination_folder.join(&file_name);

    if destination.exists() {
        return Ok(ProcessingOutcome::Skipped);
    }

    create_folder(destination_folder)?;
    fs::copy(source, &destination).map_err(|e| {
        format!(
            "failed to copy '{}' to '{}': {}",
            source.display(),
            destination.display(),
            e
        )
    })?;

    Ok(outcome)
}

/// Decodes an image by trusting what the file holds rather than what its name
/// claims to be.
///
/// `image::open` derives the decoder from the file extension alone, so a page
/// named `.png` that really holds a JPEG is handed to the PNG decoder and
/// rejected ("Invalid PNG signature"), and the file never reaches the optimized
/// folder. Reading the magic bytes first decodes those pages correctly, while the
/// extension remains the fallback for a content the crate does not recognize.
fn open_image(source: &Path) -> image::ImageResult<image::DynamicImage> {
    image::ImageReader::open(source)?
        .with_guessed_format()?
        .decode()
}

/// True when a page is already a WebP that encoding it again would only make
/// worse, so the source file is kept under its own name.
///
/// Measured on the library this app was built for: a lossy WebP narrower than the
/// cap comes back at 97.4% of its own size on average (the second generation buys
/// 2.6% of the bytes and pays with quality), while a wider one is brought down by
/// the cap and comes back at 74.8%. An animation is kept for the same reason a GIF
/// is: flattening it would throw every frame but the first away, and the script
/// only did that by accident.
fn keeps_webp_page(bytes: &[u8], options: &OptimizeOptions) -> bool {
    let Some(features) = webp::BitstreamFeatures::new(bytes) else {
        return false;
    };

    if features.has_animation() {
        return true;
    }

    // A lossless bitstream is a first generation for the lossy encoder, so it is
    // always worth converting.
    !matches!(features.format(), Some(webp::BitstreamFormat::Lossless))
        && features.width() <= options.max_width
}

/// Decodes a WebP held in memory, which is how every `.webp` page is decoded: the
/// bytes were read to look at the header anyway.
///
/// libwebp goes first because it is the SIMD decoder of the encoder's own library:
/// measured on a real page it decoded in 124 ms against the 307 ms of the pure Rust
/// one. The `image` crate stays as the fallback, so a bitstream libwebp refuses is
/// still tried.
fn decode_webp_bytes(bytes: &[u8]) -> Option<image::DynamicImage> {
    webp::Decoder::new(bytes)
        .decode()
        .map(|image| image.to_image())
        .or_else(|| decode_webp_with_image_crate(bytes))
}

/// The same page through the pure Rust decoder of the `image` crate: the fallback of
/// [`decode_webp_bytes`], and the yardstick the measurement compares libwebp to.
fn decode_webp_with_image_crate(bytes: &[u8]) -> Option<image::DynamicImage> {
    image::load_from_memory_with_format(bytes, image::ImageFormat::WebP).ok()
}

/// Converts an image into WebP or copies a file the optimizer does not convert.
///
/// This is `processar_uma_imagem` of the original script, rule for rule: a file
/// outside the convertible list is copied under its own name, and every page is
/// encoded to `<name>.webp` with a capped width, whether or not the result is
/// smaller than the source. Nothing here compares sizes or reaches for a second
/// encoder, which is what makes the run as fast as the script was.
///
/// The only page the script wasted a whole generation on is the WebP that is
/// already good enough: see [`keeps_webp_page`].
fn process_file(
    source: &Path,
    destination_folder: &Path,
    options: &OptimizeOptions,
) -> Result<ProcessingOutcome, String> {
    if !is_convertible(source) {
        return keep_source(source, destination_folder, ProcessingOutcome::Copied);
    }

    // A `.webp` source is read once: its header decides whether encoding it again
    // can pay off, and the very same bytes are what the decode uses.
    let webp_bytes = match lowercase_extension(source).as_str() {
        "webp" => fs::read(source).ok(),
        _ => None,
    };

    if let Some(bytes) = webp_bytes.as_deref() {
        if keeps_webp_page(bytes, options) {
            return keep_source(source, destination_folder, ProcessingOutcome::Kept);
        }
    }

    create_folder(destination_folder)?;

    // Every message carries the full path: it is the only trace a failure leaves,
    // and a bare `002.png` would not tell which doujinshi gave the problem.
    let image = match webp_bytes.as_deref().and_then(decode_webp_bytes) {
        Some(image) => image,
        // A page whose extension lies about its content has no WebP bitstream to
        // read: the magic bytes decide, and the error message comes from the same
        // place it always did.
        None => open_image(source)
            .map_err(|e| format!("failed to open '{}': {}", source.display(), e))?,
    };

    // The width is the dimension the reader scales to the screen (fit width), so
    // it is the one that must not be given away: a narrower page is enlarged on
    // the phone, a wider one is only ever seen at 1:1.
    let prepared = if image.width() > options.max_width {
        resize_lanczos(&image, options.max_width)?
    } else {
        flatten(image)
    };

    let encoded = encode_webp(&prepared, &webp_config(options)?)
        .map_err(|_| format!("failed to encode '{}' as WebP", source.display()))?;

    let destination = webp_destination(source, destination_folder);

    fs::write(&destination, &*encoded)
        .map_err(|e| format!("failed to write '{}': {}", destination.display(), e))?;

    Ok(ProcessingOutcome::Converted)
}

/// What the packing phase did, which is what the summary reports.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Compaction {
    packed: usize,
    failed: usize,
}

/// Packs every chapter folder of the optimized library into a `.cbz` next to it,
/// exactly like `converter_pastas_para_cbz` did: a folder that holds sub folders
/// is a series and is left alone, while a folder full of pages and without
/// children becomes `Folder.cbz` and the folder itself is deleted.
fn compact_chapters(optimized_path: &Path) -> Compaction {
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

    for entry in entries {
        let entry = entry.map_err(|e| format!("failed to read an entry: {}", e))?;
        let source = entry.path();

        if !entry.file_type().map(|kind| kind.is_file()).unwrap_or(false) {
            continue;
        }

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

/// Formats an elapsed time the way the script printed it at the end of a run.
fn format_duration(elapsed: std::time::Duration) -> String {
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

/// Creates the destination folder of every collected task once, so the optimized
/// library ends up with the same tree the script built while mapping the source.
fn create_destination_folders(tasks: &[(usize, PathBuf, PathBuf)]) {
    let mut folders: Vec<&Path> = tasks.iter().map(|(_, _, folder)| folder.as_path()).collect();

    folders.sort_unstable();
    folders.dedup();

    folders.par_iter().for_each(|folder| {
        if let Err(error) = create_folder(folder) {
            log::error!("{}", error);
        }
    });
}

/// `Folder/file.png` of a page, which is what the tqdm postfix of the script
/// showed next to the progress bar.
fn progress_label(source: &Path) -> String {
    let file = folder_name(source);

    match source.parent().map(folder_name) {
        Some(parent) if !parent.is_empty() => format!("{}/{}", parent, file),
        _ => file,
    }
}

/// Packs the chapter folders when the settings ask for it, announcing the phase
/// the way the script printed "Compactando capítulos em arquivos .cbz...".
fn pack_when_requested(
    app: &AppHandle,
    optimized_path: &Path,
    options: &OptimizeOptions,
    done: usize,
    total: usize,
) -> Compaction {
    if !options.compact_cbz {
        return Compaction::default();
    }

    emit_progress(
        app,
        OPTIMIZE_EVENT,
        done,
        total,
        "Packing the chapters into .cbz...",
    );

    compact_chapters(optimized_path)
}

/// Fragment of the summary that reports the packing phase.
fn compaction_summary(compaction: &Compaction) -> String {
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

/// True when the optimized folder holds the output of `options`.
fn policy_is_current(optimized_path: &Path, options: &OptimizeOptions) -> bool {
    fs::read_to_string(optimized_path.join(POLICY_FILE))
        .map(|content| content.trim() == options.signature())
        .unwrap_or(false)
}

/// Records the policy that produced the contents of the optimized folder, so a
/// later run with other settings knows that the folders have to be rebuilt.
fn write_policy(optimized_path: &Path, options: &OptimizeOptions) {
    let marker = optimized_path.join(POLICY_FILE);

    let result = fs::create_dir_all(optimized_path)
        .and_then(|_| fs::write(&marker, options.signature()));

    if let Err(error) = result {
        // The optimized files are already written: failing to record the policy
        // only means that the next run repeats the work.
        log::error!(
            "failed to record the optimizer policy in '{}': {}",
            marker.display(),
            error
        );
    }
}

/// Drops the [`DONE_FILE`] of a run, if it is there: a completed run leaves only
/// the policy marker behind, and that marker is what the next run reads.
fn discard_done_log(optimized_path: &Path) {
    let _ = fs::remove_file(optimized_path.join(DONE_FILE));
}

/// Folders a run that was interrupted already finished, when the list belongs to
/// the policy in use now. A list from another policy is dropped on the spot: those
/// folders have to be rebuilt from the library.
fn read_done_folders(optimized_path: &Path, options: &OptimizeOptions) -> HashSet<String> {
    let path = optimized_path.join(DONE_FILE);

    let Ok(content) = fs::read_to_string(&path) else {
        return HashSet::new();
    };

    let mut lines = content.lines();
    let signature = lines.next().unwrap_or_default().trim();

    if signature != options.signature() {
        let _ = fs::remove_file(&path);

        return HashSet::new();
    }

    lines
        .map(|line| line.trim().to_lowercase())
        .filter(|line| !line.is_empty())
        .collect()
}

/// Log of the doujinshi a run has finished, appended the moment the last file of a
/// folder is written. That is what makes a run interrupted halfway resumable: the
/// next run reads the list and only does what is missing.
struct DoneLog {
    file: std::sync::Mutex<fs::File>,
    path: PathBuf,
}

impl DoneLog {
    fn record(&self, folder: &str) {
        let Ok(mut file) = self.file.lock() else {
            return;
        };

        if let Err(error) = writeln!(file, "{}", folder) {
            // Failing to log a folder only means that the next run repeats it.
            log::error!(
                "failed to record '{}' in '{}': {}",
                folder,
                self.path.display(),
                error
            );
        }
    }

    fn discard(&self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Opens the [`DONE_FILE`] of a run, keeping the folders an earlier (interrupted)
/// run had already finished and writing the signature when the list is new.
fn open_done_log(optimized_path: &Path, options: &OptimizeOptions) -> Result<DoneLog, String> {
    let path = optimized_path.join(DONE_FILE);
    create_folder(optimized_path)?;

    let is_current = fs::read_to_string(&path)
        .map(|content| content.lines().next().unwrap_or_default().trim() == options.signature())
        .unwrap_or(false);

    let mut file = if is_current {
        fs::OpenOptions::new().append(true).open(&path)
    } else {
        fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&path)
    }
    .map_err(|e| format!("failed to open '{}': {}", path.display(), e))?;

    if !is_current {
        writeln!(file, "{}", options.signature())
            .map_err(|e| format!("failed to write '{}': {}", path.display(), e))?;
    }

    Ok(DoneLog {
        file: std::sync::Mutex::new(file),
        path,
    })
}

/// Creates a folder only when it is missing: every file of a doujinshi shares the
/// same destination folder, so the recursive creation is needed once at most.
fn create_folder(folder: &Path) -> Result<(), String> {
    if folder.exists() {
        return Ok(());
    }

    fs::create_dir_all(folder)
        .map_err(|e| format!("failed to create '{}': {}", folder.display(), e))
}

/// Encoder settings of a run, taken from the stored policy.
fn webp_config(options: &OptimizeOptions) -> Result<webp::WebPConfig, String> {
    let mut config =
        webp::WebPConfig::new().map_err(|_| "failed to initialize the WebP encoder".to_string())?;

    config.quality = options.quality;
    config.method = options.method;
    config.alpha_compression = 1;
    config.alpha_quality = 100;
    // The parallelism is already handled by rayon.
    config.thread_level = 0;

    Ok(config)
}

/// Converts a decoded image into the 8-bit RGB/RGBA buffer libwebp expects,
/// reusing the pixels already in memory when they have that layout.
fn flatten(image: image::DynamicImage) -> EncoderInput {
    if image.color().has_alpha() {
        let buffer = image.into_rgba8();
        let (width, height) = buffer.dimensions();

        EncoderInput {
            data: buffer.into_raw(),
            width,
            height,
            alpha: true,
        }
    } else {
        let buffer = image.into_rgb8();
        let (width, height) = buffer.dimensions();

        EncoderInput {
            data: buffer.into_raw(),
            width,
            height,
            alpha: false,
        }
    }
}

/// Dimensions of a page that is too wide, mirroring what `DynamicImage::resize`
/// computes internally (`resize_dimensions` is private in the `image` crate,
/// hence this copy of its two lines). A page that already fits is never enlarged.
fn resize_target(width: u32, height: u32, max_width: u32) -> (u32, u32) {
    let ratio = f64::from(max_width) / f64::from(width);

    (
        ((f64::from(width) * ratio).round() as u32).max(1),
        ((f64::from(height) * ratio).round() as u32).max(1),
    )
}

/// Resizes a page with the SIMD 8-bit Lanczos3 kernel of `fast_image_resize`.
///
/// `DynamicImage::resize` expands every picture into a 32-bit float RGBA buffer
/// before resampling (`vertical_sample`/`horizontal_sample` in
/// `image::imageops`), which costs bandwidth without improving the result for
/// this use case. Grayscale pages are also resized as a single channel, three
/// times less work than resizing them after the pixels were expanded to RGB.
fn resize_lanczos(image: &image::DynamicImage, max_width: u32) -> Result<EncoderInput, String> {
    let (width, height) = resize_target(image.width(), image.height(), max_width);
    let has_alpha = image.color().has_alpha();

    let (source, pixel_type) = match image.pixel_type() {
        Some(fir::PixelType::U8) => (Cow::Borrowed(image), fir::PixelType::U8),
        Some(fir::PixelType::U8x3) => (Cow::Borrowed(image), fir::PixelType::U8x3),
        Some(fir::PixelType::U8x4) => (Cow::Borrowed(image), fir::PixelType::U8x4),
        // 16-bit, float and gray+alpha pages are normalized to 8-bit first,
        // which is the layout the WebP encoder needs anyway.
        _ => {
            let pixel_type = if has_alpha {
                fir::PixelType::U8x4
            } else {
                fir::PixelType::U8x3
            };
            let normalized = if has_alpha {
                image::DynamicImage::ImageRgba8(image.to_rgba8())
            } else {
                image::DynamicImage::ImageRgb8(image.to_rgb8())
            };

            (Cow::Owned(normalized), pixel_type)
        }
    };

    let options = fir::ResizeOptions::new()
        .resize_alg(fir::ResizeAlg::Convolution(fir::FilterType::Lanczos3));
    let mut resized = fir::images::Image::new(width, height, pixel_type);
    let mut resizer = fir::Resizer::new();

    resizer
        .resize(source.as_ref(), &mut resized, Some(&options))
        .map_err(|e| format!("failed to resize the image: {}", e))?;

    let buffer = resized.into_vec();

    // A single-channel result still has to reach libwebp as RGB.
    if pixel_type == fir::PixelType::U8 {
        let gray = image::GrayImage::from_raw(width, height, buffer)
            .ok_or_else(|| "failed to build the resized image".to_string())?;
        let rgb = image::DynamicImage::ImageLuma8(gray).into_rgb8();

        return Ok(EncoderInput {
            data: rgb.into_raw(),
            width,
            height,
            alpha: false,
        });
    }

    Ok(EncoderInput {
        data: buffer,
        width,
        height,
        alpha: has_alpha,
    })
}

/// Encodes one page with libwebp, which is where most of the time is spent.
fn encode_webp(
    input: &EncoderInput,
    config: &webp::WebPConfig,
) -> Result<webp::WebPMemory, webp::WebPEncodingError> {
    let encoder = if input.alpha {
        webp::Encoder::from_rgba(&input.data, input.width, input.height)
    } else {
        webp::Encoder::from_rgb(&input.data, input.width, input.height)
    };

    encoder.encode_advanced(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a page with a deterministic pattern (a gradient plus a diagonal
    /// wave), so that the encoders cannot cheat on a flat color. When `alpha` is
    /// set the left half of the page is fully transparent.
    fn page(width: u32, height: u32, alpha: bool) -> image::DynamicImage {
        let mut buffer = image::RgbaImage::new(width, height);

        for (x, y, pixel) in buffer.enumerate_pixels_mut() {
            let wave = (((x + y) / 7) % 32) as u8;
            let red = ((x * 255) / width.max(1)) as u8;
            let green = ((y * 255) / height.max(1)) as u8;

            *pixel = image::Rgba([red, green, wave * 4, 255]);
        }

        if alpha {
            for (x, _, pixel) in buffer.enumerate_pixels_mut() {
                if x < width / 2 {
                    pixel.0[3] = 0;
                }
            }

            image::DynamicImage::ImageRgba8(buffer)
        } else {
            image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(buffer).into_rgb8())
        }
    }

    /// Creates an empty source folder inside the temporary directory.
    fn fixture(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join("mihon-manager-optimize").join(name);

        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("source")).unwrap();

        root.join("source")
    }

    /// Policy used by the tests, i.e. the defaults the app ships with.
    fn options() -> OptimizeOptions {
        OptimizeOptions {
            max_width: settings::DEFAULT_MAX_WIDTH,
            quality: settings::DEFAULT_WEBP_QUALITY,
            method: settings::DEFAULT_WEBP_METHOD,
            compact_cbz: settings::DEFAULT_COMPACT_CBZ,
        }
    }

    /// Reads a measurement knob from the environment.
    ///
    /// The application reads no environment variable at all: this is the same escape
    /// hatch `MIHON_LIBRARY` already is for the library path, and it exists so one run
    /// can sample more of the library, or another width cap, without touching the
    /// defaults every test of this file relies on. A missing or unparsable value keeps
    /// `default`.
    fn measurement_env(name: &str, default: usize) -> usize {
        std::env::var(name)
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(default)
    }

    /// Folders a measurement walks: `MIHON_FOLDERS` when it is set (0 means every
    /// folder of the library), else the default of the measurement.
    fn measurement_folders(library: &Path, default: usize) -> usize {
        let folders = directory_entries(library).unwrap_or_default().len();

        match measurement_env("MIHON_FOLDERS", default) {
            0 => folders,
            wanted => wanted.min(folders),
        }
    }

    /// The folders a measurement samples: `wanted` of them spread over the whole
    /// library instead of the first ones. The alphabetical order puts the same handful
    /// of doujinshi first on every run, and their pages are not representative of the
    /// rest: the first folders of the library this measurement was written on hold
    /// pages much wider than the library average, which is exactly what the width cap
    /// decides about.
    fn spread_folders(library: &Path, wanted: usize) -> Vec<PathBuf> {
        let folders = directory_entries(library).unwrap_or_default();

        if wanted == 0 || wanted >= folders.len() {
            return folders;
        }

        let step = folders.len() as f64 / wanted as f64;

        (0..wanted)
            .map(|index| folders[(index as f64 * step) as usize].clone())
            .collect()
    }

    /// The policy of a measurement: the defaults of the app with the width
    /// `MIHON_MAX_WIDTH` asks for, so the very same library can be measured under two
    /// caps. Without the variable this is exactly [`options`].
    fn measurement_options() -> OptimizeOptions {
        let max_width =
            measurement_env("MIHON_MAX_WIDTH", settings::DEFAULT_MAX_WIDTH as usize) as u32;

        OptimizeOptions {
            max_width,
            ..options()
        }
    }

    /// Optimizes every file of a folder, exactly like `optimize` does per file.
    fn process_folder(source: &Path, destination: &Path) -> Vec<ProcessingOutcome> {
        let options = options();

        collect_tasks(source, destination)
            .unwrap()
            .into_iter()
            .map(|(file, folder)| process_file(&file, &folder, &options).unwrap())
            .collect()
    }

    /// Writes a WebP encoded by libwebp itself, so the tests can hand the
    /// optimizer the exact kind of bitstream it has to tell apart.
    fn write_webp(path: &Path, image: &image::DynamicImage, quality: f32) {
        let rgb = image.to_rgb8();
        let (width, height) = rgb.dimensions();
        let encoded = webp::Encoder::from_rgb(rgb.as_raw(), width, height).encode(quality);

        fs::write(path, &*encoded).unwrap();
    }

    /// Writes a WebP without loss, i.e. a page the lossy encoder can still beat
    /// whatever the cap is.
    fn write_lossless_webp(path: &Path, image: &image::DynamicImage) {
        let rgb = image.to_rgb8();
        let (width, height) = rgb.dimensions();
        let encoded = webp::Encoder::from_rgb(rgb.as_raw(), width, height).encode_lossless();

        fs::write(path, &*encoded).unwrap();
    }

    /// Writes a two frame animated WebP, the kind of page the script flattened
    /// without noticing, because `.webp` is in its list of extensions.
    fn write_animated_webp(path: &Path, image: &image::DynamicImage) {
        let rgb = image.to_rgb8();
        let (width, height) = rgb.dimensions();
        let config = webp_config(&OptimizeOptions {
            quality: 80.0,
            ..options()
        })
        .unwrap();
        let mut inverted = rgb.clone();

        for pixel in inverted.pixels_mut() {
            pixel.0[0] = 255 - pixel.0[0];
        }

        let mut encoder = webp::AnimEncoder::new(width, height, &config);
        encoder.set_loop_count(0);
        encoder.add_frame(webp::AnimFrame::from_rgb(rgb.as_raw(), width, height, 0));
        encoder.add_frame(webp::AnimFrame::from_rgb(inverted.as_raw(), width, height, 500));

        let encoded = encoder.try_encode().unwrap();

        fs::write(path, &*encoded).unwrap();
    }

    /// Writes a two frame animated GIF, which the script copied instead of
    /// converting because `.gif` is not in its list of extensions.
    fn write_animated_gif(path: &Path) {
        let delay = image::Delay::from_numer_denom_ms(100, 1);
        let first = page(80, 120, false).to_rgba8();
        let mut second = first.clone();

        for pixel in second.pixels_mut() {
            pixel.0[0] = 255 - pixel.0[0];
        }

        let mut encoder = image::codecs::gif::GifEncoder::new(fs::File::create(path).unwrap());
        encoder.set_repeat(image::codecs::gif::Repeat::Infinite).unwrap();
        encoder
            .encode_frame(image::Frame::from_parts(first, 0, 0, delay))
            .unwrap();
        encoder
            .encode_frame(image::Frame::from_parts(second, 0, 0, delay))
            .unwrap();
    }

    /// Writes a single frame GIF, which is copied just like an animated one: the
    /// script never opened a `.gif`.
    fn write_still_gif(path: &Path, width: u32, height: u32) {
        let rgba = page(width, height, false).to_rgba8();

        image::save_buffer_with_format(
            path,
            rgba.as_raw(),
            width,
            height,
            image::ExtendedColorType::Rgba8,
            image::ImageFormat::Gif,
        )
        .unwrap();
    }

    /// Size of a file, which is what the whole policy is about.
    fn size_of(path: &Path) -> u64 {
        fs::metadata(path).unwrap().len()
    }

    #[test]
    fn caps_wide_pages_and_leaves_small_ones_alone() {
        let source = fixture("sizes");
        let destination = source.parent().unwrap().join("optimized");

        // A page wider than the cap: the width is what the reader scales to the
        // screen, so it is the one the cap has to bring down.
        page(3000, 600, false).save(source.join("1.png")).unwrap();
        page(120, 200, false).save(source.join("2.png")).unwrap();

        let outcomes = process_folder(&source, &destination);

        assert!(outcomes
            .iter()
            .all(|outcome| *outcome == ProcessingOutcome::Converted));

        let cap = options().max_width;
        let wide = image::open(destination.join("1.webp")).unwrap();

        assert_eq!(wide.width(), cap);
        assert_eq!(wide.height(), (f64::from(cap) * 600.0 / 3000.0).round() as u32);

        let small = image::open(destination.join("2.webp")).unwrap();
        assert_eq!((small.width(), small.height()), (120, 200));
    }

    #[test]
    fn decodes_a_page_whose_extension_lies_about_its_format() {
        let source = fixture("mislabeled-extension");
        let destination = source.parent().unwrap().join("optimized");

        // Downloaders do save a JPEG under a ".png" name. Choosing the decoder
        // from the extension alone made such a page fail to open, so it was left
        // out of the optimized folder. Wide enough that capping the width makes
        // the WebP clearly smaller than the source: the conversion has to pay off.
        page(4000, 2000, false)
            .save_with_format(source.join("1.png"), image::ImageFormat::Jpeg)
            .unwrap();

        let outcomes = process_folder(&source, &destination);

        assert_eq!(outcomes, vec![ProcessingOutcome::Converted]);

        // The 4000x2000 page is capped at the policy width, aspect kept.
        let cap = options().max_width;
        let output = image::open(destination.join("1.webp")).unwrap();

        assert_eq!(output.width(), cap);
        assert_eq!(output.height(), cap / 2);
    }

    #[test]
    fn keeps_a_lossy_webp_the_cap_would_not_touch() {
        let source = fixture("kept-webp");
        let destination = source.parent().unwrap().join("optimized");

        // Measured on a real library: a lossy WebP narrower than the cap comes back
        // at 97% of its own size, so encoding it again would cost a generation of
        // quality to buy almost nothing.
        write_webp(&source.join("1.webp"), &page(400, 600, false), 10.0);

        let outcomes = process_folder(&source, &destination);

        assert_eq!(outcomes, vec![ProcessingOutcome::Kept]);
        assert_eq!(
            fs::read(destination.join("1.webp")).unwrap(),
            fs::read(source.join("1.webp")).unwrap()
        );
    }

    #[test]
    fn converts_a_lossless_webp_the_cap_would_not_touch() {
        let source = fixture("lossless-webp");
        let destination = source.parent().unwrap().join("optimized");

        // A lossless bitstream is a first generation for the lossy encoder, so
        // there is everything to win even without a resize.
        write_lossless_webp(&source.join("1.webp"), &page(400, 600, false));

        let outcomes = process_folder(&source, &destination);

        assert_eq!(outcomes, vec![ProcessingOutcome::Converted]);

        // The synthetic page of the tests compresses so well without loss that the
        // lossy result is not necessarily the smaller file; what matters here is
        // that a lossless bitstream is never kept.
        let output = image::open(destination.join("1.webp")).unwrap();

        assert_eq!((output.width(), output.height()), (400, 600));
    }

    #[test]
    fn writes_the_webp_of_a_page_that_is_not_one_yet() {
        let source = fixture("writes-webp");
        let destination = source.parent().unwrap().join("optimized");

        // A page that is not a WebP yet has no size comparison: the encoded result
        // is written, and the source is never the one that is kept (which is what
        // the script did, and what makes the `.webp` folder the only output).
        fs::create_dir_all(&destination).unwrap();
        fs::write(destination.join("1.webp"), b"stale").unwrap();
        page(400, 600, false).save(source.join("1.png")).unwrap();

        let outcomes = process_folder(&source, &destination);

        assert_eq!(outcomes, vec![ProcessingOutcome::Converted]);
        assert_ne!(fs::read(destination.join("1.webp")).unwrap(), b"stale".to_vec());
        assert!(!destination.join("1.png").exists());
    }

    #[test]
    fn converts_a_lossy_webp_that_saves_a_lot() {
        let source = fixture("lossy-source");
        let destination = source.parent().unwrap().join("optimized");

        // A wide lossy WebP: capping its width makes it several times smaller,
        // which is what makes the second generation worth it.
        write_webp(&source.join("1.webp"), &page(4000, 2000, false), 95.0);

        let outcomes = process_folder(&source, &destination);

        assert_eq!(outcomes, vec![ProcessingOutcome::Converted]);

        // The 4000x2000 page is capped at the policy width, aspect kept.
        let cap = options().max_width;
        let output = image::open(destination.join("1.webp")).unwrap();

        assert_eq!(output.width(), cap);
        assert_eq!(output.height(), cap / 2);
        assert!(size_of(&destination.join("1.webp")) < size_of(&source.join("1.webp")));
    }

    #[test]
    fn keeps_an_animated_webp_intact() {
        let source = fixture("animated");
        let destination = source.parent().unwrap().join("optimized");

        write_animated_webp(&source.join("1.webp"), &page(120, 160, false));

        let outcomes = process_folder(&source, &destination);

        // Flattening it would throw every frame but the first away, so the page is
        // kept as it is. (The script flattened these by accident, because `.webp`
        // is in the list of extensions it opened.)
        assert_eq!(outcomes, vec![ProcessingOutcome::Kept]);

        let copied = fs::read(destination.join("1.webp")).unwrap();

        assert_eq!(copied, fs::read(source.join("1.webp")).unwrap());
        assert!(webp::BitstreamFeatures::new(&copied)
            .unwrap()
            .has_animation());
    }

    #[test]
    fn copies_gif_files_untouched() {
        let source = fixture("gif");
        let destination = source.parent().unwrap().join("optimized");

        write_animated_gif(&source.join("1.gif"));
        write_still_gif(&source.join("2.gif"), 400, 600);

        let outcomes = process_folder(&source, &destination);

        // `.gif` is not in the list of the script, so neither the animated one nor
        // the still one was opened: both are copied, frames included.
        assert_eq!(
            outcomes,
            vec![ProcessingOutcome::Copied, ProcessingOutcome::Copied]
        );
        assert_eq!(
            fs::read(destination.join("1.gif")).unwrap(),
            fs::read(source.join("1.gif")).unwrap()
        );
        assert_eq!(
            fs::read(destination.join("2.gif")).unwrap(),
            fs::read(source.join("2.gif")).unwrap()
        );
        assert!(!destination.join("1.webp").exists());
        assert!(!destination.join("2.webp").exists());
    }

    #[test]
    fn copies_a_tif_untouched() {
        let source = fixture("tif");
        let destination = source.parent().unwrap().join("optimized");

        // `.tif` is not in the list of the script (`.tiff` is), so this page is
        // copied instead of converted.
        page(80, 120, false).save(source.join("1.tif")).unwrap();

        let outcomes = process_folder(&source, &destination);

        assert_eq!(outcomes, vec![ProcessingOutcome::Copied]);
        assert!(destination.join("1.tif").is_file());
        assert!(!destination.join("1.webp").exists());
    }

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
    fn a_stale_policy_makes_every_folder_pending_again() {
        let source = fixture("stale-policy");
        let root = source.parent().unwrap();
        let destination = root.join("optimized");

        fs::create_dir_all(source.join("doujin")).unwrap();
        fs::create_dir_all(destination.join("doujin")).unwrap();

        let settings = settings::Settings {
            organizer_path: String::new(),
            library_path: source.to_string_lossy().to_string(),
            optimized_path: destination.to_string_lossy().to_string(),
            max_width: settings::DEFAULT_MAX_WIDTH,
            webp_quality: settings::DEFAULT_WEBP_QUALITY,
            webp_method: settings::DEFAULT_WEBP_METHOD,
            compact_cbz: settings::DEFAULT_COMPACT_CBZ,
        };
        let entries = directory_entries(&source).unwrap();

        assert_eq!(pending_folders(&settings, &entries).len(), 1);

        write_policy(&destination, &OptimizeOptions::from_settings(&settings));

        assert!(pending_folders(&settings, &entries).is_empty());
        assert_eq!(
            fs::read_to_string(destination.join(POLICY_FILE))
                .unwrap()
                .trim(),
            format!(
                "w{}-q{}-m{}",
                settings::DEFAULT_MAX_WIDTH,
                settings::DEFAULT_WEBP_QUALITY,
                settings::DEFAULT_WEBP_METHOD
            )
        );
    }

    #[test]
    fn a_policy_change_invalidates_the_optimized_folder() {
        let source = fixture("policy");
        let destination = source.parent().unwrap().join("optimized");

        let current = options();
        assert!(!policy_is_current(&destination, &current));

        write_policy(&destination, &current);
        assert!(policy_is_current(&destination, &current));

        // Retuning the width or the quality is enough to have the folders
        // rebuilt by the next run.
        let retuned = OptimizeOptions {
            max_width: 1600,
            quality: 92.0,
            method: settings::DEFAULT_WEBP_METHOD,
            compact_cbz: settings::DEFAULT_COMPACT_CBZ,
        };
        assert!(!policy_is_current(&destination, &retuned));

        write_policy(&destination, &retuned);
        assert!(policy_is_current(&destination, &retuned));
        assert!(!policy_is_current(&destination, &current));

        // The effort is part of the policy too: another method produces other bytes,
        // so the folders have to be rebuilt for it as well.
        let faster = OptimizeOptions {
            method: 4,
            ..retuned
        };
        assert!(!policy_is_current(&destination, &faster));

        // The packing flag is not part of the policy: turning the chapters into
        // `.cbz` (or back) must not force every page to be encoded again.
        let unpacked = OptimizeOptions {
            compact_cbz: false,
            ..retuned
        };
        assert!(policy_is_current(&destination, &unpacked));
    }

    #[test]
    fn a_run_interrupted_halfway_is_resumed() {
        let source = fixture("resume");
        let optimized = source.parent().unwrap().join("optimized");
        let options = options();

        // A run that ended after two doujinshi left these two lines behind.
        let log = open_done_log(&optimized, &options).unwrap();

        log.record("First");
        log.record("Second");

        let finished = read_done_folders(&optimized, &options);

        assert!(finished.contains("first"));
        assert!(finished.contains("second"));

        // The list is only trusted while the policy that wrote it is the one in
        // use: another policy rebuilds those folders from the library.
        let retuned = OptimizeOptions {
            max_width: 1200,
            ..options
        };

        assert!(read_done_folders(&optimized, &retuned).is_empty());
        assert!(!optimized.join(DONE_FILE).exists());
    }

    #[test]
    fn the_done_log_is_dropped_when_the_run_finishes() {
        let source = fixture("resume-done");
        let optimized = source.parent().unwrap().join("optimized");
        let options = options();

        let log = open_done_log(&optimized, &options).unwrap();

        log.record("Only");
        log.discard();

        assert!(!optimized.join(DONE_FILE).exists());
        assert!(read_done_folders(&optimized, &options).is_empty());
    }

    #[test]
    fn keeps_the_transparency_of_a_page() {
        let source = fixture("alpha");
        let destination = source.parent().unwrap().join("optimized");

        page(200, 300, true).save(source.join("1.png")).unwrap();

        process_folder(&source, &destination);

        let output = image::open(destination.join("1.webp")).unwrap();
        assert!(output.color().has_alpha());
        assert_eq!((output.width(), output.height()), (200, 300));

        let rgba = output.to_rgba8();
        assert!(rgba.get_pixel(10, 10).0[3] < 16);
        assert!(rgba.get_pixel(190, 10).0[3] > 240);
    }

    #[test]
    fn copies_auxiliary_files_and_mirrors_subfolders() {
        let source = fixture("auxiliary");
        let destination = source.parent().unwrap().join("optimized");

        fs::create_dir_all(source.join("Chapter 1")).unwrap();
        page(80, 120, false)
            .save(source.join("Chapter 1").join("1.png"))
            .unwrap();
        fs::write(source.join("ComicInfo.xml"), b"<ComicInfo/>").unwrap();

        let outcomes = process_folder(&source, &destination);
        assert_eq!(outcomes.len(), 2);

        assert_eq!(
            fs::read(destination.join("ComicInfo.xml")).unwrap(),
            b"<ComicInfo/>".to_vec()
        );
        assert!(destination.join("Chapter 1").join("1.webp").exists());

        // A second run only has to notice that the auxiliary file is there.
        let skipped = process_folder(&source, &destination)
            .into_iter()
            .filter(|outcome| matches!(outcome, ProcessingOutcome::Skipped))
            .count();
        assert_eq!(skipped, 1);
    }

    /// Prints where the time of a single page goes. Each measurement runs the
    /// real production functions, so the phases are read as differences; run it
    /// alone (and once per build profile) for numbers that mean something:
    ///
    /// ```text
    /// cargo test measures_the_cost_of_each_phase -- --nocapture --test-threads=1
    /// ```
    #[test]
    fn measures_the_cost_of_each_phase() {
        let source = fixture("benchmark");
        let destination = source.parent().unwrap().join("optimized");
        let file = source.join("1.jpg");

        // Wide enough to be over the cap, so the benchmark really measures a
        // downscale instead of a pass through.
        let (source_width, source_height) = (4000u32, 2000u32);

        page(source_width, source_height, false).save(&file).unwrap();

        let options = options();
        let (target_width, target_height) =
            resize_target(source_width, source_height, options.max_width);

        let started = Instant::now();
        let decoded = image::open(&file).unwrap();
        let decode = started.elapsed();

        let started = Instant::now();
        let prepared = resize_lanczos(&decoded, options.max_width).unwrap();
        let resize = started.elapsed();

        let config = webp_config(&options).unwrap();
        let started = Instant::now();
        let encoded = encode_webp(&prepared, &config).unwrap();
        let encode = started.elapsed();
        drop(encoded);

        // The same resize done by `image`, as it was before, down to the
        // dimensions the policy asks for.
        let started = Instant::now();
        let legacy = decoded.resize(
            target_width,
            target_height,
            image::imageops::FilterType::Lanczos3,
        );
        let legacy_resize = started.elapsed();
        drop(legacy);

        let started = Instant::now();
        let outcome = process_file(&file, &destination, &options).unwrap();
        let whole = started.elapsed();

        assert_eq!(outcome, ProcessingOutcome::Converted);

        let output = size_of(&destination.join("1.webp"));

        println!(
            "{}x{} page -> {}x{} | decode {:?} | resize {:?} (image crate: {:?}) | \
             encode {:?} | decode+resize+encode {:?} | {} KiB",
            source_width,
            source_height,
            target_width,
            target_height,
            decode,
            resize,
            legacy_resize,
            encode,
            whole,
            output / 1024
        );
    }

    /// Root of the library this app uses on this machine, when it exists.
    fn real_library() -> Option<PathBuf> {
        let home = std::env::var("USERPROFILE").ok()?;
        let library = PathBuf::from(home)
            .join("Documents")
            .join("Mihon Room")
            .join("Biblioteca");

        library.is_dir().then_some(library)
    }

    /// Pages read from each of the folders the measurement below visits.
    const SAMPLE_FOLDERS: usize = 3;
    const SAMPLE_PAGES: usize = 4;

    /// How many classes [`SourceClass::all`] holds, i.e. the width of the tables
    /// the measurements group their pages by.
    const CLASS_COUNT: usize = 6;

    /// Configurations on the encoder table, i.e. the width of its columns.
    const CHOICES: usize = ENCODER_CHOICES.len();

    /// Source classes the measurements group their pages by. `LossyWide` is the
    /// one that pays a second generation: the cap makes the optimizer decode and
    /// re-encode a page whose own bytes were already lossy.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum SourceClass {
        /// A page that is not a WebP yet: a JPEG, a PNG, a BMP, a TIFF.
        Convertible,
        /// A file outside the convertible list, copied under its own name.
        Copied,
        /// A lossy WebP the width cap would not touch, i.e. kept as it is.
        LossyNarrow,
        /// A lossy WebP the cap shrinks, i.e. encoded a second time.
        LossyWide,
        /// A lossless WebP, which is a first generation for the lossy encoder.
        Lossless,
        /// An animated WebP, kept as it is.
        Animated,
    }

    impl SourceClass {
        /// The classes in the order the tables print them.
        fn all() -> [SourceClass; CLASS_COUNT] {
            [
                SourceClass::Convertible,
                SourceClass::Copied,
                SourceClass::LossyNarrow,
                SourceClass::LossyWide,
                SourceClass::Lossless,
                SourceClass::Animated,
            ]
        }

        /// Column this class occupies in the tables.
        fn index(self) -> usize {
            SourceClass::all()
                .iter()
                .position(|class| *class == self)
                .unwrap_or_default()
        }

        fn label(self) -> &'static str {
            match self {
                SourceClass::Convertible => "jpg/png/bmp/tiff",
                SourceClass::Copied => "copied as they are",
                SourceClass::LossyNarrow => "webp lossy <= cap",
                SourceClass::LossyWide => "webp lossy  > cap",
                SourceClass::Lossless => "webp lossless",
                SourceClass::Animated => "webp animated",
            }
        }
    }

    /// Classifies a source file the way the optimizer reads it. A `.webp` is the
    /// only page whose outcome depends on what its bytes already are, so it is the
    /// only one whose header has to be parsed.
    fn classify_source(path: &Path, options: &OptimizeOptions) -> SourceClass {
        if !is_convertible(path) {
            return SourceClass::Copied;
        }

        if lowercase_extension(path) != "webp" {
            return SourceClass::Convertible;
        }

        match fs::read(path) {
            Ok(bytes) => classify_webp_bytes(&bytes, options),
            Err(_) => SourceClass::Convertible,
        }
    }

    /// The class of a `.webp` whose bytes the caller already holds, so a page is never
    /// read twice by the same measurement.
    fn classify_webp_bytes(bytes: &[u8], options: &OptimizeOptions) -> SourceClass {
        let Some(features) = webp::BitstreamFeatures::new(bytes) else {
            return SourceClass::Convertible;
        };

        if features.has_animation() {
            return SourceClass::Animated;
        }

        if matches!(features.format(), Some(webp::BitstreamFormat::Lossless)) {
            return SourceClass::Lossless;
        }

        if features.width() > options.max_width {
            SourceClass::LossyWide
        } else {
            SourceClass::LossyNarrow
        }
    }

    /// Dimensions the header of a page declares, i.e. what the width cap compares
    /// against. `None` for a page that is not a WebP.
    fn webp_dimensions(path: &Path) -> Option<(u32, u32)> {
        if lowercase_extension(path) != "webp" {
            return None;
        }

        let bytes = fs::read(path).ok()?;
        let features = webp::BitstreamFeatures::new(&bytes)?;

        Some((features.width(), features.height()))
    }

    /// What the savings measurement accumulated for one source class.
    #[derive(Clone, Copy, Default)]
    struct SavingsBucket {
        pages: usize,
        source: u64,
        output: u64,
    }

    /// Runs the real policy over a sample of the real library and prints what
    /// every page became. The library itself is only read: everything this
    /// writes lands in the temporary directory.
    ///
    /// Ignored by default, because it depends on the machine and takes a while:
    ///
    /// ```text
    /// cargo test measures_the_savings_on_a_library_sample -- --ignored --nocapture
    /// ```
    #[test]
    #[ignore = "reads the real library"]
    fn measures_the_savings_on_a_library_sample() {
        let Some(library) = measurement_library() else {
            println!("no library found: set MIHON_LIBRARY to measure one");
            return;
        };

        let destination = std::env::temp_dir()
            .join("mihon-manager-optimize")
            .join("library-sample");
        let _ = fs::remove_dir_all(&destination);

        let options = measurement_options();
        let selected = spread_folders(&library, measurement_folders(&library, SAMPLE_FOLDERS));
        let pages = measurement_env("MIHON_PAGES", SAMPLE_PAGES);
        let mut source_total = 0u64;
        let mut output_total = 0u64;
        let mut converted = 0usize;
        let mut copied = 0usize;
        let mut class_savings = [SavingsBucket::default(); CLASS_COUNT];
        let started = Instant::now();

        println!(
            "policy: cap {} px, q{}, m{} | {} folder(s) spread over the library, \
             up to {} page(s) each",
            options.max_width,
            options.quality,
            options.method,
            selected.len(),
            pages
        );

        for folder in selected {
            let name = folder_name(&folder);
            let mut tasks = collect_tasks(&folder, &destination.join(&name)).unwrap();

            // `collect_tasks` hands the entries over in the order the file system lists
            // them, which is not stable between runs. Two caps are only comparable when
            // they measure the very same pages, so the sample is sorted first.
            tasks.sort();

            for (file, target) in tasks
                .iter()
                .filter(|(file, _)| is_convertible(file))
                .take(pages)
            {
                let before = size_of(file);
                let outcome = process_file(file, target, &options).unwrap();
                let webp = webp_destination(file, target);
                let output = if webp.exists() {
                    webp
                } else {
                    target.join(folder_name(file))
                };
                let after = size_of(&output);

                source_total += before;
                output_total += after;

                let bucket = classify_source(file, &options).index();

                class_savings[bucket].pages += 1;
                class_savings[bucket].source += before;
                class_savings[bucket].output += after;

                if outcome == ProcessingOutcome::Converted {
                    converted += 1;
                } else {
                    copied += 1;
                }

                println!(
                    "{name}/({}) -> {:>7} KiB -> {:>7} KiB ({:>5.1}%) {:?}",
                    folder_name(file),
                    before / 1024,
                    after / 1024,
                    100.0 * after as f64 / before as f64,
                    outcome
                );
            }
        }

        println!(
            "\ncap {} px | {} page(s) in {:?}: {} KiB -> {} KiB ({:.1}%), {} converted, {} copied",
            options.max_width,
            converted + copied,
            started.elapsed(),
            source_total / 1024,
            output_total / 1024,
            100.0 * output_total as f64 / source_total as f64,
            converted,
            copied
        );

        // The classes of the source say where the bytes and the generations go: a
        // lossy WebP the cap would not touch is kept (100%), one the cap shrinks is
        // encoded a second time, and the classes that are not a WebP yet pay their
        // first lossy generation.
        println!("\n=== savings by source class ===");
        println!(
            "{:<20} {:>6} {:>11} {:>11} {:>8}",
            "source class", "pages", "source", "output", "share"
        );

        for class in SourceClass::all() {
            let bucket = class_savings[class.index()];

            if bucket.pages == 0 || bucket.source == 0 {
                continue;
            }

            println!(
                "{:<20} {:>6} {:>8} KiB {:>8} KiB {:>7.1}%",
                class.label(),
                bucket.pages,
                bucket.source / 1024,
                bucket.output / 1024,
                100.0 * bucket.output as f64 / bucket.source as f64
            );
        }

        println!(
            "\n`webp lossy  > cap` is the subset that pays a second generation: the cap \
             makes the optimizer re-encode bytes that were already lossy."
        );
    }

    /// Library the measurements read: `MIHON_LIBRARY` when it is set, else the
    /// library the app has stored, else the default folder of this machine.
    fn measurement_library() -> Option<PathBuf> {
        if let Ok(path) = std::env::var("MIHON_LIBRARY") {
            let library = PathBuf::from(path);

            if library.is_dir() {
                return Some(library);
            }
        }

        settings_library().or_else(real_library)
    }

    /// Library path of the stored settings, read straight from the app config file
    /// so a measurement does not need the app to be running.
    fn settings_library() -> Option<PathBuf> {
        let app_data = std::env::var("APPDATA").ok()?;
        let file = PathBuf::from(app_data)
            .join("com.luans.mihon-manager")
            .join("settings.json");
        let content = fs::read_to_string(file).ok()?;
        let settings: serde_json::Value = serde_json::from_str(&content).ok()?;
        let library = PathBuf::from(settings.get("libraryPath")?.as_str()?);

        library.is_dir().then_some(library)
    }

    /// Pages measured per format, i.e. how many of the biggest pages of each
    /// extension the harness visits.
    const MEASURED_PAGES_PER_FORMAT: usize = 2;

    /// Folders the harness walks to pick its pages: more than the savings
    /// measurement, because the encoder choices are compared and a wider sample
    /// keeps one heavy doujinshi from deciding the ranking on its own.
    const MEASURED_FOLDERS: usize = 6;

    /// Pages measured: up to [`MEASURED_PAGES_PER_FORMAT`] of every format the
    /// optimizer has to decode, taken from the first [`MEASURED_FOLDERS`] folders of
    /// the library and the biggest file of each format, so the sample is the same on
    /// every run and covers the pages where the time actually goes.
    fn measurement_pages(library: &Path, per_format: usize) -> Vec<PathBuf> {
        let mut by_extension: std::collections::HashMap<String, Vec<PathBuf>> =
            std::collections::HashMap::new();

        let folders = directory_entries(library).unwrap_or_default();

        for folder in folders.into_iter().take(MEASURED_FOLDERS) {
            for (file, _) in collect_tasks(&folder, &folder).unwrap_or_default() {
                let extension = lowercase_extension(&file);

                if CONVERTIBLE_EXTENSIONS.contains(&extension.as_str()) {
                    by_extension.entry(extension).or_default().push(file);
                }
            }
        }

        let mut extensions: Vec<String> = by_extension.keys().cloned().collect();
        extensions.sort();

        let mut pages = Vec::new();

        for extension in extensions {
            let mut files = by_extension.remove(&extension).unwrap();

            files.sort_by_key(|file| {
                std::cmp::Reverse(fs::metadata(file).map(|data| data.len()).unwrap_or(0))
            });

            pages.extend(files.into_iter().take(per_format));
        }

        pages
    }

    /// One encoder configuration the harness measures.
    struct EncoderChoice {
        label: &'static str,
        quality: f32,
        method: i32,
        sharp_yuv: bool,
        /// `WEBP_PRESET_DRAWING` of libwebp, field by field.
        drawing: bool,
        /// `WEBP_PRESET_TEXT` of libwebp, field by field.
        text: bool,
        /// Stores the pixels without loss, which is the only way to add no
        /// generation to a page whose own bytes were already lossy. `quality` and
        /// `method` still drive the effort of libwebp in this mode.
        lossless: bool,
    }

    /// The configurations on the table: the one the optimizer uses today, the
    /// quality steps around it, the fast method, libwebp's own presets for line
    /// art (`sns_strength`, `filter_sharpness`, `filter_strength` and `segments` of
    /// `WebPConfigInitInternal`, in `src/enc/config_enc.c` of libwebp), and the
    /// lossless encoder at the end, which is the only one that adds no generation
    /// to a page whose bytes were already lossy.
    ///
    /// The lossless rows stay at the end so index 0 is still the policy of the
    /// pipeline: every share and ratio of the table is relative to it.
    const ENCODER_CHOICES: [EncoderChoice; 9] = [
        EncoderChoice {
            label: "q75 m6 (current)",
            quality: 75.0,
            method: 6,
            sharp_yuv: false,
            drawing: false,
            text: false,
            lossless: false,
        },
        EncoderChoice {
            label: "q70 m6",
            quality: 70.0,
            method: 6,
            sharp_yuv: false,
            drawing: false,
            text: false,
            lossless: false,
        },
        EncoderChoice {
            label: "q80 m6",
            quality: 80.0,
            method: 6,
            sharp_yuv: false,
            drawing: false,
            text: false,
            lossless: false,
        },
        EncoderChoice {
            label: "q75 m4 (fast)",
            quality: 75.0,
            method: 4,
            sharp_yuv: false,
            drawing: false,
            text: false,
            lossless: false,
        },
        EncoderChoice {
            label: "q75 m6 sharp yuv",
            quality: 75.0,
            method: 6,
            sharp_yuv: true,
            drawing: false,
            text: false,
            lossless: false,
        },
        EncoderChoice {
            label: "q75 m6 preset drawing",
            quality: 75.0,
            method: 6,
            sharp_yuv: false,
            drawing: true,
            text: false,
            lossless: false,
        },
        EncoderChoice {
            label: "q75 m6 preset text",
            quality: 75.0,
            method: 6,
            sharp_yuv: false,
            drawing: false,
            text: true,
            lossless: false,
        },
        EncoderChoice {
            label: "lossless m6",
            quality: 75.0,
            method: 6,
            sharp_yuv: false,
            drawing: false,
            text: false,
            lossless: true,
        },
        EncoderChoice {
            label: "lossless m4 (fast)",
            quality: 75.0,
            method: 4,
            sharp_yuv: false,
            drawing: false,
            text: false,
            lossless: true,
        },
    ];

    /// Encoder settings of one choice: the policy of the optimizer with the fields
    /// the choice changes on top.
    fn choice_config(choice: &EncoderChoice) -> webp::WebPConfig {
        let policy = OptimizeOptions {
            quality: choice.quality,
            method: choice.method,
            ..options()
        };
        let mut config = webp_config(&policy).unwrap();

        // `webp_config` is the lossy configuration of the pipeline. A lossless
        // choice overrides the two fields libwebp reads in that mode while
        // `quality` and `method` keep driving its effort, which is what makes the
        // comparison honest: `Encoder::encode_lossless` of the crate would not do
        // here, because it hardcodes quality 75 and drops the method of the policy.
        if choice.lossless {
            config.lossless = 1;
            config.alpha_compression = 0;
        }

        if choice.sharp_yuv {
            config.use_sharp_yuv = 1;
        }

        if choice.drawing {
            config.sns_strength = 25;
            config.filter_sharpness = 6;
            config.filter_strength = 10;
        }

        if choice.text {
            config.sns_strength = 0;
            config.filter_strength = 0;
            config.segments = 2;
        }

        config
    }

    /// One page taken through the real pipeline, up to the point where the encoder
    /// receives the pixels, with the time each phase took.
    struct PreparedPage {
        pixels: EncoderInput,
        /// The pixels the encoder is asked to store. Distortion is measured against
        /// this, so the resize is not mixed into the encoder's numbers.
        reference: Vec<u8>,
        source_bytes: u64,
        decode: std::time::Duration,
        resize: std::time::Duration,
        /// Bytes of a `.webp` page, kept so the two decoders can be timed on the
        /// very same file.
        webp_bytes: Option<Vec<u8>>,
    }

    fn prepare_page(path: &Path, options: &OptimizeOptions) -> PreparedPage {
        let webp_bytes = match lowercase_extension(path).as_str() {
            "webp" => fs::read(path).ok(),
            _ => None,
        };

        let started = Instant::now();
        let image = match webp_bytes.as_deref().and_then(decode_webp_bytes) {
            Some(image) => image,
            None => open_image(path).unwrap(),
        };
        let decode = started.elapsed();

        let started = Instant::now();
        let pixels = if image.width() > options.max_width {
            resize_lanczos(&image, options.max_width).unwrap()
        } else {
            flatten(image)
        };
        let resize = started.elapsed();

        let reference = if pixels.alpha {
            Vec::new()
        } else {
            pixels.data.clone()
        };

        PreparedPage {
            pixels,
            reference,
            source_bytes: size_of(path),
            decode,
            resize,
            webp_bytes,
        }
    }

    /// What the encoder comparison accumulated for one source class.
    #[derive(Clone, Copy)]
    struct ClassComparison {
        pages: usize,
        source: u64,
        /// Bytes every configuration of the table produced for this class.
        bytes: [u64; CHOICES],
        /// Pages of the class whose distortion could be scored, i.e. the ones
        /// without an alpha channel.
        scored: usize,
        psnr: f64,
        ssim: f64,
    }

    impl Default for ClassComparison {
        fn default() -> Self {
            Self {
                pages: 0,
                source: 0,
                bytes: [0; CHOICES],
                scored: 0,
                psnr: 0.0,
                ssim: 0.0,
            }
        }
    }

    /// Mean squared error between the reference pixels and another page.
    ///
    /// Distortion is accumulated in this domain instead of dB, because the dB of an
    /// average is not the average of the dB, and two distortions of the same page only
    /// add up here.
    fn mse(reference: &[u8], output: &[u8]) -> f64 {
        if reference.is_empty() || reference.len() != output.len() {
            return f64::NAN;
        }

        let sum: f64 = reference
            .iter()
            .zip(output)
            .map(|(a, b)| {
                let difference = f64::from(*a) - f64::from(*b);
                difference * difference
            })
            .sum();

        sum / reference.len() as f64
    }

    /// Peak signal to noise ratio a mean squared error stands for, in dB (higher is
    /// better; above ~40 dB the difference is invisible on a screen). A perfect match
    /// is `f64::INFINITY`.
    fn psnr_of(mse: f64) -> f64 {
        if mse <= 0.0 {
            return f64::INFINITY;
        }

        10.0 * (255.0 * 255.0 / mse).log10()
    }

    /// Peak signal to noise ratio between the reference pixels and the page the
    /// encoder produced.
    fn psnr(reference: &[u8], output: &[u8]) -> f64 {
        psnr_of(mse(reference, output))
    }

    /// Mean structural similarity of the luma over 8x8 blocks: the closer to 1, the
    /// more the page still looks like the reference. PSNR alone ranks a blurry page
    /// above a sharp one, which is the wrong way round for line art.
    fn luma_ssim(reference: &[u8], output: &[u8], width: u32) -> f64 {
        const WINDOW: usize = 8;
        // (0.01 * 255)^2 and (0.03 * 255)^2, the constants of the original paper.
        const C1: f64 = 6.5025;
        const C2: f64 = 58.5225;

        let length = reference.len().min(output.len());
        let luma = |data: &[u8]| -> Vec<f64> {
            data[..length]
                .chunks_exact(3)
                .map(|pixel| {
                    0.299 * f64::from(pixel[0])
                        + 0.587 * f64::from(pixel[1])
                        + 0.114 * f64::from(pixel[2])
                })
                .collect()
        };
        let (left, right) = (luma(reference), luma(output));
        let width = width as usize;
        let height = left.len() / width.max(1);

        if width < WINDOW || height < WINDOW {
            return f64::NAN;
        }

        let (mut sum, mut blocks) = (0.0, 0usize);

        for top in (0..=(height - WINDOW)).step_by(WINDOW) {
            for start in (0..=(width - WINDOW)).step_by(WINDOW) {
                let mut mean_left = 0.0;
                let mut mean_right = 0.0;

                for row in 0..WINDOW {
                    for column in 0..WINDOW {
                        let index = (top + row) * width + start + column;
                        mean_left += left[index];
                        mean_right += right[index];
                    }
                }

                let count = (WINDOW * WINDOW) as f64;
                mean_left /= count;
                mean_right /= count;

                let (mut variance_left, mut variance_right, mut covariance) = (0.0, 0.0, 0.0);

                for row in 0..WINDOW {
                    for column in 0..WINDOW {
                        let index = (top + row) * width + start + column;
                        let a = left[index] - mean_left;
                        let b = right[index] - mean_right;
                        variance_left += a * a;
                        variance_right += b * b;
                        covariance += a * b;
                    }
                }

                variance_left /= count;
                variance_right /= count;
                covariance /= count;

                sum += (2.0 * mean_left * mean_right + C1) * (2.0 * covariance + C2)
                    / ((mean_left * mean_left + mean_right * mean_right + C1)
                        * (variance_left + variance_right + C2));
                blocks += 1;
            }
        }

        if blocks == 0 {
            return f64::NAN;
        }

        sum / blocks as f64
    }

    /// Measures, on the real library, what every encoder configuration costs in
    /// bytes, in time and in distortion, so the policy is decided with the numbers
    /// of this library instead of an opinion.
    ///
    /// ```text
    /// cargo test measures_the_encoder_choices -- --ignored --nocapture
    /// ```
    ///
    /// The library comes from `MIHON_LIBRARY`, else from the settings the app has
    /// stored, else from the default folder of this machine.
    #[test]
    #[ignore = "reads the real library and takes a minute"]
    fn measures_the_encoder_choices() {
        let Some(library) = measurement_library() else {
            println!("no library found: set MIHON_LIBRARY to measure one");
            return;
        };

        let options = options();
        let pages = measurement_pages(&library, MEASURED_PAGES_PER_FORMAT);
        let mut bytes = vec![0u64; ENCODER_CHOICES.len()];
        let mut encode_time = vec![std::time::Duration::ZERO; ENCODER_CHOICES.len()];
        let mut psnr_total = vec![0.0; ENCODER_CHOICES.len()];
        let mut ssim_total = vec![0.0; ENCODER_CHOICES.len()];
        let mut measured = vec![0usize; ENCODER_CHOICES.len()];
        let mut source_total = 0u64;

        println!(
            "library: {}\n{} page(s), cap {} px, {} choice(s) per page",
            library.display(),
            pages.len(),
            options.max_width,
            ENCODER_CHOICES.len()
        );

        let mut class_comparison = [ClassComparison::default(); CLASS_COUNT];

        for path in &pages {
            let prepared = prepare_page(path, &options);
            source_total += prepared.source_bytes;

            // The class of the source is what the last table of this measurement
            // groups by. A `.webp` is the only page with the right to be left
            // untouched, which is why the comparison is not the same for all of them.
            let class = classify_source(path, &options);
            let bucket = class.index();

            class_comparison[bucket].pages += 1;
            class_comparison[bucket].source += prepared.source_bytes;

            // A WebP is also the only page that declares its own resolution, which
            // is what decides whether the cap is going to shrink it.
            let header = match webp_dimensions(path) {
                Some((width, height)) => format!(" | header {}x{}", width, height),
                None => String::new(),
            };

            println!(
                "\n{}/{} | {}x{} from {} KiB | {}{} | decode {:?}, resize {:?}",
                folder_name(path.parent().unwrap_or(Path::new(""))),
                folder_name(path),
                prepared.pixels.width,
                prepared.pixels.height,
                prepared.source_bytes / 1024,
                class.label(),
                header,
                prepared.decode,
                prepared.resize
            );

            if let Some(data) = &prepared.webp_bytes {
                let started = Instant::now();
                let decoded = decode_webp_with_image_crate(data).is_some();
                let pure_rust = started.elapsed();

                println!(
                    "    decode: pipeline {:?} against the image crate {:?} (image crate decoded: {})",
                    prepared.decode, pure_rust, decoded
                );
            }

            for (index, choice) in ENCODER_CHOICES.iter().enumerate() {
                let started = Instant::now();
                let Ok(encoded) = encode_webp(&prepared.pixels, &choice_config(choice)) else {
                    println!("    {:<22} failed to encode", choice.label);
                    continue;
                };
                let elapsed = started.elapsed();
                let (psnr_value, ssim_value) = if prepared.pixels.alpha {
                    (f64::NAN, f64::NAN)
                } else {
                    match decode_webp_bytes(&encoded) {
                        Some(decoded) => {
                            let output = decoded.to_rgb8().into_raw();

                            (
                                psnr(&prepared.reference, &output),
                                luma_ssim(&prepared.reference, &output, prepared.pixels.width),
                            )
                        }
                        None => (f64::NAN, f64::NAN),
                    }
                };

                println!(
                    "    {:<22} {:>7.1} KiB {:>6.1}% | encode {:>8.2?} | PSNR {:>5.2} dB | SSIM {:.4}",
                    choice.label,
                    encoded.len() as f64 / 1024.0,
                    100.0 * encoded.len() as f64 / prepared.source_bytes as f64,
                    elapsed,
                    psnr_value,
                    ssim_value
                );

                bytes[index] += encoded.len() as u64;
                encode_time[index] += elapsed;
                psnr_total[index] += psnr_value;
                ssim_total[index] += ssim_value;
                measured[index] += 1;

                class_comparison[bucket].bytes[index] += encoded.len() as u64;

                // Only the configuration the pipeline uses today (index 0, the
                // baseline the table is relative to) is scored per class, and only
                // when the page has no alpha channel: an alpha page returns `NaN`,
                // which would poison an average.
                if index == 0 && psnr_value.is_finite() && ssim_value.is_finite() {
                    class_comparison[bucket].scored += 1;
                    class_comparison[bucket].psnr += psnr_value;
                    class_comparison[bucket].ssim += ssim_value;
                }
            }
        }

        println!(
            "\n=== averages of {} page(s), {} MiB of source ===",
            pages.len(),
            source_total / 1024 / 1024
        );
        println!(
            "{:<22} {:>9} {:>7} {:>9} {:>8} {:>7} {:>7} {:>7}",
            "configuration", "KiB", "share", "encode", "PSNR", "SSIM", "bytes", "time"
        );

        for (index, choice) in ENCODER_CHOICES.iter().enumerate() {
            if measured[index] == 0 || measured[0] == 0 {
                continue;
            }

            let count = measured[index] as f64;
            let average_bytes = bytes[index] as f64 / count / 1024.0;
            let average_time = encode_time[index] / measured[index] as u32;
            let baseline_bytes = bytes[0] as f64 / measured[0] as f64 / 1024.0;
            let baseline_time = encode_time[0] / measured[0] as u32;

            println!(
                "{:<22} {:>9.1} {:>6.1}% {:>9.2?} {:>6.2} dB {:>7.4} {:>6.1}% {:>6.1}%",
                choice.label,
                average_bytes,
                100.0 * bytes[index] as f64 / source_total as f64,
                average_time,
                psnr_total[index] / count,
                ssim_total[index] / count,
                100.0 * average_bytes / baseline_bytes,
                100.0 * average_time.as_secs_f64() / baseline_time.as_secs_f64()
            );
        }

        // The question the lossless rows answer: a page whose own bytes are already
        // lossy pays a second generation when the cap shrinks it. Would storing the
        // resized page without loss beat the lossy re-encode of the pipeline (A),
        // and, above all, beat leaving the file untouched (C)?
        //
        // Both (A) and (B) pay the same resampling of the cap, so it cancels in the
        // comparison: what is left is the price, in bytes, of adding no generation
        // to the pixels. (B) is exact by construction, which is why its distortion
        // against the reference is not scored here.
        let lossless_index = ENCODER_CHOICES
            .iter()
            .position(|choice| choice.lossless && choice.method == options.method)
            .expect("the table holds the lossless encoder of the policy");

        println!("\n=== (A) current policy against (B) lossless and (C) the source ===");
        println!(
            "{:<20} {:>6} {:>10} {:>10} {:>10} {:>9} {:>9} {:>9}",
            "source class", "pages", "(A) KiB", "(B) KiB", "(C) KiB", "(B)/(C)", "(A) PSNR", "(A) SSIM"
        );

        for class in SourceClass::all() {
            let summary = class_comparison[class.index()];

            if summary.pages == 0 || summary.source == 0 {
                continue;
            }

            let count = summary.pages as f64;
            let current = summary.bytes[0] as f64 / count / 1024.0;
            let lossless = summary.bytes[lossless_index] as f64 / count / 1024.0;
            let source = summary.source as f64 / count / 1024.0;
            let (psnr, ssim) = if summary.scored > 0 {
                (
                    summary.psnr / summary.scored as f64,
                    summary.ssim / summary.scored as f64,
                )
            } else {
                (f64::NAN, f64::NAN)
            };

            println!(
                "{:<20} {:>6} {:>10.1} {:>10.1} {:>10.1} {:>8.1}% {:>6.2} dB {:>9.4}",
                class.label(),
                summary.pages,
                current,
                lossless,
                source,
                100.0 * lossless / source,
                psnr,
                ssim
            );
        }

        println!(
            "\n(B)/(C) is the decisive number: below 100% storing the resized page \
             without loss would be smaller than keeping the file, which is the only \
             case where it could be worth paying the cap without a second generation."
        );
    }

    /// Widths the page is really drawn at: the 1080x2408 screen this library is read
    /// on, in portrait and in landscape. The reader scales every page to the width of
    /// the screen (`SCALE_TYPE_FIT_WIDTH`), which is what the width cap is tuned for.
    const READER_WIDTHS: [u32; 2] = [1080, 2408];

    /// Lossy WebP pages the generation measurement reads from the library.
    const MEASURED_WEBP_PAGES: usize = 4;

    /// Distortion the project itself calls invisible on a screen, in dB (see the doc
    /// of `psnr`).
    const INVISIBLE_PSNR: f64 = 40.0;

    /// Lossy WebP pages the width cap would shrink, i.e. the subset that pays a
    /// second generation. The biggest ones first, so the sample is the same on every
    /// run and covers the pages where the cost actually is.
    fn wide_lossy_webp_pages(library: &Path, cap: u32, limit: usize) -> Vec<PathBuf> {
        let mut pages: Vec<PathBuf> = Vec::new();

        for folder in directory_entries(library)
            .unwrap_or_default()
            .into_iter()
            .take(MEASURED_FOLDERS)
        {
            for (file, _) in collect_tasks(&folder, &folder).unwrap_or_default() {
                if lowercase_extension(&file) != "webp" {
                    continue;
                }

                let Ok(bytes) = fs::read(&file) else { continue };
                let Some(features) = webp::BitstreamFeatures::new(&bytes) else {
                    continue;
                };

                let stores_without_loss =
                    matches!(features.format(), Some(webp::BitstreamFormat::Lossless));

                if features.has_animation() || stores_without_loss || features.width() <= cap {
                    continue;
                }

                pages.push(file);
            }
        }

        pages.sort_by_key(|file| {
            std::cmp::Reverse(fs::metadata(file).map(|data| data.len()).unwrap_or(0))
        });
        pages.truncate(limit);

        pages
    }

    /// Raw RGB pixels as an image, which is the layout every page of this measurement
    /// is in (the alpha ones are skipped).
    fn image_rgb(data: Vec<u8>, width: u32, height: u32) -> image::DynamicImage {
        image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(width, height, data).unwrap())
    }

    /// Resizes an image to explicit dimensions with the same Lanczos3 kernel the
    /// pipeline uses. `resize_lanczos` derives the height from a width, which cannot
    /// put images of different heights on the same grid -- and comparing them pixel
    /// by pixel is exactly what the measurement below needs.
    fn resize_rgb_exact(image: &image::DynamicImage, width: u32, height: u32) -> Vec<u8> {
        let options = fir::ResizeOptions::new()
            .resize_alg(fir::ResizeAlg::Convolution(fir::FilterType::Lanczos3));
        let mut resized = fir::images::Image::new(width, height, fir::PixelType::U8x3);
        let mut resizer = fir::Resizer::new();

        resizer.resize(image, &mut resized, Some(&options)).unwrap();

        resized.into_vec()
    }

    /// The lossless configuration of the policy, i.e. the `lossless mN` row of the
    /// encoder table, so this measurement and that table agree on what (B) is.
    fn lossless_policy_config(options: &OptimizeOptions) -> webp::WebPConfig {
        let choice = ENCODER_CHOICES
            .iter()
            .find(|choice| choice.lossless && choice.method == options.method)
            .expect("the table holds the lossless encoder of the policy");

        choice_config(choice)
    }

    /// Measures what the second generation of a wide lossy WebP costs, at the
    /// resolution the encoder works on and at the widths the reader really draws the
    /// page at.
    ///
    /// The first generation is already inside the page (C) keeps, so it is common to
    /// every alternative and cancels: what is left is what the re-encode of the
    /// pipeline (A) costs against (C) and against the resize alone, which is what (B)
    /// would pay. Upscaling to the reader width smooths both sides of every
    /// comparison, so these numbers simulate what the eye sees, optimistically by
    /// construction, and are not a perceptual metric.
    ///
    /// ```text
    /// cargo test measures_the_generation_of_a_wide_webp -- --ignored --nocapture
    /// ```
    #[test]
    #[ignore = "reads the real library"]
    fn measures_the_generation_of_a_wide_webp() {
        let Some(library) = measurement_library() else {
            println!("no library found: set MIHON_LIBRARY to measure one");
            return;
        };

        let options = options();
        let pages = wide_lossy_webp_pages(&library, options.max_width, MEASURED_WEBP_PAGES);

        if pages.is_empty() {
            println!(
                "no lossy WebP wider than {} px among the first {} folder(s) of {}",
                options.max_width,
                MEASURED_FOLDERS,
                library.display()
            );
            return;
        }

        let config = webp_config(&options).unwrap();
        let lossless = lossless_policy_config(&options);

        println!(
            "library: {}\n{} page(s) wider than {} px, q{} m{}",
            library.display(),
            pages.len(),
            options.max_width,
            options.quality,
            options.method
        );

        // Every sample is a (sum, count) pair, so a page that is skipped cannot drag
        // an average towards zero. The sums are mean squared errors, not dB.
        let mut cap = (0.0, 0usize);
        let mut cap_ssim = (0.0, 0usize);
        let mut total = [(0.0, 0usize); READER_WIDTHS.len()];
        let mut total_ssim = [(0.0, 0usize); READER_WIDTHS.len()];
        let mut resampled = [(0.0, 0usize); READER_WIDTHS.len()];
        let mut resampled_ssim = [(0.0, 0usize); READER_WIDTHS.len()];
        let mut regenerated = [(0.0, 0usize); READER_WIDTHS.len()];
        let mut source_bytes = 0u64;
        let mut output_bytes = 0u64;

        for path in &pages {
            let Ok(bytes) = fs::read(path) else { continue };
            let Some(source) = decode_webp_bytes(&bytes) else {
                println!("{}: could not be decoded", folder_name(path));
                continue;
            };

            let (source_width, source_height) = (source.width(), source.height());
            // The pixels the encoder is fed: the reference of every distortion below.
            let resized = resize_lanczos(&source, options.max_width).unwrap();

            if resized.alpha {
                println!("{}: alpha page, not scored", folder_name(path));
                continue;
            }

            // (A): one more lossy generation on top of the resize, which is exactly
            // what the pipeline writes today.
            let encoded = encode_webp(&resized, &config).unwrap();
            let lossy = decode_webp_bytes(&encoded).unwrap().to_rgb8().into_raw();

            // (B) is stored too, so the byte table of the other measurement is not
            // taken on faith: it has to come back identical to the reference.
            let exact = encode_webp(&resized, &lossless).unwrap();
            let exact = decode_webp_bytes(&exact).unwrap().to_rgb8().into_raw();

            source_bytes += size_of(path);
            output_bytes += encoded.len() as u64;

            println!(
                "\n{} | header {}x{} | {} KiB -> {}x{} | (A) {} KiB",
                folder_name(path),
                source_width,
                source_height,
                size_of(path) / 1024,
                resized.width,
                resized.height,
                encoded.len() / 1024
            );

            // The second generation alone, at the resolution the encoder works on.
            let cap_error = mse(&resized.data, &lossy);
            let cap_page_ssim = luma_ssim(&resized.data, &lossy, resized.width);

            cap.0 += cap_error;
            cap.1 += 1;
            cap_ssim.0 += cap_page_ssim;
            cap_ssim.1 += 1;

            println!(
                "    (A) vs the resized page: PSNR {:.2} dB | SSIM {:.4} (the 2nd generation alone)",
                psnr_of(cap_error),
                cap_page_ssim
            );

            if exact != resized.data {
                println!("    (B) lossless did not reproduce the resized page exactly");
            }

            let source_image = image_rgb(source.to_rgb8().into_raw(), source_width, source_height);
            let lossy_image = image_rgb(lossy, resized.width, resized.height);
            let resized_image = image_rgb(resized.data.clone(), resized.width, resized.height);

            // What the eye sees: (C), (B) and (A) are put on the grid of the reader,
            // which is what makes the three of them comparable at all.
            for (index, display) in READER_WIDTHS.iter().enumerate() {
                let (view_width, view_height) =
                    resize_target(source_width, source_height, *display);

                let source_view = resize_rgb_exact(&source_image, view_width, view_height);
                let lossy_view = resize_rgb_exact(&lossy_image, view_width, view_height);
                let resized_view = resize_rgb_exact(&resized_image, view_width, view_height);

                // (A) against (C): the resize plus the second generation together.
                let total_error = mse(&source_view, &lossy_view);
                let ssim_lossy = luma_ssim(&source_view, &lossy_view, view_width);
                // The resize alone, i.e. what (B) would pay and (C) does not.
                let resampled_error = mse(&source_view, &resized_view);
                let ssim_resize = luma_ssim(&source_view, &resized_view, view_width);
                // The second generation alone, on the very same grid.
                let regenerated_error = mse(&resized_view, &lossy_view);

                total[index].0 += total_error;
                total[index].1 += 1;
                total_ssim[index].0 += ssim_lossy;
                total_ssim[index].1 += 1;
                resampled[index].0 += resampled_error;
                resampled[index].1 += 1;
                resampled_ssim[index].0 += ssim_resize;
                resampled_ssim[index].1 += 1;
                regenerated[index].0 += regenerated_error;
                regenerated[index].1 += 1;

                println!(
                    "    at {} px wide: (A) vs (C) PSNR {:>5.2} dB | SSIM {:.4} | \
                     resize alone PSNR {:>5.2} dB | SSIM {:.4}",
                    display,
                    psnr_of(total_error),
                    ssim_lossy,
                    psnr_of(resampled_error),
                    ssim_resize
                );
            }
        }

        let average = |samples: (f64, usize)| {
            if samples.1 == 0 {
                f64::NAN
            } else {
                samples.0 / samples.1 as f64
            }
        };

        println!(
            "\n=== averages | {} KiB of source -> {} KiB after (A) ({:.1}%) ===",
            source_bytes / 1024,
            output_bytes / 1024,
            100.0 * output_bytes as f64 / source_bytes as f64
        );
        println!(
            "at the cap: (A) vs the resized page    PSNR {:>5.2} dB | SSIM {:.4}",
            psnr_of(average(cap)),
            average(cap_ssim)
        );

        for (index, display) in READER_WIDTHS.iter().enumerate() {
            let total_error = average(total[index]);
            let resampled_error = average(resampled[index]);
            let regenerated_error = average(regenerated[index]);

            println!(
                "at {:>4} px wide: (A) vs (C) PSNR {:>5.2} dB | SSIM {:.4} | \
                 resize alone PSNR {:>5.2} dB | SSIM {:.4}",
                display,
                psnr_of(total_error),
                average(total_ssim[index]),
                psnr_of(resampled_error),
                average(resampled_ssim[index])
            );
            println!(
                "                squared error: {:.0}% the resize of the cap ({:>5.2} dB \
                 alone) | {:.0}% the 2nd generation ({:>5.2} dB alone)",
                100.0 * resampled_error / total_error,
                psnr_of(resampled_error),
                100.0 * regenerated_error / total_error,
                psnr_of(regenerated_error)
            );
        }

        println!(
            "\n`resize alone` is what (B) would cost and what (C) does not pay, and the \
             gap up to `(A) vs (C)` is the second generation; the two shares do not add \
             to 100%, because the two distortions are not independent. Downscaling to \
             1080 hides the resize -- it alone lands above the {:.0} dB this project \
             calls invisible -- so there the second generation is what is left, while \
             enlarging to 2408 exposes exactly the detail the cap threw away and the \
             resize becomes the dominant term. The two widths bracket the answer, the \
             way portrait and landscape reading do.",
            INVISIBLE_PSNR
        );
    }

    /// Wall clock of the same pages encoded with different numbers of threads: the
    /// encoder of method 6 is AVX2 heavy, so hyper threading may cost more than it
    /// gives.
    ///
    /// ```text
    /// cargo test measures_the_thread_scaling -- --ignored --nocapture
    /// ```
    #[test]
    #[ignore = "reads the real library and takes a few minutes"]
    fn measures_the_thread_scaling() {
        let Some(library) = measurement_library() else {
            println!("no library found: set MIHON_LIBRARY to measure one");
            return;
        };

        let options = options();
        let pages = measurement_pages(&library, MEASURED_PAGES_PER_FORMAT * 3);
        let config = webp_config(&options).unwrap();
        // Decoded once: what is measured is the encoder under a different number of
        // threads, not the decode.
        let prepared: Vec<EncoderInput> = pages
            .iter()
            .map(|path| prepare_page(path, &options).pixels)
            .collect();
        let pixels: u64 = prepared
            .iter()
            .map(|page| u64::from(page.width) * u64::from(page.height))
            .sum();

        println!(
            "{} page(s), {:.1} Mpixel(s), method {} q{}",
            prepared.len(),
            pixels as f64 / 1_000_000.0,
            options.method,
            options.quality
        );

        for threads in [2, 4, 6, 8, 12] {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap();
            let started = Instant::now();

            pool.install(|| {
                prepared.par_iter().for_each(|page| {
                    let _ = encode_webp(page, &config);
                })
            });

            let elapsed = started.elapsed();

            println!(
                "{:>2} thread(s): {:>8.2?} ({:.2} Mpixel/s)",
                threads,
                elapsed,
                pixels as f64 / 1_000_000.0 / elapsed.as_secs_f64()
            );
        }
    }

    /// The width cap the policy uses today, and the long side of the screen of the
    /// phone this library is read on: the two candidates the histogram below compares.
    const NARROW_CAP: u32 = settings::DEFAULT_MAX_WIDTH;
    const WIDE_CAP: u32 = 2400;

    /// Ranges the histogram groups the pages by. The second one is the one the width
    /// of the cap decides about: a lossy WebP in it is re-encoded at [`NARROW_CAP`] and
    /// left untouched at [`WIDE_CAP`].
    const WIDTH_RANGES: [(&str, u32, u32); 4] = [
        ("<= 1600", 0, NARROW_CAP),
        ("1601-2400", NARROW_CAP + 1, WIDE_CAP),
        ("2401-3200", WIDE_CAP + 1, 3200),
        ("> 3200", 3201, u32::MAX),
    ];

    /// What the histogram accumulated for one range of widths.
    #[derive(Clone, Copy, Default)]
    struct WidthBucket {
        pages: usize,
        bytes: u64,
        /// Pages the cap of today leaves untouched.
        narrow_kept: usize,
        /// The same count under the wider cap. A cap can only turn a converted page
        /// into a kept one, never the other way round.
        wide_kept: usize,
        /// Sum of [`pixel_ratio`] over the bytes of the range, i.e. the pixels the wider
        /// cap would carry, weighted the way the bytes of the library are.
        weighted_ratio: f64,
    }

    /// Pixels the wider cap would carry over the pixels the narrower one carries, for a
    /// page of this width: the ratio of the areas, since both caps keep the aspect.
    ///
    /// A page under the narrow cap is not resized by either, so the ratio is 1; one
    /// between the two caps is only resized by the narrow one, so the ratio is
    /// `(width / narrow)^2`; one over both is resized by the two, so it is
    /// `(wide / narrow)^2` whatever its width.
    fn pixel_ratio(width: u32) -> f64 {
        let narrow = f64::from(u32::min(width, NARROW_CAP));
        let wide = f64::from(u32::min(width, WIDE_CAP));

        (wide / narrow).powi(2)
    }

    /// Dimensions the header of a page declares, whatever its extension claims to be.
    /// The WebP header is read first because that is also the one the `Kept` rule of
    /// the optimizer reads.
    fn source_dimensions(path: &Path) -> Option<(u32, u32)> {
        if lowercase_extension(path) == "webp" {
            if let Some(dimensions) = webp_dimensions(path) {
                return Some(dimensions);
            }
        }

        image::ImageReader::open(path)
            .ok()?
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()
    }

    /// Bytes read from the head of a `.webp` to learn its width and its class.
    ///
    /// The header of a WebP lives in the first bytes of the file, and `WebPGetFeatures`
    /// -- which is what `BitstreamFeatures::new` calls -- does not ask for the picture
    /// itself: `have_all_data` is false on that path, so the truncation checks of
    /// libwebp are skipped. A library of tens of thousands of pages therefore does not
    /// have to be read whole just to be counted. A bitstream the head is not enough for
    /// falls back to the whole file, and this measurement reports how much it read, so
    /// the fallback is visible instead of assumed.
    const WEBP_HEAD_BYTES: usize = 4096;

    /// Reads the head of a file, i.e. at most [`WEBP_HEAD_BYTES`] of it.
    fn read_head(path: &Path) -> std::io::Result<Vec<u8>> {
        use std::io::Read;

        let mut file = fs::File::open(path)?;
        let mut buffer = vec![0u8; WEBP_HEAD_BYTES];
        let mut filled = 0usize;

        while filled < buffer.len() {
            match file.read(&mut buffer[filled..]) {
                Ok(0) => break,
                Ok(read) => filled += read,
                Err(error) => return Err(error),
            }
        }

        buffer.truncate(filled);

        Ok(buffer)
    }

    /// What a page told the histogram, and what it cost to learn it.
    struct InspectedPage {
        width: u32,
        class: SourceClass,
        /// Bytes read from the file, which is what says whether the head was enough.
        bytes: u64,
    }

    /// Width and class of a page, reading as little as possible of it.
    ///
    /// A `.webp` only has its head read, because a single header gives both its width
    /// and the class the `Kept` rule looks at. Every other page only has its header read
    /// by the `image` crate, which does not decode the picture either. `None` when
    /// neither the WebP header nor the guessed format could be read.
    fn inspect_page(path: &Path, options: &OptimizeOptions) -> Option<InspectedPage> {
        if lowercase_extension(path) == "webp" {
            let head = read_head(path).ok();

            if let Some(head) = head.as_deref() {
                if let Some(features) = webp::BitstreamFeatures::new(head) {
                    return Some(InspectedPage {
                        width: features.width(),
                        class: classify_webp_bytes(head, options),
                        bytes: head.len() as u64,
                    });
                }
            }

            // A head the WebP header does not fit in: reading the whole file is the only
            // way left to know what it holds.
            let bytes = fs::read(path).ok()?;
            let features = webp::BitstreamFeatures::new(&bytes)?;
            let head_bytes = head.map_or(0, |head| head.len()) as u64;

            return Some(InspectedPage {
                width: features.width(),
                class: classify_webp_bytes(&bytes, options),
                bytes: head_bytes + bytes.len() as u64,
            });
        }

        // A page that is not a WebP: the class comes from the name alone, exactly like
        // `classify_source` decides it.
        let class = if is_convertible(path) {
            SourceClass::Convertible
        } else {
            SourceClass::Copied
        };

        Some(InspectedPage {
            width: source_dimensions(path)?.0,
            class,
            bytes: 0,
        })
    }

    /// True when the optimizer writes the page into the optimized folder unchanged: a
    /// lossy WebP the cap would not touch, or an animation.
    fn is_kept(class: SourceClass) -> bool {
        matches!(class, SourceClass::LossyNarrow | SourceClass::Animated)
    }

    /// Histogram of the widths of the pages a run would touch, with what each width cap
    /// decides about them.
    ///
    /// Only the headers are read, so this costs seconds even on a library of tens of
    /// thousands of pages, and it is the cheapest way to see how much of a library the
    /// width of the cap actually decides about.
    ///
    /// ```text
    /// cargo test measures_the_source_widths -- --ignored --nocapture
    /// ```
    ///
    /// `MIHON_FOLDERS` sets how many folders are walked (0 means all of them) and
    /// `MIHON_LIBRARY` which library.
    #[test]
    #[ignore = "reads the real library"]
    fn measures_the_source_widths() {
        let Some(library) = measurement_library() else {
            println!("no library found: set MIHON_LIBRARY to measure one");
            return;
        };

        let selected = spread_folders(&library, measurement_folders(&library, MEASURED_FOLDERS));
        let folders = selected.len();
        let narrow = OptimizeOptions {
            max_width: NARROW_CAP,
            ..options()
        };
        let mut buckets = [WidthBucket::default(); WIDTH_RANGES.len()];
        let mut pages = 0usize;
        let mut bytes = 0u64;
        let mut read = 0u64;
        let mut unreadable = 0usize;
        let mut inspecting = std::time::Duration::ZERO;
        let started = Instant::now();

        for folder in selected {
            for (file, _) in collect_tasks(&folder, &folder).unwrap_or_default() {
                // A GIF, a `.tif` or a `ComicInfo.xml` is copied whatever the cap is, so
                // the width of the cap has nothing to decide about them.
                if !is_convertible(&file) {
                    continue;
                }

                let opening = Instant::now();
                let inspected = inspect_page(&file, &narrow);

                inspecting += opening.elapsed();

                let Some(inspected) = inspected else {
                    unreadable += 1;
                    continue;
                };

                let (width, class) = (inspected.width, inspected.class);

                read += inspected.bytes;

                let index = WIDTH_RANGES
                    .iter()
                    .position(|(_, low, high)| (*low..=*high).contains(&width))
                    .unwrap_or(WIDTH_RANGES.len() - 1);
                let size = size_of(&file);

                // Only a lossy WebP is decided by the width of the cap: every other page
                // is converted or kept whatever the cap is.
                let wide_kept = match class {
                    SourceClass::LossyWide => width <= WIDE_CAP,
                    other => is_kept(other),
                };

                let ratio = pixel_ratio(width);

                pages += 1;
                bytes += size;
                buckets[index].pages += 1;
                buckets[index].bytes += size;
                buckets[index].narrow_kept += usize::from(is_kept(class));
                buckets[index].wide_kept += usize::from(wide_kept);
                buckets[index].weighted_ratio += ratio * size as f64;
            }
        }

        if pages == 0 {
            println!(
                "no convertible page in {} folder(s) of {}",
                folders,
                library.display()
            );
            return;
        }

        println!(
            "library: {}\n{} folder(s) | {} page(s), {} MiB | {} MiB read ({:.3}%) | \
             inspect {:?} of {:?}",
            library.display(),
            folders,
            pages,
            bytes / 1024 / 1024,
            read / 1024 / 1024,
            100.0 * read as f64 / bytes as f64,
            inspecting,
            started.elapsed()
        );

        if unreadable > 0 {
            println!(
                "{} page(s) whose header could not be read were left out",
                unreadable
            );
        }

        println!(
            "\n=== widths | cap {} px against {} px ===",
            NARROW_CAP, WIDE_CAP
        );
        println!(
            "{:<12} {:>7} {:>10} {:>7} {:>8} | {:>10} {:>10} | {:>6}",
            "range", "pages", "bytes", "share", "pixels", "kept 1600", "kept 2400", "stops"
        );

        let mut stopping = (0usize, 0u64);
        let mut weighted_ratio = 0.0f64;

        for (index, (label, _, _)) in WIDTH_RANGES.iter().enumerate() {
            let bucket = buckets[index];

            if bucket.pages == 0 {
                continue;
            }

            let stops = bucket.wide_kept.saturating_sub(bucket.narrow_kept);

            stopping.0 += stops;
            // Only the share of the range that stops is counted, which is exact when the
            // range is homogeneous and an estimate otherwise.
            stopping.1 += bucket.bytes * stops as u64 / bucket.pages as u64;
            weighted_ratio += bucket.weighted_ratio;

            println!(
                "{:<12} {:>7} {:>7} KiB {:>6.1}% {:>7.2}x | {:>10} {:>10} | {:>6}",
                *label,
                bucket.pages,
                bucket.bytes / 1024,
                100.0 * bucket.bytes as f64 / bytes as f64,
                bucket.weighted_ratio / bucket.bytes as f64,
                bucket.narrow_kept,
                bucket.wide_kept,
                stops
            );
        }

        println!(
            "\nThe pages of this library would carry {:.2}x the pixels they carry today if \
             the cap moved from {} to {} px, weighted by their bytes. That ratio, and not \
             the 2.25x of a page both caps resize, is what a run would have to pay for, \
             and what the bytes a run really writes can be compared against.",
            weighted_ratio / bytes as f64,
            NARROW_CAP,
            WIDE_CAP
        );

        println!(
            "\n{} page(s), {} MiB, stop being re-encoded when the cap moves from {} to {} \
             px: they reach the optimized folder with their own bytes instead of the \
             smaller WebP a re-encode produced, and pay no second generation in exchange. \
             Every other page keeps the outcome it has today, but a page wider than {} px \
             is still re-encoded, to a bigger size: that part of the bill is not a page \
             count but the pixel ratio of the cap.",
            stopping.0,
            stopping.1 / 1024 / 1024,
            NARROW_CAP,
            WIDE_CAP,
            WIDE_CAP
        );
    }
}

