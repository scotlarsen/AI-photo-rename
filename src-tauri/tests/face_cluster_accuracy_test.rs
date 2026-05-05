//! Cluster-path face recognition accuracy test.
//!
//! Exercises the "Organize Faces" rename-time flow end-to-end against the
//! user's REAL face library at `%APPDATA%/com.scotlarsen.photo-rename/` —
//!
//!   1. scan_photo_for_faces   (Gemini detect + InsightFace embed, persisted)
//!   2. cluster_detections     (auto-match to labeled clusters + HAC remainder)
//!   3. get_people_for_photo   (the O(1) rename lookup)
//!
//! Per-photo predictions are scored against filename-encoded expectations
//! (same convention as `face_accuracy_test.rs`: `scot_sophie.jpg` expects
//! `["Scot","Sophie"]`). Results land in `test_photos/results_cluster.txt`.
//!
//! Unlike `face_clustering_e2e_test.rs`, this test **mutates the live DB** —
//! that's the point. We want to measure the production cluster path.
//!
//! Run:
//!   cargo test --test face_cluster_accuracy_test -- --nocapture --test-threads=1

use photo_rename_lib::services::face_clustering::{
    self, ClusterThresholds, ScanEndpoints, ScanPhotoResult,
};
use std::path::{Path, PathBuf};

fn load_dotenv(repo_root: &Path) {
    let env_path = repo_root.join(".env");
    let Ok(text) = std::fs::read_to_string(&env_path) else {
        return;
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let k = k.trim();
            let v = v.trim().trim_matches('"').trim_matches('\'');
            if std::env::var(k).is_err() {
                std::env::set_var(k, v);
            }
        }
    }
}

