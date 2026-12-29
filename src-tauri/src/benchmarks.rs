use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use fast_image_resize as fir;
use rayon::prelude::*;

use crate::fs_utils::{directory_entries, folder_name};
use crate::optimizer::test_helpers::{lowercase_extension, options, size_of};
use crate::optimizer::{
    build_encoder_context, clean_bw_chroma_noise, collect_tasks, decode_avif_bytes,
    decode_jxl_bytes, decode_webp_bytes, decode_webp_with_image_crate, encode_avif_with_context,
    encode_jxl_pixels, encode_webp, flatten, is_convertible, open_image, process_file, read_head,
    resize_page, resize_target, resolve_verified_avifenc_path, resolve_verified_cjxl_path,
    strip_opaque_alpha, webp_config, webp_destination, EncoderInput, ProcessingOutcome,
    CONVERTIBLE_EXTENSIONS, DOWNSCALE_FILTER,
};
use crate::policy::OptimizeOptions;
use crate::settings::{self, OutputFormat};

/// Root of the library this app uses on this machine, when it exists.
fn real_library() -> Option<PathBuf> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()?;
    let library = PathBuf::from(home)
        .join("Documents")
        .join("PageVault")
        .join("Library");

    library.is_dir().then_some(library)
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
/// `PAGEVAULT_MAX_WIDTH` asks for, so the very same library can be measured under two
/// caps. Without the variable this is exactly [`options`].
fn measurement_options() -> OptimizeOptions {
    let max_width =
        measurement_env("PAGEVAULT_MAX_WIDTH", settings::DEFAULT_MAX_WIDTH as usize) as u32;

    OptimizeOptions {
        max_width,
        ..options()
    }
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
        .join("pagevault-optimize")
        .join("library-sample");
    let _ = fs::remove_dir_all(&destination);

    let options = measurement_options();
    let encoder = build_encoder_context(None, &options).unwrap();
    let mut resizer = fir::Resizer::new();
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
            let outcome =
                process_file(file, target, &options, &encoder, &mut resizer, true).unwrap();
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
        .join("com.luans.pagevault")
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
    autofilter: bool,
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
/// legacy baseline, the quality steps around it, the fast method, libwebp's
/// own presets for line art, and the lossless encoder at the end.
///
/// The lossless rows stay at the end so index 0 is still the policy of the
/// pipeline: every share and ratio of the table is relative to it.
const ENCODER_CHOICES: [EncoderChoice; 10] = [
    EncoderChoice {
        label: "q75 m6 (current)",
        quality: 75.0,
        method: 6,
        sharp_yuv: true,
        autofilter: true,
        drawing: false,
        text: false,
        lossless: false,
    },
    EncoderChoice {
        label: "q75 m6 (legacy)",
        quality: 75.0,
        method: 6,
        sharp_yuv: false,
        autofilter: false,
        drawing: false,
        text: false,
        lossless: false,
    },
    EncoderChoice {
        label: "q70 m6",
        quality: 70.0,
        method: 6,
        sharp_yuv: true,
        autofilter: true,
        drawing: false,
        text: false,
        lossless: false,
    },
    EncoderChoice {
        label: "q80 m6",
        quality: 80.0,
        method: 6,
        sharp_yuv: true,
        autofilter: true,
        drawing: false,
        text: false,
        lossless: false,
    },
    EncoderChoice {
        label: "q75 m4 (fast)",
        quality: 75.0,
        method: 4,
        sharp_yuv: true,
        autofilter: true,
        drawing: false,
        text: false,
        lossless: false,
    },
    EncoderChoice {
        label: "q75 m6 sharp yuv",
        quality: 75.0,
        method: 6,
        sharp_yuv: true,
        autofilter: false,
        drawing: false,
        text: false,
        lossless: false,
    },
    EncoderChoice {
        label: "q75 m6 preset drawing",
        quality: 75.0,
        method: 6,
        sharp_yuv: false,
        autofilter: false,
        drawing: true,
        text: false,
        lossless: false,
    },
    EncoderChoice {
        label: "q75 m6 preset text",
        quality: 75.0,
        method: 6,
        sharp_yuv: false,
        autofilter: false,
        drawing: false,
        text: true,
        lossless: false,
    },
    EncoderChoice {
        label: "lossless m6",
        quality: 75.0,
        method: 6,
        sharp_yuv: false,
        autofilter: false,
        drawing: false,
        text: false,
        lossless: true,
    },
    EncoderChoice {
        label: "lossless m4 (fast)",
        quality: 75.0,
        method: 4,
        sharp_yuv: false,
        autofilter: false,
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

    config.use_sharp_yuv = i32::from(choice.sharp_yuv);
    config.autofilter = i32::from(choice.autofilter);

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

    let mut resizer = fir::Resizer::new();
    let started = Instant::now();
    let pixels = if image.width() > options.max_width {
        resize_page(&image, options.max_width, &mut resizer).unwrap()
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
            .as_chunks::<3>()
            .0
            .iter()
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

/// Widths the page is commonly drawn at: 1080px portrait and 2400px landscape/HiDPI.
/// The reader scales every page to the width of the screen (`SCALE_TYPE_FIT_WIDTH`),
/// which is what the width cap is tuned for.
const READER_WIDTHS: [u32; 2] = [1080, 2400];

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

/// Resizes an image to explicit dimensions with the same kernel the pipeline
/// uses. `resize_page` derives the height from a width, which cannot
/// put images of different heights on the same grid -- and comparing them pixel
/// by pixel is exactly what the measurement below needs.
fn resize_rgb_exact(image: &image::DynamicImage, width: u32, height: u32) -> Vec<u8> {
    let options = fir::ResizeOptions::new()
        .resize_alg(fir::ResizeAlg::Convolution(DOWNSCALE_FILTER));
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

    let mut resizer = fir::Resizer::new();
    for path in &pages {
        let Ok(bytes) = fs::read(path) else { continue };
        let Some(source) = decode_webp_bytes(&bytes) else {
            println!("{}: could not be decoded", folder_name(path));
            continue;
        };

        let (source_width, source_height) = (source.width(), source.height());
        // The pixels the encoder is fed: the reference of every distortion below.
        let resized = resize_page(&source, options.max_width, &mut resizer).unwrap();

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
         enlarging to 2400 exposes exactly the detail the cap threw away and the \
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

/// Compares WebP, AVIF and JPEG XL on the same real-library sample (bytes,
/// encode time, PSNR and SSIM).
///
/// ```text
/// cargo test measures_the_codec_comparison -- --ignored --nocapture
/// ```
#[test]
#[ignore = "reads the real library and takes a few minutes"]
fn measures_the_codec_comparison() {
    let Some(library) = measurement_library() else {
        println!("no library found: set MIHON_LIBRARY to measure one");
        return;
    };

    let opts = options();
    let pages = measurement_pages(&library, MEASURED_PAGES_PER_FORMAT);
    let avifenc = resolve_verified_avifenc_path(None).ok();
    let cjxl = resolve_verified_cjxl_path(None).ok();

    struct CodecSpec {
        label: &'static str,
        kind: OutputFormat,
        quality: f32,
        effort_or_speed: u8,
    }

    let specs = [
        CodecSpec { label: "WebP q75 m6", kind: OutputFormat::Webp, quality: 75.0, effort_or_speed: 6 },
        CodecSpec { label: "WebP q75 m4", kind: OutputFormat::Webp, quality: 75.0, effort_or_speed: 4 },
        CodecSpec { label: "AVIF q68 s1", kind: OutputFormat::Avif, quality: 68.0, effort_or_speed: 1 },
        CodecSpec { label: "AVIF q68 s4", kind: OutputFormat::Avif, quality: 68.0, effort_or_speed: 4 },
        CodecSpec { label: "AVIF q68 s6", kind: OutputFormat::Avif, quality: 68.0, effort_or_speed: 6 },
        CodecSpec { label: "JXL q78 e7", kind: OutputFormat::Jxl, quality: 78.0, effort_or_speed: 7 },
        CodecSpec { label: "JXL q78 e9", kind: OutputFormat::Jxl, quality: 78.0, effort_or_speed: 9 },
    ];

    let mut bytes = vec![0u64; specs.len()];
    let mut elapsed = vec![std::time::Duration::ZERO; specs.len()];
    let mut psnr_sum = vec![0.0f64; specs.len()];
    let mut ssim_sum = vec![0.0f64; specs.len()];
    let mut counts = vec![0usize; specs.len()];

    for path in &pages {
        let mut prepared = prepare_page(path, &opts);
        prepared.pixels = strip_opaque_alpha(prepared.pixels);
        clean_bw_chroma_noise(&mut prepared.pixels);
        if !prepared.pixels.alpha {
            prepared.reference = prepared.pixels.data.clone();
        }

        for (idx, spec) in specs.iter().enumerate() {
            let started = Instant::now();
            let encoded: Option<Vec<u8>> = match spec.kind {
                OutputFormat::Webp => {
                    let cfg = webp_config(&OptimizeOptions {
                        quality: spec.quality,
                        method: i32::from(spec.effort_or_speed),
                        ..opts
                    })
                    .unwrap();
                    match encode_webp(&prepared.pixels, &cfg) {
                        Ok(mem) => Some(mem.to_vec()),
                        Err(e) => {
                            eprintln!("{} failed on {}: {:?}", spec.label, path.display(), e);
                            None
                        }
                    }
                }
                OutputFormat::Avif => match encode_avif_with_context(
                    avifenc.as_deref(),
                    &prepared.pixels,
                    &OptimizeOptions {
                        output_format: OutputFormat::Avif,
                        avif_quality: spec.quality,
                        avif_speed: spec.effort_or_speed,
                        ..opts
                    },
                ) {
                    Ok(buf) => Some(buf),
                    Err(e) => {
                        eprintln!("{} failed on {}: {}", spec.label, path.display(), e);
                        None
                    }
                },
                OutputFormat::Jxl => cjxl.as_ref().and_then(|bin| {
                    match encode_jxl_pixels(bin, &prepared.pixels, spec.quality, spec.effort_or_speed) {
                        Ok(buf) => Some(buf),
                        Err(e) => {
                            eprintln!("{} failed on {}: {}", spec.label, path.display(), e);
                            None
                        }
                    }
                }),
            };
            let dt = started.elapsed();
            let Some(encoded) = encoded else { continue };

            let (psnr_v, ssim_v) = if prepared.pixels.alpha {
                (f64::NAN, f64::NAN)
            } else {
                let decoded = match spec.kind {
                    OutputFormat::Webp => decode_webp_bytes(&encoded),
                    OutputFormat::Avif => decode_avif_bytes(&encoded),
                    OutputFormat::Jxl => decode_jxl_bytes(&encoded),
                };
                match decoded {
                    Some(img) => {
                        let rgb = img.to_rgb8().into_raw();
                        (
                            psnr(&prepared.reference, &rgb),
                            luma_ssim(&prepared.reference, &rgb, prepared.pixels.width),
                        )
                    }
                    None => (f64::NAN, f64::NAN),
                }
            };

            bytes[idx] += encoded.len() as u64;
            elapsed[idx] += dt;
            if psnr_v.is_finite() && ssim_v.is_finite() {
                psnr_sum[idx] += psnr_v;
                ssim_sum[idx] += ssim_v;
            }
            counts[idx] += 1;
        }
    }

    println!("\n=== Multi-codec comparison ({} pages) ===", pages.len());
    println!("{:<14} {:>9} {:>9} {:>9} {:>8} {:>7}", "codec", "KiB", "time", "vs WebP", "PSNR", "SSIM");
    let base_bytes = bytes[0].max(1) as f64;
    for (idx, spec) in specs.iter().enumerate() {
        if counts[idx] == 0 {
            continue;
        }
        let n = counts[idx] as f64;
        println!(
            "{:<14} {:>9.1} {:>9.2?} {:>8.1}% {:>6.2} dB {:>7.4}",
            spec.label,
            bytes[idx] as f64 / n / 1024.0,
            elapsed[idx] / counts[idx] as u32,
            100.0 * bytes[idx] as f64 / base_bytes,
            psnr_sum[idx] / n,
            ssim_sum[idx] / n
        );
    }
}

/// Benchmarks WebP, AVIF and JPEG XL at maximum effort (prioritizing file size
/// reduction over encoding speed) using the real parallel `process_file`
/// pipeline on the series in `Library`.
///
/// Set `MIHON_SAMPLE_PAGES=0` to run across every convertible page in the
/// library (default: 18 stratified pages across all doujinshi folders).
///
/// ```text
/// cargo test measures_max_effort_codec_comparison -- --ignored --nocapture
/// ```
#[test]
#[ignore = "reads the real library and compares WebP, AVIF and JXL at max effort"]
fn measures_max_effort_codec_comparison() {
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let Some(library) = measurement_library() else {
        println!("no library found: set MIHON_LIBRARY to measure one");
        return;
    };

    let mut folders = directory_entries(&library).unwrap_or_default();
    folders.sort();
    if folders.is_empty() {
        println!("no doujinshi folders found in {}", library.display());
        return;
    }

    let mut all_pages: Vec<PathBuf> = Vec::new();
    let mut per_folder_pages: Vec<Vec<PathBuf>> = Vec::with_capacity(folders.len());
    for folder in &folders {
        let mut tasks = collect_tasks(folder, folder).unwrap_or_default();
        tasks.sort();
        let convertible: Vec<PathBuf> = tasks
            .into_iter()
            .map(|(file, _)| file)
            .filter(|file| is_convertible(file))
            .collect();
        all_pages.extend(convertible.iter().cloned());
        per_folder_pages.push(convertible);
    }

    let total_library_pages = all_pages.len();
    if total_library_pages == 0 {
        println!("no convertible pages found in {}", library.display());
        return;
    }

    let wanted = measurement_env("MIHON_SAMPLE_PAGES", 18);
    let sample: Vec<PathBuf> = if wanted == 0 || wanted >= total_library_pages {
        all_pages
    } else {
        let mut picked = Vec::with_capacity(wanted);
        let folder_count = per_folder_pages.len();
        let base_per_folder = (wanted / folder_count).max(1);
        let mut extra = wanted.saturating_sub(base_per_folder * folder_count);

        for pages in &per_folder_pages {
            if pages.is_empty() {
                continue;
            }
            let take_here = (base_per_folder + usize::from(extra > 0)).min(pages.len());
            extra = extra.saturating_sub(1);
            if take_here == 1 {
                picked.push(pages[0].clone());
            } else {
                let last = pages.len() - 1;
                for i in 0..take_here {
                    let idx = i * last / (take_here - 1);
                    picked.push(pages[idx].clone());
                }
            }
        }
        picked.truncate(wanted);
        picked
    };

    let base_opts = measurement_options();
    let source_total: u64 = sample.iter().map(|p| size_of(p)).sum();

    println!(
        "library: {} ({} doujinshi, {} convertible pages total)\n\
         sample: {} page(s) ({:.2} MiB), cap {} px, {} rayon thread(s)",
        library.display(),
        folders.len(),
        total_library_pages,
        sample.len(),
        source_total as f64 / (1024.0 * 1024.0),
        base_opts.max_width,
        rayon::current_num_threads()
    );

    // Precompute resized RGB reference pixels once per non-alpha page for PSNR/SSIM.
    let references: Vec<Option<(u32, Vec<u8>)>> = sample
        .par_iter()
        .map_init(fir::Resizer::new, |resizer, path| {
            let ext = lowercase_extension(path);
            let img = match ext.as_str() {
                "webp" => fs::read(path)
                    .ok()
                    .and_then(|b| decode_webp_bytes(&b))
                    .or_else(|| open_image(path).ok())?,
                "avif" => fs::read(path)
                    .ok()
                    .and_then(|b| decode_avif_bytes(&b))
                    .or_else(|| open_image(path).ok())?,
                "jxl" => fs::read(path)
                    .ok()
                    .and_then(|b| decode_jxl_bytes(&b))
                    .or_else(|| open_image(path).ok())?,
                _ => open_image(path).ok()?,
            };
            let mut prepared = if img.width() > base_opts.max_width {
                resize_page(&img, base_opts.max_width, resizer).ok()?
            } else {
                flatten(img)
            };
            prepared = strip_opaque_alpha(prepared);
            clean_bw_chroma_noise(&mut prepared);
            if prepared.alpha {
                None
            } else {
                Some((prepared.width, prepared.data))
            }
        })
        .collect();

    struct MaxEffortSpec {
        label: &'static str,
        slug: &'static str,
        options: OptimizeOptions,
    }

    let specs = [
        MaxEffortSpec {
            label: "WebP q75 m6 (max)",
            slug: "webp-q75-m6",
            options: OptimizeOptions {
                output_format: OutputFormat::Webp,
                quality: 75.0,
                method: 6,
                ..base_opts
            },
        },
        MaxEffortSpec {
            label: "AVIF q68 s1 (max)",
            slug: "avif-q68-s1",
            options: OptimizeOptions {
                output_format: OutputFormat::Avif,
                avif_quality: 68.0,
                avif_speed: 1,
                ..base_opts
            },
        },
        MaxEffortSpec {
            label: "AVIF q68 s2",
            slug: "avif-q68-s2",
            options: OptimizeOptions {
                output_format: OutputFormat::Avif,
                avif_quality: 68.0,
                avif_speed: 2,
                ..base_opts
            },
        },
        MaxEffortSpec {
            label: "AVIF q68 s4",
            slug: "avif-q68-s4",
            options: OptimizeOptions {
                output_format: OutputFormat::Avif,
                avif_quality: 68.0,
                avif_speed: 4,
                ..base_opts
            },
        },
        MaxEffortSpec {
            label: "JXL q78 e9 (lj=on)",
            slug: "jxl-q78-e9-lj1",
            options: OptimizeOptions {
                output_format: OutputFormat::Jxl,
                jxl_quality: 78.0,
                jxl_effort: 9,
                jxl_lossless_jpeg: true,
                ..base_opts
            },
        },
        MaxEffortSpec {
            label: "JXL q78 e9 (lossy)",
            slug: "jxl-q78-e9-lj0",
            options: OptimizeOptions {
                output_format: OutputFormat::Jxl,
                jxl_quality: 78.0,
                jxl_effort: 9,
                jxl_lossless_jpeg: false,
                ..base_opts
            },
        },
    ];

    let bench_root = std::env::temp_dir()
        .join("pagevault-optimize")
        .join("max-effort-bench");
    let _ = fs::remove_dir_all(&bench_root);

    #[derive(Default, Clone, Copy)]
    struct ExtStats {
        pages: usize,
        source_bytes: u64,
        output_bytes: u64,
    }

    struct RunResult {
        label: &'static str,
        output_bytes: u64,
        elapsed: std::time::Duration,
        converted: usize,
        kept: usize,
        failed: usize,
        avg_psnr: f64,
        avg_ssim: f64,
        by_ext: BTreeMap<String, ExtStats>,
    }

    let mut results = Vec::with_capacity(specs.len());

    for spec in &specs {
        let out_dir = bench_root.join(spec.slug);
        fs::create_dir_all(&out_dir).unwrap();
        let encoder = build_encoder_context(None, &spec.options).unwrap();

        let converted = AtomicUsize::new(0);
        let kept = AtomicUsize::new(0);
        let failed = AtomicUsize::new(0);

        let started = Instant::now();
        let per_page: Vec<(String, u64, u64, Option<PathBuf>)> = sample
            .par_iter()
            .enumerate()
            .map_init(fir::Resizer::new, |resizer, (idx, source)| {
                let page_dir = out_dir.join(format!("p{:04}", idx));
                let ext = lowercase_extension(source);
                let src_size = size_of(source);

                match process_file(source, &page_dir, &spec.options, &encoder, resizer, true) {
                    Ok(ProcessingOutcome::Converted) => {
                        converted.fetch_add(1, Ordering::Relaxed);
                        let stem = source.file_stem().unwrap_or_default().to_string_lossy();
                        let dst = page_dir.join(format!("{}.{}", stem, spec.options.output_format.extension()));
                        let out_size = size_of(&dst);
                        (ext, src_size, out_size, Some(dst))
                    }
                    Ok(ProcessingOutcome::Kept) => {
                        kept.fetch_add(1, Ordering::Relaxed);
                        let dst = page_dir.join(folder_name(source));
                        let out_size = size_of(&dst);
                        (ext, src_size, out_size, Some(dst))
                    }
                    Ok(ProcessingOutcome::Copied) | Ok(ProcessingOutcome::Skipped) => {
                        let dst = page_dir.join(folder_name(source));
                        let out_size = if dst.exists() { size_of(&dst) } else { src_size };
                        (ext, src_size, out_size, Some(dst))
                    }
                    Err(err) => {
                        failed.fetch_add(1, Ordering::Relaxed);
                        eprintln!("[{}] failed '{}': {}", spec.label, source.display(), err);
                        (ext, src_size, 0, None)
                    }
                }
            })
            .collect();
        let elapsed = started.elapsed();

        let failed_count = failed.load(Ordering::Relaxed);
        assert_eq!(
            failed_count, 0,
            "{} had {} failed page(s); see stderr above",
            spec.label, failed_count
        );

        let mut output_bytes = 0u64;
        let mut by_ext: BTreeMap<String, ExtStats> = BTreeMap::new();
        for (ext, src_size, out_size, _) in &per_page {
            output_bytes += *out_size;
            let entry = by_ext.entry(ext.clone()).or_default();
            entry.pages += 1;
            entry.source_bytes += *src_size;
            entry.output_bytes += *out_size;
        }

        // Decode actual outputs in parallel to compute PSNR & SSIM.
        let quality_scores: Vec<(f64, f64)> = per_page
            .par_iter()
            .enumerate()
            .filter_map(|(idx, (_, _, _, dst_opt))| {
                let (width, ref_rgb) = references[idx].as_ref()?;
                let dst = dst_opt.as_ref()?;
                let dst_ext = lowercase_extension(dst);
                let img = match dst_ext.as_str() {
                    "webp" => decode_webp_bytes(&fs::read(dst).ok()?),
                    "avif" => decode_avif_bytes(&fs::read(dst).ok()?),
                    "jxl" => decode_jxl_bytes(&fs::read(dst).ok()?),
                    _ => open_image(dst).ok(),
                }?;
                let rgb = img.to_rgb8().into_raw();
                if rgb.len() != ref_rgb.len() {
                    return None;
                }
                let p = psnr(ref_rgb, &rgb);
                let s = luma_ssim(ref_rgb, &rgb, *width);
                if p.is_finite() && s.is_finite() {
                    Some((p, s))
                } else {
                    None
                }
            })
            .collect();

        let (avg_psnr, avg_ssim) = if quality_scores.is_empty() {
            (f64::NAN, f64::NAN)
        } else {
            let n = quality_scores.len() as f64;
            let p_sum: f64 = quality_scores.iter().map(|(p, _)| *p).sum();
            let s_sum: f64 = quality_scores.iter().map(|(_, s)| *s).sum();
            (p_sum / n, s_sum / n)
        };

        results.push(RunResult {
            label: spec.label,
            output_bytes,
            elapsed,
            converted: converted.load(Ordering::Relaxed),
            kept: kept.load(Ordering::Relaxed),
            failed: failed_count,
            avg_psnr,
            avg_ssim,
            by_ext,
        });
    }

    let _ = fs::remove_dir_all(&bench_root);

    println!("\n=== Table 1: File Size Reduction & Parallel Execution Speed ===");
    println!(
        "{:<22} {:>10} {:>10} {:>9} {:>8} {:>10} {:>8} {:>12} {:>12}",
        "codec", "src KiB", "out KiB", "reduced", "share", "time", "pages/s", "est. full", "conv/kept/fail"
    );
    for r in &results {
        let share = 100.0 * r.output_bytes as f64 / source_total as f64;
        let reduced = 100.0 - share;
        let secs = r.elapsed.as_secs_f64().max(1e-6);
        let pages_per_sec = sample.len() as f64 / secs;
        let est_full_secs = total_library_pages as f64 / pages_per_sec;
        let est_full = crate::fs_utils::format_duration(std::time::Duration::from_secs_f64(est_full_secs));
        let counts = format!("{}/{}/{}", r.converted, r.kept, r.failed);
        println!(
            "{:<22} {:>10} {:>10} {:>8.1}% {:>7.1}% {:>10.2?} {:>8.2} {:>12} {:>12}",
            r.label,
            source_total / 1024,
            r.output_bytes / 1024,
            reduced,
            share,
            r.elapsed,
            pages_per_sec,
            est_full,
            counts
        );
    }

    println!("\n=== Table 2: Visual Quality (against resized RGB reference) ===");
    println!("{:<22} {:>10} {:>10}", "codec", "PSNR (dB)", "SSIM");
    for r in &results {
        println!("{:<22} {:>10.2} {:>10.4}", r.label, r.avg_psnr, r.avg_ssim);
    }

    println!("\n=== Table 3: Breakdown by Source Extension ===");
    println!(
        "{:<22} {:<6} {:>6} {:>10} {:>10} {:>9}",
        "codec", "ext", "pages", "src KiB", "out KiB", "reduced"
    );
    for r in &results {
        for (ext, st) in &r.by_ext {
            let reduced = 100.0 * (1.0 - st.output_bytes as f64 / st.source_bytes.max(1) as f64);
            println!(
                "{:<22} {:<6} {:>6} {:>10} {:>10} {:>8.1}%",
                r.label,
                ext,
                st.pages,
                st.source_bytes / 1024,
                st.output_bytes / 1024,
                reduced
            );
        }
    }
}
