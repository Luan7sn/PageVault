use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use fast_image_resize as fir;
use fast_image_resize::IntoImageView;
use rayon::prelude::*;
use tauri::AppHandle;

use crate::commands::{emit_progress, emit_progress_done};
use crate::fs_utils::{folder_name, has_any_extension, is_page, natural_cmp};
use crate::optimizer::{decode_avif_bytes, decode_jxl_bytes, decode_webp_bytes};

const DUPLICATE_EVENT: &str = "duplicate-progress";
const PROGRESS_INTERVAL_MS: u64 = 100;
const MAX_TOLERANCE: u32 = 10;
pub(crate) const DEFAULT_THUMB_DIM: u32 = 320;
const MIN_THUMB_DIM: u32 = 64;
const MAX_THUMB_DIM: u32 = 640;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DuplicateMode {
    CompareFolders,
    Internal,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InternalScope {
    #[default]
    ChapterPages,
    SeriesTitles,
    AllPages,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HashAlgorithm {
    #[default]
    PHash,
    DHash,
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateScanRequest {
    pub mode: DuplicateMode,
    pub internal_scope: Option<InternalScope>,
    pub algorithm: HashAlgorithm,
    pub tolerance: u32,
    pub new_folder_path: Option<String>,
    pub reference_folder_path: Option<String>,
    pub internal_folder_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageEntryInfo {
    pub path: String,
    pub delete_path: String,
    pub file_name: String,
    pub parent_label: String,
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub size_bytes: u64,
    pub is_reference: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicatePair {
    pub id: String,
    pub left: ImageEntryInfo,
    pub right: ImageEntryInfo,
    pub distance: u32,
    pub similarity: f64,
    pub exact_match: bool,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateScanResult {
    pub mode: DuplicateMode,
    pub algorithm: HashAlgorithm,
    pub tolerance: u32,
    pub scanned_images: usize,
    pub reference_images: usize,
    pub unreadable_images: usize,
    pub pairs: Vec<DuplicatePair>,
    pub duration_ms: u64,
    pub cancelled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateTrashResult {
    pub dry_run: bool,
    pub requested: usize,
    pub trashed: usize,
    pub skipped_protected: usize,
    pub freed_bytes: u64,
    pub failures: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ExactFingerprint {
    len: u64,
    h1: u64,
    h2: u64,
}

#[derive(Clone, Debug)]
struct DiscoveredImage {
    path: PathBuf,
    delete_path: PathBuf,
    parent_label: String,
    group_key: String,
    is_reference: bool,
}

#[derive(Clone, Debug)]
struct HashedImage {
    entry: ImageEntryInfo,
    group_key: String,
    fingerprint: ExactFingerprint,
    phash: u64,
    dhash: u64,
}

#[derive(Clone, Debug)]
struct DecodedHashes {
    width: u32,
    height: u32,
    format: String,
    phash: u64,
    dhash: u64,
}

fn fnv1a_64(bytes: &[u8], seed: u64) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64 ^ seed;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn compute_exact_fingerprint(bytes: &[u8]) -> ExactFingerprint {
    ExactFingerprint {
        len: bytes.len() as u64,
        h1: fnv1a_64(bytes, 0),
        h2: fnv1a_64(bytes, 0x9e37_79b9_7f4a_7c15),
    }
}

fn is_jxl_magic(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0x0A])
        || bytes.starts_with(&[
            0x00, 0x00, 0x00, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A,
        ])
}

fn is_avif_magic(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[4..8] != b"ftyp" {
        return false;
    }
    let brand = &bytes[8..12];
    brand == b"avif" || brand == b"avis" || brand == b"mif1"
}

fn is_webp_magic(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
}

fn image_format_label(fmt: image::ImageFormat) -> &'static str {
    match fmt {
        image::ImageFormat::Jpeg => "JPEG",
        image::ImageFormat::Png => "PNG",
        image::ImageFormat::WebP => "WEBP",
        image::ImageFormat::Bmp => "BMP",
        image::ImageFormat::Gif => "GIF",
        image::ImageFormat::Tiff => "TIFF",
        _ => "IMAGE",
    }
}

/// Decodes an image from in-memory bytes using magic bytes first and falling
/// back to the file extension when necessary. Rejects 0-byte and 0-dimension images.
pub(crate) fn decode_image_bytes(
    path: &Path,
    bytes: &[u8],
) -> Result<(image::DynamicImage, String), String> {
    if bytes.is_empty() {
        return Err("Empty 0-byte image file".to_string());
    }

    let (img, format_name) = if is_jxl_magic(bytes) {
        let img = decode_jxl_bytes(bytes)
            .ok_or_else(|| "Failed to decode JPEG XL image stream".to_string())?;
        (img, "JXL".to_string())
    } else if is_avif_magic(bytes) {
        let img = decode_avif_bytes(bytes)
            .ok_or_else(|| "Failed to decode AVIF image stream".to_string())?;
        (img, "AVIF".to_string())
    } else if is_webp_magic(bytes) {
        let img = decode_webp_bytes(bytes)
            .ok_or_else(|| "Failed to decode WebP image stream".to_string())?;
        (img, "WEBP".to_string())
    } else {
        let reader = image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| format!("Failed to inspect image header: {}", e))?;

        let detected_fmt = reader.format().or_else(|| image::ImageFormat::from_path(path).ok());
        let reader = if reader.format().is_none() {
            if let Some(ext_fmt) = detected_fmt {
                let mut r = image::ImageReader::new(Cursor::new(bytes));
                r.set_format(ext_fmt);
                r
            } else {
                reader
            }
        } else {
            reader
        };

        let label = detected_fmt
            .map(image_format_label)
            .unwrap_or("IMAGE")
            .to_string();
        let img = reader
            .decode()
            .map_err(|e| format!("Failed to decode {} image: {}", label, e))?;
        (img, label)
    };

    if img.width() == 0 || img.height() == 0 {
        return Err("Image has zero width or height".to_string());
    }

    Ok((img, format_name))
}

fn resize_luma_bytes(
    img: &image::DynamicImage,
    target_w: u32,
    target_h: u32,
    resizer: &mut fir::Resizer,
) -> Vec<u8> {
    let luma = img.to_luma8();
    if luma.width() == target_w && luma.height() == target_h {
        return luma.into_raw();
    }

    let gray_img = image::DynamicImage::ImageLuma8(luma);
    if gray_img.pixel_type() == Some(fir::PixelType::U8) {
        let options =
            fir::ResizeOptions::new().resize_alg(fir::ResizeAlg::Convolution(fir::FilterType::Lanczos3));
        let mut dst = fir::images::Image::new(target_w, target_h, fir::PixelType::U8);
        if resizer.resize(&gray_img, &mut dst, Some(&options)).is_ok() {
            return dst.into_vec();
        }
    }

    image::imageops::resize(
        &gray_img.to_luma8(),
        target_w,
        target_h,
        image::imageops::FilterType::Lanczos3,
    )
    .into_raw()
}

/// Computes a 64-bit perceptual hash (pHash) using a 32x32 grayscale resize
/// followed by a separable 2D Type-II DCT and median thresholding of the 63
/// low-frequency AC coefficients (excluding DC for brightness invariance).
pub(crate) fn compute_phash(img: &image::DynamicImage, resizer: &mut fir::Resizer) -> u64 {
    let pixels = resize_luma_bytes(img, 32, 32, resizer);

    // Precompute cos(PI * (2*n + 1) * k / 64.0) for k in 0..8, n in 0..32.
    let mut cos_table = [[0.0_f64; 32]; 8];
    for (k, row) in cos_table.iter_mut().enumerate() {
        for (n, cell) in row.iter_mut().enumerate() {
            *cell = (std::f64::consts::PI * ((2 * n + 1) as f64) * (k as f64) / 64.0).cos();
        }
    }

    // 1D horizontal DCT for rows 0..32, keeping columns 0..8.
    let mut temp = [[0.0_f64; 8]; 32];
    for (y, temp_row) in temp.iter_mut().enumerate() {
        let row_offset = y * 32;
        for (u, cell) in temp_row.iter_mut().enumerate() {
            let mut sum = 0.0_f64;
            for x in 0..32 {
                sum += f64::from(pixels[row_offset + x]) * cos_table[u][x];
            }
            *cell = sum;
        }
    }

    // 1D vertical DCT for v in 0..8, u in 0..8.
    let mut dct = [0.0_f64; 64];
    for v in 0..8 {
        for u in 0..8 {
            let mut sum = 0.0_f64;
            for y in 0..32 {
                sum += temp[y][u] * cos_table[v][y];
            }
            dct[v * 8 + u] = sum;
        }
    }

    // Median of the 63 AC coefficients (skipping DC at index 0).
    let mut ac = [0.0_f64; 63];
    ac.copy_from_slice(&dct[1..64]);
    ac.sort_by(f64::total_cmp);
    let median = ac[31];

    let mut hash = 0_u64;
    for (idx, &val) in dct.iter().enumerate().skip(1) {
        if val > median {
            hash |= 1_u64 << idx;
        }
    }
    hash
}

/// Computes a 64-bit difference hash (dHash) over a 9x8 grayscale resize.
pub(crate) fn compute_dhash(img: &image::DynamicImage, resizer: &mut fir::Resizer) -> u64 {
    let pixels = resize_luma_bytes(img, 9, 8, resizer);
    let mut hash = 0_u64;
    for y in 0..8 {
        let row = y * 9;
        for x in 0..8 {
            if pixels[row + x] > pixels[row + x + 1] {
                hash |= 1_u64 << (y * 8 + x);
            }
        }
    }
    hash
}

pub(crate) fn hamming_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

fn similarity_percent(distance: u32) -> f64 {
    (((64_u32.saturating_sub(distance)) as f64 / 64.0) * 1000.0).round() / 10.0
}

fn is_hidden_name(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with('.'))
}

fn is_cover_name(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| {
            name.as_bytes()
                .get(..5)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"cover"))
        })
}

