//! Filename-hint bootstrap: for every photo in test_photos/, parse the
//! filename for known person names, then for each detection in that photo
//! find the best-matching labeled cluster (among the filename candidates)
//! and attach the detection to it.
//!
//! Purpose: establish the true ceiling of the cluster-based lookup path
//! under maximum labeling assistance. If the filename tells us "brandon.jpg"
//! contains Brandon, and a Brandon cluster exists, and a face was detected,
//! every one of those conditions should point the detection to the right
//! cluster. This tool makes that assignment explicit so the next accuracy
//! run answers "how well does lookup work when every detection is correctly
//! assigned?"
//!
//! Strategy per photo:
//!   1. Parse expected names from filename (split on `_`/space, match case-
//!      insensitively against labeled cluster labels)
//!   2. Candidates = labeled clusters whose label is in expected_names
//!   3. For each non-dismissed detection in the photo:
//!        best = argmax cosine(detection.emb, candidate.mean_or_member)
//!      If best exists and cosine >= MIN_COS, attach detection to that
//!      cluster. Also clear dismissed_at so a prior "Remove Group" doesn't
//!      block the assignment — the filename is authoritative here.
//!
//! Run (explicit — do NOT run as part of `cargo test`):
//!   cargo test --test face_filename_bootstrap --ignored -- --nocapture

use photo_rename_lib::services::face_clustering as fc;
use rusqlite::params;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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

fn parse_expected(filename: &str, library: &[String]) -> Vec<String> {
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let mut out = Vec::new();
    for part in stem.split(|c: char| c == '_' || c == ' ') {
        let part_l = part.to_lowercase();
        let normalized = part.replace('-', " ").to_lowercase();
        if let Some(f) = library.iter().find(|n| n.to_lowercase() == part_l) {
            if !out.contains(f) {
                out.push(f.clone());
            }
        } else if let Some(f) = library.iter().find(|n| n.to_lowercase() == normalized) {
            if !out.contains(f) {
                out.push(f.clone());
            }
        }
    }
    out
}

