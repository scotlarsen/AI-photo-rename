//! E2E test: face detection and recognition must NOT produce false positives
//! on images that contain no real human or animal faces.
//!
//! This test creates synthetic images that resemble common false-positive
//! scenarios (book covers, illustrations, product packaging) and verifies
//! that neither `detect_faces` nor `recognize_faces` returns results.
//!
//! Run with: cargo test --test false_positive_e2e_test -- --nocapture

use photo_rename_lib::services::face_recognition;
use std::fs;
use std::path::Path;

/// Create a synthetic "book cover" image — colored rectangles with text-like
/// patterns but no actual human faces. This mimics the false-positive scenario
/// where Gemini was detecting faces on book covers.
fn create_book_cover_image(path: &Path) {
    let img = image::RgbImage::from_fn(400, 600, |x, y| {
        // Background: dark blue
        let mut r: u8 = 20;
        let mut g: u8 = 30;
        let mut b: u8 = 80;

        // Title area (top band)
        if y > 50 && y < 120 {
            r = 255;
            g = 215;
            b = 0; // gold
        }

        // Author area (bottom band)
        if y > 500 && y < 550 {
            r = 200;
            g = 200;
            b = 200; // gray
        }

        // Central illustration: abstract shapes (circles, lines) but NOT face-like
        let cx = 200.0f32;
        let cy = 300.0f32;
        let dx = x as f32 - cx;
        let dy = y as f32 - cy;
        let dist = (dx * dx + dy * dy).sqrt();

        // Star/burst pattern (clearly non-face)
        if dist < 100.0 {
            let angle = dy.atan2(dx);
            let ray = (angle * 5.0).sin().abs();
            if ray > 0.5 {
                r = 255;
                g = 100;
                b = 50;
            }
        }

        // Horizontal stripe pattern (text simulation)
        if y > 140 && y < 200 && y % 8 < 3 {
            r = 220;
            g = 220;
            b = 220;
        }

        image::Rgb([r, g, b])
    });
    img.save(path).expect("Failed to save book cover image");
}

/// Create a landscape/scenery image — sky gradient and green ground.
/// No faces at all.
fn create_landscape_image(path: &Path) {
    let img = image::RgbImage::from_fn(600, 400, |_x, y| {
        if y < 250 {
            // Sky gradient
            let t = y as f32 / 250.0;
            image::Rgb([
                (100.0 + 80.0 * t) as u8,
                (150.0 + 60.0 * t) as u8,
                (220.0 + 20.0 * t) as u8,
            ])
        } else {
            // Ground
            let t = (y - 250) as f32 / 150.0;
            image::Rgb([
                (50.0 + 30.0 * t) as u8,
                (120.0 - 40.0 * t) as u8,
                (30.0 + 10.0 * t) as u8,
            ])
        }
    });
    img.save(path).expect("Failed to save landscape image");
}

/// Create an image with skin-tone colored shapes that could trick naive
/// face detectors, but are clearly NOT faces (circles, rectangles).
fn create_skin_tone_shapes_image(path: &Path) {
    let img = image::RgbImage::from_fn(400, 400, |x, y| {
        let mut r: u8 = 40;
        let mut g: u8 = 40;
        let mut b: u8 = 40;

        // Skin-tone circle (no facial features)
        let dx = x as f32 - 150.0;
        let dy = y as f32 - 150.0;
        if (dx * dx + dy * dy).sqrt() < 80.0 {
            r = 220;
            g = 180;
            b = 160;
        }

        // Another skin-tone rectangle
        if x > 250 && x < 380 && y > 200 && y < 350 {
            r = 200;
            g = 160;
            b = 140;
        }

        // Skin-tone triangle-ish region
        let tx = x as f32 - 100.0;
        let ty = y as f32 - 300.0;
        if ty > 0.0 && ty < 80.0 && tx.abs() < ty {
            r = 210;
            g = 170;
            b = 150;
        }

        image::Rgb([r, g, b])
    });
    img.save(path)
        .expect("Failed to save skin-tone shapes image");
}

fn get_api_endpoint() -> Option<String> {
    let api_key = std::env::var("VITE_GEMINI_API_KEY")
        .or_else(|_| std::env::var("GEMINI_API_KEY"))
        .ok()?;
    Some(format!(
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key={}",
        api_key
    ))
}