fn relative_parent_label(root: &Path, file_path: &Path) -> String {
    let Some(parent) = file_path.parent() else {
        return folder_name(root);
    };
    match parent.strip_prefix(root) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel.to_string_lossy().replace('\\', "/"),
        _ => folder_name(root),
    }
}

fn collect_images_recursive(
    root: &Path,
    current: &Path,
    is_reference: bool,
    skip_series_covers: bool,
    out: &mut Vec<DiscoveredImage>,
) -> Result<(), String> {
    let entries = fs::read_dir(current)
        .map_err(|e| format!("Failed to read '{}': {}", current.display(), e))?;

    let mut subdirs = Vec::new();
    let mut files = Vec::new();

    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if is_hidden_name(&path) {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            subdirs.push(path);
        } else if ft.is_file() && is_page(&path) {
            files.push(path);
        }
    }

    let has_subdirs = !subdirs.is_empty();
    let group_key = current.to_string_lossy().to_string();

    files.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));
    for file_path in files {
        if skip_series_covers && has_subdirs && is_cover_name(&file_path) {
            continue;
        }
        out.push(DiscoveredImage {
            parent_label: relative_parent_label(root, &file_path),
            delete_path: file_path.clone(),
            path: file_path,
            group_key: group_key.clone(),
            is_reference,
        });
    }

    subdirs.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));
    for dir in subdirs {
        collect_images_recursive(root, &dir, is_reference, skip_series_covers, out)?;
    }

    Ok(())
}