#[test]
#[ignore = "one-shot bootstrap; mutates live DB"]
fn bootstrap_assign_detections_by_filename_hints() {
    let repo = find_repo_root().expect("repo root");
    let test_dir = repo.join("test_photos");
    let data_dir_str = data_dir().to_string_lossy().to_string();

    let mut conn = fc::open_db(&data_dir_str).expect("open db");

    // Build: label -> Vec<Vec<f32>> of all available reference vectors per
    // labeled cluster (centroid + every member embedding). This mirrors the
    // max-over-members logic in match_to_existing_clusters.
    let mut label_to_cluster_id: HashMap<String, String> = HashMap::new();
    let mut cluster_vectors: HashMap<String, Vec<Vec<f32>>> = HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT id, label, centroid FROM clusters
                 WHERE label IS NOT NULL AND centroid IS NOT NULL",
            )
            .unwrap();
        for row in stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                ))
            })
            .unwrap()
            .flatten()
        {
            let (id, label, blob) = row;
            // First writer wins for the label→cluster_id map. If two
            // clusters share a label, we attach to the earliest-created
            // one (pre-unified by the v1 cleanup).
            label_to_cluster_id
                .entry(label.to_lowercase())
                .or_insert_with(|| id.clone());
            if let Some(v) = decode_embedding(&blob) {
                cluster_vectors.entry(id).or_default().push(v);
            }
        }
        let mut mem = conn
            .prepare(
                "SELECT c.id, d.embedding
                 FROM detections d JOIN clusters c ON c.id = d.cluster_id
                 WHERE c.label IS NOT NULL AND d.embedding IS NOT NULL",
            )
            .unwrap();
        for row in mem
            .query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
            })
            .unwrap()
            .flatten()
        {
            if let Some(v) = decode_embedding(&row.1) {
                cluster_vectors.entry(row.0).or_default().push(v);
            }
        }
    }
    let library_names: Vec<String> =
        label_to_cluster_id.keys().map(|s| s.to_string()).collect();
    // But parse_expected compares case-insensitively against display names;
    // we need the ORIGINAL-cased labels for the name set.
    let display_library: Vec<String> = {
        let mut names = std::collections::BTreeSet::new();
        let mut s = conn
            .prepare("SELECT DISTINCT label FROM clusters WHERE label IS NOT NULL")
            .unwrap();
        for r in s.query_map([], |r| r.get::<_, String>(0)).unwrap().flatten() {
            names.insert(r);
        }
        names.into_iter().collect()
    };

    eprintln!(
        "Library: {} labeled cluster(s), {} unique name(s)",
        label_to_cluster_id.len(),
        display_library.len()
    );
    let _ = library_names; // unused hint variable

    // No cosine threshold — the filename IS ground truth for this
    // bootstrap. Sanity floor at 0.0 to avoid assigning opposite-facing
    // vectors (negative cosine = pointing away).
    const MIN_COS: f32 = 0.0;
    let mut total_photos = 0usize;
    let mut total_detections = 0usize;
    let mut assigned = 0usize;
    let mut already_correct = 0usize;
    let mut no_candidate = 0usize;
    let mut below_threshold = 0usize;
    let mut cleared_dismissed = 0usize;

    let now = chrono::Utc::now().to_rfc3339();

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
        total_photos += 1;
        let filename = path.file_name().unwrap().to_string_lossy().to_string();
        let path_str = path.to_string_lossy().to_string();

        let expected = parse_expected(&filename, &display_library);
        if expected.is_empty() {
            continue; // no candidates
        }
        let candidate_cluster_ids: Vec<String> = expected
            .iter()
            .filter_map(|n| label_to_cluster_id.get(&n.to_lowercase()).cloned())
            .collect();
        if candidate_cluster_ids.is_empty() {
            continue;
        }

        // Load detections for this photo (including dismissed — the filename
        // overrides prior user dismissals for this bootstrap)
        let mut dets: Vec<(String, Vec<f32>, Option<String>, bool)> = Vec::new();
        let mut stmt = conn
            .prepare(
                "SELECT id, embedding, cluster_id,
                        CASE WHEN dismissed_at IS NULL THEN 0 ELSE 1 END AS dismissed
                 FROM detections
                 WHERE photo_path = ?1 AND embedding IS NOT NULL",
            )
            .unwrap();
        for row in stmt
            .query_map(params![path_str], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Vec<u8>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, i64>(3)? != 0,
                ))
            })
            .unwrap()
            .flatten()
        {
            if let Some(v) = decode_embedding(&row.1) {
                dets.push((row.0, v, row.2, row.3));
            }
        }

        // Build cosine matrix: dets × candidate_clusters. Then greedily
        // pick the highest-similarity (det, cluster) pair, assign, mark both
        // as used, repeat. This yields a one-to-one matching so a photo
        // with expected=[Brandon,Dad,Su] actually spreads its 3 detections
        // across the 3 clusters instead of all landing on the closest one.
        let n_dets = dets.len();
        let n_cands = candidate_cluster_ids.len();
        if n_dets == 0 || n_cands == 0 {
            total_detections += n_dets;
            continue;
        }
        let mut sim: Vec<Vec<f32>> = vec![vec![f32::NEG_INFINITY; n_cands]; n_dets];
        for (i, (_, emb, _, _)) in dets.iter().enumerate() {
            for (j, cid) in candidate_cluster_ids.iter().enumerate() {
                if let Some(vecs) = cluster_vectors.get(cid) {
                    let mut cmax = f32::NEG_INFINITY;
                    for v in vecs {
                        let s = cosine(emb, v);
                        if s > cmax {
                            cmax = s;
                        }
                    }
                    sim[i][j] = cmax;
                }
            }
        }

        let mut det_used = vec![false; n_dets];
        let mut cand_used = vec![false; n_cands];
        loop {
            let mut best: Option<(usize, usize, f32)> = None;
            for i in 0..n_dets {
                if det_used[i] {
                    continue;
                }
                for j in 0..n_cands {
                    if cand_used[j] {
                        continue;
                    }
                    let s = sim[i][j];
                    if s >= MIN_COS && best.as_ref().map(|(_, _, bs)| s > *bs).unwrap_or(true) {
                        best = Some((i, j, s));
                    }
                }
            }
            let Some((i, j, _)) = best else { break };
            det_used[i] = true;
            cand_used[j] = true;

            let (det_id, _, current_cluster_id, was_dismissed) = &dets[i];
            total_detections += 1;
            if current_cluster_id.as_deref() == Some(candidate_cluster_ids[j].as_str()) {
                already_correct += 1;
                continue;
            }
            conn.execute(
                "UPDATE detections
                 SET cluster_id = ?1, dismissed_at = NULL, synced_at = NULL
                 WHERE id = ?2",
                params![candidate_cluster_ids[j], det_id],
            )
            .unwrap();
            assigned += 1;
            if *was_dismissed {
                cleared_dismissed += 1;
            }
        }
        // Detections the matching loop didn't touch (more detections than
        // candidates — bystanders). Count them as no-candidate.
        for i in 0..n_dets {
            if !det_used[i] {
                total_detections += 1;
                no_candidate += 1;
            }
        }
        let _ = below_threshold; // reserved for future lower-bound reporting
    }

    // Rebuild member_counts + centroids for every touched cluster
    {
        let all_touched: Vec<String> = label_to_cluster_id.values().cloned().collect();
        let tx = conn.transaction().unwrap();
        let now_iso = now.clone();
        for cid in &all_touched {
            let total_members: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM detections WHERE cluster_id = ?1",
                    params![cid],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            // Recompute centroid from current members (keep centroid even if 0)
            let mut emb_stmt = tx
                .prepare(
                    "SELECT embedding FROM detections
                     WHERE cluster_id = ?1 AND embedding IS NOT NULL",
                )
                .unwrap();
            let mut sum: Option<Vec<f32>> = None;
            let mut n = 0u32;
            for row in emb_stmt
                .query_map(params![cid], |r| r.get::<_, Vec<u8>>(0))
                .unwrap()
                .flatten()
            {
                if let Some(v) = decode_embedding(&row) {
                    match sum {
                        None => {
                            sum = Some(v);
                        }
                        Some(ref mut acc) => {
                            for (a, b) in acc.iter_mut().zip(v.iter()) {
                                *a += *b;
                            }
                        }
                    }
                    n += 1;
                }
            }
            let centroid_blob: Option<Vec<u8>> = sum.and_then(|mut v| {
                if n == 0 {
                    return None;
                }
                let nf = n as f32;
                for x in v.iter_mut() {
                    *x /= nf;
                }
                // L2 normalize
                let mag: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
                if mag > 0.0 {
                    for x in v.iter_mut() {
                        *x /= mag;
                    }
                }
                let mut out = Vec::with_capacity(v.len() * 4);
                for f in v {
                    out.extend_from_slice(&f.to_le_bytes());
                }
                Some(out)
            });
            drop(emb_stmt);
            tx.execute(
                "UPDATE clusters
                 SET member_count = ?1, centroid = COALESCE(?2, centroid),
                     updated_at = ?3, synced_at = NULL
                 WHERE id = ?4",
                params![total_members, centroid_blob, now_iso, cid],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }

    eprintln!("\n=== FILENAME-HINT BOOTSTRAP SUMMARY ===");
    eprintln!("Photos examined:       {}", total_photos);
    eprintln!("Detections considered: {}", total_detections);
    eprintln!("Assigned (moved):      {}", assigned);
    eprintln!("...of which un-dismissed: {}", cleared_dismissed);
    eprintln!("Already correct:       {}", already_correct);
    eprintln!("No candidate cluster:  {}", no_candidate);
    eprintln!("Below cos {}:          {}", MIN_COS, below_threshold);
}
