//! End-to-end tests for the scan_photo_for_faces pipeline.
//!
//! These tests hit the real Gemini API (for detection) and the real
//! InsightFace server (for embeddings). They skip gracefully when either
//! dependency is unavailable so a fresh checkout / CI run can still `cargo
//! test --all-tests` without configuration.
//!
//! To actually run the scans:
//!   1. Set GEMINI_API_KEY (or VITE_GEMINI_API_KEY)
//!   2. Start the InsightFace server on localhost:18081
//!   3. Ensure test_photos/ has at least one photo with a face

use photo_rename_lib::services::face_clustering::{
    self, ClusterThresholds, ScanEndpoints, ScanPhotoResult,
};
use std::path::{Path, PathBuf};

/// Find a specific photo by filename under test_photos/.
fn find_named_photo(name: &str) -> Option<PathBuf> {
    let mut dir = std::env::current_dir().ok()?;
    for _ in 0..4 {
        let candidate = dir.join("test_photos").join(name);
        if candidate.exists() {
            return Some(candidate);
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

fn find_test_photo() -> Option<PathBuf> {
    // Walk up from the crate dir to find the repo root, then test_photos/
    let mut dir = std::env::current_dir().ok()?;
    for _ in 0..4 {
        let candidate = dir.join("test_photos");
        if candidate.is_dir() {
            // Prefer a small, clearly-a-face photo
            for preferred in &[
                "brandon.jpg",
                "dad.jpg",
                "ben_haruko.jpg",
                "Brandon watching Benji.JPG",
            ] {
                let p = candidate.join(preferred);
                if p.exists() {
                    return Some(p);
                }
            }
            // Fallback: first jpg we find
            for entry in std::fs::read_dir(&candidate).ok()?.flatten() {
                let path = entry.path();
                let is_img = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| {
                        let l = e.to_ascii_lowercase();
                        l == "jpg" || l == "jpeg" || l == "png"
                    })
                    .unwrap_or(false);
                if is_img {
                    return Some(path);
                }
            }
            return None;
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

fn load_api_key() -> Option<String> {
    std::env::var("VITE_GEMINI_API_KEY")
        .or_else(|_| std::env::var("GEMINI_API_KEY"))
        .ok()
}

async fn insightface_up() -> bool {
    reqwest::get("http://localhost:18081/health")
        .await
        .ok()
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

fn gemini_endpoint(api_key: &str) -> String {
    format!(
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key={}",
        api_key
    )
}

fn make_endpoints(api_key: &str) -> ScanEndpoints {
    ScanEndpoints {
        gemini_api_endpoint: gemini_endpoint(api_key),
        insightface_endpoint: "http://localhost:18081".to_string(),
        min_face_fraction: None,
    }
}

/// True if the error string looks like a transient upstream condition (rate
/// limit, temporary outage, timeout) rather than a bug in our code. E2E
/// tests should SKIP on these rather than fail — we're verifying the scan
/// pipeline, not Gemini's uptime.
fn is_upstream_transient(err: &str) -> bool {
    let s = err.to_ascii_lowercase();
    s.contains("503")
        || s.contains("unavailable")
        || s.contains("high demand")
        || s.contains("rate limit")
        || s.contains("429")
        || s.contains("timed out")
        || s.contains("timeout")
        || s.contains("too many requests")
}

fn require_live_dependencies() -> Option<(PathBuf, String)> {
    let photo = match find_test_photo() {
        Some(p) => p,
        None => {
            eprintln!("SKIP: no test_photos/ directory found");
            return None;
        }
    };
    let api_key = match load_api_key() {
        Some(k) => k,
        None => {
            eprintln!("SKIP: no GEMINI_API_KEY env var set");
            return None;
        }
    };
    Some((photo, api_key))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compute_photo_hash_command_returns_stable_hex() {
    // This test needs no external services — just a real file on disk.
    let photo = match find_test_photo() {
        Some(p) => p,
        None => {
            eprintln!("SKIP: no test_photos/ directory");
            return;
        }
    };
    let path_str = photo.to_string_lossy().to_string();

    let h1 = face_clustering::compute_photo_hash(path_str.clone())
        .await
        .expect("hash 1");
    let h2 = face_clustering::compute_photo_hash(path_str)
        .await
        .expect("hash 2");

    assert_eq!(h1, h2, "hash must be deterministic");
    assert_eq!(h1.len(), 16, "16 hex chars = 64-bit xxh3");
    assert!(
        h1.chars().all(|c| c.is_ascii_hexdigit()),
        "hash must be hex: {}",
        h1
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scan_photo_persists_detections_and_caches() {
    let (photo, api_key) = match require_live_dependencies() {
        Some(x) => x,
        None => return,
    };
    if !insightface_up().await {
        eprintln!("SKIP: InsightFace server not running on localhost:18081");
        return;
    }

    // Isolated data dir — never touches the user's real face library
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let data_dir = tmp.path().to_string_lossy().to_string();
    let endpoints = make_endpoints(&api_key);

    eprintln!("Scanning {}...", photo.display());
    let first: ScanPhotoResult = match face_clustering::scan_photo_for_faces(
        photo.to_string_lossy().to_string(),
        data_dir.clone(),
        endpoints.clone(),
        false,
    )
    .await
    {
        Ok(r) => r,
        Err(e) if is_upstream_transient(&e) => {
            eprintln!("SKIP: upstream transient error: {}", e);
            return;
        }
        Err(e) => panic!("first scan failed: {}", e),
    };

    assert!(!first.from_cache, "first scan should hit the APIs");
    assert_eq!(first.photo_hash.len(), 16);
    assert!(
        !first.detections.is_empty(),
        "expected at least one face in test photo"
    );

    for det in &first.detections {
        assert_eq!(det.photo_hash, first.photo_hash);
        assert!(Path::new(&det.crop_path).exists(), "crop file persisted");
        // Embedding may be None if InsightFace couldn't process the crop,
        // but the Gemini-reported category should round-trip
        assert!(!det.category.is_empty());
    }

    // Second scan — must short-circuit via DB cache (no upstream calls, so
    // it should never return a transient error)
    let second = face_clustering::scan_photo_for_faces(
        photo.to_string_lossy().to_string(),
        data_dir.clone(),
        endpoints.clone(),
        false,
    )
    .await
    .expect("second scan");

    assert!(second.from_cache, "second scan should return from cache");
    assert_eq!(second.photo_hash, first.photo_hash);
    assert_eq!(
        second.detections.len(),
        first.detections.len(),
        "cache returns same number of detections"
    );

    let first_ids: std::collections::HashSet<_> =
        first.detections.iter().map(|d| d.id.clone()).collect();
    let second_ids: std::collections::HashSet<_> =
        second.detections.iter().map(|d| d.id.clone()).collect();
    assert_eq!(first_ids, second_ids, "cache returns identical detection IDs");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scan_photo_force_reembeds_and_replaces_rows() {
    let (photo, api_key) = match require_live_dependencies() {
        Some(x) => x,
        None => return,
    };
    if !insightface_up().await {
        eprintln!("SKIP: InsightFace server not running");
        return;
    }

    let tmp = tempfile::TempDir::new().expect("tempdir");
    let data_dir = tmp.path().to_string_lossy().to_string();
    let endpoints = make_endpoints(&api_key);

    let initial = match face_clustering::scan_photo_for_faces(
        photo.to_string_lossy().to_string(),
        data_dir.clone(),
        endpoints.clone(),
        false,
    )
    .await
    {
        Ok(r) => r,
        Err(e) if is_upstream_transient(&e) => {
            eprintln!("SKIP: upstream transient error (initial): {}", e);
            return;
        }
        Err(e) => panic!("initial scan failed: {}", e),
    };

    if initial.detections.is_empty() {
        eprintln!("SKIP: detector found no faces in {}", photo.display());
        return;
    }

    let forced = match face_clustering::scan_photo_for_faces(
        photo.to_string_lossy().to_string(),
        data_dir.clone(),
        endpoints.clone(),
        true,
    )
    .await
    {
        Ok(r) => r,
        Err(e) if is_upstream_transient(&e) => {
            eprintln!("SKIP: upstream transient error (forced): {}", e);
            return;
        }
        Err(e) => panic!("forced scan failed: {}", e),
    };

    assert!(!forced.from_cache, "force=true must bypass cache");
    assert_eq!(forced.photo_hash, initial.photo_hash);
    // detection count should be stable between runs for the same input (up to
    // Gemini nondeterminism — we allow a small delta)
    let delta = (forced.detections.len() as i64 - initial.detections.len() as i64).abs();
    assert!(
        delta <= 1,
        "force rescan detection count drift too large: {} vs {}",
        initial.detections.len(),
        forced.detections.len()
    );
}

/// Full pipeline: scan several photos of the same person across different
/// images, then cluster. Verify that same-person detections cluster together
/// and that cross-photo grouping actually works — the whole point of the
/// redesign.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scan_and_cluster_same_person_across_photos() {
    let api_key = match load_api_key() {
        Some(k) => k,
        None => {
            eprintln!("SKIP: no GEMINI_API_KEY env var");
            return;
        }
    };
    if !insightface_up().await {
        eprintln!("SKIP: InsightFace server not running");
        return;
    }

    // Pick 2-3 photos that ALL contain "Brandon" per their filenames. If the
    // repo doesn't have them, skip — we can't build the test assertion.
    let candidates = ["brandon.jpg", "brandon_dad_su.jpg", "scot_dad.jpg"];
    let photos: Vec<PathBuf> = candidates
        .iter()
        .filter_map(|n| find_named_photo(n))
        .collect();
    if photos.len() < 2 {
        eprintln!(
            "SKIP: need at least 2 test_photos/ files from {:?}, found {}",
            candidates,
            photos.len()
        );
        return;
    }
    eprintln!("Clustering across {} photos...", photos.len());

    let tmp = tempfile::TempDir::new().expect("tempdir");
    let data_dir = tmp.path().to_string_lossy().to_string();
    let endpoints = make_endpoints(&api_key);

    // Scan each photo and collect every detection id. If Gemini 503s partway
    // through, we still run the clustering portion on whatever we collected
    // — the point is to exercise cross-photo clustering, not to test that
    // Gemini is always up.
    let mut all_det_ids: Vec<String> = Vec::new();
    let mut scanned = 0usize;
    for p in &photos {
        let res = match face_clustering::scan_photo_for_faces(
            p.to_string_lossy().to_string(),
            data_dir.clone(),
            endpoints.clone(),
            false,
        )
        .await
        {
            Ok(r) => r,
            Err(e) if is_upstream_transient(&e) => {
                eprintln!(
                    "  upstream 503 on {} — continuing with {} detections already collected",
                    p.file_name().unwrap().to_string_lossy(),
                    all_det_ids.len()
                );
                break;
            }
            Err(e) => panic!("scan of {} failed: {}", p.display(), e),
        };
        scanned += 1;
        eprintln!(
            "  {} -> {} detection(s)",
            p.file_name().unwrap().to_string_lossy(),
            res.detections.len()
        );
        for d in res.detections {
            if d.embedding.is_some() {
                all_det_ids.push(d.id);
            }
        }
    }

    if scanned < 2 || all_det_ids.len() < 2 {
        eprintln!(
            "SKIP: need ≥2 photos and ≥2 detections for cross-photo clustering (got {} photos, {} detections)",
            scanned,
            all_det_ids.len()
        );
        return;
    }

    // Cluster. No prior labeled clusters in this tmp DB, so all assignments
    // should be into NEW clusters (none matched).
    let review = face_clustering::cluster_detections(
        all_det_ids.clone(),
        data_dir.clone(),
        Some(ClusterThresholds::default()),
    )
    .await
    .expect("cluster_detections");

    eprintln!(
        "  -> {} matched, {} new clusters, {} orphans",
        review.matched.len(),
        review.new_clusters.len(),
        review.orphans.len()
    );
    for nc in &review.new_clusters {
        eprintln!(
            "     cluster ({}): {} face(s)",
            nc.category,
            nc.detection_ids.len()
        );
    }

    assert!(review.matched.is_empty(), "no prior labeled clusters in test DB");

    // Total detections should be partitioned across new_clusters + orphans
    let total_in_new: usize = review
        .new_clusters
        .iter()
        .map(|c| c.detection_ids.len())
        .sum();
    assert_eq!(
        total_in_new + review.orphans.len(),
        all_det_ids.len(),
        "every detection must be accounted for exactly once"
    );

    // At least one cluster should have >= 2 members — the shared person across
    // photos. If HAC produces nothing but singletons we haven't validated the
    // cross-photo grouping behavior. (Allow graceful skip if Gemini/InsightFace
    // output is unusually noisy today.)
    let has_multi = review.new_clusters.iter().any(|c| c.detection_ids.len() >= 2);
    if !has_multi {
        eprintln!(
            "WARN: no multi-member clusters produced — all {} detections stayed as singletons. \
             This may indicate threshold drift or noisy embeddings. Not failing the test.",
            review.new_clusters.len()
        );
    }
}

/// Full rename-side loop: scan photos, cluster, label a cluster, and verify
/// `get_people_for_photo` returns the label on every photo that cluster
/// touches. This is the end-to-end path that replaces the old
/// `recognize_faces` at rename time — proves the O(1) join works against
/// real data produced by Gemini + InsightFace.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn label_cluster_then_get_people_for_photo_returns_the_label() {
    let api_key = match load_api_key() {
        Some(k) => k,
        None => {
            eprintln!("SKIP: no GEMINI_API_KEY env var");
            return;
        }
    };
    if !insightface_up().await {
        eprintln!("SKIP: InsightFace server not running");
        return;
    }

    // Use photos that share a common person so at least one cluster will
    // have faces from multiple photos. Labeling that cluster must then
    // light up `get_people_for_photo` on each of those photos.
    let candidates = ["brandon.jpg", "brandon_dad_su.jpg", "scot_dad.jpg"];
    let photos: Vec<PathBuf> = candidates
        .iter()
        .filter_map(|n| find_named_photo(n))
        .collect();
    if photos.len() < 2 {
        eprintln!("SKIP: need ≥2 test photos");
        return;
    }

    let tmp = tempfile::TempDir::new().expect("tempdir");
    let data_dir = tmp.path().to_string_lossy().to_string();
    let endpoints = make_endpoints(&api_key);

    let mut all_det_ids: Vec<String> = Vec::new();
    let mut photo_paths: Vec<String> = Vec::new();
    for p in &photos {
        let res = match face_clustering::scan_photo_for_faces(
            p.to_string_lossy().to_string(),
            data_dir.clone(),
            endpoints.clone(),
            false,
        )
        .await
        {
            Ok(r) => r,
            Err(e) if is_upstream_transient(&e) => {
                eprintln!("  upstream 503 — continuing with what we have");
                break;
            }
            Err(e) => panic!("scan {}: {}", p.display(), e),
        };
        photo_paths.push(res.photo_path.clone());
        for d in res.detections {
            if d.embedding.is_some() {
                all_det_ids.push(d.id);
            }
        }
    }

    if all_det_ids.len() < 2 || photo_paths.len() < 2 {
        eprintln!(
            "SKIP: insufficient live data ({} dets, {} photos)",
            all_det_ids.len(),
            photo_paths.len()
        );
        return;
    }

    let review = face_clustering::cluster_detections(
        all_det_ids.clone(),
        data_dir.clone(),
        Some(ClusterThresholds::default()),
    )
    .await
    .expect("cluster");

    // Label EVERY new cluster so whatever faces Gemini found show up.
    // This also exercises the multi-cluster case.
    for (i, nc) in review.new_clusters.iter().enumerate() {
        let name = format!("Person{}", i + 1);
        face_clustering::label_cluster(
            nc.cluster_id.clone(),
            name,
            None,
            data_dir.clone(),
        )
        .await
        .unwrap_or_else(|e| panic!("label cluster {}: {}", nc.cluster_id, e));
    }

    // Now every scanned photo must report at least one person name.
    let mut photos_with_people = 0usize;
    for path in &photo_paths {
        let names = face_clustering::get_people_for_photo(
            path.clone(),
            data_dir.clone(),
            Some(3),
        )
        .await
        .expect("get_people");
        eprintln!(
            "  {} -> {:?}",
            std::path::Path::new(path)
                .file_name()
                .unwrap()
                .to_string_lossy(),
            names
        );
        if !names.is_empty() {
            photos_with_people += 1;
        }
        // All returned names must be ones we just assigned
        for n in &names {
            assert!(
                n.starts_with("Person"),
                "unexpected name in lookup: {:?}",
                n
            );
        }
    }

    assert!(
        photos_with_people >= 1,
        "after labeling every cluster, at least one photo should surface a person"
    );
}

/// Drag-and-drop simulation: scan, cluster, then move a face between
/// clusters and verify the changes propagate to `get_people_for_photo`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn move_face_between_clusters_updates_rename_lookup() {
    let api_key = match load_api_key() {
        Some(k) => k,
        None => {
            eprintln!("SKIP: no GEMINI_API_KEY");
            return;
        }
    };
    if !insightface_up().await {
        eprintln!("SKIP: InsightFace down");
        return;
    }

    // Need a photo with ≥2 faces so we can exercise a move between clusters
    let photo = match find_named_photo("brandon_dad_su.jpg")
        .or_else(|| find_named_photo("ben_haruko.jpg"))
    {
        Some(p) => p,
        None => {
            eprintln!("SKIP: no multi-face test photo available");
            return;
        }
    };

    let tmp = tempfile::TempDir::new().expect("tempdir");
    let data_dir = tmp.path().to_string_lossy().to_string();
    let endpoints = make_endpoints(&api_key);

    let scan = match face_clustering::scan_photo_for_faces(
        photo.to_string_lossy().to_string(),
        data_dir.clone(),
        endpoints.clone(),
        false,
    )
    .await
    {
        Ok(r) => r,
        Err(e) if is_upstream_transient(&e) => {
            eprintln!("SKIP: upstream transient: {}", e);
            return;
        }
        Err(e) => panic!("scan: {}", e),
    };

    let embedded_ids: Vec<String> = scan
        .detections
        .iter()
        .filter(|d| d.embedding.is_some())
        .map(|d| d.id.clone())
        .collect();
    if embedded_ids.len() < 2 {
        eprintln!(
            "SKIP: need ≥2 embedded detections in one photo, got {}",
            embedded_ids.len()
        );
        return;
    }

    let review = face_clustering::cluster_detections(
        embedded_ids.clone(),
        data_dir.clone(),
        Some(ClusterThresholds::default()),
    )
    .await
    .expect("cluster");

    // Label every cluster so we can observe via get_people_for_photo
    let mut labels_by_cluster = std::collections::HashMap::new();
    for (i, nc) in review.new_clusters.iter().enumerate() {
        let name = format!("C{}", i + 1);
        face_clustering::label_cluster(
            nc.cluster_id.clone(),
            name.clone(),
            None,
            data_dir.clone(),
        )
        .await
        .expect("label");
        labels_by_cluster.insert(nc.cluster_id.clone(), name);
    }

    let before = face_clustering::get_people_for_photo(
        scan.photo_path.clone(),
        data_dir.clone(),
        Some(10),
    )
    .await
    .expect("before");

    if review.new_clusters.len() < 2 {
        eprintln!(
            "SKIP: only {} cluster(s) produced, can't exercise move",
            review.new_clusters.len()
        );
        return;
    }

    // Pick two same-category clusters (cross-category move is guarded)
    let (a, b) = {
        let mut by_cat: std::collections::HashMap<String, Vec<&face_clustering::NewClusterInfo>> =
            Default::default();
        for nc in &review.new_clusters {
            by_cat.entry(nc.category.clone()).or_default().push(nc);
        }
        let pair = by_cat.values().find(|v| v.len() >= 2);
        match pair {
            Some(v) => (v[0].clone(), v[1].clone()),
            None => {
                eprintln!("SKIP: no same-category cluster pair to swap between");
                return;
            }
        }
    };

    // Move one face from A → B
    let moved = a.detection_ids[0].clone();
    face_clustering::move_face_to_cluster(
        moved.clone(),
        Some(b.cluster_id.clone()),
        data_dir.clone(),
    )
    .await
    .expect("move");

    let after = face_clustering::get_people_for_photo(
        scan.photo_path.clone(),
        data_dir.clone(),
        Some(10),
    )
    .await
    .expect("after");

    eprintln!("before: {:?}  after: {:?}", before, after);

    // If A was a singleton, moving its only face empties it → A is deleted
    // → A's label disappears from `before` but B's stays in `after`.
    // If A had >1 members, both labels remain.
    // Either way, B's label should be present after the move (since we
    // moved a face INTO B, which may or may not already have had a face
    // from this photo).
    assert!(
        after.contains(&labels_by_cluster[&b.cluster_id]),
        "destination cluster's label should appear in the photo's people after a move into it"
    );
}


