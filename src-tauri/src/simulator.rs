use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use fast_image_resize as fir;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::commands::{emit_progress, emit_progress_done};
use crate::extractor::sanitize_archive_path;
use crate::fs_utils::{folder_name, has_any_extension, natural_cmp, recursive_dir_size};
use crate::optimizer::{
    build_encoder_context, is_convertible, process_file, ProcessingOutcome,
};
use crate::policy::OptimizeOptions;
use crate::settings::{self, OutputFormat};

const SIMULATOR_EVENT: &str = "simulator-progress";
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Result<Self, String> {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!("{}-{}-{}", prefix, pid, id));
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create temporary simulation directory: {}", e))?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SimulationPolicy {
    pub max_width: Option<u32>,
    pub grayscale: Option<bool>,
    pub webp_quality: Option<f32>,
    pub webp_method: Option<i32>,
    pub avif_quality: Option<f32>,
    pub avif_speed: Option<u8>,
    pub jxl_quality: Option<f32>,
    pub jxl_effort: Option<u8>,
    pub jxl_lossless_jpeg: Option<bool>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulationRequest {
    pub chapter_path: String,
    #[serde(default)]
    pub total_library_pages: usize,
    #[serde(default)]
    pub total_library_bytes: u64,
    #[serde(default)]
    pub policy: Option<SimulationPolicy>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodecSimulationResult {
    pub format: OutputFormat,
    pub available: bool,
    pub error: Option<String>,
    pub output_bytes: u64,
    pub saved_bytes: i64,
    pub saved_percent: f64,
    pub converted_count: usize,
    pub kept_count: usize,
    pub failed_count: usize,
    pub duration_ms: u64,
    pub estimated_library_ms: u64,
    pub estimated_library_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulationResult {
    pub chapter_path: String,
    pub chapter_name: String,
    pub page_count: usize,
    pub original_bytes: u64,
    pub total_library_pages: usize,
    pub total_library_bytes: u64,
    pub codecs: Vec<CodecSimulationResult>,
    pub cancelled: bool,
}

fn apply_policy_overrides(
    mut base: OptimizeOptions,
    overrides: Option<&SimulationPolicy>,
) -> OptimizeOptions {
    let Some(p) = overrides else {
        return base;
    };

    if let Some(max_width) = p.max_width {
        base.max_width = if max_width == 0 {
            0
        } else {
            max_width.clamp(480, 4800)
        };
    }
    if let Some(grayscale) = p.grayscale {
        base.grayscale = grayscale;
    }
    if let Some(q) = p.webp_quality {
        if q.is_finite() {
            base.quality = q.clamp(40.0, 100.0);
        }
    }
    if let Some(m) = p.webp_method {
        base.method = m.clamp(0, 6);
    }
    if let Some(q) = p.avif_quality {
        if q.is_finite() {
            base.avif_quality = q.clamp(20.0, 100.0);
        }
    }
    if let Some(s) = p.avif_speed {
        base.avif_speed = s.clamp(0, 10);
    }
    if let Some(q) = p.jxl_quality {
        if q.is_finite() {
            base.jxl_quality = q.clamp(30.0, 100.0);
        }
    }
    if let Some(e) = p.jxl_effort {
        base.jxl_effort = e.clamp(1, 9);
    }
    if let Some(lossless) = p.jxl_lossless_jpeg {
        base.jxl_lossless_jpeg = lossless;
    }

    base
}

fn collect_chapter_pages(
    chapter_path: &Path,
    extract_dir: &Path,
) -> Result<(Vec<PathBuf>, u64), String> {
    if !chapter_path.exists() {
        return Err(format!(
            "Selected chapter does not exist: {}",
            chapter_path.display()
        ));
    }

    if chapter_path.is_dir() {
        let mut pages: Vec<PathBuf> = fs::read_dir(chapter_path)
            .map_err(|e| format!("Failed to read '{}': {}", chapter_path.display(), e))?
            .filter_map(Result::ok)
            .filter(|entry| {
                entry.file_type().map(|k| k.is_file()).unwrap_or(false)
                    && is_convertible(&entry.path())
            })
            .map(|entry| entry.path())
            .collect();

        pages.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));

        let original_bytes = pages
            .iter()
            .map(|p| fs::metadata(p).map(|m| m.len()).unwrap_or(0))
            .sum();

        return Ok((pages, original_bytes));
    }

    if chapter_path.is_file() && has_any_extension(chapter_path, &["cbz", "zip"]) {
        fs::create_dir_all(extract_dir)
            .map_err(|e| format!("Failed to create temporary extract folder: {}", e))?;

        let file = fs::File::open(chapter_path)
            .map_err(|e| format!("Failed to open '{}': {}", chapter_path.display(), e))?;
        let mut archive = zip::ZipArchive::new(io::BufReader::new(file))
            .map_err(|e| format!("Invalid archive '{}': {}", chapter_path.display(), e))?;

        let mut extracted: Vec<(String, PathBuf, u64)> = Vec::new();
        for idx in 0..archive.len() {
            let mut entry = archive
                .by_index(idx)
                .map_err(|e| format!("Failed reading archive entry: {}", e))?;
            if entry.is_dir() {
                continue;
            }
            let raw_name = entry.name().to_string();
            let Some(segments) = sanitize_archive_path(&raw_name)? else {
                continue;
            };
            let Some(file_name) = segments.last() else {
                continue;
            };
            if !is_convertible(Path::new(file_name)) {
                continue;
            }

            let out_name = format!("{:06}_{}", idx, file_name);
            let out_path = extract_dir.join(&out_name);
            let mut out_file = fs::File::create(&out_path)
                .map_err(|e| format!("Failed to stage archive page: {}", e))?;
            let bytes_written = io::copy(&mut entry, &mut out_file)
                .map_err(|e| format!("Failed to extract '{}': {}", raw_name, e))?;
            extracted.push((raw_name, out_path, bytes_written));
        }

        extracted.sort_by(|a, b| natural_cmp(&a.0, &b.0));
        let original_bytes = extracted.iter().map(|(_, _, sz)| *sz).sum();
        let pages = extracted.into_iter().map(|(_, path, _)| path).collect();
        return Ok((pages, original_bytes));
    }

    Err("Selected chapter must be a folder or a .cbz/.zip archive.".to_string())
}