fn find_first_series_image(series_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(series_dir).ok()?;
    let mut covers = Vec::new();
    let mut loose_pages = Vec::new();
    let mut subdirs = Vec::new();

    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if is_hidden_name(&path) {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_file() && is_page(&path) {
            if is_cover_name(&path) {
                covers.push(path);
            } else {
                loose_pages.push(path);
            }
        } else if ft.is_dir() {
            subdirs.push(path);
        }
    }

    covers.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));
    if let Some(first_cover) = covers.into_iter().next() {
        return Some(first_cover);
    }

    loose_pages.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));
    if let Some(first_page) = loose_pages.into_iter().next() {
        return Some(first_page);
    }

    subdirs.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));
    for subdir in subdirs {
        if let Some(found) = find_first_series_image(&subdir) {
            return Some(found);
        }
    }

    None
}

fn collect_series_title_images(root: &Path) -> Result<Vec<DiscoveredImage>, String> {
    let entries = fs::read_dir(root)
        .map_err(|e| format!("Failed to read '{}': {}", root.display(), e))?;

    let mut series_dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| {
            !is_hidden_name(&e.path()) && e.file_type().map(|k| k.is_dir()).unwrap_or(false)
        })
        .map(|e| e.path())
        .collect();

    series_dirs.sort_by(|a, b| natural_cmp(&folder_name(a), &folder_name(b)));

    let mut out = Vec::new();
    for series_dir in series_dirs {
        if let Some(rep_image) = find_first_series_image(&series_dir) {
            out.push(DiscoveredImage {
                path: rep_image,
                delete_path: series_dir.clone(),
                parent_label: folder_name(&series_dir),
                group_key: "series".to_string(),
                is_reference: false,
            });
        }
    }

    Ok(out)
}

fn index_images<P>(
    discovered: Vec<DiscoveredImage>,
    cancel: &AtomicBool,
    progress_offset: usize,
    progress_total: usize,
    on_progress: &P,
) -> (Vec<HashedImage>, usize)
where
    P: Fn(usize, usize, &str) + Sync,
{
    if discovered.is_empty() {
        return (Vec::new(), 0);
    }

    // Phase 1: compute exact fingerprints per file and drop bytes immediately.
    let unreadable_count = AtomicUsize::new(0);
    let fingerprinted: Vec<(DiscoveredImage, ExactFingerprint)> = discovered
        .into_par_iter()
        .filter_map(|item| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let bytes = match fs::read(&item.path) {
                Ok(b) if !b.is_empty() => b,
                _ => {
                    unreadable_count.fetch_add(1, Ordering::Relaxed);
                    return None;
                }
            };
            let fp = compute_exact_fingerprint(&bytes);
            drop(bytes);
            Some((item, fp))
        })
        .collect();

    // Deduplicate identical byte streams before decoding & perceptual hashing.
    let mut unique_paths: HashMap<ExactFingerprint, PathBuf> = HashMap::new();
    for (item, fp) in &fingerprinted {
        unique_paths.entry(*fp).or_insert_with(|| item.path.clone());
    }

    let unique_list: Vec<(ExactFingerprint, PathBuf)> = unique_paths.into_iter().collect();
    let processed = AtomicUsize::new(0);
    let start = Instant::now();
    let last_emit_ms = AtomicU64::new(0);

    // Phase 2: decode each unique representative once with per-worker Resizer.
    let decoded_results: Vec<(ExactFingerprint, Option<DecodedHashes>)> = unique_list
        .into_par_iter()
        .map_init(fir::Resizer::new, |resizer, (fp, path)| {
            if cancel.load(Ordering::Relaxed) {
                return (fp, None);
            }

            let decoded = fs::read(&path)
                .ok()
                .and_then(|bytes| decode_image_bytes(&path, &bytes).ok())
                .map(|(img, format)| DecodedHashes {
                    width: img.width(),
                    height: img.height(),
                    format,
                    phash: compute_phash(&img, resizer),
                    dhash: compute_dhash(&img, resizer),
                });

            let done_now = processed.fetch_add(1, Ordering::Relaxed) + 1;
            let current_total = progress_offset + done_now;
            let elapsed_ms = start.elapsed().as_millis() as u64;
            let prev_ms = last_emit_ms.load(Ordering::Relaxed);
            if elapsed_ms.saturating_sub(prev_ms) >= PROGRESS_INTERVAL_MS
                && last_emit_ms
                    .compare_exchange(prev_ms, elapsed_ms, Ordering::Relaxed, Ordering::Relaxed)
                    .is_ok()
            {
                let name = folder_name(&path);
                on_progress(current_total.min(progress_total), progress_total, &name);
            }

            (fp, decoded)
        })
        .collect();

    let mut hash_map: HashMap<ExactFingerprint, DecodedHashes> =
        HashMap::with_capacity(decoded_results.len());
    for (fp, maybe_decoded) in decoded_results {
        if let Some(d) = maybe_decoded {
            hash_map.insert(fp, d);
        } else if !cancel.load(Ordering::Relaxed) {
            unreadable_count.fetch_add(1, Ordering::Relaxed);
        }
    }

    let mut hashed = Vec::with_capacity(fingerprinted.len());
    for (item, fp) in fingerprinted {
        if let Some(d) = hash_map.get(&fp) {
            hashed.push(HashedImage {
                entry: ImageEntryInfo {
                    path: item.path.to_string_lossy().to_string(),
                    delete_path: item.delete_path.to_string_lossy().to_string(),
                    file_name: folder_name(&item.path),
                    parent_label: item.parent_label,
                    width: d.width,
                    height: d.height,
                    format: d.format.clone(),
                    size_bytes: fp.len,
                    is_reference: item.is_reference,
                },
                group_key: item.group_key,
                fingerprint: fp,
                phash: d.phash,
                dhash: d.dhash,
            });
        }
    }

    (hashed, unreadable_count.load(Ordering::Relaxed))
}