// ===== detect_faces tests =====

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn detect_faces_rejects_book_cover_image() {
    let api_endpoint = match get_api_endpoint() {
        Some(e) => e,
        None => {
            eprintln!("SKIP: No GEMINI_API_KEY — cannot run live API test");
            return;
        }
    };

    let tmp_dir = tempfile::tempdir().expect("Failed to create temp dir");
    let image_path = tmp_dir.path().join("book_cover.jpg");
    create_book_cover_image(&image_path);
    let output_dir = tmp_dir.path().join("crops");
    fs::create_dir_all(&output_dir).unwrap();

    let result = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        face_recognition::detect_faces(
            image_path.to_string_lossy().to_string(),
            api_endpoint,
            output_dir.to_string_lossy().to_string(),
        ),
    )
    .await
    .expect("detect_faces timed out");

    let faces = result.expect("detect_faces returned an error");
    assert!(
        faces.is_empty(),
        "Book cover image should have 0 detected faces, got {}: {:?}",
        faces.len(),
        faces.iter().map(|f| &f.id).collect::<Vec<_>>()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn detect_faces_rejects_landscape_image() {
    let api_endpoint = match get_api_endpoint() {
        Some(e) => e,
        None => {
            eprintln!("SKIP: No GEMINI_API_KEY — cannot run live API test");
            return;
        }
    };

    let tmp_dir = tempfile::tempdir().expect("Failed to create temp dir");
    let image_path = tmp_dir.path().join("landscape.jpg");
    create_landscape_image(&image_path);
    let output_dir = tmp_dir.path().join("crops");
    fs::create_dir_all(&output_dir).unwrap();

    let result = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        face_recognition::detect_faces(
            image_path.to_string_lossy().to_string(),
            api_endpoint,
            output_dir.to_string_lossy().to_string(),
        ),
    )
    .await
    .expect("detect_faces timed out");

    let faces = result.expect("detect_faces returned an error");
    assert!(
        faces.is_empty(),
        "Landscape image should have 0 detected faces, got {}",
        faces.len()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn detect_faces_rejects_skin_tone_shapes() {
    let api_endpoint = match get_api_endpoint() {
        Some(e) => e,
        None => {
            eprintln!("SKIP: No GEMINI_API_KEY — cannot run live API test");
            return;
        }
    };

    let tmp_dir = tempfile::tempdir().expect("Failed to create temp dir");
    let image_path = tmp_dir.path().join("shapes.jpg");
    create_skin_tone_shapes_image(&image_path);
    let output_dir = tmp_dir.path().join("crops");
    fs::create_dir_all(&output_dir).unwrap();

    let result = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        face_recognition::detect_faces(
            image_path.to_string_lossy().to_string(),
            api_endpoint,
            output_dir.to_string_lossy().to_string(),
        ),
    )
    .await
    .expect("detect_faces timed out");

    let faces = result.expect("detect_faces returned an error");
    assert!(
        faces.is_empty(),
        "Skin-tone shapes image should have 0 detected faces, got {}",
        faces.len()
    );
}

// ===== recognize_faces tests =====

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recognize_faces_returns_none_for_book_cover() {
    let api_endpoint = match get_api_endpoint() {
        Some(e) => e,
        None => {
            eprintln!("SKIP: No GEMINI_API_KEY — cannot run live API test");
            return;
        }
    };

    // Need a face library to test against
    let data_dir = dirs::data_dir()
        .map(|d| d.join("com.scotlarsen.photo-rename"))
        .expect("Could not find AppData dir");
    let manifest_path = data_dir.join("face_library").join("manifest.json");
    if !manifest_path.exists() {
        eprintln!("SKIP: No face library — cannot test recognition false positives");
        return;
    }

    let tmp_dir = tempfile::tempdir().expect("Failed to create temp dir");
    let image_path = tmp_dir.path().join("book_cover.jpg");
    create_book_cover_image(&image_path);

    let result = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        face_recognition::recognize_faces(
            image_path.to_string_lossy().to_string(),
            data_dir.to_string_lossy().to_string(),
            api_endpoint,
        ),
    )
    .await
    .expect("recognize_faces timed out");

    let people = result.expect("recognize_faces returned an error");
    assert!(
        people.is_empty(),
        "Book cover image should match 0 faces from library, got: {:?}",
        people
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recognize_faces_returns_none_for_landscape() {
    let api_endpoint = match get_api_endpoint() {
        Some(e) => e,
        None => {
            eprintln!("SKIP: No GEMINI_API_KEY — cannot run live API test");
            return;
        }
    };

    let data_dir = dirs::data_dir()
        .map(|d| d.join("com.scotlarsen.photo-rename"))
        .expect("Could not find AppData dir");
    let manifest_path = data_dir.join("face_library").join("manifest.json");
    if !manifest_path.exists() {
        eprintln!("SKIP: No face library — cannot test recognition false positives");
        return;
    }

    let tmp_dir = tempfile::tempdir().expect("Failed to create temp dir");
    let image_path = tmp_dir.path().join("landscape.jpg");
    create_landscape_image(&image_path);

    let result = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        face_recognition::recognize_faces(
            image_path.to_string_lossy().to_string(),
            data_dir.to_string_lossy().to_string(),
            api_endpoint,
        ),
    )
    .await
    .expect("recognize_faces timed out");

    let people = result.expect("recognize_faces returned an error");
    assert!(
        people.is_empty(),
        "Landscape image should match 0 faces from library, got: {:?}",
        people
    );
}