fn find_repo_root() -> Option<PathBuf> {
    let mut dir = std::env::current_dir().ok()?;
    for _ in 0..5 {
        if dir.join("test_photos").is_dir() && dir.join(".env").exists() {
            return Some(dir);
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

async fn insightface_up() -> bool {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(3))
        .build()
        .unwrap();
    client
        .get("http://localhost:18081/health")
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

fn gemini_endpoint(api_key: &str) -> String {
    format!(
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key={}",
        api_key
    )
}

/// Parse filename → expected labels using the same logic as
/// `face_accuracy_test::parse_expected_names`: split on `_`/space, match
/// case-insensitively against the library's known names (with hyphen→space
/// normalization).
fn parse_expected_names(filename: &str, library_names: &[String]) -> Vec<String> {
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    stem.split(|c: char| c == '_' || c == ' ')
        .filter_map(|part| {
            if let Some(found) = library_names
                .iter()
                .find(|n| n.to_lowercase() == part.to_lowercase())
            {
                return Some(found.clone());
            }
            let normalized = part.replace('-', " ");
            library_names
                .iter()
                .find(|n| n.to_lowercase() == normalized.to_lowercase())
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

fn data_dir() -> PathBuf {
    dirs::data_dir()
        .map(|d| d.join("com.scotlarsen.photo-rename"))
        .expect("data dir")
}

/// Collect all labels available in the user's face library — manifest AND
/// any cluster labels in the DB. We need the union so filename parsing can
/// match names that only exist as cluster labels (not manifest entries) or
/// vice versa.
fn collect_library_names(data_dir_str: &str) -> Vec<String> {
    let mut names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    let manifest_path = data_dir()
        .join("face_library")
        .join("manifest.json");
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

    if let Ok(conn) = face_clustering::open_db(data_dir_str) {
        if let Ok(mut stmt) = conn.prepare(
            "SELECT DISTINCT label FROM clusters WHERE label IS NOT NULL",
        ) {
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cluster_path_accuracy() {
    let repo_root = match find_repo_root() {
        Some(r) => r,
        None => {
            eprintln!("SKIP: repo root (with test_photos/ and .env) not found");
            return;
        }
    };
    load_dotenv(&repo_root);

    let api_key = std::env::var("VITE_GEMINI_API_KEY")
        .or_else(|_| std::env::var("GEMINI_API_KEY"))
        .ok();
    let Some(api_key) = api_key else {
        eprintln!("SKIP: no Gemini API key in env or .env");
        return;
    };

    if !insightface_up().await {
        eprintln!("SKIP: InsightFace server not reachable at http://localhost:18081");
        return;
    }

    let test_dir = repo_root.join("test_photos");
    let data_dir_path = data_dir();
    let data_dir_str = data_dir_path.to_string_lossy().to_string();

    let library_names = collect_library_names(&data_dir_str);
    eprintln!(
        "Library has {} unique name(s) across manifest + cluster labels",
        library_names.len()
    );

    let endpoints = ScanEndpoints {
        gemini_api_endpoint: gemini_endpoint(&api_key),
        insightface_endpoint: "http://localhost:18081".to_string(),
        min_face_fraction: None,
    };

    // Collect test photos and their expected labels
    let mut test_cases: Vec<(PathBuf, Vec<String>)> = Vec::new();
    for entry in std::fs::read_dir(&test_dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let lower = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(lower.as_str(), "jpg" | "jpeg" | "png") {
            continue;
        }
        let filename = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let expected = parse_expected_names(&filename, &library_names);
        test_cases.push((path, expected));
    }
    test_cases.sort_by(|a, b| a.0.cmp(&b.0));

    eprintln!(
        "\n=== Cluster-path accuracy on {} test photos ===\n",
        test_cases.len()
    );

    // Phase 1: scan every photo. `force=false` so photos already in the DB
    // short-circuit without upstream calls. Collect detection ids that got
    // embedded (no embedding = can't match/cluster).
    let mut all_embedded_ids: Vec<String> = Vec::new();
    let mut skipped_scans = 0usize;
    let mut failed_scans: Vec<String> = Vec::new();
    let scan_started = std::time::Instant::now();

    for (path, _) in &test_cases {
        let path_str = path.to_string_lossy().to_string();
        let res: ScanPhotoResult = match face_clustering::scan_photo_for_faces(
            path_str.clone(),
            data_dir_str.clone(),
            endpoints.clone(),
            false,
        )
        .await
        {
            Ok(r) => r,
            Err(e) => {
                let fname = path.file_name().unwrap().to_string_lossy().to_string();
                eprintln!("  scan ERROR on {}: {}", fname, e);
                failed_scans.push(fname);
                continue;
            }
        };
        if res.from_cache {
            skipped_scans += 1;
        }
        for d in &res.detections {
            if d.embedding.is_some() {
                all_embedded_ids.push(d.id.clone());
            }
        }
    }
    eprintln!(
        "\nScan complete: {} from cache, {} failed, {} detections with embeddings, took {:.1}s\n",
        skipped_scans,
        failed_scans.len(),
        all_embedded_ids.len(),
        scan_started.elapsed().as_secs_f64()
    );

    // Phase 2: cluster. Auto-matches against existing labeled clusters first,
    // then HAC-groups the remainder. Mutates the live DB.
    if !all_embedded_ids.is_empty() {
        let cluster_started = std::time::Instant::now();
        let review = face_clustering::cluster_detections(
            all_embedded_ids.clone(),
            data_dir_str.clone(),
            Some(ClusterThresholds::default()),
        )
        .await
        .expect("cluster_detections");
        eprintln!(
            "Clustering: matched={} to existing, new_clusters={}, orphans={}, took {:.1}s\n",
            review.matched.len(),
            review.new_clusters.len(),
            review.orphans.len(),
            cluster_started.elapsed().as_secs_f64()
        );
    }

    // Phase 3: score each photo via get_people_for_photo (the rename-time lookup).
    let mut total_expected = 0usize;
    let mut total_predicted = 0usize;
    let mut tp = 0usize;
    let mut fp = 0usize;
    let mut fn_count = 0usize;
    let mut total_photo_score = 0.0f64;
    let mut total_raw_photo_score = 0.0f64;
    let mut results_log: Vec<String> = Vec::new();

    for (path, expected) in &test_cases {
        let path_str = path.to_string_lossy().to_string();
        let filename = path.file_name().unwrap().to_string_lossy().to_string();

        let predicted = match face_clustering::get_people_for_photo(
            path_str,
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

        let (raw, score) = score_photo(photo_tp, photo_fp, expected.len());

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

        let line = format!(
            "{:6} {:40} expected={:?}  predicted={:?}  TP={} FP={} FN={}  score={:.1}% raw={:.1}%",
            status, filename, expected, predicted, photo_tp, photo_fp, photo_fn, score, raw
        );
        eprintln!("  {}", line);
        results_log.push(line);

        total_expected += expected.len();
        total_predicted += predicted.len();
        tp += photo_tp;
        fp += photo_fp;
        fn_count += photo_fn;
        total_photo_score += score;
        total_raw_photo_score += raw;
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
    let avg_score = total_photo_score / photo_count;
    let avg_raw = total_raw_photo_score / photo_count;

    eprintln!("\n=== CLUSTER-PATH RESULTS ===");
    eprintln!("Test photos:       {}", test_cases.len());
    eprintln!("Total expected:    {}", total_expected);
    eprintln!("Total predicted:   {}", total_predicted);
    eprintln!("TP={}  FP={}  FN={}", tp, fp, fn_count);
    eprintln!("Precision: {:.1}%", precision * 100.0);
    eprintln!("Recall:    {:.1}%", recall * 100.0);
    eprintln!("F1 Score:  {:.1}%", f1 * 100.0);
    eprintln!("Avg photo score (clamped): {:.1}%", avg_score);
    eprintln!("Avg photo score (raw):     {:.1}%", avg_raw);

    // Write results.txt (cluster variant)
    let results_path = test_dir.join("results_cluster.txt");
    let summary = format!(
        "Precision={:.1}% Recall={:.1}% F1={:.1}% AvgRawPhotoScore={:.1}% AvgPhotoScore={:.1}% TP={} FP={} FN={}\n{}\n",
        precision * 100.0,
        recall * 100.0,
        f1 * 100.0,
        avg_raw,
        avg_score,
        tp,
        fp,
        fn_count,
        results_log.join("\n")
    );
    let _ = std::fs::write(&results_path, &summary);
    eprintln!("Results written to {}", results_path.display());
}
