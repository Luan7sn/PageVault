use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use rayon::prelude::*;

use crate::fs_utils::{
    create_folder, directory_entries, existing_folder_names, folder_name, recursive_dir_size,
};
use crate::settings::{self, OutputFormat};

/// Version of the optimizer policy pipeline; bumped when encoder defaults or
/// signature format change so existing `.optimize-policy` folders are rebuilt.
pub(crate) const POLICY_VERSION: u32 = 3;

/// Name of the file written inside the optimized folder with the signature of the
/// policy that produced its contents. A run with different settings (or an older
/// build) sees the mismatch and redoes the folders instead of skipping them.
pub(crate) const POLICY_FILE: &str = ".optimize-policy";

/// Name of the file that records which series a run has already finished, so a
/// run interrupted halfway can be resumed instead of starting over. Its first line
/// is the policy signature, and the folders of another policy are dropped.
pub(crate) const DONE_FILE: &str = ".optimize-done";

/// Resize and encoder policy of a run, read from the stored settings so the user
/// can retune it without rebuilding the app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OptimizeOptions {
    pub(crate) output_format: OutputFormat,
    pub(crate) max_width: u32,
    pub(crate) quality: f32,
    /// Effort of the lossy WebP encoder, 0 (fastest) to 6 (slowest and smallest).
    pub(crate) method: i32,
    pub(crate) avif_quality: f32,
    pub(crate) avif_speed: u8,
    pub(crate) jxl_quality: f32,
    pub(crate) jxl_effort: u8,
    pub(crate) jxl_lossless_jpeg: bool,
    pub(crate) grayscale: bool,
    /// Packs the chapter folders of the optimized library into `.cbz` archives
    /// after the conversion, which is what the script did unconditionally.
    ///
    /// It is deliberately left out of `signature`: packing only rearranges files
    /// a run already produced, so turning it on or off must not force the pages
    /// to be encoded again.
    pub(crate) compact_cbz: bool,
}

impl OptimizeOptions {
    pub(crate) fn from_settings(settings: &settings::Settings) -> Self {
        Self {
            output_format: settings.output_format,
            max_width: settings.max_width,
            quality: settings.webp_quality,
            method: settings.webp_method,
            avif_quality: settings.avif_quality,
            avif_speed: settings.avif_speed,
            jxl_quality: settings.jxl_quality,
            jxl_effort: settings.jxl_effort,
            jxl_lossless_jpeg: settings.jxl_lossless_jpeg,
            grayscale: settings.grayscale,
            compact_cbz: settings.compact_cbz,
        }
    }

    /// Identifies the encoder policy in a readable way. Only the active codec
    /// and its parameters are included so changing an inactive codec's settings
    /// does not invalidate the current optimized folder.
    pub(crate) fn signature(&self) -> String {
        let mut base = match self.output_format {
            OutputFormat::Webp => format!(
                "v{}-{}-w{}-q{}-m{}",
                POLICY_VERSION,
                self.output_format.signature_tag(),
                self.max_width,
                self.quality,
                self.method
            ),
            OutputFormat::Avif => format!(
                "v{}-{}-w{}-q{}-s{}",
                POLICY_VERSION,
                self.output_format.signature_tag(),
                self.max_width,
                self.avif_quality,
                self.avif_speed
            ),
            OutputFormat::Jxl => format!(
                "v{}-{}-w{}-q{}-e{}-lj{}",
                POLICY_VERSION,
                self.output_format.signature_tag(),
                self.max_width,
                self.jxl_quality,
                self.jxl_effort,
                u8::from(self.jxl_lossless_jpeg)
            ),
        };
        if self.grayscale {
            base.push_str("-g1");
        }
        base
    }
}

/// True when the optimized folder holds the output of `options`.
pub(crate) fn policy_is_current(optimized_path: &Path, options: &OptimizeOptions) -> bool {
    fs::read_to_string(optimized_path.join(POLICY_FILE))
        .map(|content| content.trim() == options.signature())
        .unwrap_or(false)
}