pub(crate) fn simulate_chapter_core<F>(
    app: Option<&AppHandle>,
    request: &SimulationRequest,
    base_options: OptimizeOptions,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<SimulationResult, String>
where
    F: FnMut(usize, usize, &str),
{
    let chapter_path = Path::new(&request.chapter_path);
    let chapter_name = folder_name(chapter_path);
    let temp = TempDirGuard::new("pagevault-sim")?;

    let (pages, original_bytes) =
        collect_chapter_pages(chapter_path, &temp.path().join("source"))?;

    if pages.is_empty() {
        return Err("No convertible image pages found in the selected chapter.".to_string());
    }

    let page_count = pages.len();
    let base = apply_policy_overrides(base_options, request.policy.as_ref());
    let formats = [OutputFormat::Webp, OutputFormat::Avif, OutputFormat::Jxl];
    let total_steps = formats.len();
    let mut codecs = Vec::with_capacity(total_steps);
    let mut cancelled = false;

    for (idx, format) in formats.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }

        on_progress(
            idx,
            total_steps,
            &format!("Benchmarking {}...", format.display_name()),
        );

        let codec_options = OptimizeOptions {
            output_format: format,
            ..base
        };

        let encoder = match build_encoder_context(app, &codec_options) {
            Ok(enc) => enc,
            Err(reason) => {
                codecs.push(CodecSimulationResult {
                    format,
                    available: false,
                    error: Some(reason),
                    output_bytes: 0,
                    saved_bytes: 0,
                    saved_percent: 0.0,
                    converted_count: 0,
                    kept_count: 0,
                    failed_count: 0,
                    duration_ms: 0,
                    estimated_library_ms: 0,
                    estimated_library_bytes: 0,
                });
                continue;
            }
        };

        let out_dir = temp.path().join(format.extension());
        if let Err(err) = fs::create_dir_all(&out_dir) {
            return Err(format!("Failed to create simulation output dir: {}", err));
        }

        let converted = AtomicUsize::new(0);
        let kept = AtomicUsize::new(0);
        let failed = AtomicUsize::new(0);
        let started = Instant::now();

        pages
            .par_iter()
            .for_each_init(fir::Resizer::new, |resizer, source| {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }

                match process_file(source, &out_dir, &codec_options, &encoder, resizer, false) {
                    Ok(ProcessingOutcome::Converted) => {
                        converted.fetch_add(1, Ordering::Relaxed);
                    }
                    Ok(ProcessingOutcome::Kept) | Ok(ProcessingOutcome::Copied) => {
                        kept.fetch_add(1, Ordering::Relaxed);
                    }
                    Ok(ProcessingOutcome::Skipped) => {}
                    Err(err) => {
                        failed.fetch_add(1, Ordering::Relaxed);
                        log::warn!("Simulator error for '{}': {}", source.display(), err);
                    }
                }
            });

        let duration_ms = started.elapsed().as_millis() as u64;

        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }

        let output_bytes = recursive_dir_size(&out_dir);
        let saved_bytes = original_bytes as i64 - output_bytes as i64;
        let saved_percent = if original_bytes > 0 {
            (saved_bytes as f64 / original_bytes as f64) * 100.0
        } else {
            0.0
        };

        let scale_pages = if request.total_library_pages > 0 {
            request.total_library_pages as f64 / page_count as f64
        } else {
            1.0
        };
        let estimated_library_ms = ((duration_ms as f64) * scale_pages).round().max(0.0) as u64;
        let estimated_library_bytes =
            if request.total_library_bytes > 0 && original_bytes > 0 {
                ((output_bytes as f64) * (request.total_library_bytes as f64)
                    / (original_bytes as f64))
                    .round()
                    .max(0.0) as u64
            } else {
                output_bytes
            };

        codecs.push(CodecSimulationResult {
            format,
            available: true,
            error: None,
            output_bytes,
            saved_bytes,
            saved_percent,
            converted_count: converted.load(Ordering::Relaxed),
            kept_count: kept.load(Ordering::Relaxed),
            failed_count: failed.load(Ordering::Relaxed),
            duration_ms,
            estimated_library_ms,
            estimated_library_bytes,
        });
    }

    Ok(SimulationResult {
        chapter_path: request.chapter_path.clone(),
        chapter_name,
        page_count,
        original_bytes,
        total_library_pages: request.total_library_pages,
        total_library_bytes: request.total_library_bytes,
        codecs,
        cancelled,
    })
}

