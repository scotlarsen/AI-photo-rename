//! Integration test for list_subdirectories command.
//!
//! Tests the actual Rust function with real temp directories
//! and a tokio runtime with timeout to catch deadlocks.

use photo_rename_lib::commands::filesystem;
use std::fs;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_subdirectories_returns_child_dirs() {
    let tmp = tempfile::tempdir().expect("Failed to create temp dir");
    let root = tmp.path();

    // Create subdirectories
    fs::create_dir_all(root.join("AlbumA")).unwrap();
    fs::create_dir_all(root.join("AlbumB")).unwrap();
    fs::create_dir_all(root.join("AlbumB").join("SubAlbum")).unwrap();
    fs::create_dir_all(root.join(".hidden")).unwrap(); // should be skipped

    // Create some photo files
    let img = image::RgbImage::from_fn(8, 8, |_, _| image::Rgb([100, 100, 100]));
    img.save(root.join("AlbumA").join("photo1.jpg")).unwrap();
    img.save(root.join("AlbumA").join("photo2.jpg")).unwrap();
    fs::write(root.join("AlbumA").join("notes.txt"), b"not a photo").unwrap();
    img.save(root.join("AlbumB").join("pic.png")).unwrap();

    let result = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        filesystem::list_subdirectories(root.to_string_lossy().to_string()),
    )
    .await
    .expect("list_subdirectories timed out");

    let dirs = result.expect("list_subdirectories failed");

    assert_eq!(dirs.len(), 2, "Should list 2 dirs (hidden excluded)");

    let album_a = dirs.iter().find(|d| d.name == "AlbumA").expect("AlbumA missing");
    assert_eq!(album_a.photo_count, 2, "AlbumA should have 2 photos");
    assert!(!album_a.has_children, "AlbumA has no subdirs");

    let album_b = dirs.iter().find(|d| d.name == "AlbumB").expect("AlbumB missing");
    assert_eq!(album_b.photo_count, 1, "AlbumB should have 1 photo");
    assert!(album_b.has_children, "AlbumB has SubAlbum subdir");

    // Hidden dir should not appear
    assert!(
        dirs.iter().all(|d| d.name != ".hidden"),
        "Hidden directories should be excluded"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_subdirectories_empty_folder() {
    let tmp = tempfile::tempdir().expect("Failed to create temp dir");

    let result = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        filesystem::list_subdirectories(tmp.path().to_string_lossy().to_string()),
    )
    .await
    .expect("timed out");

    let dirs = result.expect("should succeed on empty dir");
    assert_eq!(dirs.len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_subdirectories_invalid_path() {
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        filesystem::list_subdirectories("/nonexistent/path/xyz".to_string()),
    )
    .await
    .expect("timed out");

    assert!(result.is_err(), "Should error on nonexistent path");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_subdirectories_sorted_alphabetically() {
    let tmp = tempfile::tempdir().expect("Failed to create temp dir");
    let root = tmp.path();

    fs::create_dir_all(root.join("Zebra")).unwrap();
    fs::create_dir_all(root.join("alpha")).unwrap();
    fs::create_dir_all(root.join("Beta")).unwrap();

    let result = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        filesystem::list_subdirectories(root.to_string_lossy().to_string()),
    )
    .await
    .expect("timed out");

    let dirs = result.expect("should succeed");
    let names: Vec<&str> = dirs.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, vec!["alpha", "Beta", "Zebra"], "Should be sorted case-insensitively");
}
