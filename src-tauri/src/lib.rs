mod archive;
#[cfg(test)]
mod benchmarks;
mod commands;
mod duplicates;
mod exporter;
mod extractor;
mod fs_utils;
mod integrity;
mod logs;
mod optimizer;
mod organizer;
mod plugins;
mod policy;
mod scanner;
mod settings;
mod simulator;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_http::init())
        .manage(commands::OperationState::default())
        .invoke_handler(tauri::generate_handler![
            settings::get_settings,
            settings::save_settings,
            commands::scan_library,
            commands::scan_series,
            commands::read_comic_info,
            commands::write_comic_info,
            commands::write_series_metadata,
            commands::list_metadata_plugins,
            commands::fetch_plugin_metadata,
            commands::open_plugins_folder,
            commands::count_extractable_archives,
            commands::count_organizer_folders,
            commands::count_pending_optimizations,
            commands::run_extract,
            commands::preview_organize,
            commands::run_organize,
            commands::run_optimize,
            commands::cancel_optimize,
            commands::count_exportable_cbz,
            commands::run_export_cbz,
            commands::cancel_export_cbz,
            commands::check_jxl_available,
            commands::run_duplicate_scan,
            commands::cancel_audit,
            commands::get_image_thumbnail,
            commands::trash_duplicate_files,
            commands::run_integrity_check,
            commands::get_optimization_savings,
            commands::inspect_dropped_path,
            commands::run_savings_simulation,
            commands::cancel_simulation,
            commands::read_app_logs,
            commands::clear_app_logs,
            commands::open_logs_folder,
            commands::open_external_url,
        ])
        .setup(|app| {
            // The plugin is registered in release as well: the optimizer reports every
            // file it could not process only to the log, so the message shown at the
            // end of a run ("check the log for the details") has to lead somewhere.
            // The file lives in the app log directory (%LOCALAPPDATA%\com.luans.pagevault\
            // logs on Windows) and the 40 KiB default is small for a run over a whole
            // library, which can report hundreds of failures.
            app.handle().plugin(
                tauri_plugin_log::Builder::default()
                    .level(log::LevelFilter::Info)
                    .max_file_size(5 * 1024 * 1024)
                    .build(),
            )?;
            settings::ensure_default_folders(app.handle());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