pub(crate) fn run_simulation(
    app: AppHandle,
    request: SimulationRequest,
    cancel: &AtomicBool,
) -> Result<SimulationResult, String> {
    let settings = settings::load(&app);
    let base_options = OptimizeOptions::from_settings(&settings);

    let result = simulate_chapter_core(
        Some(&app),
        &request,
        base_options,
        cancel,
        |current, total, message| {
            emit_progress(&app, SIMULATOR_EVENT, current, total, message);
        },
    )?;

    emit_progress_done(&app, SIMULATOR_EVENT, 3, 3, "Simulation finished.");
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_utils::fixture;
    use crate::optimizer::test_helpers::options;
    use std::io::Write;

    fn write_sample_png(path: &Path, width: u32, height: u32) {
        let mut img = image::RgbImage::new(width, height);
        for (x, y, pixel) in img.enumerate_pixels_mut() {
            let v = ((x.wrapping_mul(7) ^ y.wrapping_mul(13)) & 0xff) as u8;
            *pixel = image::Rgb([v, v.saturating_add(15), v.saturating_sub(15)]);
        }
        img.save_with_format(path, image::ImageFormat::Png).unwrap();
    }

    #[test]
    fn simulates_chapter_folder_across_codecs_and_extrapolates_library() {
        let chapter = fixture("sim-folder").join("Chapter 1");
        fs::create_dir_all(&chapter).unwrap();
        write_sample_png(&chapter.join("01.png"), 240, 320);
        write_sample_png(&chapter.join("02.png"), 240, 320);

        let request = SimulationRequest {
            chapter_path: chapter.to_string_lossy().to_string(),
            total_library_pages: 20,
            total_library_bytes: 100_000,
            policy: None,
        };
        let cancel = AtomicBool::new(false);
        let mut progress_steps = Vec::new();

        let result = simulate_chapter_core(
            None,
            &request,
            options(),
            &cancel,
            |cur, tot, msg| progress_steps.push((cur, tot, msg.to_string())),
        )
        .unwrap();

        assert!(!result.cancelled);
        assert_eq!(result.page_count, 2);
        assert!(result.original_bytes > 0);
        assert_eq!(result.codecs.len(), 3);
        assert_eq!(progress_steps.len(), 3);

        let webp = result
            .codecs
            .iter()
            .find(|c| c.format == OutputFormat::Webp)
            .unwrap();
        assert!(webp.available);
        assert!(webp.output_bytes > 0);
        assert_eq!(webp.converted_count + webp.kept_count, 2);
        assert_eq!(webp.failed_count, 0);
        assert_eq!(webp.estimated_library_ms, webp.duration_ms * 10);

        let avif = result
            .codecs
            .iter()
            .find(|c| c.format == OutputFormat::Avif)
            .unwrap();
        assert!(avif.available);
        assert!(avif.output_bytes > 0);
    }

    #[test]
    fn simulates_cbz_chapter_archive() {
        let root = fixture("sim-cbz");
        let p1 = root.join("01.png");
        write_sample_png(&p1, 180, 240);
        let png_bytes = fs::read(&p1).unwrap();

        let cbz = root.join("Chapter 1.cbz");
        let file = fs::File::create(&cbz).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file("01.png", opts).unwrap();
        zip.write_all(&png_bytes).unwrap();
        zip.finish().unwrap();

        let request = SimulationRequest {
            chapter_path: cbz.to_string_lossy().to_string(),
            total_library_pages: 1,
            total_library_bytes: png_bytes.len() as u64,
            policy: None,
        };
        let cancel = AtomicBool::new(false);
        let result = simulate_chapter_core(None, &request, options(), &cancel, |_, _, _| {}).unwrap();

        assert_eq!(result.page_count, 1);
        assert_eq!(result.original_bytes, png_bytes.len() as u64);
        assert!(result.codecs.iter().any(|c| c.format == OutputFormat::Webp && c.available));
    }

    #[test]
    fn respects_cancellation_and_rejects_empty_chapter() {
        let empty = fixture("sim-empty").join("Empty");
        fs::create_dir_all(&empty).unwrap();
        let request = SimulationRequest {
            chapter_path: empty.to_string_lossy().to_string(),
            total_library_pages: 0,
            total_library_bytes: 0,
            policy: None,
        };
        let cancel = AtomicBool::new(false);
        assert!(simulate_chapter_core(None, &request, options(), &cancel, |_, _, _| {}).is_err());

        write_sample_png(&empty.join("01.png"), 64, 64);
        let cancelled = AtomicBool::new(true);
        let result =
            simulate_chapter_core(None, &request, options(), &cancelled, |_, _, _| {}).unwrap();
        assert!(result.cancelled);
        assert!(result.codecs.is_empty());
    }
}