fn pick_hash(item: &HashedImage, algorithm: HashAlgorithm) -> u64 {
    match algorithm {
        HashAlgorithm::PHash => item.phash,
        HashAlgorithm::DHash => item.dhash,
    }
}

fn orient_internal_pair<'a>(
    a: &'a HashedImage,
    b: &'a HashedImage,
) -> (&'a HashedImage, &'a HashedImage) {
    let pixels_a = u64::from(a.entry.width) * u64::from(a.entry.height);
    let pixels_b = u64::from(b.entry.width) * u64::from(b.entry.height);
    let ord = pixels_b
        .cmp(&pixels_a)
        .then_with(|| b.entry.size_bytes.cmp(&a.entry.size_bytes))
        .then_with(|| natural_cmp(&a.entry.path, &b.entry.path));

    if ord == std::cmp::Ordering::Greater {
        (b, a)
    } else {
        (a, b)
    }
}

fn sort_and_assign_ids(mut pairs: Vec<DuplicatePair>) -> Vec<DuplicatePair> {
    pairs.sort_by(|a, b| {
        a.distance
            .cmp(&b.distance)
            .then_with(|| natural_cmp(&a.left.file_name, &b.left.file_name))
            .then_with(|| natural_cmp(&a.right.file_name, &b.right.file_name))
    });

    for (idx, pair) in pairs.iter_mut().enumerate() {
        pair.id = format!("pair-{}", idx);
    }

    pairs
}

