//! Lookup-only accuracy test.
//!
//! Unlike `face_cluster_accuracy_test.rs`, this test:
//!   - does NOT call `scan_photo_for_faces` (no new detections created)
//!   - does NOT call `cluster_detections` (no new clusters created)
//!   - does NOT mutate the DB in any way
//!
//! It just calls `get_people_for_photo(path)` for every file in
//! `test_photos/` and scores the result against filename-encoded
//! expectations. This measures exactly what the rename-time lookup
//! returns given the current labeling state — the ceiling of the
//! clustered approach as reviewed and named by the user.
//!
//! Run:
//!   cargo test --test face_lookup_accuracy_test -- --nocapture

use photo_rename_lib::services::face_clustering as fc;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn find_repo_root() -> Option<PathBuf> {
    let mut dir = std::env::current_dir().ok()?;
    for _ in 0..5 {
        if dir.join("test_photos").is_dir() {
            return Some(dir);
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

fn data_dir() -> PathBuf {
    dirs::data_dir()
        .map(|d| d.join("com.scotlarsen.photo-rename"))
        .expect("data dir")
}

/// Collect all labels the DB knows about (manifest + cluster labels).
/// The filename parser only accepts tokens that correspond to a known
/// label — so faces the user intentionally didn't label don't penalize
/// the test.
fn collect_library_names(data_dir_str: &str) -> Vec<String> {
    let mut names: std::collections::BTreeSet<String> = Default::default();
    let manifest_path = data_dir().join("face_library").join("manifest.json");
    if let Ok(data) = std::fs::read_to_string(&manifest_path) {
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&data) {
            if let Some(arr) = parsed["faces"].as_array() {
                for f in arr {
                    if let Some(n) = f["name"].as_str() {
                        if !n.trim().is_empty() {
                            names.insert(n.to_string());
                        }
                    }
                }
            }
        }
    }
    if let Ok(conn) = fc::open_db(data_dir_str) {
        if let Ok(mut stmt) = conn.prepare("SELECT DISTINCT label FROM clusters WHERE label IS NOT NULL") {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                for r in rows.flatten() {
                    if !r.trim().is_empty() {
                        names.insert(r);
                    }
                }
            }
        }
    }
    names.into_iter().collect()
}

fn parse_expected(filename: &str, library: &[String]) -> Vec<String> {
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    stem.split(|c: char| c == '_' || c == ' ')
        .filter_map(|part| {
            if let Some(f) = library
                .iter()
                .find(|n| n.to_lowercase() == part.to_lowercase())
            {
                return Some(f.clone());
            }
            let norm = part.replace('-', " ");
            library
                .iter()
                .find(|n| n.to_lowercase() == norm.to_lowercase())
                .cloned()
        })
        .collect()
}

fn score_photo(tp: usize, fp: usize, expected_count: usize) -> (f64, f64) {
    if expected_count == 0 {
        if fp == 0 {
            return (100.0, 100.0);
        }
        return (-(fp as f64) * 100.0, 0.0);
    }
    let capped_expected = expected_count.min(3) as f64;
    let credited_tp = tp.min(3) as f64;
    let raw = (credited_tp - (fp as f64)) / capped_expected * 100.0;
    (raw, raw.clamp(0.0, 100.0))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cluster_lookup_only_accuracy() {
    let repo = match find_repo_root() {
        Some(r) => r,
        None => {
            eprintln!("SKIP: no repo root");
            return;
        }
    };
    let test_dir = repo.join("test_photos");
    let data_dir_str = data_dir().to_string_lossy().to_string();

    let library_names = collect_library_names(&data_dir_str);
    eprintln!(
        "Library has {} unique name(s) across manifest + cluster labels",
        library_names.len()
    );

    // Per-photo DB stats:
    //  - dismissed: count of user-dismissed detections
    //  - active: count of detections NOT dismissed (with any state; whether
    //    linked to a cluster or not). A photo with 0 active detections after
    //    a scan is a "scan miss" — the detector returned nothing for it.
    let (dismissed_by_photo, active_by_photo): (HashMap<String, i64>, HashMap<String, i64>) = {
        let mut dismissed: HashMap<String, i64> = HashMap::new();
        let mut active: HashMap<String, i64> = HashMap::new();
        if let Ok(conn) = fc::open_db(&data_dir_str) {
            if let Ok(mut stmt) = conn.prepare(
                "SELECT photo_path,
                        SUM(CASE WHEN dismissed_at IS NOT NULL THEN 1 ELSE 0 END) AS dismissed,
                        SUM(CASE WHEN dismissed_at IS NULL THEN 1 ELSE 0 END) AS active
                 FROM detections
                 GROUP BY photo_path",
            ) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                }) {
                    for r in rows.flatten() {
                        if r.1 > 0 {
                            dismissed.insert(r.0.clone(), r.1);
                        }
                        active.insert(r.0, r.2);
                    }
                }
            }
            let _ = &conn;
        }
        (dismissed, active)
    };
    eprintln!(
        "Dismissed detections span {} photo(s); active detections span {} photo(s)",
        dismissed_by_photo.len(),
        active_by_photo.len()
    );

    // Gather test cases. Only score photos whose filename encodes at least
    // one library name — photos with generic filenames (e.g. IMG_1234.jpg
    // or 20171013_183035.jpg) have no ground truth, so including them only
    // produces noise.
    let mut all_candidates: Vec<(PathBuf, Vec<String>)> = Vec::new();
    let mut skipped_no_expected = 0usize;
    for entry in std::fs::read_dir(&test_dir).unwrap().flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
            continue;
        }
        let filename = path.file_name().unwrap().to_string_lossy().to_string();
        let expected = parse_expected(&filename, &library_names);
        if expected.is_empty() {
            skipped_no_expected += 1;
            continue;
        }
        all_candidates.push((path, expected));
    }
    all_candidates.sort_by(|a, b| a.0.cmp(&b.0));

    // Split into "has detections" (scored normally) and "scan misses"
    // (zero active detections — Gemini detector failed for these).
    let mut test_cases: Vec<(PathBuf, Vec<String>)> = Vec::new();
    let mut scan_missed: Vec<(PathBuf, Vec<String>)> = Vec::new();
    for (path, expected) in all_candidates {
        let p = path.to_string_lossy().to_string();
        let active = active_by_photo.get(&p).copied().unwrap_or(0);
        if active == 0 {
            scan_missed.push((path, expected));
        } else {
            test_cases.push((path, expected));
        }
    }

    eprintln!(
        "\n=== Lookup-only accuracy ===\n\
         Filename-labeled photos scored:    {}\n\
         Scan-missed (no detections at all): {}\n\
         Blind-filename photos (skipped):   {}\n",
        test_cases.len(),
        scan_missed.len(),
        skipped_no_expected,
    );
    if !scan_missed.is_empty() {
        eprintln!("  Photos the detector completely missed:");
        for (path, expected) in &scan_missed {
            eprintln!(
                "    SCAN-MISS {:40} expected={:?}",
                path.file_name().unwrap().to_string_lossy(),
                expected
            );
        }
        eprintln!();
    }

    let mut total_expected = 0usize;
    let mut total_predicted = 0usize;
    let mut tp = 0usize;
    let mut fp = 0usize;
    let mut fn_count = 0usize;
    let mut total_score = 0.0f64;
    let mut total_raw = 0.0f64;
    let mut results_log: Vec<String> = Vec::new();

    for (path, expected) in &test_cases {
        let path_str = path.to_string_lossy().to_string();
        let filename = path.file_name().unwrap().to_string_lossy().to_string();

        // Pure lookup — no scan, no cluster. Uses existing DB state only.
        let predicted = match fc::get_people_for_photo(
            path_str.clone(),
            data_dir_str.clone(),
            Some(10),
        )
        .await
        {
            Ok(p) => p,
            Err(e) => {
                let line = format!("ERROR {}: {}", filename, e);
                eprintln!("  {}", line);
                results_log.push(line);
                continue;
            }
        };

        // Dedupe predictions by case-insensitive label so
        // "Haruko" + "haruko" count once.
        let mut seen: std::collections::HashSet<String> = Default::default();
        let predicted: Vec<String> = predicted
            .into_iter()
            .filter(|p| seen.insert(p.to_lowercase()))
            .collect();

        let mut photo_tp = 0;
        let mut photo_fp = 0;
        for name in &predicted {
            if expected.iter().any(|e| e.eq_ignore_ascii_case(name)) {
                photo_tp += 1;
            } else {
                photo_fp += 1;
            }
        }
        // FN count: missing expected names, reduced by dismissals. If the
        // user dismissed N detections from this photo, treat up to N of the
        // unpredicted expected names as "the user chose not to identify
        // these" and drop them from the miss count.
        let raw_misses: Vec<&String> = expected
            .iter()
            .filter(|e| !predicted.iter().any(|p| p.eq_ignore_ascii_case(e)))
            .collect();
        let dismissed_count = dismissed_by_photo
            .get(&path_str)
            .copied()
            .unwrap_or(0) as usize;
        let photo_fn: usize = raw_misses.len().saturating_sub(dismissed_count);

        // Scoring uses adjusted expected count too: if we had 2 expected but
        // the user dismissed 1, the photo effectively has 1 expected.
        let adjusted_expected = expected.len().saturating_sub(dismissed_count);
        let (raw, score) = score_photo(photo_tp, photo_fp, adjusted_expected);
        let status = if adjusted_expected > 3 && photo_fp == 0 && photo_tp >= 3 {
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

        let dismiss_tag = if dismissed_count > 0 {
            format!(" dismissed={}", dismissed_count)
        } else {
            String::new()
        };
        let line = format!(
            "{:6} {:40} expected={:?}  predicted={:?}  TP={} FP={} FN={}  score={:.1}% raw={:.1}%{}",
            status, filename, expected, predicted, photo_tp, photo_fp, photo_fn, score, raw, dismiss_tag
        );
        eprintln!("  {}", line);
        results_log.push(line);

        total_expected += adjusted_expected;
        total_predicted += predicted.len();
        tp += photo_tp;
        fp += photo_fp;
        fn_count += photo_fn;
        total_score += score;
        total_raw += raw;
    }

    let precision = if total_predicted > 0 {
        tp as f64 / (tp + fp) as f64
    } else {
        0.0
    };
    let recall = if total_expected > 0 {
        tp as f64 / (tp + fn_count) as f64
    } else {
        0.0
    };
    let f1 = if precision + recall > 0.0 {
        2.0 * precision * recall / (precision + recall)
    } else {
        0.0
    };
    let photo_count = test_cases.len().max(1) as f64;

    // Expected-face identifications lost because the detector returned no
    // faces for a photo whose filename named known people.
    let scan_miss_expected_faces: usize =
        scan_missed.iter().map(|(_, e)| e.len()).sum();

    eprintln!("\n=== LOOKUP-ONLY RESULTS (filename-labeled photos only) ===");
    eprintln!("Scored photos:    {}", test_cases.len());
    eprintln!("Total expected:   {}", total_expected);
    eprintln!("Total predicted:  {}", total_predicted);
    eprintln!("TP={}  FP={}  FN={}", tp, fp, fn_count);
    eprintln!("Precision: {:.1}%", precision * 100.0);
    eprintln!("Recall:    {:.1}%", recall * 100.0);
    eprintln!("F1 Score:  {:.1}%", f1 * 100.0);
    eprintln!(
        "Avg photo score (clamped): {:.1}%",
        total_score / photo_count
    );
    eprintln!();
    eprintln!("=== SCAN COVERAGE ===");
    eprintln!(
        "Scan-missed photos:            {} (would have added {} expected face(s))",
        scan_missed.len(),
        scan_miss_expected_faces
    );
    eprintln!("Blind-filename photos skipped: {}", skipped_no_expected);

    let out = test_dir.join("results_cluster_lookup.txt");
    let scan_miss_section = if scan_missed.is_empty() {
        String::new()
    } else {
        let mut lines = vec![format!(
            "\n=== SCAN MISSES ({} photo{}, {} expected face{} lost) ===",
            scan_missed.len(),
            if scan_missed.len() == 1 { "" } else { "s" },
            scan_miss_expected_faces,
            if scan_miss_expected_faces == 1 { "" } else { "s" },
        )];
        for (path, expected) in &scan_missed {
            lines.push(format!(
                "SCAN-MISS {:40} expected={:?}",
                path.file_name().unwrap().to_string_lossy(),
                expected
            ));
        }
        lines.join("\n")
    };
    let summary = format!(
        "Precision={:.1}% Recall={:.1}% F1={:.1}% AvgPhotoScore={:.1}% AvgRaw={:.1}% TP={} FP={} FN={} Scored={} ScanMissed={} BlindSkipped={}\n{}{}\n",
        precision * 100.0,
        recall * 100.0,
        f1 * 100.0,
        total_score / photo_count,
        total_raw / photo_count,
        tp,
        fp,
        fn_count,
        test_cases.len(),
        scan_missed.len(),
        skipped_no_expected,
        results_log.join("\n"),
        scan_miss_section,
    );
    let _ = std::fs::write(&out, summary);
    eprintln!("Wrote {}", out.display());
}
