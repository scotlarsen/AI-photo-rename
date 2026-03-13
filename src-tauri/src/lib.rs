mod commands;
mod db;
mod models;
mod services;

use commands::{exif, filesystem, geocode, rename, thumbnail};
use services::ai_caption;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .invoke_handler(tauri::generate_handler![
            // Filesystem
            filesystem::scan_folder,
            filesystem::get_supported_extensions,
            // EXIF
            exif::extract_metadata,
            exif::extract_metadata_batch,
            // Thumbnails
            thumbnail::generate_thumbnail,
            thumbnail::generate_thumbnails_batch,
            // Geocoding
            geocode::reverse_geocode,
            // Rename
            rename::generate_rename_plan,
            rename::execute_rename_plan,
            rename::undo_last_rename,
            rename::can_undo,
            // AI Caption
            ai_caption::generate_caption,
            ai_caption::generate_captions_batch,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
