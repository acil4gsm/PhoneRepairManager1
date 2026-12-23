mod app_error;
mod commands;
mod database;
mod key_manager;
mod lifecycle;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![commands::get_database_health])
        .setup(|app| {
            // Get the application data directory.
            let app_data_dir = app.path().app_data_dir()?;

            // Create the directory if it does not exist.
            std::fs::create_dir_all(&app_data_dir)?;

            // Define the database file path.
            let database_path = app_data_dir.join("phone_repair_manager.db");

            // Initialize the encrypted database.
            let database = tauri::async_runtime::block_on(database::DatabaseState::initialize(
                &database_path,
            ))?;

            // Expose only the guarded database state, never the raw pool.
            app.manage(database);

            // Enable application logging in debug builds.
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                let database = app_handle.state::<database::DatabaseState>();
                if let Err(error) =
                    tauri::async_runtime::block_on(database.shutdown())
                {
                    log::error!("database shutdown did not complete cleanly: {error:?}");
                }
            }
        });
}
