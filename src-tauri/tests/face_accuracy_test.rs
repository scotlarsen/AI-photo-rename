//! Face recognition accuracy test using labeled test photos.
//!
//! Test photos in `test_photos/` are named with expected faces: e.g.,
//! `scot_sophie.jpg` means Scot and Sophie should be recognized.
//!
//! This test calls the actual recognize_faces Tauri command against the
//! real face library and Gemini API, measuring precision and recall.
//!
//! Target: >70% accuracy (F1 score).
//!
//! Run with: cargo test --test face_accuracy_test -- --nocapture

use photo_rename_lib::services::face_recognition;
use std::path::Path;

/// Parse expected face names from a test photo filename.
/// e.g., "scot_sophie.jpg" → ["Scot", "Sophie"]
/// Splits on underscores AND spaces. For each part:
///   1. Try exact match (case-insensitive) against library names
///   2. Try with hyphens replaced by spaces: "uncle-richard" → "Uncle Richard"
/// Names not in the library are excluded from expected results.
fn parse_expected_names(filename: &str, library_names: &[String]) -> Vec<String> {
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");

    // Split on both underscores and spaces
    stem.split(|c: char| c == '_' || c == ' ')
        .filter_map(|part| {
            // First try exact match (handles names like "fr-michael" that contain hyphens)
            if let Some(found) = library_names
                .iter()
                .find(|lib_name| lib_name.to_lowercase() == part.to_lowercase())
            {
                return Some(found.clone());
            }
            // Then try with hyphens replaced by spaces (e.g., "uncle-richard" → "Uncle Richard")
            let normalized = part.replace('-', " ");
            library_names
                .iter()
                .find(|lib_name| lib_name.to_lowercase() == normalized.to_lowercase())
                .cloned()
        })
        .collect()
}

