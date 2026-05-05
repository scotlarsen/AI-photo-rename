//! Force-rescan every test_photo that has zero embedded detections.
//!
//! Background: `scan_photo_for_faces` is idempotent via the UNIQUE
//! (photo_hash, bbox) constraint — if detections already exist, it
//! short-circuits. But a photo that was scanned while Gemini was 503'ing
//! (before the retry logic landed) may have cached as "scanned, 0 faces"
//! and never gets retried. This test bypasses the cache with force=true
//! and uses the new 503 retry/backoff in face_recognition.rs.
//!
//! Target set: test_photos with expected names in filename AND no embedded
//! detection in the DB. We skip photos that legitimately have no faces
//! (filename contains no library name) so we don't waste Gemini calls on
//! landscapes and objects.
//!
//! Run (ignored by default — makes Gemini calls and mutates live DB):
//!   cargo test --test face_force_rescan_missed -- --ignored --nocapture

use photo_rename_lib::services::face_clustering::{self as fc, ScanEndpoints};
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

fn data_dir() -> PathBuf {
    dirs::data_dir()
        .map(|d| d.join("com.scotlarsen.photo-rename"))
        .expect("data dir")
}

async fn insightface_up() -> bool {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(3))
        .build()
        .unwrap()
        .get("http://localhost:18081/health")
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

fn library_names(data_dir_str: &str) -> Vec<String> {
    let conn = match fc::open_db(data_dir_str) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let mut out: std::collections::BTreeSet<String> = Default::default();
    if let Ok(mut s) =
        conn.prepare("SELECT DISTINCT label FROM clusters WHERE label IS NOT NULL")
    {
        for r in s.query_map([], |r| r.get::<_, String>(0)).unwrap().flatten() {
            if !r.trim().is_empty() {
                out.insert(r);
            }
        }
    }
    out.into_iter().collect()
}

fn parse_has_known_name(filename: &str, library: &[String]) -> bool {
    !parse_expected_names(filename, library).is_empty()
}

fn parse_expected_names(filename: &str, library: &[String]) -> Vec<String> {
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let mut out: Vec<String> = Vec::new();
    for part in stem.split(|c: char| c == '_' || c == ' ') {
        let pl = part.to_lowercase();
        let normalized = part.replace('-', " ").to_lowercase();
        if let Some(n) = library
            .iter()
            .find(|n| n.to_lowercase() == pl || n.to_lowercase() == normalized)
        {
            if !out.contains(n) {
                out.push(n.clone());
            }
        }
    }
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "live Gemini calls; run explicitly"]
async fn force_rescan_missed_photos() {
    let repo = find_repo_root().expect("repo root");
    load_dotenv(&repo);
    let api_key = std::env::var("VITE_GEMINI_API_KEY")
        .or_else(|_| std::env::var("GEMINI_API_KEY"))
        .expect("GEMINI key");

    if !insightface_up().await {
        eprintln!("SKIP: InsightFace not reachable");
        return;
    }

    let test_dir = repo.join("test_photos");
    let data_dir_str = data_dir().to_string_lossy().to_string();
    let lib = library_names(&data_dir_str);
    if lib.is_empty() {
        eprintln!("SKIP: no labeled clusters in DB");
        return;
    }

    // Find test_photos where the detection count falls short of the number
    // of library-named people implied by the filename. Catches:
    //   (a) zero-detection photos (scan previously returned empty)
    //   (b) partial-detection photos (Gemini found 1 in a 2-face photo)
    let conn = fc::open_db(&data_dir_str).expect("open db");
    let mut dets_per_photo: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT photo_path, COUNT(*) FROM detections
                 WHERE embedding IS NOT NULL AND photo_path LIKE '%test_photos%'
                 GROUP BY photo_path",
            )
            .unwrap();
        for r in stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .unwrap()
            .flatten()
        {
            dets_per_photo.insert(r.0, r.1 as usize);
        }
    }
    drop(conn);

    let endpoints = ScanEndpoints {
        gemini_api_endpoint: format!(
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key={}",
            api_key
        ),
        insightface_endpoint: "http://localhost:18081".to_string(),
        min_face_fraction: None,
    };

    let mut targets: Vec<PathBuf> = Vec::new();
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
        let expected = parse_expected_names(&filename, &lib);
        if expected.is_empty() {
            continue;
        }
        let path_str = path.to_string_lossy().to_string();
        let current_dets = dets_per_photo.get(&path_str).copied().unwrap_or(0);
        if current_dets >= expected.len() {
            continue; // already enough detections
        }
        targets.push(path);
    }

    eprintln!(
        "\n=== Force-rescan targets: {} photo(s) with fewer detections than expected names ===\n",
        targets.len()
    );
    for p in &targets {
        eprintln!("  {}", p.file_name().unwrap().to_string_lossy());
    }
    eprintln!();

    let mut ok = 0usize;
    let mut zero_faces = 0usize;
    let mut errors = 0usize;
    let mut new_detections = 0usize;
    let started = std::time::Instant::now();

    for path in &targets {
        let path_str = path.to_string_lossy().to_string();
        match fc::scan_photo_for_faces(
            path_str.clone(),
            data_dir_str.clone(),
            endpoints.clone(),
            true, // force — bypass cache
        )
        .await
        {
            Ok(res) => {
                let with_emb = res
                    .detections
                    .iter()
                    .filter(|d| d.embedding.is_some())
                    .count();
                new_detections += with_emb;
                if with_emb == 0 {
                    zero_faces += 1;
                    eprintln!(
                        "  zero-faces: {}",
                        path.file_name().unwrap().to_string_lossy()
                    );
                } else {
                    ok += 1;
                    eprintln!(
                        "  ok ({} face{}): {}",
                        with_emb,
                        if with_emb == 1 { "" } else { "s" },
                        path.file_name().unwrap().to_string_lossy()
                    );
                }
            }
            Err(e) => {
                errors += 1;
                eprintln!(
                    "  ERROR {}: {}",
                    path.file_name().unwrap().to_string_lossy(),
                    e
                );
            }
        }
    }

    eprintln!("\n=== FORCE-RESCAN SUMMARY ===");
    eprintln!("Targets:            {}", targets.len());
    eprintln!("Succeeded w/faces:  {}", ok);
    eprintln!("Gemini returned 0:  {} (genuine misses)", zero_faces);
    eprintln!("Errored out:        {}", errors);
    eprintln!("New detections:     {}", new_detections);
    eprintln!("Elapsed:            {:.1}s", started.elapsed().as_secs_f64());
}
