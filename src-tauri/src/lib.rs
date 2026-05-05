/// Public for integration tests
pub mod commands;
mod db;
mod models;
/// Public for integration tests — face_recognition::add_face etc.
pub mod services;

use commands::{exif, filesystem, geocode, rename, thumbnail};
use services::{ai_caption, face_clustering, face_recognition};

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
            filesystem::pick_folder,
            filesystem::list_subdirectories,
            filesystem::list_quick_locations,
            // EXIF
            exif::extract_metadata,
            exif::extract_metadata_batch,
            exif::fix_orientation,
            exif::rotate_image,
            exif::rotate_images_batch,
            // Thumbnails
            thumbnail::generate_thumbnail,
            thumbnail::generate_thumbnails_batch,
            // Geocoding
            geocode::reverse_geocode,
            // Rename
            rename::generate_rename_plan,
            rename::generate_copy_plan,
            rename::execute_rename_plan,
            rename::undo_last_rename,
            rename::can_undo,
            // AI Caption
            ai_caption::generate_caption,
            ai_caption::generate_caption_with_rotation,
            ai_caption::generate_captions_batch,
            // Face Recognition
            face_recognition::list_faces,
            face_recognition::add_face,
            face_recognition::remove_face,
            face_recognition::rename_face,
            face_recognition::update_face_category,
            face_recognition::backfill_embeddings,
            face_recognition::analyze_face_library_quality,
            face_recognition::score_face_sample,
            face_recognition::detect_faces,
            face_recognition::detect_faces_batch,
            face_recognition::recognize_faces,
            face_recognition::recognize_faces_batch,
            // Face Clustering (cluster-first workflow — see docs/facial_recognition.md)
            face_clustering::compute_photo_hash,
            face_clustering::scan_photo_for_faces,
            face_clustering::scan_photos_for_faces_batch,
            face_clustering::cluster_detections,
            face_clustering::label_cluster,
            face_clustering::update_cluster_category,
            face_clustering::move_face_to_cluster,
            face_clustering::split_cluster,
            face_clustering::merge_clusters,
            face_clustering::remove_cluster,
            face_clustering::remove_detection,
            face_clustering::get_people_for_photo,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
