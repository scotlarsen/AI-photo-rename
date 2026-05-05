//! E2E integration test for the face save flow.
//!
//! This test exercises the ACTUAL `add_face` function with real files and a tokio
//! runtime, verifying it completes within a timeout. This would have caught the
//! deadlock where `add_face` blocked the async runtime by doing ONNX inference
//! + std::sync::Mutex locks without `spawn_blocking`.
//!
//! The test:
//! 1. Creates a temp directory with a test face image
//! 2. Calls `add_face` through the tokio runtime
//! 3. Asserts it completes within 30 seconds (deadlock = timeout)
//! 4. Verifies the face was saved to the library manifest
//! 5. Calls `list_faces` and verifies the face appears
//! 6. Calls `remove_face` and verifies cleanup

use photo_rename_lib::services::face_recognition;
use std::fs;
use std::path::Path;

/// Create a minimal valid JPEG image for testing (a small red square).
fn create_test_image(path: &Path) {
    let img = image::RgbImage::from_fn(128, 128, |x, y| {
        // Simple face-like gradient
        let cx = (x as f32 - 64.0).abs();
        let cy = (y as f32 - 64.0).abs();
        let dist = (cx * cx + cy * cy).sqrt();
        if dist < 50.0 {
            image::Rgb([220, 180, 160]) // skin-ish tone
        } else {
            image::Rgb([100, 100, 100]) // background
        }
    });
    img.save(path).expect("Failed to save test image");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn add_face_completes_without_deadlock() {
    // Setup: create temp dir with a test image
    let tmp_dir = tempfile::tempdir().expect("Failed to create temp dir");
    let data_dir = tmp_dir.path().to_string_lossy().to_string();
    let crops_dir = tmp_dir.path().join("face_crops");
    fs::create_dir_all(&crops_dir).expect("Failed to create crops dir");

    let test_image = crops_dir.join("test_face.jpg");
    create_test_image(&test_image);
    let image_path = test_image.to_string_lossy().to_string();

    // THE CRITICAL TEST: add_face must complete within 30s.
    // Before the spawn_blocking fix, this would deadlock and timeout.
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        face_recognition::add_face(
            data_dir.clone(),
            "TestPerson".to_string(),
            image_path.clone(),
            None,
            Some("male".to_string()),
        ),
    )
    .await;

    // Verify it didn't timeout (deadlock detection)
    assert!(
        result.is_ok(),
        "add_face TIMED OUT after 30s — likely deadlocked. \
         Ensure blocking work (ONNX/Mutex/image I/O) is wrapped in spawn_blocking."
    );

    // Verify the command succeeded
    let entry = result.unwrap().expect("add_face returned an error");

    assert_eq!(entry.name, "TestPerson");
    assert!(!entry.id.is_empty());
    assert!(
        !entry.data_url.is_empty(),
        "data_url should contain base64 image data"
    );
    assert!(
        entry.data_url.starts_with("data:image/"),
        "data_url should be a valid data URL"
    );

    // Verify the face image was saved to the library directory
    let saved_image = Path::new(&entry.image_path);
    assert!(
        saved_image.exists(),
        "Saved face image should exist at: {}",
        entry.image_path
    );

    // Verify the manifest was written
    let manifest_path = tmp_dir.path().join("face_library").join("manifest.json");
    assert!(manifest_path.exists(), "Face library manifest should exist");
    let manifest_content = fs::read_to_string(&manifest_path).unwrap();
    assert!(
        manifest_content.contains("TestPerson"),
        "Manifest should contain the saved face name"
    );

    // Verify list_faces returns our face
    let faces = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        face_recognition::list_faces(data_dir.clone()),
    )
    .await
    .expect("list_faces timed out")
    .expect("list_faces failed");

    assert_eq!(faces.len(), 1);
    assert_eq!(faces[0].name, "TestPerson");
    assert_eq!(faces[0].id, entry.id);

    // Verify remove_face works
    let remove_result = face_recognition::remove_face(data_dir.clone(), entry.id.clone()).await;
    assert!(remove_result.is_ok(), "remove_face should succeed");

    // Verify face is gone
    let faces_after = face_recognition::list_faces(data_dir.clone())
        .await
        .expect("list_faces failed after remove");
    assert_eq!(faces_after.len(), 0, "Face should be removed from library");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn add_face_rejects_invalid_image_path() {
    let tmp_dir = tempfile::tempdir().expect("Failed to create temp dir");
    let data_dir = tmp_dir.path().to_string_lossy().to_string();

    let result = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        face_recognition::add_face(
            data_dir,
            "Ghost".to_string(),
            "/nonexistent/path/face.jpg".to_string(),
            None,
            None,
        ),
    )
    .await;

    assert!(result.is_ok(), "Should not deadlock on invalid path");
    let inner = result.unwrap();
    assert!(
        inner.is_err(),
        "Should return an error for nonexistent image"
    );
    let err_msg = inner.unwrap_err();
    assert!(
        err_msg.contains("Failed to open face image"),
        "Error should mention failing to open the image, got: {}",
        err_msg
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn add_face_enforces_50_face_limit() {
    let tmp_dir = tempfile::tempdir().expect("Failed to create temp dir");
    let data_dir = tmp_dir.path().to_string_lossy().to_string();
    let crops_dir = tmp_dir.path().join("face_crops");
    fs::create_dir_all(&crops_dir).unwrap();

    let test_image = crops_dir.join("test_face.jpg");
    create_test_image(&test_image);
    let image_path = test_image.to_string_lossy().to_string();

    // Add 50 faces
    for i in 0..50 {
        let result = face_recognition::add_face(
            data_dir.clone(),
            format!("Person{}", i),
            image_path.clone(),
            None,
            Some("male".to_string()),
        )
        .await;
        assert!(result.is_ok(), "Face {} should save successfully", i);
    }

    // The 51st should fail
    let result = face_recognition::add_face(
        data_dir.clone(),
        "OneMore".to_string(),
        image_path,
        None,
        None,
    )
    .await;
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("Maximum 50 faces"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn add_face_stores_and_returns_category() {
    let tmp_dir = tempfile::tempdir().expect("Failed to create temp dir");
    let data_dir = tmp_dir.path().to_string_lossy().to_string();
    let crops_dir = tmp_dir.path().join("face_crops");
    fs::create_dir_all(&crops_dir).unwrap();

    let test_image = crops_dir.join("test_face.jpg");
    create_test_image(&test_image);
    let image_path = test_image.to_string_lossy().to_string();

    // Add a face with category "female"
    let entry = face_recognition::add_face(
        data_dir.clone(),
        "TestPerson".to_string(),
        image_path.clone(),
        None,
        Some("female".to_string()),
    )
    .await
    .expect("add_face should succeed");

    assert_eq!(entry.category.as_deref(), Some("female"));

    // Add a pet
    let pet_entry = face_recognition::add_face(
        data_dir.clone(),
        "Buddy".to_string(),
        image_path.clone(),
        None,
        Some("pet".to_string()),
    )
    .await
    .expect("add_face for pet should succeed");

    assert_eq!(pet_entry.category.as_deref(), Some("pet"));

    // Verify list_faces returns categories
    let faces = face_recognition::list_faces(data_dir.clone())
        .await
        .expect("list_faces should succeed");
    assert_eq!(faces.len(), 2);

    let female_face = faces.iter().find(|f| f.name == "TestPerson").unwrap();
    assert_eq!(female_face.category.as_deref(), Some("female"));

    let pet_face = faces.iter().find(|f| f.name == "Buddy").unwrap();
    assert_eq!(pet_face.category.as_deref(), Some("pet"));

    // Test update_face_category
    face_recognition::update_face_category(data_dir.clone(), entry.id.clone(), "male".to_string())
        .await
        .expect("update_face_category should succeed");

    let faces_after = face_recognition::list_faces(data_dir.clone())
        .await
        .expect("list_faces should succeed");
    let updated = faces_after.iter().find(|f| f.id == entry.id).unwrap();
    assert_eq!(updated.category.as_deref(), Some("male"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn add_face_without_category_is_uncategorized() {
    let tmp_dir = tempfile::tempdir().expect("Failed to create temp dir");
    let data_dir = tmp_dir.path().to_string_lossy().to_string();
    let crops_dir = tmp_dir.path().join("face_crops");
    fs::create_dir_all(&crops_dir).unwrap();

    let test_image = crops_dir.join("test_face.jpg");
    create_test_image(&test_image);
    let image_path = test_image.to_string_lossy().to_string();

    let entry = face_recognition::add_face(
        data_dir.clone(),
        "NoCat".to_string(),
        image_path,
        None,
        None,
    )
    .await
    .expect("add_face should succeed");

    assert!(
        entry.category.is_none(),
        "Category should be None when not provided"
    );
}
