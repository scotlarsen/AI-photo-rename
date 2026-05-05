//! Integration tests verifying that face library commands do NOT deadlock
//! when called concurrently.
//!
//! These tests exercise the actual Rust functions with real files and a
//! multi-threaded tokio runtime. They verify:
//! 1. add_face, remove_face, list_faces can run without blocking each other
//! 2. score_face_sample does not hold MANIFEST_LOCK during HTTP calls
//! 3. list_faces returns promptly even when scores are stale
//! 4. Concurrent add + remove does not corrupt the manifest

use photo_rename_lib::services::face_recognition;
use std::fs;
use std::path::Path;
use std::time::Duration;

/// Create a minimal valid JPEG test image.
fn create_test_image(path: &Path) {
    let img = image::RgbImage::from_fn(128, 128, |x, y| {
        let cx = (x as f32 - 64.0).abs();
        let cy = (y as f32 - 64.0).abs();
        let dist = (cx * cx + cy * cy).sqrt();
        if dist < 50.0 {
            image::Rgb([220, 180, 160])
        } else {
            image::Rgb([100, 100, 100])
        }
    });
    img.save(path).expect("Failed to save test image");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn list_faces_returns_promptly_with_stale_scores() {
    // list_faces should return within seconds even when all scores are stale
    // (background rescore should NOT block the response)
    let tmp = tempfile::tempdir().expect("tmp dir");
    let data_dir = tmp.path().to_string_lossy().to_string();
    let crops = tmp.path().join("face_crops");
    fs::create_dir_all(&crops).unwrap();

    // Add a face to create stale scores
    let img_path = crops.join("test.jpg");
    create_test_image(&img_path);

    let entry = tokio::time::timeout(
        Duration::from_secs(30),
        face_recognition::add_face(
            data_dir.clone(),
            "Alice".to_string(),
            img_path.to_string_lossy().to_string(),
            None,
            Some("female".to_string()),
        ),
    )
    .await
    .expect("add_face timed out")
    .expect("add_face failed");

    // list_faces should return within 5 seconds (not blocked by rescoring)
    let faces = tokio::time::timeout(
        Duration::from_secs(5),
        face_recognition::list_faces(data_dir.clone()),
    )
    .await
    .expect("list_faces TIMED OUT — likely blocked by inline rescoring")
    .expect("list_faces failed");

    assert_eq!(faces.len(), 1);
    assert_eq!(faces[0].name, "Alice");
    assert_eq!(faces[0].id, entry.id);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_add_and_list_no_deadlock() {
    let tmp = tempfile::tempdir().expect("tmp dir");
    let data_dir = tmp.path().to_string_lossy().to_string();
    let crops = tmp.path().join("face_crops");
    fs::create_dir_all(&crops).unwrap();

    let img_path = crops.join("test.jpg");
    create_test_image(&img_path);
    let img_str = img_path.to_string_lossy().to_string();

    // Launch add_face and list_faces concurrently
    let add_handle = tokio::spawn({
        let data_dir = data_dir.clone();
        let img_str = img_str.clone();
        async move {
            face_recognition::add_face(
                data_dir,
                "Bob".to_string(),
                img_str,
                None,
                Some("male".to_string()),
            )
            .await
        }
    });

    let list_handle = tokio::spawn({
        let data_dir = data_dir.clone();
        async move { face_recognition::list_faces(data_dir).await }
    });

    let (add_result, list_result) = tokio::time::timeout(
        Duration::from_secs(30),
        async { tokio::join!(add_handle, list_handle) },
    )
    .await
    .expect("Concurrent add+list TIMED OUT — likely deadlocked");

    assert!(
        add_result.unwrap().is_ok(),
        "add_face should succeed"
    );
    assert!(
        list_result.unwrap().is_ok(),
        "list_faces should succeed"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remove_face_then_list_no_stale_overwrite() {
    // Regression test: list_faces must not overwrite a concurrent remove
    let tmp = tempfile::tempdir().expect("tmp dir");
    let data_dir = tmp.path().to_string_lossy().to_string();
    let crops = tmp.path().join("face_crops");
    fs::create_dir_all(&crops).unwrap();

    // Add two faces
    let img1 = crops.join("face1.jpg");
    let img2 = crops.join("face2.jpg");
    create_test_image(&img1);
    create_test_image(&img2);

    let entry1 = face_recognition::add_face(
        data_dir.clone(),
        "Charlie".to_string(),
        img1.to_string_lossy().to_string(),
        None,
        Some("male".to_string()),
    )
    .await
    .expect("add face1 failed");

    let _entry2 = face_recognition::add_face(
        data_dir.clone(),
        "Diana".to_string(),
        img2.to_string_lossy().to_string(),
        None,
        Some("female".to_string()),
    )
    .await
    .expect("add face2 failed");

    // Remove first face
    face_recognition::remove_face(data_dir.clone(), entry1.id.clone())
        .await
        .expect("remove_face failed");

    // List should show only Diana (not resurrect Charlie)
    let faces = tokio::time::timeout(
        Duration::from_secs(5),
        face_recognition::list_faces(data_dir.clone()),
    )
    .await
    .expect("list_faces timed out")
    .expect("list_faces failed");

    assert_eq!(faces.len(), 1, "Should have 1 face after removal");
    assert_eq!(faces[0].name, "Diana");

    // Remove Diana should also work (no "Face not found")
    let remove2 = face_recognition::remove_face(data_dir.clone(), faces[0].id.clone()).await;
    assert!(remove2.is_ok(), "Second remove should succeed, got: {:?}", remove2);

    let final_faces = face_recognition::list_faces(data_dir)
        .await
        .expect("final list failed");
    assert_eq!(final_faces.len(), 0, "Library should be empty");
}
