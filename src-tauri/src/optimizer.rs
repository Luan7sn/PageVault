use std::borrow::Cow;
use std::fs;
use std::io::{BufWriter, Read};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use fast_image_resize as fir;
use fast_image_resize::IntoImageView;
use rayon::prelude::*;
use rgb::FromSlice;
use tauri::{AppHandle, Manager};

use crate::archive::{compact_chapters_with_metadata, compaction_summary, Compaction};
use crate::commands::{emit_progress, emit_progress_done};
use crate::fs_utils::{
    create_folder, directory_entries, folder_name, format_duration, has_any_extension,
    has_extension,
};
use crate::policy::{
    current_optimized_folders, discard_done_log, open_done_log, read_done_folders, write_policy,
    DoneLog, OptimizeOptions,
};
use crate::settings::{self, OutputFormat};

/// Extensions the optimizer converts, including AVIF and JPEG XL.
/// Anything else (a GIF, a `.tif`, a `ComicInfo.xml`) is copied with its own
/// name, which is what `processar_uma_imagem` did for a name outside its list.
pub(crate) const CONVERTIBLE_EXTENSIONS: [&str; 8] =
    ["jpg", "jpeg", "png", "bmp", "tiff", "webp", "avif", "jxl"];

/// Extensions already stored in a compressed format supported by Mihon, where
/// re-encoding is skipped if the output saves less than `MIN_SAVINGS_PERCENT`.
const SIZE_GUARDED_EXTENSIONS: [&str; 5] = ["jpg", "jpeg", "webp", "avif", "jxl"];

/// Minimum byte savings percentage required to replace a size-guarded original.
const MIN_SAVINGS_PERCENT: u64 = 5;

/// Bytes read from the head of a `.webp` to inspect its bitstream header without
/// loading the whole file into memory.
const WEBP_HEAD_BYTES: usize = 4096;

/// Bytes read from the head of an `.avif` to inspect its ISOBMFF boxes.
const AVIF_HEAD_BYTES: usize = 16 * 1024;

/// Windows process creation flag that suppresses a flashing console window when
/// spawning the `cjxl` sidecar.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Downscale resampling filter used by `fast_image_resize` to reduce ringing on
/// manga line art and text.
pub(crate) const DOWNSCALE_FILTER: fir::FilterType = fir::FilterType::CatmullRom;

/// Conservative thresholds for detecting achromatic B&W pages with minor chroma
/// scanner noise while preserving sepia/tinted pages and color accents.
const BW_MILD_CHROMA: u8 = 18;
const BW_STRONG_CHROMA: u8 = 32;
const BW_MAX_MEAN_CHROMA: u64 = 4;

/// Minimum interval between two progress events, to avoid flooding the webview.
const PROGRESS_INTERVAL_MS: u64 = 100;

const OPTIMIZE_EVENT: &str = "optimize-progress";

/// The files one series still has to process, under the name of its folder.
pub(crate) type FolderTasks = (String, Vec<(PathBuf, PathBuf)>);

/// Pre-resolved encoder state constructed once before the parallel loop.
pub(crate) enum EncoderContext {
    Webp(webp::WebPConfig),
    Avif { avifenc_path: Option<PathBuf> },
    Jxl { cjxl_path: PathBuf },
}

/// What the optimizer did with one file, which is what the summary counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ProcessingOutcome {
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
pub(crate) struct EncoderInput {
    pub(crate) data: Vec<u8>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) alpha: bool,
}

/// True when the optimizer converts the file, i.e. when its extension is in the
/// list the original script used.
pub(crate) fn is_convertible(path: &Path) -> bool {
    has_any_extension(path, &CONVERTIBLE_EXTENSIONS)
}

/// True when keeping the original file is guarded by a minimum savings check.
fn is_size_guarded(path: &Path) -> bool {
    has_any_extension(path, &SIZE_GUARDED_EXTENSIONS)
}

pub(crate) fn build_encoder_context(
    app: Option<&AppHandle>,
    options: &OptimizeOptions,
) -> Result<EncoderContext, String> {
    match options.output_format {
        OutputFormat::Webp => Ok(EncoderContext::Webp(webp_config(options)?)),
        OutputFormat::Avif => {
            let avifenc_path = resolve_verified_avifenc_path(app).ok();
            if avifenc_path.is_none() {
                log::warn!("avifenc sidecar not found; falling back to pure-Rust ravif encoder");
            }
            Ok(EncoderContext::Avif { avifenc_path })
        }
        OutputFormat::Jxl => Ok(EncoderContext::Jxl {
            cjxl_path: resolve_verified_cjxl_path(app)?,
        }),
    }
}

pub(crate) struct BatchStats {
    pub(crate) converted: usize,
    pub(crate) kept: usize,
    pub(crate) copied: usize,
    pub(crate) skipped: usize,
    pub(crate) failed: usize,
    pub(crate) processed: usize,
    pub(crate) completed_folders: usize,
    pub(crate) incomplete_folders: Vec<String>,
    pub(crate) cancelled: bool,
}

pub(crate) fn execute_optimize_tasks<F>(
    tasks: &[(usize, PathBuf, PathBuf)],
    per_folder: &[FolderTasks],
    options: &OptimizeOptions,
    encoder: &EncoderContext,
    done_log: &DoneLog,
    cancel: &AtomicBool,
    on_progress: F,
) -> BatchStats
where
    F: Fn(usize, &Path) + Sync,
{
    let converted = AtomicUsize::new(0);
    let kept = AtomicUsize::new(0);
    let copied = AtomicUsize::new(0);
    let skipped = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let processed = AtomicUsize::new(0);

    let remaining: Vec<AtomicUsize> = per_folder
        .iter()
        .map(|(_, files)| AtomicUsize::new(files.len()))
        .collect();

    tasks.par_iter().for_each_init(
        fir::Resizer::new,
        |resizer, (index, source, destination_folder)| {
            if cancel.load(Ordering::Relaxed) {
                return;
            }

            match process_file(source, destination_folder, options, encoder, resizer, false) {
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
            on_progress(done, source);

            // The last file of a series marks it as finished: that is the line a run
            // interrupted later on reads before starting over.
            if remaining[*index].fetch_sub(1, Ordering::Relaxed) == 1 {
                done_log.record(&per_folder[*index].0);
            }
        },
    );

    let cancelled = cancel.load(Ordering::Relaxed);
    let mut completed_folders = 0usize;
    let mut incomplete_folders = Vec::new();

    for (index, (name, _)) in per_folder.iter().enumerate() {
        if remaining[index].load(Ordering::Relaxed) == 0 {
            completed_folders += 1;
        } else {
            incomplete_folders.push(name.clone());
        }
    }

    BatchStats {
        converted: converted.load(Ordering::Relaxed),
        kept: kept.load(Ordering::Relaxed),
        copied: copied.load(Ordering::Relaxed),
        skipped: skipped.load(Ordering::Relaxed),
        failed: failed.load(Ordering::Relaxed),
        processed: processed.load(Ordering::Relaxed),
        completed_folders,
        incomplete_folders,
        cancelled,
    }
}

pub(crate) fn optimize(app: AppHandle, cancel: Arc<AtomicBool>) -> Result<String, String> {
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
        return Err("No series found in the library folder.".to_string());
    }

    let already_optimized = current_optimized_folders(&settings, &options)?;
    // Series a run that was interrupted had already finished: rebuilding them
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
            if cancel.load(Ordering::Relaxed) {
                return Ok((name.clone(), Vec::new()));
            }

            collect_tasks(source, destination)
                .map(|tasks| (name.clone(), tasks))
                .map_err(|e| format!("Failed to list the files of '{}': {}", name, e))
        })
        .collect();

    let per_folder = collected?;

    if cancel.load(Ordering::Relaxed) {
        let summary = format!(
            "Optimization cancelled after {}: 0 series completed. Progress was saved and can be resumed.",
            format_duration(started.elapsed())
        );
        emit_progress_done(&app, OPTIMIZE_EVENT, 0, 0, &summary);
        return Ok(summary);
    }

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
        let compaction = pack_when_requested(&app, &optimized_path, &options, settings.metadata_target, 0, 0);

        discard_done_log(&optimized_path);
        write_policy(&optimized_path, &options);

        let summary = format!(
            "Nothing to do: the {} series in the library are already optimized{}.",
            skipped_folders,
            compaction_summary(&compaction)
        );
        emit_progress_done(&app, OPTIMIZE_EVENT, 0, 0, &summary);
        return Ok(summary);
    }

    // Build the encoder configuration once before the parallel loop.
    let encoder = build_encoder_context(Some(&app), &options)?;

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

    // Milliseconds elapsed when the last progress event was sent. A plain atomic
    // beats a mutex here: many threads finish at the same time and only the one
    // that wins the compare-and-swap reports.
    let last_emit = AtomicU64::new(0);
    let done_log = open_done_log(&optimized_path, &options)?;

    // Step 2: process the files in parallel, reporting the progress at most once
    // every PROGRESS_INTERVAL_MS to keep the webview responsive.
    let stats = execute_optimize_tasks(
        &tasks,
        &per_folder,
        &options,
        &encoder,
        &done_log,
        &cancel,
        |done, source| {
            let elapsed_ms = started.elapsed().as_millis() as u64;
            let reported_ms = last_emit.load(Ordering::Relaxed);
            let should_emit = if done == 1 {
                last_emit.store(elapsed_ms, Ordering::Relaxed);
                true
            } else {
                elapsed_ms.saturating_sub(reported_ms) >= PROGRESS_INTERVAL_MS
                    && last_emit
                        .compare_exchange(
                            reported_ms,
                            elapsed_ms,
                            Ordering::Relaxed,
                            Ordering::Relaxed,
                        )
                        .is_ok()
            };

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
        },
    );

    if stats.cancelled {
        // Remove incomplete destination folders so an incremental run does not
        // mistake a partial folder for a finished one, while keeping `.optimize-done`
        // intact for resume.
        for name in &stats.incomplete_folders {
            let _ = fs::remove_dir_all(optimized_path.join(name));
        }

        let mut summary = format!(
            "Optimization cancelled after {}: {} series completed ({} image(s) converted to {}",
            format_duration(started.elapsed()),
            stats.completed_folders,
            stats.converted,
            options.output_format.display_name()
        );

        if stats.kept > 0 {
            summary.push_str(&format!(", {} kept", stats.kept));
        }

        if stats.copied > 0 {
            summary.push_str(&format!(", {} copied", stats.copied));
        }

        summary.push_str("). Progress was saved and can be resumed.");

        if stats.failed > 0 {
            summary.push_str(&format!(
                "\n\n{} file(s) could not be processed, check the log for the details.",
                stats.failed
            ));
        }

        emit_progress_done(&app, OPTIMIZE_EVENT, stats.processed, task_total, &summary);
        return Ok(summary);
    }

    let optimized_folders = total_folders - skipped_folders;

    // The chapters are packed after every page was converted, exactly like the
    // script compacted them before printing the total time.
    let compaction = pack_when_requested(
        &app,
        &optimized_path,
        &options,
        settings.metadata_target,
        task_total,
        task_total,
    );

    // Every series is written and packed, so the resume log has nothing left to
    // say: the policy marker written below is what the next run reads.
    done_log.discard();

    // The optimized folder now holds the output of the policy of this run, which
    // is what the next run reads before skipping a folder.
    write_policy(&optimized_path, &options);

    let mut summary = format!(
        "Done! {} series optimized: {} image(s) converted to {}{}",
        optimized_folders,
        stats.converted,
        options.output_format.display_name(),
        compaction_summary(&compaction)
    );

    if stats.kept > 0 {
        summary.push_str(&format!(
            ", {} page(s) kept as they were (already optimal or saved less than 5%)",
            stats.kept
        ));
    }

    if stats.copied > 0 {
        summary.push_str(&format!(", {} file(s) copied as they were", stats.copied));
    }

    if stats.skipped > 0 {
        summary.push_str(&format!(
            ", {} file(s) already in the optimized folder",
            stats.skipped
        ));
    }

    if skipped_folders > 0 {
        summary.push_str(&format!(" ({} series already optimized)", skipped_folders));
    }

    summary.push_str(&format!(" in {}.", format_duration(started.elapsed())));

    if stats.failed > 0 {
        summary.push_str(&format!(
            "\n\n{} file(s) could not be processed, check the log for the details.",
            stats.failed
        ));
    }

    emit_progress_done(&app, OPTIMIZE_EVENT, task_total, task_total, &summary);

    Ok(summary)
}

