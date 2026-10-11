mod commands;
mod settings;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
  tauri::Builder::default()
    .plugin(tauri_plugin_dialog::init())
    .plugin(tauri_plugin_fs::init())
    .plugin(tauri_plugin_http::init())
    .invoke_handler(tauri::generate_handler![
      settings::get_settings,
      settings::save_settings,
      commands::count_organizer_folders,
      commands::run_organize,
      commands::run_optimize,
      commands::count_pending_optimizations,
    ])
    .setup(|app| {
      // The plugin is registered in release as well: the optimizer reports every
      // file it could not process only to the log, so the message shown at the
      // end of a run ("check the log for the details") has to lead somewhere.
      // The file lives in the app log directory (%LOCALAPPDATA%\com.luans.mihon-manager\
      // logs on Windows) and the 40 KiB default is small for a run over a whole
      // library, which can report hundreds of failures.
      app.handle().plugin(
        tauri_plugin_log::Builder::default()
          .level(log::LevelFilter::Info)
          .max_file_size(5 * 1024 * 1024)
          .build(),
      )?;
      Ok(())
    })
    .run(tauri::generate_context!())
    .expect("error while running tauri application");
}
