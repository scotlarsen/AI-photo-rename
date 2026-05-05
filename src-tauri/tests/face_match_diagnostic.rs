//! Diagnostic: for every labeled face name that the accuracy test expected
//! but missed, report the best cosine similarity between each detection in
//! that photo and the labeled cluster centroid for the missed name. Tells
//! us whether the 0.55 match threshold is the bottleneck or whether the
//! embeddings themselves don't line up.
//!
//! Writes `test_photos/results_diagnostic.txt`.
//!
//! Run: cargo test --test face_match_diagnostic -- --nocapture --test-threads=1

use photo_rename_lib::services::face_clustering as fc;
use rusqlite::{params, Connection};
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

fn decode_embedding(bytes: &[u8]) -> Option<Vec<f32>> {
    if bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4);
    for chunk in bytes.chunks_exact(4) {
        let arr: [u8; 4] = chunk.try_into().ok()?;
        out.push(f32::from_le_bytes(arr));
    }
    Some(out)
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0f32;
    let mut na = 0.0f32;
    let mut nb = 0.0f32;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    let denom = na.sqrt() * nb.sqrt();
    if denom == 0.0 {
        0.0
    } else {
        dot / denom
    }
}

fn load_library_names(conn: &Connection) -> Vec<String> {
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
    let mut stmt = conn
        .prepare("SELECT DISTINCT label FROM clusters WHERE label IS NOT NULL")
        .unwrap();
    for r in stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .flatten()
    {
        if !r.trim().is_empty() {
            names.insert(r);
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

#[test]
fn face_match_diagnostic() {
    let repo = match find_repo_root() {
        Some(r) => r,
        None => {
            eprintln!("SKIP: no repo root");
            return;
        }
    };
    let data_dir_str = data_dir().to_string_lossy().to_string();
    let conn = match fc::open_db(&data_dir_str) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("SKIP: open_db: {}", e);
            return;
        }
    };
    let library_names = load_library_names(&conn);
    eprintln!("Library names: {}", library_names.len());

    // Build: name -> Vec<Vec<f32>> with every labeled cluster's member
    // embedding AND the cluster centroid (as a synthetic "member"). Matching
    // uses max cosine over all of these, which is what production does after
    // the max-over-members fix.
    let mut label_vectors: std::collections::HashMap<String, Vec<Vec<f32>>> =
        Default::default();

    // (1) centroids (useful for labeled clusters that have no detection rows)
    let mut cent_stmt = conn
        .prepare("SELECT label, centroid FROM clusters WHERE label IS NOT NULL AND centroid IS NOT NULL")
        .unwrap();
    for row in cent_stmt
        .query_map([], |r| {
            let label: String = r.get(0)?;
            let blob: Vec<u8> = r.get(1)?;
            Ok((label, blob))
        })
        .unwrap()
        .flatten()
    {
        let (label, blob) = row;
        if let Some(v) = decode_embedding(&blob) {
            label_vectors.entry(label.to_lowercase()).or_default().push(v);
        }
    }

    // (2) actual member embeddings of every labeled cluster
    let mut mem_stmt = conn
        .prepare(
            "SELECT c.label, d.embedding
             FROM detections d JOIN clusters c ON c.id = d.cluster_id
             WHERE c.label IS NOT NULL AND d.embedding IS NOT NULL",
        )
        .unwrap();
    for row in mem_stmt
        .query_map([], |r| {
            let label: String = r.get(0)?;
            let blob: Vec<u8> = r.get(1)?;
            Ok((label, blob))
        })
        .unwrap()
        .flatten()
    {
        let (label, blob) = row;
        if let Some(v) = decode_embedding(&blob) {
            label_vectors.entry(label.to_lowercase()).or_default().push(v);
        }
    }

    // Walk test_photos, analyze each
    let test_dir = repo.join("test_photos");
    let mut rows: Vec<String> = Vec::new();
    let mut totals = (0usize, 0usize, 0usize, 0usize); // (expected, detected, would_match_055, would_match_045)
    let mut by_name: std::collections::BTreeMap<String, (usize, usize, Vec<f32>)> =
        Default::default();

    for entry in std::fs::read_dir(&test_dir).unwrap().flatten() {
        let path = entry.path();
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
            continue;
        }

        // Get all embeddings from DB for this photo
        let photo_path_str = path.to_string_lossy().to_string();
        let mut dets: Vec<(String, Vec<f32>, Option<String>)> = Vec::new(); // (det_id, emb, matched_label)
        let mut st = conn
            .prepare(
                "SELECT d.id, d.embedding, c.label
                 FROM detections d LEFT JOIN clusters c ON c.id = d.cluster_id
                 WHERE d.photo_path = ?1 AND d.embedding IS NOT NULL",
            )
            .unwrap();
        for r in st
            .query_map(params![photo_path_str], |r| {
                let id: String = r.get(0)?;
                let blob: Vec<u8> = r.get(1)?;
                let lbl: Option<String> = r.get(2)?;
                Ok((id, blob, lbl))
            })
            .unwrap()
            .flatten()
        {
            if let Some(v) = decode_embedding(&r.1) {
                dets.push((r.0, v, r.2));
            }
        }

        for name in &expected {
            totals.0 += 1;
            let entry = by_name.entry(name.clone()).or_insert((0, 0, Vec::new()));
            entry.0 += 1; // expected count

            let vectors = match label_vectors.get(&name.to_lowercase()) {
                Some(c) => c,
                None => {
                    rows.push(format!(
                        "{:50} name={:15} NO_LIBRARY_VECTORS",
                        filename, name
                    ));
                    continue;
                }
            };

            if dets.is_empty() {
                rows.push(format!(
                    "{:50} name={:15} NO_DETECTIONS (scan failed or no face found)",
                    filename, name
                ));
                continue;
            }

            totals.1 += 1;

            // Best cosine over all (detection, library_vector) pairs for this name.
            let mut best_sim = -1.0f32;
            let mut best_det = String::new();
            for (det_id, emb, _) in &dets {
                for cent in vectors {
                    let s = cosine(emb, cent);
                    if s > best_sim {
                        best_sim = s;
                        best_det = det_id.clone();
                    }
                }
            }

            entry.2.push(best_sim);
            if best_sim >= 0.55 {
                totals.2 += 1;
                entry.1 += 1;
            }
            if best_sim >= 0.45 {
                totals.3 += 1;
            }

            let tag = if best_sim >= 0.55 {
                "MATCH@055"
            } else if best_sim >= 0.45 {
                "WOULD@045"
            } else if best_sim >= 0.35 {
                "WOULD@035"
            } else {
                "TOO_FAR"
            };
            rows.push(format!(
                "{:50} name={:15} best_cos={:.3} det={} {}",
                filename,
                name,
                best_sim,
                &best_det[..8.min(best_det.len())],
                tag
            ));
        }
    }

    rows.sort();

    let mut out = String::new();
    out.push_str("=== DIAGNOSTIC: per-expected-name cosine to labeled centroid ===\n\n");
    for r in &rows {
        out.push_str(r);
        out.push('\n');
    }
    out.push_str("\n=== SUMMARY ===\n");
    out.push_str(&format!("Expected face identifications:      {}\n", totals.0));
    out.push_str(&format!("...of which had detections in DB:    {}\n", totals.1));
    out.push_str(&format!(
        "...of which would match @ 0.55:      {} ({:.1}%)\n",
        totals.2,
        100.0 * totals.2 as f64 / totals.0.max(1) as f64
    ));
    out.push_str(&format!(
        "...of which would match @ 0.45:      {} ({:.1}%)\n",
        totals.3,
        100.0 * totals.3 as f64 / totals.0.max(1) as f64
    ));
    out.push_str("\n=== PER-NAME BREAKDOWN ===\n");
    out.push_str("name                   expected  matched@0.55  avg_best_cos  min  max\n");
    for (name, (exp, matched, sims)) in &by_name {
        let avg = if sims.is_empty() {
            0.0
        } else {
            sims.iter().sum::<f32>() / sims.len() as f32
        };
        let mn = sims.iter().cloned().fold(f32::INFINITY, f32::min);
        let mx = sims.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
        out.push_str(&format!(
            "{:22} {:8}  {:11}  {:12.3}  {:.3}  {:.3}\n",
            name, exp, matched, avg, mn, mx
        ));
    }
    eprintln!("{}", out);

    let path = repo.join("test_photos").join("results_diagnostic.txt");
    std::fs::write(&path, out).unwrap();
    eprintln!("Wrote {}", path.display());
}