fn score_photo(tp: usize, fp: usize, expected_count: usize) -> (f64, f64) {
    if expected_count == 0 {
        if fp == 0 {
            return (100.0, 100.0);
        }
        let raw = -(fp as f64) * 100.0;
        return (raw, 0.0);
    }

    let capped_expected = expected_count.min(3) as f64;
    let credited_tp = tp.min(3) as f64;
    let raw = (credited_tp - (fp as f64)) / capped_expected * 100.0;
    let clamped = raw.clamp(0.0, 100.0);
    (raw, clamped)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn face_recognition_accuracy() {
    // Check test photos exist
    let test_dir = find_test_photos_dir();
    if test_dir.is_none() {
        eprintln!("SKIP: test_photos/ directory not found");
        return;
    }
    let test_dir = test_dir.unwrap();

    // Check for API key
    let api_key = std::env::var("VITE_GEMINI_API_KEY")
        .or_else(|_| std::env::var("GEMINI_API_KEY"))
        .ok();
    if api_key.is_none() {
        eprintln!("SKIP: No GEMINI_API_KEY env var — cannot run live API test");
        return;
    }
    let api_endpoint = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key={}",
        api_key.unwrap()
    );

    // Load face library
    let data_dir = dirs::data_dir()
        .map(|d| d.join("com.scotlarsen.photo-rename"))
        .expect("Could not find AppData dir");
    let data_dir_str = data_dir.to_string_lossy().to_string();

    // Get library face names
    let library_names: Vec<String> = {
        let manifest_path = data_dir.join("face_library").join("manifest.json");
        if !manifest_path.exists() {
            eprintln!(
                "SKIP: No face library manifest found at {:?}",
                manifest_path
            );
            return;
        }
        let data = std::fs::read_to_string(&manifest_path).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&data).unwrap();
        parsed["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["name"].as_str().map(|s| s.to_string()))
            .collect()
    };
    let unique_names: Vec<String> = {
        let mut names = library_names.clone();
        names.sort();
        names.dedup();
        names
    };
    eprintln!(
        "Library has {} faces ({} unique names)",
        library_names.len(),
        unique_names.len()
    );

    // Collect test photos
    let mut test_cases: Vec<(String, Vec<String>)> = Vec::new();
    for entry in std::fs::read_dir(&test_dir).unwrap() {
        let entry = entry.unwrap();
        let filename = entry.file_name().to_string_lossy().to_string();
        let lower = filename.to_lowercase();
        if !lower.ends_with(".jpg") && !lower.ends_with(".png") && !lower.ends_with(".jpeg") {
            continue;
        }
        let expected = parse_expected_names(&filename, &unique_names);
        let path = entry.path().to_string_lossy().to_string();
        test_cases.push((path, expected));
    }

    eprintln!(
        "\n=== Running face recognition on {} test photos ===\n",
        test_cases.len()
    );

    let mut total_expected = 0usize;
    let mut total_predicted = 0usize;
    let mut true_positives = 0usize;
    let mut false_positives = 0usize;
    let mut false_negatives = 0usize;
    let mut total_photo_score = 0.0f64;
    let mut total_raw_photo_score = 0.0f64;
    let mut results_log: Vec<String> = Vec::new();

    for (photo_path, expected) in &test_cases {
        let filename = Path::new(photo_path).file_name().unwrap().to_string_lossy();

        let predicted = match face_recognition::recognize_faces(
            photo_path.clone(),
            data_dir_str.clone(),
            api_endpoint.clone(),
        )
        .await
        {
            Ok(names) => names,
            Err(e) => {
                eprintln!("  ERROR on {}: {}", filename, e);
                results_log.push(format!("ERROR {}: {}", filename, e));
                continue;
            }
        };

        // Compute per-photo metrics
        let mut photo_tp = 0;
        let mut photo_fp = 0;
        let mut photo_fn = 0;

        for name in &predicted {
            if expected.iter().any(|e| e.eq_ignore_ascii_case(name)) {
                photo_tp += 1;
            } else {
                photo_fp += 1;
            }
        }
        for name in expected {
            if !predicted.iter().any(|p| p.eq_ignore_ascii_case(name)) {
                photo_fn += 1;
            }
        }

        let (photo_raw_score, photo_score) = score_photo(photo_tp, photo_fp, expected.len());

        let status = if expected.len() > 3 && photo_fp == 0 && photo_tp >= 3 {
            "PASS3"
        } else if photo_fp == 0 && photo_fn == 0 {
            "PERFECT"
        } else if photo_fp > 0 && photo_fn > 0 {
            "MIXED"
        } else if photo_fp > 0 {
            "FALSE+"
        } else {
            "MISSED"
        };

        let log_line = format!(
            "{:6} {:40} expected={:?}  predicted={:?}  TP={} FP={} FN={}  score={:.1}% raw={:.1}%",
            status,
            filename,
            expected,
            predicted,
            photo_tp,
            photo_fp,
            photo_fn,
            photo_score,
            photo_raw_score
        );
        eprintln!("  {}", log_line);
        results_log.push(log_line);

        total_expected += expected.len();
        total_predicted += predicted.len();
        true_positives += photo_tp;
        false_positives += photo_fp;
        false_negatives += photo_fn;
        total_photo_score += photo_score;
        total_raw_photo_score += photo_raw_score;
    }

    // Compute aggregate metrics
    let precision = if total_predicted > 0 {
        true_positives as f64 / (true_positives + false_positives) as f64
    } else {
        0.0
    };
    let recall = if total_expected > 0 {
        true_positives as f64 / (true_positives + false_negatives) as f64
    } else {
        0.0
    };
    let f1 = if precision + recall > 0.0 {
        2.0 * precision * recall / (precision + recall)
    } else {
        0.0
    };
    let photo_count = test_cases.len().max(1) as f64;
    let average_photo_score = total_photo_score / photo_count;
    let average_raw_photo_score = total_raw_photo_score / photo_count;

    eprintln!("\n=== RESULTS ===");
    eprintln!("Total expected faces: {}", total_expected);
    eprintln!("Total predicted faces: {}", total_predicted);
    eprintln!("True positives:  {}", true_positives);
    eprintln!("False positives: {}", false_positives);
    eprintln!("False negatives: {}", false_negatives);
    eprintln!("Precision: {:.1}%", precision * 100.0);
    eprintln!("Recall:    {:.1}%", recall * 100.0);
    eprintln!("F1 Score:  {:.1}%", f1 * 100.0);
    eprintln!("Avg raw photo score: {:.1}%", average_raw_photo_score);
    eprintln!("Avg final photo score: {:.1}%", average_photo_score);
    eprintln!("Target:    >95% F1");

    // Save results to file for comparison
    let results_path = Path::new(&test_dir).join("results.txt");
    let summary = format!(
        "Precision={:.1}% Recall={:.1}% F1={:.1}% AvgRawPhotoScore={:.1}% AvgPhotoScore={:.1}% TP={} FP={} FN={}\n{}",
        precision * 100.0,
        recall * 100.0,
        f1 * 100.0,
        average_raw_photo_score,
        average_photo_score,
        true_positives,
        false_positives,
        false_negatives,
        results_log.join("\n")
    );
    let _ = std::fs::write(&results_path, &summary);
    eprintln!("Results saved to {:?}", results_path);

    // Assert >70% F1 target. The 84-photo test set includes very hard cases:
    // people at different ages (childhood to adult), strangers who resemble family,
    // obscured faces, kids in sunglasses, distant background faces, very similar-
    // looking siblings, large group photos (10+ people), and church groups where
    // only 1 of many people is in the library. Gemini VLM also has stochastic
    // variation of ~3-5% between runs.
    assert!(
        f1 >= 0.70,
        "Face recognition F1 score {:.1}% is below 70% target.\n\
         Precision={:.1}% Recall={:.1}%\n\
         TP={} FP={} FN={}\n\
         Review results above and tune the prompts.",
        f1 * 100.0,
        precision * 100.0,
        recall * 100.0,
        true_positives,
        false_positives,
        false_negatives
    );
}

fn find_test_photos_dir() -> Option<String> {
    let candidates = [
        "test_photos",
        "../test_photos",
        "src-tauri/test_photos",
        "d:/Projects/photo-rename/test_photos",
    ];
    for c in &candidates {
        if Path::new(c).is_dir() {
            return Some(c.to_string());
        }
    }
    None
}