pub(crate) fn scan_duplicates_with_progress<P>(
    request: &DuplicateScanRequest,
    cancel: &AtomicBool,
    on_progress: P,
) -> Result<DuplicateScanResult, String>
where
    P: Fn(usize, usize, &str) + Sync,
{
    let started = Instant::now();
    let tolerance = request.tolerance.min(MAX_TOLERANCE);

    match request.mode {
        DuplicateMode::CompareFolders => {
            let new_path_str = request
                .new_folder_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Select the New folder to scan.".to_string())?;
            let ref_path_str = request
                .reference_folder_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Select the Reference folder to compare against.".to_string())?;

            let new_root = Path::new(new_path_str);
            let ref_root = Path::new(ref_path_str);
            if !new_root.is_dir() {
                return Err(format!("New folder does not exist: {}", new_root.display()));
            }
            if !ref_root.is_dir() {
                return Err(format!(
                    "Reference folder does not exist: {}",
                    ref_root.display()
                ));
            }

            let mut new_discovered = Vec::new();
            let mut ref_discovered = Vec::new();
            collect_images_recursive(new_root, new_root, false, false, &mut new_discovered)?;
            collect_images_recursive(ref_root, ref_root, true, false, &mut ref_discovered)?;

            let total_items = new_discovered.len() + ref_discovered.len();
            on_progress(0, total_items, "Indexing reference images...");

            let (ref_hashed, ref_unreadable) =
                index_images(ref_discovered, cancel, 0, total_items, &on_progress);
            let ref_count = ref_hashed.len();

            if cancel.load(Ordering::Relaxed) {
                return Ok(DuplicateScanResult {
                    mode: request.mode,
                    algorithm: request.algorithm,
                    tolerance,
                    scanned_images: 0,
                    reference_images: ref_count,
                    unreadable_images: ref_unreadable,
                    pairs: Vec::new(),
                    duration_ms: started.elapsed().as_millis() as u64,
                    cancelled: true,
                });
            }

            let (new_hashed, new_unreadable) =
                index_images(new_discovered, cancel, ref_count, total_items, &on_progress);

            if cancel.load(Ordering::Relaxed) {
                return Ok(DuplicateScanResult {
                    mode: request.mode,
                    algorithm: request.algorithm,
                    tolerance,
                    scanned_images: new_hashed.len(),
                    reference_images: ref_count,
                    unreadable_images: ref_unreadable + new_unreadable,
                    pairs: Vec::new(),
                    duration_ms: started.elapsed().as_millis() as u64,
                    cancelled: true,
                });
            }

            let mut exact_ref_map: HashMap<ExactFingerprint, usize> =
                HashMap::with_capacity(ref_hashed.len());
            for (idx, item) in ref_hashed.iter().enumerate() {
                exact_ref_map.entry(item.fingerprint).or_insert(idx);
            }

            let raw_pairs: Vec<DuplicatePair> = new_hashed
                .par_iter()
                .filter_map(|new_item| {
                    if cancel.load(Ordering::Relaxed) {
                        return None;
                    }

                    if let Some(&ref_idx) = exact_ref_map.get(&new_item.fingerprint) {
                        let ref_item = &ref_hashed[ref_idx];
                        return Some(DuplicatePair {
                            id: String::new(),
                            left: ref_item.entry.clone(),
                            right: new_item.entry.clone(),
                            distance: 0,
                            similarity: 100.0,
                            exact_match: true,
                        });
                    }

                    let new_hash = pick_hash(new_item, request.algorithm);
                    let mut best: Option<(usize, u32)> = None;
                    for (ref_idx, ref_item) in ref_hashed.iter().enumerate() {
                        let dist = hamming_distance(new_hash, pick_hash(ref_item, request.algorithm));
                        if dist <= tolerance && best.is_none_or(|(_, best_d)| dist < best_d) {
                            best = Some((ref_idx, dist));
                            if dist == 0 {
                                break;
                            }
                        }
                    }

                    best.map(|(ref_idx, dist)| {
                        let ref_item = &ref_hashed[ref_idx];
                        DuplicatePair {
                            id: String::new(),
                            left: ref_item.entry.clone(),
                            right: new_item.entry.clone(),
                            distance: dist,
                            similarity: similarity_percent(dist),
                            exact_match: false,
                        }
                    })
                })
                .collect();

            let pairs = sort_and_assign_ids(raw_pairs);

            Ok(DuplicateScanResult {
                mode: request.mode,
                algorithm: request.algorithm,
                tolerance,
                scanned_images: new_hashed.len(),
                reference_images: ref_count,
                unreadable_images: ref_unreadable + new_unreadable,
                pairs,
                duration_ms: started.elapsed().as_millis() as u64,
                cancelled: cancel.load(Ordering::Relaxed),
            })
        }
        DuplicateMode::Internal => {
            let folder_str = request
                .internal_folder_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Select a folder to scan for internal duplicates.".to_string())?;
            let root = Path::new(folder_str);
            if !root.is_dir() {
                return Err(format!("Target folder does not exist: {}", root.display()));
            }

            let scope = request.internal_scope.unwrap_or_default();
            let mut discovered = Vec::new();
            match scope {
                InternalScope::ChapterPages => {
                    collect_images_recursive(root, root, false, false, &mut discovered)?;
                }
                InternalScope::SeriesTitles => {
                    discovered = collect_series_title_images(root)?;
                }
                InternalScope::AllPages => {
                    collect_images_recursive(root, root, false, true, &mut discovered)?;
                    for item in &mut discovered {
                        item.group_key = "all".to_string();
                    }
                }
            }

            let total_items = discovered.len();
            on_progress(0, total_items, "Indexing images...");
            let (hashed, unreadable) =
                index_images(discovered, cancel, 0, total_items, &on_progress);

            if cancel.load(Ordering::Relaxed) {
                return Ok(DuplicateScanResult {
                    mode: request.mode,
                    algorithm: request.algorithm,
                    tolerance,
                    scanned_images: hashed.len(),
                    reference_images: 0,
                    unreadable_images: unreadable,
                    pairs: Vec::new(),
                    duration_ms: started.elapsed().as_millis() as u64,
                    cancelled: true,
                });
            }

            let mut groups: HashMap<&str, Vec<&HashedImage>> = HashMap::new();
            for item in &hashed {
                groups.entry(&item.group_key).or_default().push(item);
            }

            let group_vecs: Vec<Vec<&HashedImage>> = groups.into_values().collect();
            let raw_pairs: Vec<DuplicatePair> = group_vecs
                .par_iter()
                .flat_map_iter(|items| {
                    let mut local_pairs = Vec::new();
                    for i in 0..items.len() {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let a = items[i];
                        let hash_a = pick_hash(a, request.algorithm);
                        for b in items.iter().skip(i + 1) {
                            let exact_match = a.fingerprint == b.fingerprint;
                            let dist = if exact_match {
                                0
                            } else {
                                hamming_distance(hash_a, pick_hash(b, request.algorithm))
                            };
                            if exact_match || dist <= tolerance {
                                let (left, right) = orient_internal_pair(a, b);
                                local_pairs.push(DuplicatePair {
                                    id: String::new(),
                                    left: left.entry.clone(),
                                    right: right.entry.clone(),
                                    distance: dist,
                                    similarity: similarity_percent(dist),
                                    exact_match,
                                });
                            }
                        }
                    }
                    local_pairs
                })
                .collect();

            let pairs = sort_and_assign_ids(raw_pairs);

            Ok(DuplicateScanResult {
                mode: request.mode,
                algorithm: request.algorithm,
                tolerance,
                scanned_images: hashed.len(),
                reference_images: 0,
                unreadable_images: unreadable,
                pairs,
                duration_ms: started.elapsed().as_millis() as u64,
                cancelled: cancel.load(Ordering::Relaxed),
            })
        }
    }
}