/// Lists every file of a folder, recursively, paired with the destination folder
/// that must hold it.
pub(crate) fn collect_tasks(
    source: &Path,
    destination: &Path,
) -> Result<Vec<(PathBuf, PathBuf)>, String> {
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

/// Path the encoded version of `source` gets inside `destination_folder`.
fn encoded_destination(
    source: &Path,
    destination_folder: &Path,
    format: OutputFormat,
) -> PathBuf {
    let stem = source
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    destination_folder.join(format!("{}.{}", stem, format.extension()))
}

#[cfg(test)]
pub(crate) fn webp_destination(source: &Path, destination_folder: &Path) -> PathBuf {
    encoded_destination(source, destination_folder, OutputFormat::Webp)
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
    ensure_dir: bool,
) -> Result<ProcessingOutcome, String> {
    let file_name = folder_name(source);
    let destination = destination_folder.join(&file_name);

    if destination.exists() {
        return Ok(ProcessingOutcome::Skipped);
    }

    if ensure_dir {
        create_folder(destination_folder)?;
    }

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

/// Reads at most `max_bytes` from the head of a file.
fn read_head_n(path: &Path, max_bytes: usize) -> std::io::Result<Vec<u8>> {
    let mut file = fs::File::open(path)?;
    let mut buffer = vec![0u8; max_bytes];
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

/// Reads the head of a file, i.e. at most [`WEBP_HEAD_BYTES`] of it.
pub(crate) fn read_head(path: &Path) -> std::io::Result<Vec<u8>> {
    read_head_n(path, WEBP_HEAD_BYTES)
}

/// Decodes an image by trusting what the file holds rather than what its name
/// claims to be.
///
/// `image::open` derives the decoder from the file extension alone, so a page
/// named `.png` that really holds a JPEG is handed to the PNG decoder and
/// rejected ("Invalid PNG signature"), and the file never reaches the optimized
/// folder. Reading the magic bytes first decodes those pages correctly, while the
/// extension remains the fallback for a content the crate does not recognize.
pub(crate) fn open_image(source: &Path) -> image::ImageResult<image::DynamicImage> {
    image::ImageReader::open(source)?
        .with_guessed_format()?
        .decode()
}

fn within_max_width(width: u32, max_width: u32) -> bool {
    max_width == 0 || width <= max_width
}

fn needs_resize(width: u32, max_width: u32) -> bool {
    max_width > 0 && width > max_width
}

/// True when a parsed WebP header represents a page that should be kept intact
/// without re-encoding (animated or lossy within `options.max_width`).
fn keeps_webp_features(features: &webp::BitstreamFeatures, options: &OptimizeOptions) -> bool {
    if features.has_animation() {
        return true;
    }
    if options.grayscale {
        return false;
    }

    // A lossless bitstream is a first generation for the lossy encoder, so it is
    // always worth converting.
    !matches!(features.format(), Some(webp::BitstreamFormat::Lossless))
        && within_max_width(features.width(), options.max_width)
}

/// Decodes a WebP held in memory, which is how every `.webp` page is decoded: the
/// bytes were read to look at the header anyway.
///
/// libwebp goes first because it is the SIMD decoder of the encoder's own library:
/// measured on a real page it decoded in 124 ms against the 307 ms of the pure Rust
/// one. The `image` crate stays as the fallback, so a bitstream libwebp refuses is
/// still tried.
pub(crate) fn decode_webp_bytes(bytes: &[u8]) -> Option<image::DynamicImage> {
    webp::Decoder::new(bytes)
        .decode()
        .map(|image| image.to_image())
        .or_else(|| decode_webp_with_image_crate(bytes))
}

/// The same page through the pure Rust decoder of the `image` crate: the fallback of
/// [`decode_webp_bytes`], and the yardstick the measurement compares libwebp to.
pub(crate) fn decode_webp_with_image_crate(bytes: &[u8]) -> Option<image::DynamicImage> {
    image::load_from_memory_with_format(bytes, image::ImageFormat::WebP).ok()
}

/// Parsed header metadata from an AVIF container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AvifHeader {
    width: u32,
    height: u32,
    animated: bool,
}

fn read_isobmff_box(data: &[u8], offset: usize) -> Option<([u8; 4], usize, usize)> {
    if offset + 8 > data.len() {
        return None;
    }
    let size32 = u32::from_be_bytes(data[offset..offset + 4].try_into().ok()?);
    let kind: [u8; 4] = data[offset + 4..offset + 8].try_into().ok()?;
    let (header_len, total_size) = if size32 == 1 {
        if offset + 16 > data.len() {
            return None;
        }
        let size64 = u64::from_be_bytes(data[offset + 8..offset + 16].try_into().ok()?) as usize;
        (16usize, size64)
    } else if size32 == 0 {
        (8usize, data.len() - offset)
    } else {
        (8usize, size32 as usize)
    };

    if total_size < header_len || offset + total_size > data.len() {
        return None;
    }

    Some((kind, offset + header_len, offset + total_size))
}

fn find_ispe_dimensions(payload: &[u8]) -> Option<(u32, u32)> {
    let mut cursor = 0usize;
    while let Some((kind, start, end)) = read_isobmff_box(payload, cursor) {
        let inner = &payload[start..end];
        if &kind == b"ispe" && inner.len() >= 12 {
            let width = u32::from_be_bytes(inner[4..8].try_into().ok()?);
            let height = u32::from_be_bytes(inner[8..12].try_into().ok()?);
            return Some((width, height));
        } else if &kind == b"meta" && inner.len() > 4 {
            if let Some(dims) = find_ispe_dimensions(&inner[4..]) {
                return Some(dims);
            }
        } else if &kind == b"iprp" || &kind == b"ipco" {
            if let Some(dims) = find_ispe_dimensions(inner) {
                return Some(dims);
            }
        }
        cursor = end;
    }
    None
}

/// Inspects an AVIF ISOBMFF header for dimensions and animation (`avis` brand or
/// `moov` box) without decoding pixels.
fn inspect_avif_header(bytes: &[u8]) -> Option<AvifHeader> {
    let mut cursor = 0usize;
    let mut animated = false;
    let mut dims = None;

    while let Some((kind, start, end)) = read_isobmff_box(bytes, cursor) {
        let inner = &bytes[start..end];
        if &kind == b"ftyp" && inner.len() >= 4 {
            if &inner[0..4] == b"avis" {
                animated = true;
            }
            if inner.len() >= 8 {
                for brand in inner[8..].as_chunks::<4>().0 {
                    if brand == b"avis" {
                        animated = true;
                    }
                }
            }
        } else if &kind == b"moov" {
            animated = true;
        } else if &kind == b"meta" && inner.len() > 4 {
            if let Some((w, h)) = find_ispe_dimensions(&inner[4..]) {
                dims = Some((w, h));
            }
        }
        cursor = end;
    }

    let (width, height) = dims?;
    Some(AvifHeader {
        width,
        height,
        animated,
    })
}

/// Parsed header metadata from a JPEG XL codestream/container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct JxlHeader {
    width: u32,
    height: u32,
    animated: bool,
}

/// Inspects a `.jxl` file's header using `jxl-oxide` without rendering pixels.
fn inspect_jxl_file(path: &Path) -> Option<JxlHeader> {
    let image = jxl_oxide::JxlImage::builder().open(path).ok()?;
    let animated = image.image_header().metadata.animation.is_some();
    Some(JxlHeader {
        width: image.width(),
        height: image.height(),
        animated,
    })
}

/// Decodes an AVIF bitstream in pure Rust via `zenavif`.
pub(crate) fn decode_avif_bytes(bytes: &[u8]) -> Option<image::DynamicImage> {
    use zenpixels_convert::PixelBufferConvertTypedExt;

    let buffer = zenavif::decode(bytes).ok()?;
    let width = buffer.width();
    let height = buffer.height();
    if width == 0 || height == 0 {
        return None;
    }

    if buffer.descriptor().has_alpha() {
        let rgba = buffer.to_rgba8();
        image::RgbaImage::from_raw(width, height, rgba.copy_to_contiguous_bytes())
            .map(image::DynamicImage::ImageRgba8)
    } else {
        let rgb = buffer.to_rgb8();
        image::RgbImage::from_raw(width, height, rgb.copy_to_contiguous_bytes())
            .map(image::DynamicImage::ImageRgb8)
    }
}

/// Decodes a JPEG XL bitstream in pure Rust via `jxl-oxide`.
pub(crate) fn decode_jxl_bytes(bytes: &[u8]) -> Option<image::DynamicImage> {
    let decoder = jxl_oxide::integration::JxlDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    image::DynamicImage::from_decoder(decoder).ok()
}

/// Converts an image into the target codec (`WebP`, `AVIF`, or `JPEG XL`) or
/// copies a file the optimizer does not convert.
///
/// Animated pages (`.webp`, `.avif`, `.jxl`) are always kept intact. Pages
/// already in the target format within `options.max_width` are kept without
/// re-encoding, and size-guarded originals (`.jpg`, `.jpeg`, `.webp`, `.avif`,
/// `.jxl`) are kept when re-encoding saves less than `MIN_SAVINGS_PERCENT`.
pub(crate) fn process_file(
    source: &Path,
    destination_folder: &Path,
    options: &OptimizeOptions,
    encoder: &EncoderContext,
    resizer: &mut fir::Resizer,
    ensure_dir: bool,
) -> Result<ProcessingOutcome, String> {
    if !is_convertible(source) {
        return keep_source(source, destination_folder, ProcessingOutcome::Copied, ensure_dir);
    }

    let is_webp = has_extension(source, "webp");
    let is_avif = has_extension(source, "avif");
    let is_jxl = has_extension(source, "jxl");
    let is_jpeg = has_any_extension(source, &["jpg", "jpeg"]);

    let mut webp_bytes: Option<Vec<u8>> = None;
    let mut avif_bytes: Option<Vec<u8>> = None;

    if is_webp {
        let head_features = read_head(source)
            .ok()
            .and_then(|head| webp::BitstreamFeatures::new(&head));

        if let Some(features) = head_features {
            if features.has_animation()
                || (options.output_format == OutputFormat::Webp
                    && keeps_webp_features(&features, options))
            {
                return keep_source(source, destination_folder, ProcessingOutcome::Kept, ensure_dir);
            }
            webp_bytes = fs::read(source).ok();
        } else {
            webp_bytes = fs::read(source).ok();
            if let Some(bytes) = webp_bytes.as_deref() {
                if let Some(features) = webp::BitstreamFeatures::new(bytes) {
                    if features.has_animation()
                        || (options.output_format == OutputFormat::Webp
                            && keeps_webp_features(&features, options))
                    {
                        return keep_source(
                            source,
                            destination_folder,
                            ProcessingOutcome::Kept,
                            ensure_dir,
                        );
                    }
                }
            }
        }
    } else if is_avif {
        let header = read_head_n(source, AVIF_HEAD_BYTES)
            .ok()
            .and_then(|head| inspect_avif_header(&head))
            .or_else(|| {
                let bytes = fs::read(source).ok()?;
                let parsed = inspect_avif_header(&bytes);
                avif_bytes = Some(bytes);
                parsed
            });

        if let Some(info) = header {
            if info.animated
                || (!options.grayscale
                    && options.output_format == OutputFormat::Avif
                    && within_max_width(info.width, options.max_width))
            {
                return keep_source(source, destination_folder, ProcessingOutcome::Kept, ensure_dir);
            }
        }
    } else if is_jxl {
        if let Some(info) = inspect_jxl_file(source) {
            if info.animated
                || (!options.grayscale
                    && options.output_format == OutputFormat::Jxl
                    && within_max_width(info.width, options.max_width))
            {
                return keep_source(source, destination_folder, ProcessingOutcome::Kept, ensure_dir);
            }
        }
    }

    if ensure_dir {
        create_folder(destination_folder)?;
    }

    let destination = encoded_destination(source, destination_folder, options.output_format);
    let same_target_ext = has_extension(source, options.output_format.extension());

    // Fast lossless JPEG -> JXL transcode when no downscale or grayscale is required.
    if let EncoderContext::Jxl { cjxl_path } = encoder {
        if !options.grayscale && is_jpeg && options.jxl_lossless_jpeg {
            if let Ok(reader) = image::ImageReader::open(source) {
                if let Ok(guessed) = reader.with_guessed_format() {
                    if guessed.format() == Some(image::ImageFormat::Jpeg) {
                        if let Ok((width, _)) = guessed.into_dimensions() {
                            if within_max_width(width, options.max_width) {
                                let encoded = encode_jxl_lossless_jpeg(
                                    cjxl_path,
                                    source,
                                    options.jxl_effort,
                                )?;

                                if let Ok(meta) = fs::metadata(source) {
                                    if !saves_enough(encoded.len(), meta.len()) {
                                        let _ = fs::remove_file(&destination);
                                        return keep_source(
                                            source,
                                            destination_folder,
                                            ProcessingOutcome::Kept,
                                            ensure_dir,
                                        );
                                    }
                                }

                                let _ = fs::remove_file(destination_folder.join(folder_name(source)));
                                fs::write(&destination, &encoded).map_err(|e| {
                                    format!("failed to write '{}': {}", destination.display(), e)
                                })?;
                                return Ok(ProcessingOutcome::Converted);
                            }
                        }
                    }
                }
            }
        }
    }

    // Every message carries the full path: it is the only trace a failure leaves,
    // and a bare `002.png` would not tell which series gave the problem.
    let image = if is_webp {
        match webp_bytes.as_deref().and_then(decode_webp_bytes) {
            Some(image) => image,
            None => open_image(source)
                .map_err(|e| format!("failed to open '{}': {}", source.display(), e))?,
        }
    } else if is_avif {
        let bytes = match avif_bytes {
            Some(bytes) => bytes,
            None => fs::read(source)
                .map_err(|e| format!("failed to read '{}': {}", source.display(), e))?,
        };
        let len = bytes.len();
        let decoded = decode_avif_bytes(&bytes);
        avif_bytes = Some(bytes);
        let _ = len;
        match decoded {
            Some(image) => image,
            None => open_image(source)
                .map_err(|e| format!("failed to open '{}': {}", source.display(), e))?,
        }
    } else if is_jxl {
        let bytes = fs::read(source)
            .map_err(|e| format!("failed to read '{}': {}", source.display(), e))?;
        match decode_jxl_bytes(&bytes) {
            Some(image) => image,
            None => open_image(source)
                .map_err(|e| format!("failed to open '{}': {}", source.display(), e))?,
        }
    } else {
        open_image(source)
            .map_err(|e| format!("failed to open '{}': {}", source.display(), e))?
    };

    // The width is the dimension the reader scales to the screen (fit width), so
    // it is the one that must not be given away: a narrower page is enlarged on
    // the phone, a wider one is only ever seen at 1:1.
    let mut prepared = if needs_resize(image.width(), options.max_width) {
        resize_page(&image, options.max_width, resizer)?
    } else {
        flatten(image)
    };
    prepared = strip_opaque_alpha(prepared);
    if options.grayscale {
        to_grayscale_8bit(&mut prepared);
    } else {
        clean_bw_chroma_noise(&mut prepared);
    }

    let encoded: Vec<u8> = match encoder {
        EncoderContext::Webp(config) => encode_webp(&prepared, config)
            .map(|mem| mem.to_vec())
            .map_err(|_| format!("failed to encode '{}' as WebP", source.display()))?,
        EncoderContext::Avif { avifenc_path } => {
            encode_avif_with_context(avifenc_path.as_deref(), &prepared, options)
                .map_err(|e| format!("failed to encode '{}' as AVIF: {}", source.display(), e))?
        }
        EncoderContext::Jxl { cjxl_path } => encode_jxl_pixels(
            cjxl_path,
            &prepared,
            options.jxl_quality,
            options.jxl_effort,
        )
        .map_err(|e| format!("failed to encode '{}' as JPEG XL: {}", source.display(), e))?,
    };

    if !options.grayscale && is_size_guarded(source) {
        let source_size = webp_bytes
            .as_ref()
            .or(avif_bytes.as_ref())
            .map(|bytes| bytes.len() as u64)
            .or_else(|| fs::metadata(source).ok().map(|meta| meta.len()));

        if let Some(orig_size) = source_size {
            if !saves_enough(encoded.len(), orig_size) {
                if !same_target_ext {
                    let _ = fs::remove_file(&destination);
                }
                return keep_source(source, destination_folder, ProcessingOutcome::Kept, ensure_dir);
            }
        }
    }

    if !same_target_ext {
        let _ = fs::remove_file(destination_folder.join(folder_name(source)));
    }

    fs::write(&destination, &encoded)
        .map_err(|e| format!("failed to write '{}': {}", destination.display(), e))?;

    Ok(ProcessingOutcome::Converted)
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
    metadata_target: settings::MetadataTarget,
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

    compact_chapters_with_metadata(optimized_path, metadata_target)
}

/// Encoder settings of a run, taken from the stored policy.
pub(crate) fn webp_config(options: &OptimizeOptions) -> Result<webp::WebPConfig, String> {
    let mut config =
        webp::WebPConfig::new().map_err(|_| "failed to initialize the WebP encoder".to_string())?;

    config.quality = options.quality;
    config.method = options.method;
    config.use_sharp_yuv = 1;
    config.autofilter = 1;
    config.alpha_compression = 1;
    config.alpha_quality = 100;
    // The parallelism is already handled by rayon.
    config.thread_level = 0;

    Ok(config)
}

/// Converts a decoded image into the 8-bit RGB/RGBA buffer libwebp expects,
/// reusing the pixels already in memory when they have that layout.
pub(crate) fn flatten(image: image::DynamicImage) -> EncoderInput {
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

/// Drops a redundant alpha channel when every pixel is 100% opaque (`a == 255`),
/// compacting RGBA -> RGB in-place with zero extra allocation.
pub(crate) fn strip_opaque_alpha(mut input: EncoderInput) -> EncoderInput {
    if !input.alpha || !input.data.as_chunks::<4>().0.iter().all(|px| px[3] == 255) {
        return input;
    }

    let mut write = 0usize;
    let len = input.data.len();
    let mut read = 0usize;
    while read + 4 <= len {
        input.data[write] = input.data[read];
        input.data[write + 1] = input.data[read + 1];
        input.data[write + 2] = input.data[read + 2];
        write += 3;
        read += 4;
    }
    input.data.truncate(write);
    input.alpha = false;
    input
}

/// Converts an 8-bit RGB or RGBA buffer in-place to BT.601 8-bit grayscale
/// (`R = G = B = luma`), preserving any alpha channel.
pub(crate) fn to_grayscale_8bit(input: &mut EncoderInput) {
    if input.data.is_empty() {
        return;
    }

    let stride = if input.alpha { 4 } else { 3 };
    for px in input.data.chunks_exact_mut(stride) {
        let y = ((77 * u32::from(px[0]) + 150 * u32::from(px[1]) + 29 * u32::from(px[2]) + 128)
            >> 8) as u8;
        px[0] = y;
        px[1] = y;
        px[2] = y;
    }
}

/// Conservatively normalizes achromatic B&W pages with minor RGB scanner noise to
/// pure grayscale (`R == G == B`) so the encoder drops chrominance bits, while
/// leaving color accents and sepia/tinted pages untouched.
pub(crate) fn clean_bw_chroma_noise(input: &mut EncoderInput) -> bool {
    if input.alpha || input.data.is_empty() {
        return false;
    }

    let pixel_count = (input.data.len() / 3) as u64;
    if pixel_count == 0 {
        return false;
    }

    let max_mild_outliers = (pixel_count / 500).max(1);
    let max_strong_outliers = (pixel_count / 2000).max(1);

    let mut sum_chroma = 0u64;
    let mut mild_outliers = 0u64;
    let mut strong_outliers = 0u64;

    for px in input.data.as_chunks::<3>().0 {
        let max_c = px[0].max(px[1]).max(px[2]);
        let min_c = px[0].min(px[1]).min(px[2]);
        let chroma = max_c - min_c;

        sum_chroma += u64::from(chroma);

        if chroma > BW_MILD_CHROMA {
            mild_outliers += 1;
            if mild_outliers > max_mild_outliers {
                return false;
            }
        }
        if chroma > BW_STRONG_CHROMA {
            strong_outliers += 1;
            if strong_outliers > max_strong_outliers {
                return false;
            }
        }
    }

    if sum_chroma == 0 || sum_chroma > pixel_count * BW_MAX_MEAN_CHROMA {
        return false;
    }

    for px in input.data.as_chunks_mut::<3>().0 {
        let y = ((77 * u32::from(px[0]) + 150 * u32::from(px[1]) + 29 * u32::from(px[2]) + 128)
            >> 8) as u8;
        px[0] = y;
        px[1] = y;
        px[2] = y;
    }

    true
}

/// Returns `true` when the encoded WebP saves at least `MIN_SAVINGS_PERCENT`
/// relative to `source_size`.
fn saves_enough(encoded_len: usize, source_size: u64) -> bool {
    if source_size == 0 {
        return true;
    }

    (encoded_len as u64).saturating_mul(100) <= source_size.saturating_mul(100 - MIN_SAVINGS_PERCENT)
}

/// Dimensions of a page that is too wide, mirroring what `DynamicImage::resize`
/// computes internally (`resize_dimensions` is private in the `image` crate,
/// hence this copy of its two lines). A page that already fits is never enlarged.
pub(crate) fn resize_target(width: u32, height: u32, max_width: u32) -> (u32, u32) {
    let ratio = f64::from(max_width) / f64::from(width);

    (
        ((f64::from(width) * ratio).round() as u32).max(1),
        ((f64::from(height) * ratio).round() as u32).max(1),
    )
}

/// Resizes a page with the SIMD 8-bit `DOWNSCALE_FILTER` kernel of `fast_image_resize`,
/// reusing `resizer` across pages on the same worker thread.
pub(crate) fn resize_page(
    image: &image::DynamicImage,
    max_width: u32,
    resizer: &mut fir::Resizer,
) -> Result<EncoderInput, String> {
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

    let options = fir::ResizeOptions::new().resize_alg(fir::ResizeAlg::Convolution(DOWNSCALE_FILTER));
    let mut resized = fir::images::Image::new(width, height, pixel_type);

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
pub(crate) fn encode_webp(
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

/// Returns `true` when an RGB buffer is already pure grayscale (`R == G == B`
/// for every pixel), allowing monochrome encoders to omit chroma planes.
fn is_grayscale_rgb(data: &[u8]) -> bool {
    !data.is_empty()
        && data
            .as_chunks::<3>()
            .0
            .iter()
            .all(|px| px[0] == px[1] && px[1] == px[2])
}

/// Maps `1.0..=100.0` AVIF quality to `rav1e`'s `quantizer` (`0..=255`),
/// matching `ravif`'s piecewise mapping.
fn quality_to_av1_quantizer(quality: f32) -> usize {
    if quality >= 100.0 {
        return 0;
    }
    let q = quality.clamp(1.0, 100.0) / 100.0;
    let x = if q >= 0.85 {
        (1.0 - q) * 3.0
    } else if q > 0.25 {
        1.0 - 0.125 - q * 0.5
    } else {
        1.0 - q
    };
    ((x * 255.0).round() as usize).clamp(1, 255)
}

/// Encodes an 8-bit RGB buffer as true monochrome YUV 4:0:0 AVIF using `rav1e`
/// + `avif-serialize` (fallback when `avifenc` sidecar is unavailable).
fn encode_avif_monochrome(
    input: &EncoderInput,
    quality: f32,
    speed: u8,
) -> Result<Vec<u8>, String> {
    let width = input.width as usize;
    let height = input.height as usize;
    let quantizer = quality_to_av1_quantizer(quality);
    let speed = speed.max(1);

    let mut enc = rav1e::EncoderConfig::with_speed_preset(speed);
    enc.width = width;
    enc.height = height;
    enc.bit_depth = 8;
    enc.chroma_sampling = rav1e::color::ChromaSampling::Cs400;
    enc.pixel_range = rav1e::color::PixelRange::Full;
    enc.still_picture = true;
    enc.quantizer = quantizer;
    enc.min_quantizer = quantizer as u8;
    enc.speed_settings.multiref = false;
    enc.speed_settings.rdo_lookahead_frames = 1;
    enc.speed_settings.scene_detection_mode = rav1e::prelude::SceneDetectionSpeed::None;
    enc.speed_settings.motion.include_near_mvs = false;
    enc.speed_settings.motion.use_satd_subpel = false;
    enc.speed_settings.partition.non_square_partition_max_threshold =
        rav1e::prelude::BlockSize::BLOCK_16X16;
    enc.speed_settings.partition.partition_range = match speed {
        0..=4 => rav1e::prelude::PartitionRange::new(
            rav1e::prelude::BlockSize::BLOCK_4X4,
            rav1e::prelude::BlockSize::BLOCK_16X16,
        ),
        5..=8 => rav1e::prelude::PartitionRange::new(
            rav1e::prelude::BlockSize::BLOCK_8X8,
            rav1e::prelude::BlockSize::BLOCK_16X16,
        ),
        _ => rav1e::prelude::PartitionRange::new(
            rav1e::prelude::BlockSize::BLOCK_16X16,
            rav1e::prelude::BlockSize::BLOCK_16X16,
        ),
    };

    let cfg = rav1e::Config::new().with_encoder_config(enc).with_threads(1);
    let mut ctx: rav1e::Context<u8> = cfg
        .new_context()
        .map_err(|e| format!("failed to initialize monochrome AV1 encoder: {}", e))?;

    let mut frame = ctx.new_frame();
    let y_row: Vec<u8> = input.data.as_chunks::<3>().0.iter().map(|px| px[0]).collect();
    frame.planes[0].copy_from_raw_u8(&y_row, width, 1);

    ctx.send_frame(frame)
        .map_err(|e| format!("failed to send monochrome frame: {}", e))?;
    ctx.flush();

    let packet = loop {
        match ctx.receive_packet() {
            Ok(pkt) => break pkt,
            Err(rav1e::EncoderStatus::Encoded) | Err(rav1e::EncoderStatus::NeedMoreData) => continue,
            Err(e) => return Err(format!("failed to encode monochrome AV1 frame: {:?}", e)),
        }
    };

    let mut serializer = avif_serialize::Aviffy::new();
    serializer.set_monochrome(true);
    let encoded = serializer.to_vec(&packet.data, None, input.width, input.height, 8);
    Ok(encoded)
}

/// Pure-Rust AVIF fallback (`ravif` / `rav1e`) used when the `avifenc` sidecar
/// is not available.
fn encode_avif_ravif(input: &EncoderInput, options: &OptimizeOptions) -> Result<Vec<u8>, String> {
    if !input.alpha && is_grayscale_rgb(&input.data) {
        return encode_avif_monochrome(input, options.avif_quality, options.avif_speed);
    }

    let encoder = ravif::Encoder::new()
        .with_quality(options.avif_quality)
        .with_alpha_quality(options.avif_quality)
        .with_speed(options.avif_speed.max(1))
        .with_num_threads(Some(1))
        .with_alpha_color_mode(ravif::AlphaColorMode::UnassociatedClean);

    let encoded = if input.alpha {
        encoder
            .encode_rgba(ravif::Img::new(
                input.data.as_rgba(),
                input.width as usize,
                input.height as usize,
            ))
            .map_err(|e| e.to_string())?
    } else {
        encoder
            .encode_rgb(ravif::Img::new(
                input.data.as_rgb(),
                input.width as usize,
                input.height as usize,
            ))
            .map_err(|e| e.to_string())?
    };

    Ok(encoded.avif_file)
}

/// Encodes one page as AVIF using the native `avifenc` (`libavif` + `libaom`)
/// sidecar binary for full SIMD speed and compression efficiency.
fn encode_avif_via_avifenc(
    avifenc: &Path,
    input: &EncoderInput,
    options: &OptimizeOptions,
) -> Result<Vec<u8>, String> {
    let monochrome = !input.alpha && is_grayscale_rgb(&input.data);
    let inp = TempFileGuard::unique("in", "png");
    let out = TempFileGuard::unique("out", "avif");

    {
        let file = fs::File::create(inp.path())
            .map_err(|e| format!("failed to create temporary PNG input: {}", e))?;
        let encoder = image::codecs::png::PngEncoder::new_with_quality(
            BufWriter::new(file),
            image::codecs::png::CompressionType::Fast,
            image::codecs::png::FilterType::NoFilter,
        );

        use image::ImageEncoder;
        if monochrome {
            let gray: Vec<u8> = input.data.as_chunks::<3>().0.iter().map(|px| px[0]).collect();
            encoder
                .write_image(&gray, input.width, input.height, image::ExtendedColorType::L8)
                .map_err(|e| format!("failed to write temporary grayscale PNG: {}", e))?;
        } else if input.alpha {
            encoder
                .write_image(
                    &input.data,
                    input.width,
                    input.height,
                    image::ExtendedColorType::Rgba8,
                )
                .map_err(|e| format!("failed to write temporary RGBA PNG: {}", e))?;
        } else {
            encoder
                .write_image(
                    &input.data,
                    input.width,
                    input.height,
                    image::ExtendedColorType::Rgb8,
                )
                .map_err(|e| format!("failed to write temporary RGB PNG: {}", e))?;
        }
    }

    let mut args = vec![
        "-c".to_string(),
        "aom".to_string(),
        "-s".to_string(),
        options.avif_speed.to_string(),
        "-j".to_string(),
        "1".to_string(),
        "-d".to_string(),
        if options.grayscale { "8" } else { "10" }.to_string(),
    ];

    if options.avif_quality >= 100.0 {
        args.push("--lossless".to_string());
        if monochrome {
            args.push("-y".to_string());
            args.push("400".to_string());
        }
    } else {
        let q = (options.avif_quality.round() as u8).clamp(1, 99);
        args.push("-q".to_string());
        args.push(q.to_string());
        if input.alpha {
            args.push("--qalpha".to_string());
            args.push(q.to_string());
        }
        args.push("-y".to_string());
        args.push(if monochrome { "400" } else { "420" }.to_string());
    }

    args.push(inp.path().to_string_lossy().into_owned());
    args.push(out.path().to_string_lossy().into_owned());

    let output = new_command_no_window(avifenc)
        .args(&args)
        .output()
        .map_err(|e| format!("failed to launch avifenc: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "avifenc exited with {}: {}",
            output.status,
            stderr.trim()
        ));
    }

    fs::read(out.path())
        .map_err(|e| format!("failed to read avifenc output '{}': {}", out.path().display(), e))
}

/// Encodes one page as AVIF using `avifenc` when available, falling back to
/// pure-Rust `ravif` otherwise.
pub(crate) fn encode_avif_with_context(
    avifenc_path: Option<&Path>,
    input: &EncoderInput,
    options: &OptimizeOptions,
) -> Result<Vec<u8>, String> {
    if let Some(avifenc) = avifenc_path {
        encode_avif_via_avifenc(avifenc, input, options)
    } else {
        encode_avif_ravif(input, options)
    }
}

/// RAII guard that removes a temporary file when dropped.
struct TempFileGuard(PathBuf);

impl TempFileGuard {
    fn unique(tag: &str, ext: &str) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "pagevault_opt_{}_{}_{}.{}",
            std::process::id(),
            tag,
            id,
            ext
        ));
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn new_command_no_window(program: &Path) -> Command {
    #[cfg(windows)]
    {
        let mut cmd = Command::new(program);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }
    #[cfg(not(windows))]
    {
        Command::new(program)
    }
}

fn verify_sidecar(path: &Path) -> bool {
    new_command_no_window(path)
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
}

fn verify_cjxl(path: &Path) -> bool {
    verify_sidecar(path)
}

fn verify_avifenc(path: &Path) -> bool {
    verify_sidecar(path)
}

fn cjxl_binary_names() -> &'static [&'static str] {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        &["cjxl-x86_64-pc-windows-msvc.exe", "cjxl.exe"]
    }
    #[cfg(all(target_os = "windows", not(target_arch = "x86_64")))]
    {
        &["cjxl.exe"]
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        &["cjxl-x86_64-unknown-linux-gnu", "cjxl"]
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        &["cjxl-aarch64-unknown-linux-gnu", "cjxl"]
    }
    #[cfg(all(
        not(target_os = "windows"),
        not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))
    ))]
    {
        &["cjxl"]
    }
}