/// Records the policy that produced the contents of the optimized folder, so a
/// later run with other settings knows that the folders have to be rebuilt.
pub(crate) fn write_policy(optimized_path: &Path, options: &OptimizeOptions) {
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
pub(crate) fn discard_done_log(optimized_path: &Path) {
    let _ = fs::remove_file(optimized_path.join(DONE_FILE));
}

/// Reads the folders listed in [`DONE_FILE`] for `options`, without modifying
/// the file on disk (used by read-only counters such as [`pending_folders`]).
pub(crate) fn read_done_folders_readonly(
    optimized_path: &Path,
    options: &OptimizeOptions,
) -> HashSet<String> {
    let path = optimized_path.join(DONE_FILE);

    let Ok(content) = fs::read_to_string(&path) else {
        return HashSet::new();
    };

    let mut lines = content.lines();
    let signature = lines.next().unwrap_or_default().trim();

    if signature != options.signature() {
        return HashSet::new();
    }

    lines
        .map(|line| line.trim().to_lowercase())
        .filter(|line| !line.is_empty())
        .collect()
}

/// Folders a run that was interrupted already finished, when the list belongs to
/// the policy in use now. A list from another policy is dropped on the spot: those
/// folders have to be rebuilt from the library.
pub(crate) fn read_done_folders(
    optimized_path: &Path,
    options: &OptimizeOptions,
) -> HashSet<String> {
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
pub(crate) struct DoneLog {
    file: std::sync::Mutex<fs::File>,
    path: PathBuf,
}

impl DoneLog {
    pub(crate) fn record(&self, folder: &str) {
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

    pub(crate) fn discard(&self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Opens the [`DONE_FILE`] of a run, keeping the folders an earlier (interrupted)
/// run had already finished and writing the signature when the list is new.
pub(crate) fn open_done_log(
    optimized_path: &Path,
    options: &OptimizeOptions,
) -> Result<DoneLog, String> {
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

/// Sub folders of `optimized_path` that already hold the output of the current
/// policy. A stale (or missing) policy marker makes the whole folder pending
/// again, so the counter and the next run agree.
pub(crate) fn current_optimized_folders(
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

/// Library folders that still have to be processed, excluding folders already
/// present under the current policy and folders recorded in `.optimize-done`.
pub(crate) fn pending_folders(
    settings: &settings::Settings,
    library_entries: &[PathBuf],
) -> Vec<PathBuf> {
    let options = OptimizeOptions::from_settings(settings);
    let already_optimized = current_optimized_folders(settings, &options).unwrap_or_default();
    let finished = read_done_folders_readonly(Path::new(&settings.optimized_path), &options);

    library_entries
        .iter()
        .filter(|entry| {
            let key = folder_name(entry).to_lowercase();
            !already_optimized.contains(&key) && !finished.contains(&key)
        })
        .cloned()
        .collect()
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizationSavingsSummary {
    pub original_bytes: u64,
    pub optimized_bytes: u64,
    pub saved_bytes: i64,
    pub saved_percent: f64,
    pub optimized_series_count: usize,
    pub total_series_count: usize,
    pub output_format: OutputFormat,
}

/// Computes total disk usage before/after optimization for series currently
/// optimized under the active policy (or recorded in `.optimize-done`).
pub(crate) fn compute_optimization_savings(
    settings: &settings::Settings,
) -> OptimizationSavingsSummary {
    let options = OptimizeOptions::from_settings(settings);
    let library_entries =
        directory_entries(Path::new(&settings.library_path)).unwrap_or_default();
    let total_series_count = library_entries.len();

    if total_series_count == 0 {
        return OptimizationSavingsSummary {
            original_bytes: 0,
            optimized_bytes: 0,
            saved_bytes: 0,
            saved_percent: 0.0,
            optimized_series_count: 0,
            total_series_count: 0,
            output_format: options.output_format,
        };
    }

    let optimized_root = Path::new(&settings.optimized_path);
    let mut active_optimized = current_optimized_folders(settings, &options).unwrap_or_default();
    let done_folders = read_done_folders_readonly(optimized_root, &options);
    active_optimized.extend(done_folders);

    let matched_pairs: Vec<(PathBuf, PathBuf)> = library_entries
        .into_iter()
        .filter_map(|lib_dir| {
            let name = folder_name(&lib_dir);
            let key = name.to_lowercase();
            if !active_optimized.contains(&key) {
                return None;
            }
            let opt_dir = optimized_root.join(&name);
            if opt_dir.is_dir() {
                Some((lib_dir, opt_dir))
            } else {
                None
            }
        })
        .collect();

    let optimized_series_count = matched_pairs.len();
    let (original_bytes, optimized_bytes) = matched_pairs
        .par_iter()
        .map(|(lib_dir, opt_dir)| (recursive_dir_size(lib_dir), recursive_dir_size(opt_dir)))
        .reduce(|| (0, 0), |(a1, b1), (a2, b2)| (a1 + a2, b1 + b2));

    let saved_bytes = original_bytes as i64 - optimized_bytes as i64;
    let saved_percent = if original_bytes > 0 {
        (saved_bytes as f64 / original_bytes as f64) * 100.0
    } else {
        0.0
    };

    OptimizationSavingsSummary {
        original_bytes,
        optimized_bytes,
        saved_bytes,
        saved_percent,
        optimized_series_count,
        total_series_count,
        output_format: options.output_format,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_utils::{directory_entries, fixture};
    use crate::optimizer::test_helpers::options;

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
            output_format: settings::DEFAULT_OUTPUT_FORMAT,
            max_width: settings::DEFAULT_MAX_WIDTH,
            webp_quality: settings::DEFAULT_WEBP_QUALITY,
            webp_method: settings::DEFAULT_WEBP_METHOD,
            avif_quality: settings::DEFAULT_AVIF_QUALITY,
            avif_speed: settings::DEFAULT_AVIF_SPEED,
            jxl_quality: settings::DEFAULT_JXL_QUALITY,
            jxl_effort: settings::DEFAULT_JXL_EFFORT,
            jxl_lossless_jpeg: settings::DEFAULT_JXL_LOSSLESS_JPEG,
            grayscale: settings::DEFAULT_GRAYSCALE,
            compact_cbz: settings::DEFAULT_COMPACT_CBZ,
            custom_presets: Vec::new(),
            language: settings::DEFAULT_LANGUAGE.to_string(),
            ..settings::Settings::default()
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
                "v{}-webp-w{}-q{}-m{}",
                POLICY_VERSION,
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
            ..options()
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
    fn pending_folders_respects_done_log_without_removing_stale_log() {
        let source = fixture("pending-done-log");
        let root = source.parent().unwrap();
        let destination = root.join("optimized");

        fs::create_dir_all(source.join("First")).unwrap();
        fs::create_dir_all(source.join("Second")).unwrap();

        let settings = settings::Settings {
            organizer_path: String::new(),
            library_path: source.to_string_lossy().to_string(),
            optimized_path: destination.to_string_lossy().to_string(),
            output_format: settings::DEFAULT_OUTPUT_FORMAT,
            max_width: settings::DEFAULT_MAX_WIDTH,
            webp_quality: settings::DEFAULT_WEBP_QUALITY,
            webp_method: settings::DEFAULT_WEBP_METHOD,
            avif_quality: settings::DEFAULT_AVIF_QUALITY,
            avif_speed: settings::DEFAULT_AVIF_SPEED,
            jxl_quality: settings::DEFAULT_JXL_QUALITY,
            jxl_effort: settings::DEFAULT_JXL_EFFORT,
            jxl_lossless_jpeg: settings::DEFAULT_JXL_LOSSLESS_JPEG,
            grayscale: settings::DEFAULT_GRAYSCALE,
            compact_cbz: settings::DEFAULT_COMPACT_CBZ,
            custom_presets: Vec::new(),
            language: settings::DEFAULT_LANGUAGE.to_string(),
            ..settings::Settings::default()
        };
        let options = OptimizeOptions::from_settings(&settings);
        let log = open_done_log(&destination, &options).unwrap();
        log.record("First");
        drop(log);

        let entries = directory_entries(&source).unwrap();
        let pending = pending_folders(&settings, &entries);
        assert_eq!(pending.len(), 1);
        assert_eq!(folder_name(&pending[0]), "Second");

        // A stale done log for another policy is ignored without deleting it.
        let other = settings::Settings {
            max_width: 1200,
            ..settings
        };
        assert_eq!(pending_folders(&other, &entries).len(), 2);
        assert!(destination.join(DONE_FILE).exists());
    }

    #[test]
    fn signature_tracks_output_format_and_active_codec_params_only() {
        let webp_opts = options();
        let webp_other_avif = OptimizeOptions {
            avif_quality: 50.0,
            jxl_effort: 9,
            ..webp_opts
        };
        assert_eq!(webp_opts.signature(), webp_other_avif.signature());

        let avif_opts = OptimizeOptions {
            output_format: OutputFormat::Avif,
            ..webp_opts
        };
        let jxl_opts = OptimizeOptions {
            output_format: OutputFormat::Jxl,
            ..webp_opts
        };
        assert_ne!(webp_opts.signature(), avif_opts.signature());
        assert_ne!(avif_opts.signature(), jxl_opts.signature());

        let unpacked = OptimizeOptions {
            compact_cbz: false,
            ..avif_opts
        };
        assert_eq!(avif_opts.signature(), unpacked.signature());

        let gray_opts = OptimizeOptions {
            grayscale: true,
            ..webp_opts
        };
        assert_ne!(webp_opts.signature(), gray_opts.signature());
        assert!(gray_opts.signature().ends_with("-g1"));

        let original_opts = OptimizeOptions {
            max_width: settings::ORIGINAL_MAX_WIDTH,
            ..webp_opts
        };
        assert_ne!(webp_opts.signature(), original_opts.signature());
        assert!(original_opts.signature().contains("-w0-"));
    }

    #[test]
    fn compute_optimization_savings_tracks_active_policy_and_resets_when_stale() {
        let source = fixture("savings-summary");
        let root = source.parent().unwrap();
        let destination = root.join("optimized");

        fs::create_dir_all(source.join("Series A")).unwrap();
        fs::write(source.join("Series A").join("01.png"), vec![1u8; 1000]).unwrap();
        fs::create_dir_all(source.join("Series B")).unwrap();
        fs::write(source.join("Series B").join("01.png"), vec![2u8; 500]).unwrap();

        fs::create_dir_all(destination.join("Series A")).unwrap();
        fs::write(destination.join("Series A").join("01.webp"), vec![3u8; 400]).unwrap();

        let settings = settings::Settings {
            library_path: source.to_string_lossy().to_string(),
            optimized_path: destination.to_string_lossy().to_string(),
            ..settings::Settings::default()
        };

        // Without policy marker, no series are counted as optimized under current policy.
        let before_policy = compute_optimization_savings(&settings);
        assert_eq!(before_policy.total_series_count, 2);
        assert_eq!(before_policy.optimized_series_count, 0);
        assert_eq!(before_policy.saved_bytes, 0);

        write_policy(&destination, &OptimizeOptions::from_settings(&settings));
        let summary = compute_optimization_savings(&settings);
        assert_eq!(summary.total_series_count, 2);
        assert_eq!(summary.optimized_series_count, 1);
        assert_eq!(summary.original_bytes, 1000);
        assert_eq!(summary.optimized_bytes, 400);
        assert_eq!(summary.saved_bytes, 600);
        assert!((summary.saved_percent - 60.0).abs() < 0.01);

        // Changing quality invalidates the policy marker, resetting savings to 0.
        let stale_settings = settings::Settings {
            webp_quality: 90.0,
            ..settings
        };
        let stale_summary = compute_optimization_savings(&stale_settings);
        assert_eq!(stale_summary.optimized_series_count, 0);
    }
}