pub(crate) fn scan_duplicates(
    app: AppHandle,
    request: DuplicateScanRequest,
    cancel: &AtomicBool,
) -> Result<DuplicateScanResult, String> {
    let result = scan_duplicates_with_progress(&request, cancel, |current, total, message| {
        emit_progress(&app, DUPLICATE_EVENT, current, total, message);
    })?;

    emit_progress_done(
        &app,
        DUPLICATE_EVENT,
        result.scanned_images + result.reference_images,
        result.scanned_images + result.reference_images,
        "Done",
    );

    Ok(result)
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Generates a compact WebP thumbnail data URL (`data:image/webp;base64,...`)
/// for any supported image format (including AVIF and JPEG XL).
pub(crate) fn generate_thumbnail_data_url(path: &Path, max_dim: u32) -> Result<String, String> {
    let max_dim = max_dim.clamp(MIN_THUMB_DIM, MAX_THUMB_DIM);
    let bytes =
        fs::read(path).map_err(|e| format!("Failed to read '{}': {}", path.display(), e))?;
    let (img, _) = decode_image_bytes(path, &bytes)?;

    let (w, h) = (img.width(), img.height());
    let (target_w, target_h) = if w <= max_dim && h <= max_dim {
        (w, h)
    } else if w >= h {
        let nh = ((u64::from(h) * u64::from(max_dim)) / u64::from(w)).max(1) as u32;
        (max_dim, nh)
    } else {
        let nw = ((u64::from(w) * u64::from(max_dim)) / u64::from(h)).max(1) as u32;
        (nw, max_dim)
    };

    let has_alpha = img.color().has_alpha();
    let (width, height, raw, is_rgba) = if target_w == w && target_h == h {
        if has_alpha {
            let rgba = img.to_rgba8();
            (w, h, rgba.into_raw(), true)
        } else {
            let rgb = img.to_rgb8();
            (w, h, rgb.into_raw(), false)
        }
    } else {
        let (norm, pixel_type, rgba_flag) = if has_alpha {
            (
                image::DynamicImage::ImageRgba8(img.to_rgba8()),
                fir::PixelType::U8x4,
                true,
            )
        } else {
            (
                image::DynamicImage::ImageRgb8(img.to_rgb8()),
                fir::PixelType::U8x3,
                false,
            )
        };

        let mut resizer = fir::Resizer::new();
        let options =
            fir::ResizeOptions::new().resize_alg(fir::ResizeAlg::Convolution(fir::FilterType::Bilinear));
        let mut dst = fir::images::Image::new(target_w, target_h, pixel_type);
        resizer
            .resize(&norm, &mut dst, Some(&options))
            .map_err(|e| format!("Failed to resize thumbnail: {}", e))?;
        (target_w, target_h, dst.into_vec(), rgba_flag)
    };

    let encoded = if is_rgba {
        webp::Encoder::from_rgba(&raw, width, height).encode(75.0)
    } else {
        webp::Encoder::from_rgb(&raw, width, height).encode(75.0)
    };

    Ok(format!("data:image/webp;base64,{}", base64_encode(&encoded)))
}

fn normalize_for_compare(path: &Path) -> PathBuf {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    #[cfg(windows)]
    {
        PathBuf::from(resolved.to_string_lossy().to_lowercase())
    }
    #[cfg(not(windows))]
    {
        resolved
    }
}

fn entry_size_bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::metadata(path) else {
        return 0;
    };
    if meta.is_file() {
        return meta.len();
    }
    if meta.is_dir() {
        let mut total = 0_u64;
        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.filter_map(Result::ok) {
                total = total.saturating_add(entry_size_bytes(&entry.path()));
            }
        }
        return total;
    }
    0
}

pub(crate) fn trash_duplicate_paths_with<F>(
    paths: &[String],
    dry_run: bool,
    protected_root: Option<&Path>,
    mut trash_fn: F,
) -> Result<DuplicateTrashResult, String>
where
    F: FnMut(&Path) -> Result<(), String>,
{
    let protected_norm = protected_root.map(normalize_for_compare);
    let mut seen: HashSet<String> = HashSet::new();
    let mut unique_paths: Vec<PathBuf> = Vec::new();

    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        #[cfg(windows)]
        let key = trimmed.to_lowercase();
        #[cfg(not(windows))]
        let key = trimmed.to_string();

        if seen.insert(key) {
            unique_paths.push(PathBuf::from(trimmed));
        }
    }

    let requested = unique_paths.len();
    let mut trashed = 0usize;
    let mut skipped_protected = 0usize;
    let mut freed_bytes = 0_u64;
    let mut failures = Vec::new();

    for path in unique_paths {
        if let Some(ref prot) = protected_norm {
            let candidate_norm = normalize_for_compare(&path);
            if candidate_norm.starts_with(prot) {
                skipped_protected += 1;
                continue;
            }
        }

        if !path.exists() {
            failures.push(format!("File no longer exists: {}", path.display()));
            continue;
        }

        let size = entry_size_bytes(&path);
        if dry_run {
            freed_bytes = freed_bytes.saturating_add(size);
            continue;
        }

        match trash_fn(&path) {
            Ok(()) => {
                trashed += 1;
                freed_bytes = freed_bytes.saturating_add(size);
            }
            Err(err) => {
                failures.push(format!("{}: {}", folder_name(&path), err));
            }
        }
    }

    Ok(DuplicateTrashResult {
        dry_run,
        requested,
        trashed,
        skipped_protected,
        freed_bytes,
        failures,
    })
}