fn avifenc_binary_names() -> &'static [&'static str] {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        &["avifenc-x86_64-pc-windows-msvc.exe", "avifenc.exe"]
    }
    #[cfg(all(target_os = "windows", not(target_arch = "x86_64")))]
    {
        &["avifenc.exe"]
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        &["avifenc-x86_64-unknown-linux-gnu", "avifenc"]
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        &["avifenc-aarch64-unknown-linux-gnu", "avifenc"]
    }
    #[cfg(all(
        not(target_os = "windows"),
        not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))
    ))]
    {
        &["avifenc"]
    }
}

fn resolve_sidecar_path(
    app: Option<&AppHandle>,
    env_var: &str,
    names: &[&str],
) -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var(env_var) {
        let candidate = PathBuf::from(env_path.trim());
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    let manifest_binaries = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries");
    for name in names {
        let candidate = manifest_binaries.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    if let Some(app_handle) = app {
        if let Ok(resource_dir) = app_handle.path().resource_dir() {
            for name in names {
                for candidate in [
                    resource_dir.join(name),
                    resource_dir.join("binaries").join(name),
                ] {
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }

    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

pub(crate) fn resolve_verified_cjxl_path(app: Option<&AppHandle>) -> Result<PathBuf, String> {
    let path = resolve_sidecar_path(app, "PAGEVAULT_CJXL", cjxl_binary_names())
        .filter(|p| verify_cjxl(p));
    path.ok_or_else(|| {
        "JPEG XL encoder (cjxl) was not found or could not run. Make sure the cjxl sidecar binary is present in src-tauri/binaries/ (or install cjxl on PATH) and try again.".to_string()
    })
}

pub(crate) fn resolve_verified_avifenc_path(app: Option<&AppHandle>) -> Result<PathBuf, String> {
    let path = resolve_sidecar_path(app, "PAGEVAULT_AVIFENC", avifenc_binary_names())
        .filter(|p| verify_avifenc(p));
    path.ok_or_else(|| {
        "AVIF encoder (avifenc) was not found or could not run. Make sure the avifenc sidecar binary is present in src-tauri/binaries/ (or install avifenc on PATH) and try again.".to_string()
    })
}

fn run_cjxl(cjxl: &Path, args: &[String], output_path: &Path) -> Result<Vec<u8>, String> {
    let output = new_command_no_window(cjxl)
        .args(args)
        .output()
        .map_err(|e| format!("failed to launch cjxl: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("cjxl exited with {}: {}", output.status, stderr.trim()));
    }

    fs::read(output_path)
        .map_err(|e| format!("failed to read cjxl output '{}': {}", output_path.display(), e))
}

fn encode_jxl_lossless_jpeg(cjxl: &Path, source: &Path, effort: u8) -> Result<Vec<u8>, String> {
    let out = TempFileGuard::unique("out", "jxl");
    let args = vec![
        source.to_string_lossy().into_owned(),
        out.path().to_string_lossy().into_owned(),
        "--lossless_jpeg=1".to_string(),
        format!("--effort={}", effort),
        "--num_threads=0".to_string(),
    ];
    run_cjxl(cjxl, &args, out.path())
}

pub(crate) fn encode_jxl_pixels(
    cjxl: &Path,
    input: &EncoderInput,
    quality: f32,
    effort: u8,
) -> Result<Vec<u8>, String> {
    let (ext, payload) = if !input.alpha && is_grayscale_rgb(&input.data) {
        let header = format!("P5\n{} {}\n255\n", input.width, input.height);
        let mut buf = Vec::with_capacity(header.len() + input.data.len() / 3);
        buf.extend_from_slice(header.as_bytes());
        for px in input.data.as_chunks::<3>().0 {
            buf.push(px[0]);
        }
        ("pgm", buf)
    } else if !input.alpha {
        let header = format!("P6\n{} {}\n255\n", input.width, input.height);
        let mut buf = Vec::with_capacity(header.len() + input.data.len());
        buf.extend_from_slice(header.as_bytes());
        buf.extend_from_slice(&input.data);
        ("ppm", buf)
    } else {
        let header = format!(
            "P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n",
            input.width, input.height
        );
        let mut buf = Vec::with_capacity(header.len() + input.data.len());
        buf.extend_from_slice(header.as_bytes());
        buf.extend_from_slice(&input.data);
        ("pam", buf)
    };

    let inp = TempFileGuard::unique("in", ext);
    let out = TempFileGuard::unique("out", "jxl");

    fs::write(inp.path(), &payload)
        .map_err(|e| format!("failed to write temporary NetPBM input: {}", e))?;

    let quality_arg = if quality >= 100.0 {
        "--distance=0".to_string()
    } else {
        format!("--quality={:.1}", quality)
    };

    let args = vec![
        inp.path().to_string_lossy().into_owned(),
        out.path().to_string_lossy().into_owned(),
        quality_arg,
        format!("--effort={}", effort),
        "--num_threads=0".to_string(),
    ];

    run_cjxl(cjxl, &args, out.path())
}

#[cfg(test)]
pub(crate) mod test_helpers {
    use super::*;
    use crate::fs_utils::extension_str;

    /// Builds a page with a deterministic pattern (a gradient plus a diagonal
    /// wave), so that the encoders cannot cheat on a flat color. When `alpha` is
    /// set the left half of the page is fully transparent.
    pub(crate) fn page(width: u32, height: u32, alpha: bool) -> image::DynamicImage {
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

    /// Builds a deterministic noisy/textured page so lossless WebP cannot
    /// compress it smaller than lossy WebP.
    pub(crate) fn noisy_page(width: u32, height: u32) -> image::DynamicImage {
        let mut buffer = image::RgbImage::new(width, height);
        let mut state: u32 = 0x1234_5678;

        for pixel in buffer.pixels_mut() {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let r = (state >> 24) as u8;
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let g = (state >> 24) as u8;
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let b = (state >> 24) as u8;
            *pixel = image::Rgb([r, g, b]);
        }

        image::DynamicImage::ImageRgb8(buffer)
    }

    pub(crate) fn lowercase_extension(path: &Path) -> String {
        extension_str(path).unwrap_or_default().to_lowercase()
    }

    /// Policy used by the tests, i.e. the defaults the app ships with.
    pub(crate) fn options() -> OptimizeOptions {
        OptimizeOptions {
            output_format: settings::DEFAULT_OUTPUT_FORMAT,
            max_width: settings::DEFAULT_MAX_WIDTH,
            quality: settings::DEFAULT_WEBP_QUALITY,
            method: settings::DEFAULT_WEBP_METHOD,
            avif_quality: settings::DEFAULT_AVIF_QUALITY,
            avif_speed: settings::DEFAULT_AVIF_SPEED,
            jxl_quality: settings::DEFAULT_JXL_QUALITY,
            jxl_effort: settings::DEFAULT_JXL_EFFORT,
            jxl_lossless_jpeg: settings::DEFAULT_JXL_LOSSLESS_JPEG,
            grayscale: settings::DEFAULT_GRAYSCALE,
            compact_cbz: settings::DEFAULT_COMPACT_CBZ,
        }
    }

    /// Optimizes every file of a folder, exactly like `optimize` does per file.
    pub(crate) fn process_folder(source: &Path, destination: &Path) -> Vec<ProcessingOutcome> {
        let options = options();
        let encoder = build_encoder_context(None, &options).unwrap();
        let mut resizer = fir::Resizer::new();

        collect_tasks(source, destination)
            .unwrap()
            .into_iter()
            .map(|(file, folder)| {
                process_file(&file, &folder, &options, &encoder, &mut resizer, true).unwrap()
            })
            .collect()
    }

    /// Writes a WebP encoded by libwebp itself, so the tests can hand the
    /// optimizer the exact kind of bitstream it has to tell apart.
    pub(crate) fn write_webp(path: &Path, image: &image::DynamicImage, quality: f32) {
        let rgb = image.to_rgb8();
        let (width, height) = rgb.dimensions();
        let encoded = webp::Encoder::from_rgb(rgb.as_raw(), width, height).encode(quality);

        fs::write(path, &*encoded).unwrap();
    }

    /// Writes a WebP without loss, i.e. a page the lossy encoder can still beat
    /// whatever the cap is.
    pub(crate) fn write_lossless_webp(path: &Path, image: &image::DynamicImage) {
        let rgb = image.to_rgb8();
        let (width, height) = rgb.dimensions();
        let encoded = webp::Encoder::from_rgb(rgb.as_raw(), width, height).encode_lossless();

        fs::write(path, &*encoded).unwrap();
    }

    /// Writes a two frame animated WebP, the kind of page the script flattened
    /// without noticing, because `.webp` is in its list of extensions.
    pub(crate) fn write_animated_webp(path: &Path, image: &image::DynamicImage) {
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
    pub(crate) fn write_animated_gif(path: &Path) {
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
    pub(crate) fn write_still_gif(path: &Path, width: u32, height: u32) {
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
    pub(crate) fn size_of(path: &Path) -> u64 {
        fs::metadata(path).unwrap().len()
    }
}

#[cfg(test)]
mod tests {
    use super::test_helpers::*;
    use super::*;
    use crate::fs_utils::fixture;
    use crate::policy::read_done_folders_readonly;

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
        // there is everything to win even without a resize on real/textured pages.
        write_lossless_webp(&source.join("1.webp"), &noisy_page(400, 600));

        let outcomes = process_folder(&source, &destination);

        assert_eq!(outcomes, vec![ProcessingOutcome::Converted]);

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

        let mut resizer = fir::Resizer::new();
        let started = Instant::now();
        let prepared = resize_page(&decoded, options.max_width, &mut resizer).unwrap();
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

        let encoder = EncoderContext::Webp(config);
        let started = Instant::now();
        let outcome =
            process_file(&file, &destination, &options, &encoder, &mut resizer, true).unwrap();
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

    #[test]
    fn strips_opaque_alpha_to_rgb_and_preserves_real_transparency() {
        let opaque_rgba = image::RgbaImage::from_fn(64, 64, |x, y| {
            image::Rgba([(x * 3) as u8, (y * 3) as u8, 128, 255])
        });
        let flattened = flatten(image::DynamicImage::ImageRgba8(opaque_rgba));
        assert!(flattened.alpha);
        let stripped = strip_opaque_alpha(flattened);
        assert!(!stripped.alpha);
        assert_eq!(stripped.data.len(), 64 * 64 * 3);

        let config = webp_config(&options()).unwrap();
        let encoded = encode_webp(&stripped, &config).unwrap();
        let features = webp::BitstreamFeatures::new(&encoded).unwrap();
        assert!(!features.has_alpha());

        let transparent_rgba = image::RgbaImage::from_fn(64, 64, |x, y| {
            image::Rgba([(x * 3) as u8, (y * 3) as u8, 128, if x < 32 { 0 } else { 255 }])
        });
        let kept_alpha = strip_opaque_alpha(flatten(image::DynamicImage::ImageRgba8(transparent_rgba)));
        assert!(kept_alpha.alpha);
        assert_eq!(kept_alpha.data.len(), 64 * 64 * 4);
    }

    #[test]
    fn cleans_bw_chroma_noise_conservatively() {
        let (w, h) = (64u32, 64u32);
        // 1. B&W page with mild scanner chroma noise (chroma = 3 <= BW_MAX_MEAN_CHROMA)
        let mut noisy_bw = EncoderInput {
            data: (0..(w * h))
                .flat_map(|i| {
                    let base = ((i * 17) % 200 + 20) as u8;
                    [base.saturating_add(2), base, base.saturating_sub(1)]
                })
                .collect(),
            width: w,
            height: h,
            alpha: false,
        };
        assert!(clean_bw_chroma_noise(&mut noisy_bw));
        assert!(noisy_bw
            .data
            .as_chunks::<3>()
            .0
            .iter()
            .all(|px| px[0] == px[1] && px[1] == px[2]));

        // 2. B&W page with a small colored accent (> 0.2% red pixels) stays untouched
        let mut accented = EncoderInput {
            data: vec![128; (w * h * 3) as usize],
            width: w,
            height: h,
            alpha: false,
        };
        for px in accented.data.as_chunks_mut::<3>().0.iter_mut().take(32) {
            px[0] = 220;
            px[1] = 20;
            px[2] = 20;
        }
        assert!(!clean_bw_chroma_noise(&mut accented));

        // 3. Warm sepia/tinted page stays untouched
        let mut sepia = EncoderInput {
            data: [180u8, 165, 140].repeat((w * h) as usize),
            width: w,
            height: h,
            alpha: false,
        };
        assert!(!clean_bw_chroma_noise(&mut sepia));

        // 4. Already pure grayscale page returns false (no-op)
        let mut pure_gray = EncoderInput {
            data: vec![128; (w * h * 3) as usize],
            width: w,
            height: h,
            alpha: false,
        };
        assert!(!clean_bw_chroma_noise(&mut pure_gray));
    }

    #[test]
    fn size_guard_keeps_jpg_and_compact_webp_when_savings_below_threshold() {
        let source = fixture("size-guard");
        let destination = source.parent().unwrap().join("optimized");
        fs::create_dir_all(&destination).unwrap();

        // Write a low-quality noisy JPEG so re-encoding to WebP q75 is larger or saves < 5%.
        let jpg_path = source.join("1.jpg");
        let rgb = noisy_page(400, 600).to_rgb8();
        let mut jpg_file = fs::File::create(&jpg_path).unwrap();
        let mut jpg_enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg_file, 10);
        jpg_enc
            .encode(rgb.as_raw(), 400, 600, image::ExtendedColorType::Rgb8)
            .unwrap();
        drop(jpg_file);

        // Pre-seed a stale 1.webp in destination to verify size guard removes it.
        fs::write(destination.join("1.webp"), b"stale-webp").unwrap();

        // Also test a smooth lossless WebP that is already smaller than lossy WebP.
        write_lossless_webp(&source.join("2.webp"), &page(400, 600, false));

        let outcomes = process_folder(&source, &destination);
        assert_eq!(
            outcomes,
            vec![ProcessingOutcome::Kept, ProcessingOutcome::Kept]
        );
        assert!(destination.join("1.jpg").is_file());
        assert!(!destination.join("1.webp").exists());
        assert!(destination.join("2.webp").is_file());
    }

    #[test]
    fn cooperative_cancel_stops_processing_and_preserves_done_log() {
        let source = fixture("cancel-coop");
        let root = source.parent().unwrap();
        let optimized = root.join("optimized");

        let d1 = source.join("Doujin1");
        let d2 = source.join("Doujin2");
        fs::create_dir_all(&d1).unwrap();
        fs::create_dir_all(&d2).unwrap();
        page(100, 150, false).save(d1.join("1.png")).unwrap();
        page(100, 150, false).save(d2.join("1.png")).unwrap();
        page(100, 150, false).save(d2.join("2.png")).unwrap();

        let per_folder: Vec<FolderTasks> = vec![
            (
                "Doujin1".to_string(),
                vec![(d1.join("1.png"), optimized.join("Doujin1"))],
            ),
            (
                "Doujin2".to_string(),
                vec![
                    (d2.join("1.png"), optimized.join("Doujin2")),
                    (d2.join("2.png"), optimized.join("Doujin2")),
                ],
            ),
        ];

        let mut tasks = Vec::new();
        for (idx, (_, files)) in per_folder.iter().enumerate() {
            for (file, dest) in files {
                tasks.push((idx, file.clone(), dest.clone()));
            }
        }

        let options = options();
        let encoder = build_encoder_context(None, &options).unwrap();
        create_destination_folders(&tasks);
        let done_log = open_done_log(&optimized, &options).unwrap();
        let cancel = AtomicBool::new(false);

        // Run in a single-threaded pool so cancellation after the first task
        // deterministically skips the remaining tasks.
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap();
        let stats = pool.install(|| {
            execute_optimize_tasks(
                &tasks,
                &per_folder,
                &options,
                &encoder,
                &done_log,
                &cancel,
                |_, _| {
                    cancel.store(true, Ordering::Relaxed);
                },
            )
        });
        drop(done_log);

        assert!(stats.cancelled);
        assert!(stats.processed < tasks.len());

        let recorded = read_done_folders_readonly(&optimized, &options);
        for incomplete in &stats.incomplete_folders {
            assert!(!recorded.contains(&incomplete.to_lowercase()));
        }
    }

    #[test]
    fn encodes_avif_rgb_rgba_and_monochrome_bw() {
        let avifenc = resolve_verified_avifenc_path(None)
            .expect("avifenc sidecar must be available in src-tauri/binaries/");
        let opts = OptimizeOptions {
            output_format: OutputFormat::Avif,
            avif_speed: 6,
            ..options()
        };

        // 1. Color RGB
        let rgb_input = flatten(page(64, 64, false));
        let avif_rgb = encode_avif_with_context(Some(&avifenc), &rgb_input, &opts).unwrap();
        let dec_rgb = decode_avif_bytes(&avif_rgb).unwrap();
        assert_eq!((dec_rgb.width(), dec_rgb.height()), (64, 64));

        // 2. Real transparency RGBA
        let rgba_input = flatten(page(64, 64, true));
        let avif_rgba = encode_avif_with_context(Some(&avifenc), &rgba_input, &opts).unwrap();
        let dec_rgba = decode_avif_bytes(&avif_rgba).unwrap();
        assert_eq!((dec_rgba.width(), dec_rgba.height()), (64, 64));
        assert!(dec_rgba.color().has_alpha());

        // 3. Monochrome B&W (YUV 4:0:0)
        let bw_input = EncoderInput {
            data: (0..(64 * 64))
                .flat_map(|i| {
                    let y = ((i * 13) % 240) as u8;
                    [y, y, y]
                })
                .collect(),
            width: 64,
            height: 64,
            alpha: false,
        };
        assert!(is_grayscale_rgb(&bw_input.data));
        let avif_bw = encode_avif_with_context(Some(&avifenc), &bw_input, &opts).unwrap();
        let header = inspect_avif_header(&avif_bw).unwrap();
        assert_eq!((header.width, header.height), (64, 64));
        assert!(!header.animated);
        let dec_bw = decode_avif_bytes(&avif_bw).unwrap();
        assert_eq!((dec_bw.width(), dec_bw.height()), (64, 64));
    }

    #[test]
    fn encodes_avif_ravif_fallback_rgb_rgba_and_monochrome() {
        let opts = OptimizeOptions {
            output_format: OutputFormat::Avif,
            avif_speed: 8,
            ..options()
        };

        let rgb_input = flatten(page(64, 64, false));
        let avif_rgb = encode_avif_with_context(None, &rgb_input, &opts).unwrap();
        let dec_rgb = decode_avif_bytes(&avif_rgb).unwrap();
        assert_eq!((dec_rgb.width(), dec_rgb.height()), (64, 64));

        let rgba_input = flatten(page(64, 64, true));
        let avif_rgba = encode_avif_with_context(None, &rgba_input, &opts).unwrap();
        let dec_rgba = decode_avif_bytes(&avif_rgba).unwrap();
        assert_eq!((dec_rgba.width(), dec_rgba.height()), (64, 64));
        assert!(dec_rgba.color().has_alpha());

        let bw_input = EncoderInput {
            data: (0..(64 * 64))
                .flat_map(|i| {
                    let y = ((i * 13) % 240) as u8;
                    [y, y, y]
                })
                .collect(),
            width: 64,
            height: 64,
            alpha: false,
        };
        let avif_bw = encode_avif_with_context(None, &bw_input, &opts).unwrap();
        let header = inspect_avif_header(&avif_bw).unwrap();
        assert_eq!((header.width, header.height), (64, 64));
        let dec_bw = decode_avif_bytes(&avif_bw).unwrap();
        assert_eq!((dec_bw.width(), dec_bw.height()), (64, 64));
    }

    #[test]
    fn keeps_narrow_avif_and_resizes_wide_avif() {
        let source = fixture("avif-guard");
        let destination = source.parent().unwrap().join("optimized");
        let avifenc = resolve_verified_avifenc_path(None).ok();
        let opts = OptimizeOptions {
            output_format: OutputFormat::Avif,
            max_width: 200,
            avif_speed: 6,
            ..options()
        };
        let encoder = EncoderContext::Avif {
            avifenc_path: avifenc.clone(),
        };
        let mut resizer = fir::Resizer::new();

        let narrow_bytes =
            encode_avif_with_context(avifenc.as_deref(), &flatten(page(120, 160, false)), &opts)
                .unwrap();
        fs::write(source.join("1.avif"), &narrow_bytes).unwrap();

        let wide_bytes =
            encode_avif_with_context(avifenc.as_deref(), &flatten(page(400, 200, false)), &opts)
                .unwrap();
        fs::write(source.join("2.avif"), &wide_bytes).unwrap();

        let o1 = process_file(&source.join("1.avif"), &destination, &opts, &encoder, &mut resizer, true).unwrap();
        let o2 = process_file(&source.join("2.avif"), &destination, &opts, &encoder, &mut resizer, true).unwrap();

        assert_eq!(o1, ProcessingOutcome::Kept);
        assert_eq!(fs::read(destination.join("1.avif")).unwrap(), narrow_bytes);

        assert_eq!(o2, ProcessingOutcome::Converted);
        let resized = inspect_avif_header(&fs::read(destination.join("2.avif")).unwrap()).unwrap();
        assert_eq!(resized.width, 200);
        assert_eq!(resized.height, 100);
    }

    #[test]
    fn encodes_jxl_pixels_and_lossless_jpeg_via_cjxl() {
        let cjxl = resolve_verified_cjxl_path(None).expect("cjxl sidecar must be available in src-tauri/binaries/");
        let source = fixture("jxl-encode");
        let destination = source.parent().unwrap().join("optimized");
        let opts = OptimizeOptions {
            output_format: OutputFormat::Jxl,
            jxl_quality: 78.0,
            jxl_effort: 5,
            jxl_lossless_jpeg: true,
            ..options()
        };
        let encoder = EncoderContext::Jxl { cjxl_path: cjxl };
        let mut resizer = fir::Resizer::new();

        // 1. RGB PNG
        page(80, 100, false).save(source.join("1.png")).unwrap();
        // 2. RGBA PNG
        page(80, 100, true).save(source.join("2.png")).unwrap();
        // 3. JPEG within max_width -> lossless JPEG transcode
        let jpg_path = source.join("3.jpg");
        let rgb = page(400, 600, false).to_rgb8();
        let mut jpg_file = fs::File::create(&jpg_path).unwrap();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg_file, 92)
            .encode(rgb.as_raw(), 400, 600, image::ExtendedColorType::Rgb8)
            .unwrap();
        drop(jpg_file);

        let o1 = process_file(&source.join("1.png"), &destination, &opts, &encoder, &mut resizer, true).unwrap();
        let o2 = process_file(&source.join("2.png"), &destination, &opts, &encoder, &mut resizer, true).unwrap();
        let o3 = process_file(&jpg_path, &destination, &opts, &encoder, &mut resizer, true).unwrap();

        assert_eq!(o1, ProcessingOutcome::Converted);
        assert_eq!(o2, ProcessingOutcome::Converted);
        assert_eq!(o3, ProcessingOutcome::Converted);

        let d1 = decode_jxl_bytes(&fs::read(destination.join("1.jxl")).unwrap()).unwrap();
        assert_eq!((d1.width(), d1.height()), (80, 100));

        let d2 = decode_jxl_bytes(&fs::read(destination.join("2.jxl")).unwrap()).unwrap();
        assert_eq!((d2.width(), d2.height()), (80, 100));
        assert!(d2.color().has_alpha());

        let d3 = decode_jxl_bytes(&fs::read(destination.join("3.jxl")).unwrap()).unwrap();
        assert_eq!((d3.width(), d3.height()), (400, 600));
    }

    #[test]
    fn keeps_narrow_jxl_and_resizes_wide_jxl() {
        let cjxl = resolve_verified_cjxl_path(None).expect("cjxl sidecar must be available");
        let source = fixture("jxl-guard");
        let destination = source.parent().unwrap().join("optimized");
        let opts = OptimizeOptions {
            output_format: OutputFormat::Jxl,
            max_width: 200,
            jxl_effort: 5,
            ..options()
        };
        let encoder = EncoderContext::Jxl { cjxl_path: cjxl.clone() };
        let mut resizer = fir::Resizer::new();

        let narrow_jxl = encode_jxl_pixels(&cjxl, &flatten(page(120, 160, false)), 78.0, 5).unwrap();
        fs::write(source.join("1.jxl"), &narrow_jxl).unwrap();

        let wide_jxl = encode_jxl_pixels(&cjxl, &flatten(page(400, 200, false)), 78.0, 5).unwrap();
        fs::write(source.join("2.jxl"), &wide_jxl).unwrap();

        let o1 = process_file(&source.join("1.jxl"), &destination, &opts, &encoder, &mut resizer, true).unwrap();
        let o2 = process_file(&source.join("2.jxl"), &destination, &opts, &encoder, &mut resizer, true).unwrap();

        assert_eq!(o1, ProcessingOutcome::Kept);
        assert_eq!(fs::read(destination.join("1.jxl")).unwrap(), narrow_jxl);

        assert_eq!(o2, ProcessingOutcome::Converted);
        let resized = inspect_jxl_file(&destination.join("2.jxl")).unwrap();
        assert_eq!((resized.width, resized.height), (200, 100));
    }

    #[test]
    fn verify_cjxl_returns_false_for_missing_binary() {
        assert!(!verify_cjxl(Path::new("nonexistent-cjxl-binary-12345.exe")));
    }

    #[test]
    fn verify_avifenc_returns_false_for_missing_binary() {
        assert!(!verify_avifenc(Path::new("nonexistent-avifenc-binary-12345.exe")));
    }

    #[test]
    fn to_grayscale_8bit_converts_rgb_and_rgba_to_luma() {
        let mut rgb = EncoderInput {
            data: vec![255, 0, 0, 0, 255, 0],
            width: 2,
            height: 1,
            alpha: false,
        };
        to_grayscale_8bit(&mut rgb);
        assert!(is_grayscale_rgb(&rgb.data));
        assert_ne!(rgb.data[0], rgb.data[3]);

        let mut rgba = EncoderInput {
            data: vec![255, 0, 0, 128],
            width: 1,
            height: 1,
            alpha: true,
        };
        to_grayscale_8bit(&mut rgba);
        assert_eq!(rgba.data[0], rgba.data[1]);
        assert_eq!(rgba.data[1], rgba.data[2]);
        assert_eq!(rgba.data[3], 128);
    }

    #[test]
    fn process_file_with_grayscale_converts_color_png_and_color_webp_to_grayscale() {
        let source = fixture("grayscale-conversion");
        let destination = source.parent().unwrap().join("optimized");
        let mut resizer = fir::Resizer::new();

        // Colorful RGB PNG
        let mut img = image::RgbImage::new(64, 64);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgb([(x * 4) as u8, (y * 4) as u8, 180]);
        }
        let png_path = source.join("color.png");
        image::DynamicImage::ImageRgb8(img).save(&png_path).unwrap();

        // Colorful lossy WebP within max_width
        let color_webp = encode_webp(
            &flatten(image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
                64,
                64,
                image::Rgb([220, 40, 90]),
            ))),
            &webp_config(&options()).unwrap(),
        )
        .unwrap();
        let webp_path = source.join("color.webp");
        fs::write(&webp_path, &*color_webp).unwrap();

        let opts = OptimizeOptions {
            grayscale: true,
            ..options()
        };
        let encoder = build_encoder_context(None, &opts).unwrap();

        assert_eq!(
            process_file(&png_path, &destination, &opts, &encoder, &mut resizer, true).unwrap(),
            ProcessingOutcome::Converted
        );
        assert_eq!(
            process_file(&webp_path, &destination, &opts, &encoder, &mut resizer, true).unwrap(),
            ProcessingOutcome::Converted
        );

        let decoded_png = open_image(&destination.join("color.webp")).unwrap().into_rgb8();
        assert!(decoded_png.pixels().all(|p| {
            let max_c = p[0].max(p[1]).max(p[2]);
            let min_c = p[0].min(p[1]).min(p[2]);
            max_c - min_c <= 4
        }));

        let decoded_webp = open_image(&destination.join("color.webp")).unwrap().into_rgb8();
        assert!(decoded_webp.pixels().all(|p| {
            let max_c = p[0].max(p[1]).max(p[2]);
            let min_c = p[0].min(p[1]).min(p[2]);
            max_c - min_c <= 4
        }));
    }

    #[test]
    fn process_file_with_max_width_zero_keeps_original_dimensions() {
        let source = fixture("original-width");
        let destination = source.parent().unwrap().join("optimized");
        let mut resizer = fir::Resizer::new();

        let png_path = source.join("wide.png");
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            2400,
            120,
            image::Rgb([100, 140, 180]),
        ))
        .save(&png_path)
        .unwrap();

        let opts = OptimizeOptions {
            max_width: settings::ORIGINAL_MAX_WIDTH,
            ..options()
        };
        let encoder = build_encoder_context(None, &opts).unwrap();

        assert_eq!(
            process_file(&png_path, &destination, &opts, &encoder, &mut resizer, true).unwrap(),
            ProcessingOutcome::Converted
        );

        let decoded = open_image(&destination.join("wide.webp")).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (2400, 120));
    }
}