pub(crate) fn trash_duplicate_paths(
    paths: &[String],
    dry_run: bool,
    protected_root: Option<&Path>,
) -> Result<DuplicateTrashResult, String> {
    trash_duplicate_paths_with(paths, dry_run, protected_root, |path| {
        trash::delete(path).map_err(|e| e.to_string())
    })
}

#[allow(dead_code)]
fn _unused_page_check(path: &Path) -> bool {
    has_any_extension(path, &["png", "jpg"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_utils::fixture;
    use std::sync::Mutex;

    fn make_pattern_image(width: u32, height: u32, variant: u8) -> image::DynamicImage {
        let mut img = image::RgbImage::new(width, height);
        for y in 0..height {
            for x in 0..width {
                let fx = x as f64 / width.max(1) as f64;
                let fy = y as f64 / height.max(1) as f64;
                let px = match variant {
                    0 => {
                        let wave = ((fx * 6.0).sin() * 60.0 + (fy * 4.0).cos() * 60.0 + 128.0)
                            .clamp(0.0, 255.0) as u8;
                        let accent = if fx < 0.4 && fy < 0.4 { 40 } else { 0 };
                        let r = wave.saturating_add(accent);
                        let g = (wave / 2).saturating_add((fx * 100.0) as u8);
                        let b = 255_u8.saturating_sub(wave / 2);
                        [r, g, b]
                    }
                    _ => {
                        let checker = if ((x / 16) + (y / 16)) % 2 == 0 { 240 } else { 15 };
                        let dx = x as i32 - (width as i32 * 3 / 4);
                        let dy = y as i32 - (height as i32 * 3 / 4);
                        if dx * dx + dy * dy < 900 {
                            [250, 40, 40]
                        } else {
                            [checker, checker, checker]
                        }
                    }
                };
                img.put_pixel(x, y, image::Rgb(px));
            }
        }
        image::DynamicImage::ImageRgb8(img)
    }

    fn save_png(path: &Path, img: &image::DynamicImage) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        img.save_with_format(path, image::ImageFormat::Png).unwrap();
    }

    fn save_jpeg(path: &Path, img: &image::DynamicImage) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut out = fs::File::create(path).unwrap();
        img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
    }

    #[test]
    fn detects_identical_and_recompressed_resized_images_without_false_positives() {
        let dir = fixture("dup-perceptual");
        let new_dir = dir.join("new");
        let ref_dir = dir.join("ref");

        let img_a = make_pattern_image(240, 320, 0);
        let img_b = make_pattern_image(240, 320, 1);

        // Reference has img_a (PNG) and img_b (PNG)
        save_png(&ref_dir.join("ref_a.png"), &img_a);
        save_png(&ref_dir.join("ref_b.png"), &img_b);

        // New has exact copy of img_a, resized+JPEG recompressed img_a, and distinct img_b_diff
        save_png(&new_dir.join("exact_a.png"), &img_a);
        let resized_a = img_a.resize_exact(120, 160, image::imageops::FilterType::CatmullRom);
        save_jpeg(&new_dir.join("recompressed_a.jpg"), &resized_a);

        // Only ref_a in reference when testing distinct image
        let ref_only_a = dir.join("ref_only_a");
        let new_only_b = dir.join("new_only_b");
        save_png(&ref_only_a.join("a.png"), &img_a);
        save_png(&new_only_b.join("b.png"), &img_b);

        let cancel = AtomicBool::new(false);

        // 1. CompareFolders detects exact & recompressed/resized
        for algo in [HashAlgorithm::PHash, HashAlgorithm::DHash] {
            let req = DuplicateScanRequest {
                mode: DuplicateMode::CompareFolders,
                internal_scope: None,
                algorithm: algo,
                tolerance: 5,
                new_folder_path: Some(new_dir.to_string_lossy().to_string()),
                reference_folder_path: Some(ref_dir.to_string_lossy().to_string()),
                internal_folder_path: None,
            };
            let res = scan_duplicates_with_progress(&req, &cancel, |_, _, _| {}).unwrap();
            assert_eq!(res.pairs.len(), 2, "Expected 2 pairs for {:?}", algo);
            assert!(res.pairs.iter().all(|p| p.left.is_reference && !p.right.is_reference));
            let exact = res.pairs.iter().find(|p| p.exact_match).unwrap();
            assert_eq!(exact.distance, 0);
            assert_eq!(exact.similarity, 100.0);
        }

        // 2. Distinct images do not false-positive even at max tolerance 10
        let distinct_req = DuplicateScanRequest {
            mode: DuplicateMode::CompareFolders,
            internal_scope: None,
            algorithm: HashAlgorithm::PHash,
            tolerance: 10,
            new_folder_path: Some(new_only_b.to_string_lossy().to_string()),
            reference_folder_path: Some(ref_only_a.to_string_lossy().to_string()),
            internal_folder_path: None,
        };
        let distinct_res =
            scan_duplicates_with_progress(&distinct_req, &cancel, |_, _, _| {}).unwrap();
        assert!(distinct_res.pairs.is_empty());
    }

    #[test]
    fn internal_modes_respect_scopes_and_skip_series_covers_in_all_pages() {
        let dir = fixture("dup-internal");
        let img_a = make_pattern_image(180, 240, 0);
        let img_b = make_pattern_image(180, 240, 1);

        // Series 1 has cover.png (same as Ch1/01.png) and duplicate 01/02 in Ch1
        save_png(&dir.join("Series One/cover.png"), &img_a);
        save_png(&dir.join("Series One/Chapter 1/01.png"), &img_a);
        save_png(&dir.join("Series One/Chapter 1/02.png"), &img_a);
        save_png(&dir.join("Series One/Chapter 1/03.png"), &img_b);

        // Series 2 has same cover.png as Series One
        save_png(&dir.join("Series Two/cover.png"), &img_a);
        save_png(&dir.join("Series Two/Chapter 1/01.png"), &img_b);

        let cancel = AtomicBool::new(false);

        // ChapterPages: only 01.png vs 02.png inside Series One/Chapter 1
        let ch_req = DuplicateScanRequest {
            mode: DuplicateMode::Internal,
            internal_scope: Some(InternalScope::ChapterPages),
            algorithm: HashAlgorithm::PHash,
            tolerance: 5,
            new_folder_path: None,
            reference_folder_path: None,
            internal_folder_path: Some(dir.to_string_lossy().to_string()),
        };
        let ch_res = scan_duplicates_with_progress(&ch_req, &cancel, |_, _, _| {}).unwrap();
        assert_eq!(ch_res.pairs.len(), 1);

        // SeriesTitles: Series One vs Series Two
        let titles_req = DuplicateScanRequest {
            internal_scope: Some(InternalScope::SeriesTitles),
            ..ch_req.clone()
        };
        let titles_res =
            scan_duplicates_with_progress(&titles_req, &cancel, |_, _, _| {}).unwrap();
        assert_eq!(titles_res.pairs.len(), 1);
        assert!(titles_res.pairs[0].left.delete_path.ends_with("Series One"));
        assert!(titles_res.pairs[0].right.delete_path.ends_with("Series Two"));

        // AllPages: skips Series One/cover.png and Series Two/cover.png, finds:
        // (Series One/Ch1/01, 02) and (Series One/Ch1/03, Series Two/Ch1/01)
        let all_req = DuplicateScanRequest {
            internal_scope: Some(InternalScope::AllPages),
            ..ch_req
        };
        let all_res = scan_duplicates_with_progress(&all_req, &cancel, |_, _, _| {}).unwrap();
        assert_eq!(all_res.pairs.len(), 2);
    }

    #[test]
    fn trash_duplicate_paths_respects_dry_run_dedup_and_protected_root() {
        let dir = fixture("dup-trash");
        let ref_dir = dir.join("reference");
        let new_dir = dir.join("new");
        let ref_file = ref_dir.join("keep.png");
        let new_file = new_dir.join("dup.png");

        let img = make_pattern_image(64, 64, 0);
        save_png(&ref_file, &img);
        save_png(&new_file, &img);

        let paths = vec![
            ref_file.to_string_lossy().to_string(),
            new_file.to_string_lossy().to_string(),
            new_file.to_string_lossy().to_string(), // duplicate path
        ];

        // Dry-run does not invoke trash_fn and reports skipped_protected = 1
        let called_dry = Mutex::new(Vec::new());
        let dry_res = trash_duplicate_paths_with(&paths, true, Some(&ref_dir), |p| {
            called_dry.lock().unwrap().push(p.to_path_buf());
            Ok(())
        })
        .unwrap();
        assert!(dry_res.dry_run);
        assert_eq!(dry_res.requested, 2);
        assert_eq!(dry_res.trashed, 0);
        assert_eq!(dry_res.skipped_protected, 1);
        assert!(dry_res.freed_bytes > 0);
        assert!(called_dry.lock().unwrap().is_empty());

        // Real run trashes only new_file
        let called_real = Mutex::new(Vec::new());
        let real_res = trash_duplicate_paths_with(&paths, false, Some(&ref_dir), |p| {
            called_real.lock().unwrap().push(p.to_path_buf());
            Ok(())
        })
        .unwrap();
        assert!(!real_res.dry_run);
        assert_eq!(real_res.trashed, 1);
        assert_eq!(real_res.skipped_protected, 1);
        assert_eq!(called_real.lock().unwrap().len(), 1);
        assert_eq!(called_real.lock().unwrap()[0], new_file);
    }

    #[test]
    fn generates_valid_webp_thumbnail_data_url() {
        let dir = fixture("dup-thumb");
        let img_path = dir.join("sample.png");
        save_png(&img_path, &make_pattern_image(400, 600, 0));

        let url = generate_thumbnail_data_url(&img_path, 160).unwrap();
        assert!(url.starts_with("data:image/webp;base64,"));
        assert!(url.len() > 64);
    }
}
