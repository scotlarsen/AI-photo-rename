//! Face clustering — cluster-first face recognition workflow.
//!
//! This module owns the SQLite-backed store for face detections and clusters,
//! which are the source of truth (locally) for cross-photo face grouping.
//!
//! Design: see docs/facial_recognition.md
//!
//! The legacy `face_library/manifest.json` remains the source of truth for
//! *labeled* people (FaceEntry rows). On first open of the clusters DB we
//! seed `clusters` with one row per distinct `person_id` in the manifest so
//! existing work carries over.
//!
//! Milestones landed:
//!   1. Schema, open/init, embedding codec, photo_hash, manifest seed
//!   2. scan_photo_for_faces — detect + embed + persist, idempotent by photo_hash
//!
//! Scan/cluster CRUD and the review UI land in subsequent milestones.

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};

use super::face_recognition::{DetectedFace, FaceCategory, FaceEntry};

// ===== Paths =====

fn clusters_db_path(data_dir: &str) -> PathBuf {
    Path::new(data_dir).join("face_library").join("clusters.db")
}

/// Persistent directory for face crops owned by the clustering DB.
/// Kept separate from ad-hoc `detect_faces` output dirs so we can clean up
/// by photo_hash on force-rescan without touching unrelated files.
fn detection_crops_dir(data_dir: &str) -> PathBuf {
    Path::new(data_dir)
        .join("face_library")
        .join("detection_crops")
}

// ===== Types (mirror the SQLite rows) =====

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceDetection {
    pub id: String,
    pub photo_hash: String,
    /// Local-only, not synced to cloud
    pub photo_path: String,
    pub bbox: [f64; 4],
    pub crop_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub embedding: Option<Vec<f32>>,
    pub category: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cluster_id: Option<String>,
    pub detected_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub synced_at: Option<String>,
    /// base64 data URL of the crop image. Populated on responses going to the
    /// frontend (scan results, cache hits) so the UI can render thumbnails
    /// without depending on Tauri's asset protocol, which is flaky in dev.
    /// Not persisted — always derived from `crop_path` at read time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceCluster {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person_id: Option<String>,
    pub category: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub centroid: Option<Vec<f32>>,
    pub member_count: i64,
    pub created_at: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub synced_at: Option<String>,
}

// ===== Embedding <-> BLOB codec =====

/// Encode a 512-d f32 embedding as little-endian bytes (2048 bytes).
pub(crate) fn encode_embedding(embedding: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(embedding.len() * 4);
    for &f in embedding {
        out.extend_from_slice(&f.to_le_bytes());
    }
    out
}

/// Decode little-endian f32 bytes back into an embedding vector.
/// Returns None if the byte length is not a multiple of 4.
pub(crate) fn decode_embedding(bytes: &[u8]) -> Option<Vec<f32>> {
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

// ===== Photo hashing =====

/// Compute a stable content hash for a photo file using xxHash3 (64-bit).
///
/// Chosen over SHA-256 because collision resistance isn't security-critical
/// here — we're joining a user's own photos to their own face metadata.
/// xxHash3 is ~1 GB/s, so hashing is essentially free next to a Gemini call.
pub fn compute_photo_hash_from_path(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path)
        .map_err(|e| format!("Failed to open {}: {}", path.display(), e))?;

    let mut hasher = xxhash_rust::xxh3::Xxh3::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buffer)
            .map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Ok(format!("{:016x}", hasher.digest()))
}

/// Tauri command: hash a photo on disk. Returns a 16-char hex string.
#[tauri::command]
pub async fn compute_photo_hash(file_path: String) -> Result<String, String> {
    let path = PathBuf::from(&file_path);
    tokio::task::spawn_blocking(move || compute_photo_hash_from_path(&path))
        .await
        .map_err(|e| format!("hash task join error: {}", e))?
}

// ===== Connection / schema =====

/// Current schema version. Bump and add a branch in `migrate()` on changes.
const SCHEMA_VERSION: u32 = 2;

/// Open (creating if needed) the clusters database for this user data dir.
/// Applies schema migrations and seeds clusters from the face library manifest
/// on first open.
pub fn open_db(data_dir: &str) -> Result<Connection, String> {
    let path = clusters_db_path(data_dir);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create clusters db dir: {}", e))?;
    }

    let conn = Connection::open(&path)
        .map_err(|e| format!("Failed to open clusters db: {}", e))?;

    // Reasonable SQLite defaults for a desktop app
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;",
    )
    .map_err(|e| format!("Failed to set pragmas: {}", e))?;

    let current: u32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| format!("Failed to read schema version: {}", e))?;

    if current < SCHEMA_VERSION {
        migrate(&conn, current)?;
        let seeded = seed_from_manifest_if_empty(&conn, data_dir)?;
        if seeded > 0 {
            log::info!(
                "[clusters] Seeded {} cluster(s) from existing face library manifest",
                seeded
            );
        }
    }

    Ok(conn)
}

fn migrate(conn: &Connection, from: u32) -> Result<(), String> {
    if from < 1 {
        conn.execute_batch(SCHEMA_V1)
            .map_err(|e| format!("Failed to apply schema v1: {}", e))?;
    }
    if from < 2 {
        // v2: track explicit user dismissals so a detached detection doesn't
        // get resurrected into a new cluster on the next scan / re-cluster
        // pass. NULL = not dismissed, timestamp = user rejected this face.
        conn.execute_batch(SCHEMA_V2)
            .map_err(|e| format!("Failed to apply schema v2: {}", e))?;
    }
    conn.execute(&format!("PRAGMA user_version = {}", SCHEMA_VERSION), [])
        .map_err(|e| format!("Failed to set schema version: {}", e))?;
    Ok(())
}

const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS clusters (
    id            TEXT PRIMARY KEY,
    label         TEXT,
    person_id     TEXT,
    category      TEXT NOT NULL,
    centroid      BLOB,
    member_count  INTEGER NOT NULL DEFAULT 0,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    synced_at     TEXT
);

CREATE TABLE IF NOT EXISTS detections (
    id           TEXT PRIMARY KEY,
    photo_hash   TEXT NOT NULL,
    photo_path   TEXT NOT NULL,
    bbox_x       REAL NOT NULL,
    bbox_y       REAL NOT NULL,
    bbox_w       REAL NOT NULL,
    bbox_h       REAL NOT NULL,
    crop_path    TEXT NOT NULL,
    embedding    BLOB,
    category     TEXT NOT NULL,
    cluster_id   TEXT REFERENCES clusters(id) ON DELETE SET NULL,
    detected_at  TEXT NOT NULL,
    synced_at    TEXT,
    UNIQUE(photo_hash, bbox_x, bbox_y, bbox_w, bbox_h)
);

CREATE INDEX IF NOT EXISTS idx_detections_photo_path ON detections(photo_path);
CREATE INDEX IF NOT EXISTS idx_detections_photo_hash ON detections(photo_hash);
CREATE INDEX IF NOT EXISTS idx_detections_cluster    ON detections(cluster_id);
CREATE INDEX IF NOT EXISTS idx_detections_dirty      ON detections(synced_at);
CREATE INDEX IF NOT EXISTS idx_clusters_person       ON clusters(person_id);
"#;

/// v2 adds dismissed_at to detections. A timestamp in this column means the
/// user explicitly rejected the face (singleton or via Remove Group). Both
/// clustering and rename lookup skip dismissed rows. Accuracy tests subtract
/// dismissed detections from a photo's expected-name count so a rejected
/// face doesn't register as a miss.
const SCHEMA_V2: &str = r#"
ALTER TABLE detections ADD COLUMN dismissed_at TEXT;
CREATE INDEX IF NOT EXISTS idx_detections_dismissed ON detections(dismissed_at);
"#;

// ===== Seeding from existing manifest =====

/// If the clusters table is empty, build one cluster per distinct `person_id`
/// in the existing face library manifest. Centroid = mean of member embeddings
/// (normalized). Returns the number of clusters created.
fn seed_from_manifest_if_empty(conn: &Connection, data_dir: &str) -> Result<usize, String> {
    let existing: i64 = conn
        .query_row("SELECT COUNT(*) FROM clusters", [], |r| r.get(0))
        .map_err(|e| format!("Failed to count clusters: {}", e))?;
    if existing > 0 {
        return Ok(0);
    }

    let library = match super::face_recognition::load_library_for_seed(data_dir) {
        Ok(lib) => lib,
        Err(e) => {
            log::warn!(
                "[clusters] Skipping seed — could not load face library: {}",
                e
            );
            return Ok(0);
        }
    };

    // Group faces by person_id. Faces without a person_id are skipped at this
    // stage — they'll flow naturally through future scans.
    let mut groups: std::collections::HashMap<String, (Option<String>, Option<FaceCategory>, Vec<FaceEntry>)> =
        std::collections::HashMap::new();
    for face in &library.faces {
        let pid = match &face.person_id {
            Some(p) => p.clone(),
            None => continue,
        };
        let entry = groups
            .entry(pid)
            .or_insert_with(|| (Some(face.name.clone()), face.category.clone(), Vec::new()));
        // Prefer the first non-empty name we saw
        if entry.0.as_deref().map(|s| s.is_empty()).unwrap_or(true) {
            entry.0 = Some(face.name.clone());
        }
        if entry.1.is_none() {
            entry.1 = face.category.clone();
        }
        entry.2.push(face.clone());
    }

    let now = Utc::now().to_rfc3339();
    let mut created = 0usize;

    for (person_id, (label, category, members)) in groups {
        let centroid_bytes = compute_mean_embedding(&members).map(|v| encode_embedding(&v));
        let cluster_id = uuid::Uuid::new_v4().to_string();
        let category_str = match category {
            Some(FaceCategory::Male) => "male",
            Some(FaceCategory::Female) => "female",
            Some(FaceCategory::Pet) => "pet",
            None => "male", // best-effort default; the cluster is already labeled so category is informational
        };

        conn.execute(
            "INSERT INTO clusters
                (id, label, person_id, category, centroid, member_count, created_at, updated_at, synced_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL)",
            params![
                cluster_id,
                label,
                person_id,
                category_str,
                centroid_bytes,
                members.len() as i64,
                now,
                now,
            ],
        )
        .map_err(|e| format!("Failed to seed cluster: {}", e))?;
        created += 1;
    }

    Ok(created)
}

/// Normalized mean of all available embeddings. Returns None if no member has
/// an embedding yet.
fn compute_mean_embedding(members: &[FaceEntry]) -> Option<Vec<f32>> {
    let mut sum: Vec<f32> = Vec::new();
    let mut n = 0usize;
    for m in members {
        let Some(emb) = &m.embedding else { continue };
        if sum.is_empty() {
            sum = vec![0.0; emb.len()];
        }
        if sum.len() != emb.len() {
            continue;
        }
        for (s, &v) in sum.iter_mut().zip(emb.iter()) {
            *s += v;
        }
        n += 1;
    }
    if n == 0 {
        return None;
    }
    let inv = 1.0 / n as f32;
    for s in sum.iter_mut() {
        *s *= inv;
    }
    // L2 normalize
    let norm: f32 = sum.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 0.0 {
        for s in sum.iter_mut() {
            *s /= norm;
        }
    }
    Some(sum)
}

// ===== Data URL helper =====

/// Read a crop file and return a base64 JPEG data URL for UI rendering.
/// Returns None (not an empty string) when the read fails so the frontend
/// can show a clear missing-image state.
fn crop_file_to_data_url(path: &str) -> Option<String> {
    use base64::Engine;
    match std::fs::read(path) {
        Ok(bytes) => {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
            Some(format!("data:image/jpeg;base64,{}", b64))
        }
        Err(e) => {
            log::warn!(
                "[clusters] Failed to read crop file for data URL '{}': {}",
                path,
                e
            );
            None
        }
    }
}

/// Attach data_urls to each detection by reading its crop file. Mutates in
/// place so we don't allocate a new Vec.
fn attach_data_urls(dets: &mut [FaceDetection]) {
    for d in dets.iter_mut() {
        if d.data_url.is_none() {
            d.data_url = crop_file_to_data_url(&d.crop_path);
        }
    }
}

// ===== Detection CRUD =====

/// Round bbox coordinates to 4 decimals for stable dedupe keys across scans.
/// Gemini returns slightly-different floats for the same face run-to-run.
fn round_bbox(bbox: &[f64; 4]) -> [f64; 4] {
    let r = |x: f64| (x * 10_000.0).round() / 10_000.0;
    [r(bbox[0]), r(bbox[1]), r(bbox[2]), r(bbox[3])]
}

/// Insert a detection row. Returns Ok(true) if inserted, Ok(false) if a row
/// with the same `(photo_hash, bbox)` already exists and we left it alone.
pub fn insert_detection(
    conn: &Connection,
    det: &FaceDetection,
) -> Result<bool, String> {
    let [x, y, w, h] = round_bbox(&det.bbox);
    let embedding_blob = det.embedding.as_ref().map(|e| encode_embedding(e));

    let affected = conn
        .execute(
            "INSERT OR IGNORE INTO detections
                (id, photo_hash, photo_path, bbox_x, bbox_y, bbox_w, bbox_h,
                 crop_path, embedding, category, cluster_id, detected_at, synced_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, NULL)",
            params![
                det.id,
                det.photo_hash,
                det.photo_path,
                x,
                y,
                w,
                h,
                det.crop_path,
                embedding_blob,
                det.category,
                det.cluster_id,
                det.detected_at,
            ],
        )
        .map_err(|e| format!("Failed to insert detection: {}", e))?;
    Ok(affected > 0)
}

/// List all detections for a given photo_hash.
pub fn detections_for_hash(
    conn: &Connection,
    photo_hash: &str,
) -> Result<Vec<FaceDetection>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, photo_hash, photo_path, bbox_x, bbox_y, bbox_w, bbox_h,
                    crop_path, embedding, category, cluster_id, detected_at, synced_at
             FROM detections WHERE photo_hash = ?1 ORDER BY detected_at",
        )
        .map_err(|e| format!("Failed to prepare detections query: {}", e))?;

    let rows = stmt
        .query_map(params![photo_hash], |r| {
            let emb_bytes: Option<Vec<u8>> = r.get(8)?;
            Ok(FaceDetection {
                id: r.get(0)?,
                photo_hash: r.get(1)?,
                photo_path: r.get(2)?,
                bbox: [r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?],
                crop_path: r.get(7)?,
                embedding: emb_bytes.and_then(|b| decode_embedding(&b)),
                category: r.get(9)?,
                cluster_id: r.get(10)?,
                detected_at: r.get(11)?,
                synced_at: r.get(12)?,
                data_url: None,
            })
        })
        .map_err(|e| format!("Failed to query detections: {}", e))?;

    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| format!("Row decode error: {}", e))?);
    }
    Ok(out)
}

/// Delete all detections for a photo_hash and remove their crop files.
/// Used on force-rescan so we don't orphan disk files.
pub fn delete_detections_for_hash(
    conn: &Connection,
    photo_hash: &str,
) -> Result<usize, String> {
    // Collect crop paths first so we can unlink files after the DB delete.
    let existing = detections_for_hash(conn, photo_hash)?;
    let n = conn
        .execute(
            "DELETE FROM detections WHERE photo_hash = ?1",
            params![photo_hash],
        )
        .map_err(|e| format!("Failed to delete detections: {}", e))?;
    for det in existing {
        let _ = std::fs::remove_file(&det.crop_path);
    }
    Ok(n)
}

// ===== Scan pipeline =====

/// Faces whose larger bbox dimension (as a fraction of the image) is below
/// this threshold are dropped during clustering scans. Tiny faces are
/// typically background people in group/landscape shots — not useful for
/// labeling. Override per-scan via `ScanEndpoints.min_face_fraction`.
const DEFAULT_MIN_FACE_FRACTION: f64 = 0.08;

/// InsightFace detection probability below which we drop the detection.
/// Filters false positives (non-face crops that Gemini mislabeled as faces
/// and InsightFace found a face-like pattern with low confidence).
const MIN_INSIGHTFACE_CONFIDENCE: f64 = 0.5;

/// Endpoints used by the scan. Separated into a struct so callers don't have
/// to juggle two strings and so tests can substitute defaults cleanly.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanEndpoints {
    /// Full Gemini generate-content URL (the face detection API).
    pub gemini_api_endpoint: String,
    /// InsightFace base URL (e.g. <http://localhost:18081>).
    #[serde(default = "default_insightface_endpoint")]
    pub insightface_endpoint: String,
    /// Minimum face bbox fraction (0.0–1.0) of the image's dimension. Faces
    /// smaller than this are dropped before embedding. Default 0.08 (8%).
    #[serde(default)]
    pub min_face_fraction: Option<f64>,
}

fn default_insightface_endpoint() -> String {
    super::face_embedding::DEFAULT_ENDPOINT.to_string()
}

/// Outcome of scanning a single photo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanPhotoResult {
    pub photo_path: String,
    pub photo_hash: String,
    pub detections: Vec<FaceDetection>,
    /// True when detections were already persisted for this photo_hash and
    /// `force` was false — no API calls were made.
    pub from_cache: bool,
}

/// Scan ONE photo: compute hash, detect faces via Gemini, embed each crop via
/// InsightFace, persist rows. Idempotent: if detections already exist for the
/// photo's content hash and `force` is false, returns them from the DB.
///
/// Concurrency is the caller's responsibility — run this in parallel from the
/// frontend or from `scan_photos_for_faces_batch` below.
#[tauri::command]
pub async fn scan_photo_for_faces(
    file_path: String,
    data_dir: String,
    endpoints: ScanEndpoints,
    force: bool,
) -> Result<ScanPhotoResult, String> {
    // 1. Hash the source file. Blocking, spawn off the executor.
    let hash_path = PathBuf::from(&file_path);
    let photo_hash = tokio::task::spawn_blocking(move || compute_photo_hash_from_path(&hash_path))
        .await
        .map_err(|e| format!("hash task join: {}", e))??;

    // 2. Cache check (unless force).
    if !force {
        let data_dir_for_check = data_dir.clone();
        let hash_for_check = photo_hash.clone();
        let cached = tokio::task::spawn_blocking(move || -> Result<Vec<FaceDetection>, String> {
            let conn = open_db(&data_dir_for_check)?;
            detections_for_hash(&conn, &hash_for_check)
        })
        .await
        .map_err(|e| format!("cache check task join: {}", e))??;
        if !cached.is_empty() {
            let mut detections = cached;
            attach_data_urls(&mut detections);
            return Ok(ScanPhotoResult {
                photo_path: file_path,
                photo_hash,
                detections,
                from_cache: true,
            });
        }
    } else {
        // Clear stale rows + crop files for this hash before re-scanning.
        let data_dir_for_clear = data_dir.clone();
        let hash_for_clear = photo_hash.clone();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let conn = open_db(&data_dir_for_clear)?;
            delete_detections_for_hash(&conn, &hash_for_clear)?;
            Ok(())
        })
        .await
        .map_err(|e| format!("clear task join: {}", e))??;
    }

    // 3. Ensure the persistent crops directory exists.
    let crops_dir = detection_crops_dir(&data_dir);
    std::fs::create_dir_all(&crops_dir)
        .map_err(|e| format!("Failed to create crops dir: {}", e))?;
    let crops_dir_str = crops_dir.to_string_lossy().to_string();

    // 4. Detect faces (Gemini). Writes crop files into `crops_dir`.
    let all_detected: Vec<DetectedFace> = super::face_recognition::detect_faces(
        file_path.clone(),
        endpoints.gemini_api_endpoint.clone(),
        crops_dir_str,
    )
    .await?;

    // 4b. Filter out tiny background faces before embedding (expensive).
    // The tiny-face filter exists to drop bystanders in crowded shots, but
    // applying it to sparse photos also drops legitimate subjects in
    // full-body / environmental portraits (e.g. someone standing in a
    // hallway, where the face is genuinely only 3-5% of the frame).
    // Policy: if the photo has ≤ 3 detected faces, keep them all — at that
    // count they're almost certainly the subjects. Above that, apply the
    // threshold to trim bystanders from crowd shots.
    let min_frac = endpoints.min_face_fraction.unwrap_or(DEFAULT_MIN_FACE_FRACTION);
    let skip_size_filter = all_detected.len() <= 3;
    let detected: Vec<DetectedFace> = all_detected
        .into_iter()
        .filter(|d| {
            let larger = d.bbox[2].max(d.bbox[3]);
            if !skip_size_filter && larger < min_frac {
                log::info!(
                    "[clusters] Skipping tiny face ({:.1}% of image) in {}",
                    larger * 100.0,
                    file_path.split(['/', '\\']).last().unwrap_or(&file_path)
                );
                // Clean up the crop file we won't use
                let _ = std::fs::remove_file(&d.crop_path);
                false
            } else {
                true
            }
        })
        .collect();

    if detected.is_empty() {
        return Ok(ScanPhotoResult {
            photo_path: file_path,
            photo_hash,
            detections: Vec::new(),
            from_cache: false,
        });
    }

    // 5. Embed each crop via InsightFace (blocking → spawn_blocking) and
    //    persist rows in the same blocking task (keeps the Connection local).
    let insightface_endpoint = endpoints.insightface_endpoint.clone();
    let file_path_for_task = file_path.clone();
    let photo_hash_for_task = photo_hash.clone();
    let data_dir_for_task = data_dir.clone();
    let detections_out = tokio::task::spawn_blocking(move || -> Result<Vec<FaceDetection>, String> {
        let now = Utc::now().to_rfc3339();
        let mut out = Vec::with_capacity(detected.len());

        for det in detected {
            let embed_result = embed_single_crop(&det.crop_path, &insightface_endpoint);

            // Filter: drop detections where InsightFace confidence is too low.
            if let Some(ref er) = embed_result {
                if er.prob < MIN_INSIGHTFACE_CONFIDENCE {
                    log::info!(
                        "[clusters] Dropping low-confidence detection ({:.0}%) from {}",
                        er.prob * 100.0,
                        det.crop_path.split(['/', '\\']).last().unwrap_or(&det.crop_path)
                    );
                    let _ = std::fs::remove_file(&det.crop_path);
                    continue;
                }
            }

            // Re-crop the thumbnail to just the face using InsightFace's
            // precise face bbox. The original loose Gemini crop included
            // shoulders/background — fine for embedding, bad for UI display.
            if let Some(ref er) = embed_result {
                if let Some(bbox_px) = er.face_bbox_px {
                    recrop_to_face(&det.crop_path, bbox_px);
                }
            }

            let embedding = embed_result.map(|er| er.embedding);

            // Generate data_url from the (now tight) crop file
            let data_url = crop_file_to_data_url(&det.crop_path);
            out.push(FaceDetection {
                id: det.id,
                photo_hash: photo_hash_for_task.clone(),
                photo_path: file_path_for_task.clone(),
                bbox: det.bbox,
                crop_path: det.crop_path,
                embedding,
                category: det.category,
                cluster_id: None,
                detected_at: now.clone(),
                synced_at: None,
                data_url,
            });
        }

        let conn = open_db(&data_dir_for_task)?;
        for row in &out {
            insert_detection(&conn, row)?;
        }

        Ok(out)
    })
    .await
    .map_err(|e| format!("embed/persist task join: {}", e))??;

    Ok(ScanPhotoResult {
        photo_path: file_path,
        photo_hash,
        detections: detections_out,
        from_cache: false,
    })
}

/// Result from InsightFace: embedding + confidence + face bbox within the crop.
struct EmbedResult {
    embedding: Vec<f32>,
    prob: f64,
    /// Face bbox within the crop in PIXELS: [x1, y1, x2, y2].
    /// Used to re-crop the thumbnail to just the face.
    face_bbox_px: Option<[u32; 4]>,
}

/// Run InsightFace on one already-cropped face image. Returns the highest-
/// probability face's embedding, confidence, and face bbox within the crop.
fn embed_single_crop(crop_path: &str, endpoint: &str) -> Option<EmbedResult> {
    match super::face_embedding::extract_faces(crop_path, endpoint) {
        Ok(faces) => {
            let best = faces.into_iter().max_by(|a, b| {
                a.prob
                    .partial_cmp(&b.prob)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            best.and_then(|f| {
                let bbox_px = if f.bbox.len() >= 4 {
                    Some([
                        f.bbox[0].max(0.0) as u32,
                        f.bbox[1].max(0.0) as u32,
                        f.bbox[2].max(0.0) as u32,
                        f.bbox[3].max(0.0) as u32,
                    ])
                } else {
                    None
                };
                f.embedding.map(|emb| EmbedResult {
                    embedding: emb,
                    prob: f.prob,
                    face_bbox_px: bbox_px,
                })
            })
        }
        Err(e) => {
            log::warn!(
                "[clusters] InsightFace embed failed for {}: {}",
                crop_path, e
            );
            None
        }
    }
}

/// Re-crop a face crop file to a tighter region using InsightFace's detected
/// face bbox. Overwrites the file in place. The original loose crop (needed
/// for embedding) is no longer needed after embedding — the thumbnail is the
/// only remaining use.
fn recrop_to_face(crop_path: &str, face_bbox_px: [u32; 4]) {
    let img = match image::open(crop_path) {
        Ok(i) => i,
        Err(_) => return,
    };
    let (img_w, img_h) = (img.width(), img.height());

    let [x1, y1, x2, y2] = face_bbox_px;
    let face_w = x2.saturating_sub(x1);
    let face_h = y2.saturating_sub(y1);
    if face_w < 10 || face_h < 10 {
        return; // Too small to re-crop — keep the original
    }

    // Add 15% padding for a natural-looking thumbnail
    let pad_x = (face_w as f64 * 0.15) as u32;
    let pad_y = (face_h as f64 * 0.15) as u32;

    // Make it square (use the larger padded dimension)
    let padded_w = face_w + pad_x * 2;
    let padded_h = face_h + pad_y * 2;
    let side = padded_w.max(padded_h);

    // Center the square on the face center
    let cx = x1 + face_w / 2;
    let cy = y1 + face_h / 2;
    let crop_x = (cx as i64 - side as i64 / 2).max(0) as u32;
    let crop_y = (cy as i64 - side as i64 / 2).max(0) as u32;
    let crop_w = side.min(img_w.saturating_sub(crop_x));
    let crop_h = side.min(img_h.saturating_sub(crop_y));

    if crop_w < 20 || crop_h < 20 {
        return;
    }

    let cropped = img.crop_imm(crop_x, crop_y, crop_w, crop_h);
    // Resize to a standard thumbnail size for consistent UI
    let thumb = cropped.resize_exact(256, 256, image::imageops::FilterType::Lanczos3);
    let _ = thumb.save(crop_path);
}

/// Batch convenience: scans many photos with bounded concurrency. Per-photo
/// errors are surfaced individually rather than aborting the whole batch —
/// large scans shouldn't fail because of one bad file.
#[tauri::command]
pub async fn scan_photos_for_faces_batch(
    file_paths: Vec<String>,
    data_dir: String,
    endpoints: ScanEndpoints,
    force: bool,
    concurrency: Option<usize>,
) -> Result<Vec<Result<ScanPhotoResult, String>>, String> {
    let concurrency = concurrency.unwrap_or(4).max(1);
    let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(concurrency));
    let endpoints = std::sync::Arc::new(endpoints);

    let mut handles = Vec::with_capacity(file_paths.len());
    for path in file_paths {
        let sem = semaphore.clone();
        let dd = data_dir.clone();
        let ep = endpoints.clone();
        handles.push(tokio::spawn(async move {
            let _permit = match sem.acquire().await {
                Ok(p) => p,
                Err(e) => return Err(format!("semaphore: {}", e)),
            };
            scan_photo_for_faces(path, dd, (*ep).clone(), force).await
        }));
    }

    let mut results = Vec::with_capacity(handles.len());
    for h in handles {
        match h.await {
            Ok(r) => results.push(r),
            Err(e) => results.push(Err(format!("task join: {}", e))),
        }
    }
    Ok(results)
}

// ===== Clustering =====

/// Cosine/HAC thresholds. Defaults per docs/facial_recognition.md; callers can
/// override per scan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClusterThresholds {
    /// Tight: used to auto-attach a new detection to an existing LABELED
    /// cluster's centroid. False positives here glue wrong faces onto named
    /// people, so err strict.
    pub match_existing: f32,
    /// Looser: HAC merge threshold for people (male/female).
    pub hac_people: f32,
    /// Looser still: pet embeddings are noisier than human ones.
    pub hac_pets: f32,
}

impl Default for ClusterThresholds {
    fn default() -> Self {
        Self {
            match_existing: 0.55,
            hac_people: 0.42,
            hac_pets: 0.30,
        }
    }
}

/// An assignment of one detection to an existing labeled cluster.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchAssignment {
    pub detection_id: String,
    pub cluster_id: String,
    pub similarity: f32,
}

/// A freshly-created unlabeled cluster.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewClusterInfo {
    pub cluster_id: String,
    pub category: String,
    pub detection_ids: Vec<String>,
}

/// A cluster rendered with all of its current member detections — enough
/// data for the UI to draw a card without additional fetches. Used for both
/// labeled (already-saved) and unlabeled (this-scan) clusters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClusterWithDetections {
    pub cluster_id: String,
    pub label: Option<String>,
    pub category: String,
    pub detections: Vec<FaceDetection>,
}

/// Outcome of a clustering pass over a batch of detection IDs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClusterReview {
    /// Detections auto-matched to existing labeled clusters
    pub matched: Vec<MatchAssignment>,
    /// Newly created (unlabeled) clusters, including singletons
    pub new_clusters: Vec<NewClusterInfo>,
    /// Detections that had no embedding and couldn't be clustered
    pub orphans: Vec<String>,
    /// Full snapshot of every cluster (labeled + unlabeled) that has at
    /// least one detection from this scan. The UI renders this directly —
    /// previously the UI only saw `new_clusters`, which meant labeled
    /// clusters that matched from earlier sessions never appeared in the
    /// review grid (the "my labels disappeared after rescan" bug).
    pub clusters: Vec<ClusterWithDetections>,
}

// -- Pure math ---------------------------------------------------------------

/// L2-normalize a vector in place. A zero vector stays zero.
fn l2_normalize(v: &mut [f32]) {
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

/// Dot product of two slices. With L2-normalized inputs this IS cosine
/// similarity in [-1, 1].
fn dot(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Average-then-renormalize centroid of several unit-norm vectors.
fn centroid_of(vectors: &[&[f32]]) -> Option<Vec<f32>> {
    let d = vectors.first()?.len();
    let mut sum = vec![0.0_f32; d];
    for &v in vectors {
        if v.len() != d {
            return None;
        }
        for (s, x) in sum.iter_mut().zip(v.iter()) {
            *s += *x;
        }
    }
    let n = vectors.len() as f32;
    for s in sum.iter_mut() {
        *s /= n;
    }
    l2_normalize(&mut sum);
    Some(sum)
}

// -- Match against existing labeled clusters --------------------------------

/// For each detection, return the id of the best-matching existing cluster
/// (and its similarity) if any cluster is within `threshold`.
///
/// Similarity is computed as **max cosine over all member embeddings** of
/// each cluster, falling back to the cluster centroid when a cluster has no
/// member embeddings loaded. Max-over-members dramatically out-performs
/// centroid-only match when a person has members that span wide visual
/// variation (e.g. Sophie-as-baby through Sophie-as-adult): a new photo
/// only needs to match ONE library example to land in the right cluster,
/// instead of having to match the averaged-away mean.
///
/// Cross-category matches are disallowed.
pub fn match_to_existing_clusters(
    detections: &[FaceDetection],
    clusters: &[FaceCluster],
    members_by_cluster: &std::collections::HashMap<String, Vec<Vec<f32>>>,
    threshold: f32,
) -> Vec<Option<(String, f32)>> {
    detections
        .iter()
        .map(|det| {
            let Some(emb) = det.embedding.as_ref() else {
                return None;
            };
            let mut best: Option<(String, f32)> = None;
            for c in clusters {
                if c.category != det.category {
                    continue;
                }
                // Prefer max-over-members; fall back to centroid when no
                // members are loaded (e.g. manifest-seeded clusters where
                // the originating face rows aren't in the detections table).
                let sim: Option<f32> = match members_by_cluster.get(&c.id) {
                    Some(members) if !members.is_empty() => {
                        members.iter().map(|m| dot(emb, m)).fold(None, |acc, s| {
                            Some(acc.map_or(s, |a: f32| a.max(s)))
                        })
                    }
                    _ => c.centroid.as_ref().map(|cent| dot(emb, cent)),
                };
                let Some(s) = sim else { continue };
                if s >= threshold && best.as_ref().map(|(_, bs)| s > *bs).unwrap_or(true) {
                    best = Some((c.id.clone(), s));
                }
            }
            best
        })
        .collect()
}

// -- HAC clustering ----------------------------------------------------------

/// Simple average-linkage HAC with cosine distance. Input embeddings must be
/// L2-normalized (which is what InsightFace `buffalo_l` returns and what we
/// re-enforce defensively). Returns a partition of `[0..embeddings.len())`
/// into groups.
///
/// Complexity: O(n³) — acceptable up to ~1500 points per the design doc.
/// If we ever want to go bigger, swap in nearest-neighbor chain (O(n²)) or
/// canopy pre-clustering.
pub fn hac_cluster(embeddings: &[Vec<f32>], merge_threshold: f32) -> Vec<Vec<usize>> {
    let n = embeddings.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![vec![0]];
    }

    // Each cluster: (current centroid, member indices). Start: singletons.
    let mut clusters: Vec<(Vec<f32>, Vec<usize>)> = embeddings
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let mut c = e.clone();
            l2_normalize(&mut c);
            (c, vec![i])
        })
        .collect();

    loop {
        // Find the closest pair (highest cosine similarity)
        let mut best_sim = f32::NEG_INFINITY;
        let mut best_pair: Option<(usize, usize)> = None;
        for i in 0..clusters.len() {
            for j in (i + 1)..clusters.len() {
                let s = dot(&clusters[i].0, &clusters[j].0);
                if s > best_sim {
                    best_sim = s;
                    best_pair = Some((i, j));
                }
            }
        }

        let Some((i, j)) = best_pair else { break };
        if best_sim < merge_threshold {
            break;
        }

        // Merge j into i: new centroid = average of all member embeddings
        let merged_members: Vec<usize> = clusters[i]
            .1
            .iter()
            .chain(clusters[j].1.iter())
            .copied()
            .collect();
        let refs: Vec<&[f32]> = merged_members
            .iter()
            .map(|&idx| embeddings[idx].as_slice())
            .collect();
        let new_centroid = centroid_of(&refs).expect("non-empty merge");

        clusters[i] = (new_centroid, merged_members);
        clusters.remove(j);
    }

    clusters.into_iter().map(|(_, members)| members).collect()
}

// -- Orchestrator -----------------------------------------------------------

/// Cluster a batch of already-persisted detections. Runs match-to-existing
/// first, then HAC on the remainder, then writes new `clusters` rows and
/// stamps `cluster_id` on each detection — all inside a single transaction.
pub fn cluster_detections_by_ids(
    conn: &mut Connection,
    detection_ids: &[String],
    thresholds: &ClusterThresholds,
) -> Result<ClusterReview, String> {
    if detection_ids.is_empty() {
        return Ok(ClusterReview {
            matched: Vec::new(),
            new_clusters: Vec::new(),
            orphans: Vec::new(),
            clusters: Vec::new(),
        });
    }

    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed to begin tx: {}", e))?;

    // Load detections (one DB roundtrip with an IN clause)
    let placeholders: String = std::iter::repeat("?")
        .take(detection_ids.len())
        .collect::<Vec<_>>()
        .join(",");
    // Skip user-dismissed detections entirely. Without this filter, a face
    // the user rejected (Remove Group / "not a face") would be resurrected
    // into a new unlabeled cluster on every re-cluster pass. The user
    // already decided; don't override that decision.
    let sql = format!(
        "SELECT id, photo_hash, photo_path, bbox_x, bbox_y, bbox_w, bbox_h,
                crop_path, embedding, category, cluster_id, detected_at, synced_at
         FROM detections WHERE id IN ({}) AND dismissed_at IS NULL",
        placeholders
    );
    let detections: Vec<FaceDetection> = {
        let mut stmt = tx
            .prepare(&sql)
            .map_err(|e| format!("Failed to prepare select: {}", e))?;
        let params: Vec<&dyn rusqlite::ToSql> = detection_ids
            .iter()
            .map(|s| s as &dyn rusqlite::ToSql)
            .collect();
        let rows = stmt
            .query_map(params.as_slice(), |r| {
                let emb_bytes: Option<Vec<u8>> = r.get(8)?;
                Ok(FaceDetection {
                    id: r.get(0)?,
                    photo_hash: r.get(1)?,
                    photo_path: r.get(2)?,
                    bbox: [r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?],
                    crop_path: r.get(7)?,
                    embedding: emb_bytes.and_then(|b| decode_embedding(&b)),
                    category: r.get(9)?,
                    cluster_id: r.get(10)?,
                    detected_at: r.get(11)?,
                    synced_at: r.get(12)?,
                    data_url: None,
                })
            })
            .map_err(|e| format!("Failed to query detections: {}", e))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("Row decode error: {}", e))?);
        }
        out
    };

    // Split: embedded vs orphans
    let orphans: Vec<String> = detections
        .iter()
        .filter(|d| d.embedding.is_none())
        .map(|d| d.id.clone())
        .collect();
    let embedded: Vec<FaceDetection> = detections
        .into_iter()
        .filter(|d| d.embedding.is_some())
        .collect();

    // Load existing labeled clusters (only labeled ones are match targets —
    // unlabeled clusters are noise a user hasn't confirmed yet)
    let existing_clusters: Vec<FaceCluster> = {
        let mut stmt = tx
            .prepare(
                "SELECT id, label, person_id, category, centroid, member_count,
                        created_at, updated_at, synced_at
                 FROM clusters WHERE label IS NOT NULL AND centroid IS NOT NULL",
            )
            .map_err(|e| format!("Failed to prepare clusters query: {}", e))?;
        let rows = stmt
            .query_map([], |r| {
                let centroid_bytes: Option<Vec<u8>> = r.get(4)?;
                Ok(FaceCluster {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    person_id: r.get(2)?,
                    category: r.get(3)?,
                    centroid: centroid_bytes.and_then(|b| decode_embedding(&b)),
                    member_count: r.get(5)?,
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                    synced_at: r.get(8)?,
                })
            })
            .map_err(|e| format!("Failed to query clusters: {}", e))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("Row decode error: {}", e))?);
        }
        out
    };

    // Load all member embeddings for every labeled cluster so we can match
    // a new detection against any individual library crop, not just the mean
    // centroid. Huge recall win for people whose labeled examples span a
    // lot of visual variation.
    let members_by_cluster: std::collections::HashMap<String, Vec<Vec<f32>>> = {
        let mut map: std::collections::HashMap<String, Vec<Vec<f32>>> = Default::default();
        let cluster_ids: Vec<&str> =
            existing_clusters.iter().map(|c| c.id.as_str()).collect();
        if !cluster_ids.is_empty() {
            let placeholders: String = std::iter::repeat("?")
                .take(cluster_ids.len())
                .collect::<Vec<_>>()
                .join(",");
            let sql = format!(
                "SELECT cluster_id, embedding FROM detections
                 WHERE cluster_id IN ({}) AND embedding IS NOT NULL",
                placeholders
            );
            let mut stmt = tx
                .prepare(&sql)
                .map_err(|e| format!("prepare cluster members query: {}", e))?;
            let params_ref: Vec<&dyn rusqlite::ToSql> = cluster_ids
                .iter()
                .map(|s| s as &dyn rusqlite::ToSql)
                .collect();
            let rows = stmt
                .query_map(params_ref.as_slice(), |r| {
                    let cid: String = r.get(0)?;
                    let blob: Vec<u8> = r.get(1)?;
                    Ok((cid, blob))
                })
                .map_err(|e| format!("query cluster members: {}", e))?;
            for row in rows {
                let (cid, blob) = row.map_err(|e| format!("decode cluster members: {}", e))?;
                if let Some(v) = decode_embedding(&blob) {
                    map.entry(cid).or_default().push(v);
                }
            }
        }
        map
    };

    // Stage 1: match to existing (max-over-members, centroid fallback)
    let match_results = match_to_existing_clusters(
        &embedded,
        &existing_clusters,
        &members_by_cluster,
        thresholds.match_existing,
    );

    let mut matched: Vec<MatchAssignment> = Vec::new();
    let mut matched_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (det, m) in embedded.iter().zip(match_results.iter()) {
        if let Some((cluster_id, sim)) = m {
            matched.push(MatchAssignment {
                detection_id: det.id.clone(),
                cluster_id: cluster_id.clone(),
                similarity: *sim,
            });
            matched_ids.insert(det.id.clone());
        }
    }

    // Stage 2: HAC on the remainder, split by category
    let unmatched: Vec<&FaceDetection> = embedded
        .iter()
        .filter(|d| !matched_ids.contains(&d.id))
        .collect();

    let mut new_clusters: Vec<NewClusterInfo> = Vec::new();

    for category in ["male", "female", "pet"] {
        let bucket: Vec<&FaceDetection> =
            unmatched.iter().copied().filter(|d| d.category == category).collect();
        if bucket.is_empty() {
            continue;
        }

        let embs: Vec<Vec<f32>> = bucket
            .iter()
            .map(|d| d.embedding.clone().unwrap())
            .collect();
        let threshold = if category == "pet" {
            thresholds.hac_pets
        } else {
            thresholds.hac_people
        };
        let groups = hac_cluster(&embs, threshold);

        for member_indices in groups {
            // NOTE: centroid is recomputed from detection embeddings at the
            // INSERT site below so the stored value reflects the DB-loaded
            // embeddings (same result; centroid_of is deterministic).
            let new_id = uuid::Uuid::new_v4().to_string();
            let detection_ids_in_group: Vec<String> =
                member_indices.iter().map(|&i| bucket[i].id.clone()).collect();

            new_clusters.push(NewClusterInfo {
                cluster_id: new_id,
                category: category.to_string(),
                detection_ids: detection_ids_in_group,
            });
        }
    }

    // Persist new clusters + stamp detection.cluster_id for everything
    let now = Utc::now().to_rfc3339();

    // Insert new clusters
    for nc in &new_clusters {
        let member_embs: Vec<Vec<f32>> = {
            let ids = &nc.detection_ids;
            let mut out = Vec::new();
            for id in ids {
                if let Some(d) = embedded.iter().find(|d| &d.id == id) {
                    if let Some(e) = d.embedding.as_ref() {
                        out.push(e.clone());
                    }
                }
            }
            out
        };
        let refs: Vec<&[f32]> = member_embs.iter().map(|v| v.as_slice()).collect();
        let centroid = centroid_of(&refs).expect("non-empty new cluster");
        let centroid_bytes = encode_embedding(&centroid);

        tx.execute(
            "INSERT INTO clusters
                (id, label, person_id, category, centroid, member_count, created_at, updated_at, synced_at)
             VALUES (?1, NULL, NULL, ?2, ?3, ?4, ?5, ?6, NULL)",
            params![
                nc.cluster_id,
                nc.category,
                centroid_bytes,
                nc.detection_ids.len() as i64,
                now,
                now,
            ],
        )
        .map_err(|e| format!("Failed to insert new cluster: {}", e))?;

        for did in &nc.detection_ids {
            tx.execute(
                "UPDATE detections SET cluster_id = ?1, synced_at = NULL WHERE id = ?2",
                params![nc.cluster_id, did],
            )
            .map_err(|e| format!("Failed to stamp detection cluster_id: {}", e))?;
        }
    }

    // Stamp matched detections onto existing clusters
    for m in &matched {
        tx.execute(
            "UPDATE detections SET cluster_id = ?1, synced_at = NULL WHERE id = ?2",
            params![m.cluster_id, m.detection_id],
        )
        .map_err(|e| format!("Failed to stamp matched detection: {}", e))?;
    }

    // Refresh member_count + updated_at for every cluster whose membership
    // changed — both the NEW targets (matched + newly-created) AND any
    // PRIOR clusters the reassigned detections used to belong to. Without
    // including the priors, abandoned clusters keep stale inflated counts
    // and never get garbage-collected, which is how the DB accumulated
    // thousands of ghost clusters.
    let mut touched: std::collections::HashSet<String> =
        matched.iter().map(|m| m.cluster_id.clone()).collect();
    for nc in &new_clusters {
        touched.insert(nc.cluster_id.clone());
    }
    for d in &embedded {
        if let Some(prev) = d.cluster_id.as_ref() {
            touched.insert(prev.clone());
        }
    }

    for cid in &touched {
        tx.execute(
            "UPDATE clusters
             SET member_count = (SELECT COUNT(*) FROM detections WHERE cluster_id = ?1),
                 updated_at = ?2,
                 synced_at = NULL
             WHERE id = ?1",
            params![cid, now],
        )
        .map_err(|e| format!("Failed to refresh cluster membership: {}", e))?;
    }

    // Garbage-collect unlabeled clusters that are now empty. Labeled
    // clusters stay even when empty — they may be manifest-seeded match
    // targets whose centroid is still useful for future auto-matching.
    tx.execute(
        "DELETE FROM clusters
         WHERE label IS NULL
           AND id IN (SELECT id FROM clusters WHERE member_count = 0)",
        [],
    )
    .map_err(|e| format!("Failed to gc empty unlabeled clusters: {}", e))?;

    // Collect every distinct cluster_id touched this pass — the result
    // includes BOTH labeled clusters that matched and new unlabeled ones.
    // Exclude any ids that were just deleted.
    let touched_cluster_ids: Vec<String> = {
        let placeholders: String = std::iter::repeat("?")
            .take(touched.len())
            .collect::<Vec<_>>()
            .join(",");
        if touched.is_empty() {
            Vec::new()
        } else {
            let sql = format!(
                "SELECT id FROM clusters WHERE id IN ({})",
                placeholders
            );
            let ids: Vec<String> = touched.iter().cloned().collect();
            let params_ref: Vec<&dyn rusqlite::ToSql> =
                ids.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
            let mut stmt = tx
                .prepare(&sql)
                .map_err(|e| format!("prepare surviving clusters: {}", e))?;
            let rows = stmt
                .query_map(params_ref.as_slice(), |r| r.get::<_, String>(0))
                .map_err(|e| format!("query surviving clusters: {}", e))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("decode surviving clusters: {}", e))?
        }
    };
    let clusters = load_clusters_with_detections_tx(&tx, &touched_cluster_ids)?;

    tx.commit()
        .map_err(|e| format!("Failed to commit cluster tx: {}", e))?;

    Ok(ClusterReview {
        matched,
        new_clusters,
        orphans,
        clusters,
    })
}

/// Load clusters by id, each with its current detections (with data URLs
/// attached for the UI). Used inside the cluster transaction to return a
/// full snapshot to the frontend.
fn load_clusters_with_detections_tx(
    tx: &rusqlite::Transaction,
    cluster_ids: &[String],
) -> Result<Vec<ClusterWithDetections>, String> {
    if cluster_ids.is_empty() {
        return Ok(Vec::new());
    }

    let placeholders: String = std::iter::repeat("?")
        .take(cluster_ids.len())
        .collect::<Vec<_>>()
        .join(",");

    // Load cluster rows first
    let cluster_sql = format!(
        "SELECT id, label, category FROM clusters WHERE id IN ({})",
        placeholders
    );
    let mut cluster_stmt = tx
        .prepare(&cluster_sql)
        .map_err(|e| format!("prepare cluster rows: {}", e))?;
    let params: Vec<&dyn rusqlite::ToSql> = cluster_ids
        .iter()
        .map(|s| s as &dyn rusqlite::ToSql)
        .collect();
    let cluster_rows: Vec<(String, Option<String>, String)> = cluster_stmt
        .query_map(params.as_slice(), |r| {
            Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?))
        })
        .map_err(|e| format!("query cluster rows: {}", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("decode cluster rows: {}", e))?;

    // Load detections for each cluster in one query
    let det_sql = format!(
        "SELECT id, photo_hash, photo_path, bbox_x, bbox_y, bbox_w, bbox_h,
                crop_path, embedding, category, cluster_id, detected_at, synced_at
         FROM detections WHERE cluster_id IN ({})",
        placeholders
    );
    let mut det_stmt = tx
        .prepare(&det_sql)
        .map_err(|e| format!("prepare detection rows: {}", e))?;
    let params2: Vec<&dyn rusqlite::ToSql> = cluster_ids
        .iter()
        .map(|s| s as &dyn rusqlite::ToSql)
        .collect();
    let det_rows: Vec<FaceDetection> = det_stmt
        .query_map(params2.as_slice(), |r| {
            let emb_bytes: Option<Vec<u8>> = r.get(8)?;
            Ok(FaceDetection {
                id: r.get(0)?,
                photo_hash: r.get(1)?,
                photo_path: r.get(2)?,
                bbox: [r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?],
                crop_path: r.get(7)?,
                embedding: emb_bytes.and_then(|b| decode_embedding(&b)),
                category: r.get(9)?,
                cluster_id: r.get(10)?,
                detected_at: r.get(11)?,
                synced_at: r.get(12)?,
                data_url: None,
            })
        })
        .map_err(|e| format!("query detection rows: {}", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("decode detection rows: {}", e))?;

    // Group detections by cluster_id
    let mut by_cluster: std::collections::HashMap<String, Vec<FaceDetection>> =
        std::collections::HashMap::new();
    for mut det in det_rows {
        if let Some(cid) = det.cluster_id.clone() {
            // Attach data URL for UI rendering
            if det.data_url.is_none() {
                det.data_url = crop_file_to_data_url(&det.crop_path);
            }
            by_cluster.entry(cid).or_default().push(det);
        }
    }

    // Assemble, preserving the order clusters were passed in (deterministic UI)
    let mut out = Vec::new();
    for (cid, label, category) in cluster_rows {
        let detections = by_cluster.remove(&cid).unwrap_or_default();
        // Skip clusters with zero detections — they'll re-appear when photos
        // containing that person are scanned.
        if detections.is_empty() {
            continue;
        }
        out.push(ClusterWithDetections {
            cluster_id: cid,
            label,
            category,
            detections,
        });
    }

    Ok(out)
}

/// Tauri command: cluster a batch of detection IDs.
#[tauri::command]
pub async fn cluster_detections(
    detection_ids: Vec<String>,
    data_dir: String,
    thresholds: Option<ClusterThresholds>,
) -> Result<ClusterReview, String> {
    let thresholds = thresholds.unwrap_or_default();
    tokio::task::spawn_blocking(move || {
        let mut conn = open_db(&data_dir)?;
        cluster_detections_by_ids(&mut conn, &detection_ids, &thresholds)
    })
    .await
    .map_err(|e| format!("cluster task join: {}", e))?
}

// ===== Cluster CRUD =====

/// After changing which detections belong to a cluster, recompute its
/// centroid and `member_count`. Returns `Ok(false)` (and deletes the cluster
/// row) when there are no detections left — an empty cluster has no identity.
///
/// `now_iso` is passed in rather than read from `Utc::now()` so callers
/// within a transaction can use a consistent timestamp.
fn recompute_cluster_or_delete(
    tx: &rusqlite::Transaction,
    cluster_id: &str,
    now_iso: &str,
) -> Result<bool, String> {
    let mut stmt = tx
        .prepare(
            "SELECT embedding FROM detections
             WHERE cluster_id = ?1 AND embedding IS NOT NULL",
        )
        .map_err(|e| format!("prepare embedding query: {}", e))?;
    let rows = stmt
        .query_map(params![cluster_id], |r| {
            let blob: Vec<u8> = r.get(0)?;
            Ok(blob)
        })
        .map_err(|e| format!("query embeddings: {}", e))?;

    let mut embeddings: Vec<Vec<f32>> = Vec::new();
    for r in rows {
        let blob = r.map_err(|e| format!("row decode: {}", e))?;
        if let Some(v) = decode_embedding(&blob) {
            embeddings.push(v);
        }
    }

    // Count ALL detections (including ones without embeddings) for member_count
    let total_members: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM detections WHERE cluster_id = ?1",
            params![cluster_id],
            |r| r.get(0),
        )
        .map_err(|e| format!("count members: {}", e))?;

    if total_members == 0 {
        tx.execute("DELETE FROM clusters WHERE id = ?1", params![cluster_id])
            .map_err(|e| format!("delete empty cluster: {}", e))?;
        return Ok(false);
    }

    // Recompute centroid (or null it out if all members lack embeddings)
    let centroid_blob = if embeddings.is_empty() {
        None
    } else {
        let refs: Vec<&[f32]> = embeddings.iter().map(|v| v.as_slice()).collect();
        centroid_of(&refs).map(|v| encode_embedding(&v))
    };

    tx.execute(
        "UPDATE clusters
         SET centroid = ?1, member_count = ?2, updated_at = ?3, synced_at = NULL
         WHERE id = ?4",
        params![centroid_blob, total_members, now_iso, cluster_id],
    )
    .map_err(|e| format!("update cluster stats: {}", e))?;

    Ok(true)
}

/// Label a cluster. Creates a new `person_id` if the cluster doesn't already
/// have one. Safe to call repeatedly — later calls just update the name.
///
/// `category` optionally updates the cluster's category (e.g. mis-categorized
/// pet as human). Passing None leaves it unchanged.
pub fn label_cluster_in_db(
    conn: &mut Connection,
    cluster_id: &str,
    name: &str,
    category: Option<&str>,
) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Cluster label cannot be empty".to_string());
    }

    let tx = conn
        .transaction()
        .map_err(|e| format!("begin tx: {}", e))?;

    let existing_person_id: Option<String> = tx
        .query_row(
            "SELECT person_id FROM clusters WHERE id = ?1",
            params![cluster_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| format!("lookup cluster: {}", e))?
        .ok_or_else(|| format!("Cluster not found: {}", cluster_id))?;

    // If this cluster has no person_id yet, try to share one from an
    // already-labeled cluster with the same name. This keeps "Sophie"
    // consistent across a male-category and female-category cluster
    // (Gemini mis-genders; both should still resolve to one person).
    let person_id = match existing_person_id {
        Some(pid) => pid,
        None => {
            let shared: Option<String> = tx
                .query_row(
                    "SELECT person_id FROM clusters
                     WHERE person_id IS NOT NULL
                       AND id != ?1
                       AND lower(trim(label)) = lower(trim(?2))
                     LIMIT 1",
                    params![cluster_id, name],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| format!("lookup shared person_id: {}", e))?;
            shared.unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
        }
    };
    let now = Utc::now().to_rfc3339();

    if let Some(cat) = category {
        tx.execute(
            "UPDATE clusters
             SET label = ?1, person_id = ?2, category = ?3, updated_at = ?4, synced_at = NULL
             WHERE id = ?5",
            params![name, person_id, cat, now, cluster_id],
        )
        .map_err(|e| format!("update cluster label: {}", e))?;
    } else {
        tx.execute(
            "UPDATE clusters
             SET label = ?1, person_id = ?2, updated_at = ?3, synced_at = NULL
             WHERE id = ?4",
            params![name, person_id, now, cluster_id],
        )
        .map_err(|e| format!("update cluster label: {}", e))?;
    }

    tx.commit().map_err(|e| format!("commit: {}", e))?;
    Ok(())
}

#[tauri::command]
pub async fn label_cluster(
    cluster_id: String,
    name: String,
    category: Option<String>,
    data_dir: String,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let mut conn = open_db(&data_dir)?;
        label_cluster_in_db(&mut conn, &cluster_id, &name, category.as_deref())
    })
    .await
    .map_err(|e| format!("label task join: {}", e))?
}

/// Change a cluster's category (male/female/pet) and cascade the change to
/// every detection in that cluster. The clusters table enforces same-category
/// membership (no mixed clusters), so the update has to be atomic across
/// both rows — done in a single transaction.
///
/// Common use: Gemini mis-genders a face; user clicks the badge to correct.
pub fn update_cluster_category_in_db(
    conn: &mut Connection,
    cluster_id: &str,
    category: &str,
) -> Result<(), String> {
    if !matches!(category, "male" | "female" | "pet") {
        return Err(format!(
            "Invalid category '{}' — must be male, female, or pet",
            category
        ));
    }

    let tx = conn.transaction().map_err(|e| format!("begin tx: {}", e))?;
    let now = Utc::now().to_rfc3339();

    let exists: Option<String> = tx
        .query_row(
            "SELECT id FROM clusters WHERE id = ?1",
            params![cluster_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| format!("lookup cluster: {}", e))?;
    if exists.is_none() {
        return Err(format!("Cluster not found: {}", cluster_id));
    }

    tx.execute(
        "UPDATE clusters SET category = ?1, updated_at = ?2, synced_at = NULL WHERE id = ?3",
        params![category, now, cluster_id],
    )
    .map_err(|e| format!("update cluster category: {}", e))?;

    tx.execute(
        "UPDATE detections SET category = ?1, synced_at = NULL WHERE cluster_id = ?2",
        params![category, cluster_id],
    )
    .map_err(|e| format!("cascade detection categories: {}", e))?;

    tx.commit().map_err(|e| format!("commit: {}", e))?;
    Ok(())
}

#[tauri::command]
pub async fn update_cluster_category(
    cluster_id: String,
    category: String,
    data_dir: String,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let mut conn = open_db(&data_dir)?;
        update_cluster_category_in_db(&mut conn, &cluster_id, &category)
    })
    .await
    .map_err(|e| format!("update category task join: {}", e))?
}

/// Move a detection from its current cluster (if any) to `target_cluster_id`.
/// Both source and target centroids + member_counts are recomputed. If the
/// source cluster empties out, it's deleted.
pub fn move_face_to_cluster_in_db(
    conn: &mut Connection,
    detection_id: &str,
    target_cluster_id: Option<&str>,
) -> Result<(), String> {
    let tx = conn.transaction().map_err(|e| format!("begin tx: {}", e))?;
    let now = Utc::now().to_rfc3339();

    // Fetch current state + detection category for category-realignment.
    // We no longer reject cross-category moves — Gemini occasionally
    // mis-genders a face at detect time and the user must be able to
    // correct that by dragging the thumbnail to the right person's
    // cluster. If the move crosses categories, we update the detection's
    // own `category` to match the target so the row is internally
    // consistent with where it now lives.
    let (current_cluster, det_category): (Option<String>, String) = tx
        .query_row(
            "SELECT cluster_id, category FROM detections WHERE id = ?1",
            params![detection_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| format!("lookup detection: {}", e))?
        .ok_or_else(|| format!("Detection not found: {}", detection_id))?;

    let target_cat: Option<String> = if let Some(target_id) = target_cluster_id {
        let cat: String = tx
            .query_row(
                "SELECT category FROM clusters WHERE id = ?1",
                params![target_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("lookup target cluster: {}", e))?
            .ok_or_else(|| format!("Target cluster not found: {}", target_id))?;
        Some(cat)
    } else {
        None
    };

    // Perform the move. If we're crossing categories, realign the
    // detection's category to match the target cluster.
    if let Some(tc) = target_cat.as_deref() {
        if tc != det_category {
            tx.execute(
                "UPDATE detections
                 SET cluster_id = ?1, category = ?2, synced_at = NULL
                 WHERE id = ?3",
                params![target_cluster_id, tc, detection_id],
            )
            .map_err(|e| format!("move detection (with category realign): {}", e))?;
        } else {
            tx.execute(
                "UPDATE detections SET cluster_id = ?1, synced_at = NULL WHERE id = ?2",
                params![target_cluster_id, detection_id],
            )
            .map_err(|e| format!("move detection: {}", e))?;
        }
    } else {
        // Moving to orphan; leave detection's category as-is so a future
        // re-cluster pass uses the original detected gender.
        tx.execute(
            "UPDATE detections SET cluster_id = ?1, synced_at = NULL WHERE id = ?2",
            params![target_cluster_id, detection_id],
        )
        .map_err(|e| format!("move detection: {}", e))?;
    }

    // Recompute source (if any) — may delete the cluster if now empty
    if let Some(src) = current_cluster.as_deref() {
        if Some(src) != target_cluster_id {
            recompute_cluster_or_delete(&tx, src, &now)?;
        }
    }
    // Recompute target
    if let Some(tgt) = target_cluster_id {
        recompute_cluster_or_delete(&tx, tgt, &now)?;
    }

    tx.commit().map_err(|e| format!("commit: {}", e))?;
    Ok(())
}

#[tauri::command]
pub async fn move_face_to_cluster(
    detection_id: String,
    target_cluster_id: Option<String>,
    data_dir: String,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let mut conn = open_db(&data_dir)?;
        move_face_to_cluster_in_db(
            &mut conn,
            &detection_id,
            target_cluster_id.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("move task join: {}", e))?
}

/// Create a new unlabeled cluster from the given detections. All detections
/// must share a category (they will in practice since categories never mix
/// in clusters). Returns the new cluster id.
pub fn split_cluster_in_db(
    conn: &mut Connection,
    detection_ids: &[String],
) -> Result<String, String> {
    if detection_ids.is_empty() {
        return Err("split_cluster requires at least one detection".to_string());
    }

    let tx = conn.transaction().map_err(|e| format!("begin tx: {}", e))?;
    let now = Utc::now().to_rfc3339();

    // Load the detections — need their categories and source cluster ids
    let placeholders: String = std::iter::repeat("?")
        .take(detection_ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT id, cluster_id, category FROM detections WHERE id IN ({})",
        placeholders
    );
    let params_vec: Vec<&dyn rusqlite::ToSql> = detection_ids
        .iter()
        .map(|s| s as &dyn rusqlite::ToSql)
        .collect();

    let rows: Vec<(String, Option<String>, String)> = {
        let mut stmt = tx
            .prepare(&sql)
            .map_err(|e| format!("prepare split lookup: {}", e))?;
        let mapped = stmt
            .query_map(params_vec.as_slice(), |r| {
                Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?))
            })
            .map_err(|e| format!("split lookup: {}", e))?;
        let mut out = Vec::new();
        for r in mapped {
            out.push(r.map_err(|e| format!("row decode: {}", e))?);
        }
        out
    };

    if rows.len() != detection_ids.len() {
        return Err("Some detections not found".to_string());
    }

    // All must share a category
    let first_cat = rows[0].2.clone();
    if rows.iter().any(|(_, _, c)| *c != first_cat) {
        return Err("Cannot split: detections span multiple categories".to_string());
    }

    // Create the new cluster (centroid filled by recompute below)
    let new_cluster_id = uuid::Uuid::new_v4().to_string();
    tx.execute(
        "INSERT INTO clusters (id, label, person_id, category, centroid, member_count, created_at, updated_at, synced_at)
         VALUES (?1, NULL, NULL, ?2, NULL, 0, ?3, ?3, NULL)",
        params![new_cluster_id, first_cat, now],
    )
    .map_err(|e| format!("insert split cluster: {}", e))?;

    // Gather source clusters (distinct) so we can recompute them afterward
    let source_clusters: std::collections::HashSet<String> = rows
        .iter()
        .filter_map(|(_, c, _)| c.clone())
        .collect();

    // Move the detections
    for id in detection_ids {
        tx.execute(
            "UPDATE detections SET cluster_id = ?1, synced_at = NULL WHERE id = ?2",
            params![new_cluster_id, id],
        )
        .map_err(|e| format!("reassign detection: {}", e))?;
    }

    // Recompute sources (may delete), then the new cluster
    for src in &source_clusters {
        if src != &new_cluster_id {
            recompute_cluster_or_delete(&tx, src, &now)?;
        }
    }
    recompute_cluster_or_delete(&tx, &new_cluster_id, &now)?;

    tx.commit().map_err(|e| format!("commit: {}", e))?;
    Ok(new_cluster_id)
}

#[tauri::command]
pub async fn split_cluster(
    detection_ids: Vec<String>,
    data_dir: String,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let mut conn = open_db(&data_dir)?;
        split_cluster_in_db(&mut conn, &detection_ids)
    })
    .await
    .map_err(|e| format!("split task join: {}", e))?
}

/// Merge `source_id` into `dest_id`. All source detections are reassigned to
/// the destination, source cluster is deleted, destination centroid and
/// member_count are refreshed.
///
/// If both clusters are labeled, the destination's label wins — this matches
/// the user intent of "drag the source *onto* the destination".
pub fn merge_clusters_in_db(
    conn: &mut Connection,
    source_id: &str,
    dest_id: &str,
) -> Result<(), String> {
    if source_id == dest_id {
        return Err("Cannot merge a cluster into itself".to_string());
    }

    let tx = conn.transaction().map_err(|e| format!("begin tx: {}", e))?;
    let now = Utc::now().to_rfc3339();

    // Category guard
    let src_cat: Option<String> = tx
        .query_row(
            "SELECT category FROM clusters WHERE id = ?1",
            params![source_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| format!("lookup src: {}", e))?;
    let dst_cat: Option<String> = tx
        .query_row(
            "SELECT category FROM clusters WHERE id = ?1",
            params![dest_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| format!("lookup dst: {}", e))?;
    let src_cat = src_cat.ok_or_else(|| format!("Source cluster not found: {}", source_id))?;
    let dst_cat = dst_cat.ok_or_else(|| format!("Dest cluster not found: {}", dest_id))?;
    if src_cat != dst_cat {
        return Err(format!(
            "Cannot merge '{}' cluster into '{}' cluster — category mismatch",
            src_cat, dst_cat
        ));
    }

    // Reassign detections from source → dest
    tx.execute(
        "UPDATE detections SET cluster_id = ?1, synced_at = NULL WHERE cluster_id = ?2",
        params![dest_id, source_id],
    )
    .map_err(|e| format!("reassign on merge: {}", e))?;

    // Source is now empty — recompute deletes it
    recompute_cluster_or_delete(&tx, source_id, &now)?;
    recompute_cluster_or_delete(&tx, dest_id, &now)?;

    tx.commit().map_err(|e| format!("commit: {}", e))?;
    Ok(())
}

#[tauri::command]
pub async fn merge_clusters(
    source_id: String,
    dest_id: String,
    data_dir: String,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let mut conn = open_db(&data_dir)?;
        merge_clusters_in_db(&mut conn, &source_id, &dest_id)
    })
    .await
    .map_err(|e| format!("merge task join: {}", e))?
}

/// "Not a face" — detach the detection from any cluster. The row itself
/// remains so re-scans of the same photo (with force=false) don't resurrect
/// the rejection.
pub fn remove_detection_in_db(
    conn: &mut Connection,
    detection_id: &str,
) -> Result<(), String> {
    let tx = conn.transaction().map_err(|e| format!("begin tx: {}", e))?;
    let now = Utc::now().to_rfc3339();

    let prior_cluster: Option<String> = tx
        .query_row(
            "SELECT cluster_id FROM detections WHERE id = ?1",
            params![detection_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| format!("lookup detection: {}", e))?
        .ok_or_else(|| format!("Detection not found: {}", detection_id))?;

    tx.execute(
        "UPDATE detections
         SET cluster_id = NULL, dismissed_at = ?1, synced_at = NULL
         WHERE id = ?2",
        params![now, detection_id],
    )
    .map_err(|e| format!("detach detection: {}", e))?;

    if let Some(pc) = prior_cluster {
        recompute_cluster_or_delete(&tx, &pc, &now)?;
    }

    tx.commit().map_err(|e| format!("commit: {}", e))?;
    Ok(())
}

/// Delete an entire cluster: detach all member detections (set cluster_id =
/// NULL) and remove the cluster row. Detection rows are kept so rescans
/// don't resurrect them. Returns the number of detections that were detached.
pub fn remove_cluster_in_db(
    conn: &mut Connection,
    cluster_id: &str,
) -> Result<usize, String> {
    let tx = conn.transaction().map_err(|e| format!("begin tx: {}", e))?;

    let exists: Option<String> = tx
        .query_row(
            "SELECT id FROM clusters WHERE id = ?1",
            params![cluster_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| format!("lookup cluster: {}", e))?;
    if exists.is_none() {
        return Err(format!("Cluster not found: {}", cluster_id));
    }

    let now = Utc::now().to_rfc3339();
    let detached = tx
        .execute(
            "UPDATE detections
             SET cluster_id = NULL, dismissed_at = ?1, synced_at = NULL
             WHERE cluster_id = ?2",
            params![now, cluster_id],
        )
        .map_err(|e| format!("detach detections: {}", e))?;

    tx.execute("DELETE FROM clusters WHERE id = ?1", params![cluster_id])
        .map_err(|e| format!("delete cluster: {}", e))?;

    tx.commit().map_err(|e| format!("commit: {}", e))?;
    Ok(detached)
}

#[tauri::command]
pub async fn remove_cluster(
    cluster_id: String,
    data_dir: String,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let mut conn = open_db(&data_dir)?;
        remove_cluster_in_db(&mut conn, &cluster_id)?;
        Ok(())
    })
    .await
    .map_err(|e| format!("remove cluster task join: {}", e))?
}

#[tauri::command]
pub async fn remove_detection(
    detection_id: String,
    data_dir: String,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let mut conn = open_db(&data_dir)?;
        remove_detection_in_db(&mut conn, &detection_id)
    })
    .await
    .map_err(|e| format!("remove task join: {}", e))?
}

// ===== Rename-time lookup =====

/// Return deduplicated names of people in a photo, by joining:
///   detections.photo_path → detections.cluster_id → clusters.label
/// No ML at this step — pure SQL join, O(1) per photo after the initial
/// clustering work has been done.
///
/// Returns at most `max_people` labels (default 3, matching the prior
/// convention for the `{people}` template token).
pub fn get_people_for_photo_in_db(
    conn: &Connection,
    photo_path: &str,
    max_people: usize,
) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT c.label
             FROM detections d
             INNER JOIN clusters c ON c.id = d.cluster_id
             WHERE d.photo_path = ?1
               AND c.label IS NOT NULL
             ORDER BY c.label",
        )
        .map_err(|e| format!("prepare join: {}", e))?;

    let rows = stmt
        .query_map(params![photo_path], |r| r.get::<_, String>(0))
        .map_err(|e| format!("query join: {}", e))?;

    let mut names = Vec::new();
    for r in rows {
        let n = r.map_err(|e| format!("row decode: {}", e))?;
        names.push(n);
        if names.len() >= max_people {
            break;
        }
    }
    Ok(names)
}

/// Tauri command: fast, cluster-backed "who is in this photo". Used by
/// RenamePreview in place of the old `recognize_faces` path.
#[tauri::command]
pub async fn get_people_for_photo(
    photo_path: String,
    data_dir: String,
    max_people: Option<usize>,
) -> Result<Vec<String>, String> {
    let max_people = max_people.unwrap_or(3);
    tokio::task::spawn_blocking(move || {
        let conn = open_db(&data_dir)?;
        get_people_for_photo_in_db(&conn, &photo_path, max_people)
    })
    .await
    .map_err(|e| format!("get_people task join: {}", e))?
}

// ===== Read helpers (used by later milestones; exported for tests now) =====

#[allow(dead_code)]
pub fn count_clusters(conn: &Connection) -> Result<i64, String> {
    conn.query_row("SELECT COUNT(*) FROM clusters", [], |r| r.get(0))
        .map_err(|e| format!("Failed to count clusters: {}", e))
}

#[allow(dead_code)]
pub fn get_cluster(conn: &Connection, id: &str) -> Result<Option<FaceCluster>, String> {
    conn.query_row(
        "SELECT id, label, person_id, category, centroid, member_count, created_at, updated_at, synced_at
         FROM clusters WHERE id = ?1",
        params![id],
        |r| {
            let centroid_bytes: Option<Vec<u8>> = r.get(4)?;
            Ok(FaceCluster {
                id: r.get(0)?,
                label: r.get(1)?,
                person_id: r.get(2)?,
                category: r.get(3)?,
                centroid: centroid_bytes.and_then(|b| decode_embedding(&b)),
                member_count: r.get(5)?,
                created_at: r.get(6)?,
                updated_at: r.get(7)?,
                synced_at: r.get(8)?,
            })
        },
    )
    .optional()
    .map_err(|e| format!("Failed to read cluster: {}", e))
}

// ===== Tests =====

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn open_db_creates_schema_and_is_idempotent() {
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().to_str().unwrap();

        let conn = open_db(data_dir).expect("open 1");
        assert_eq!(count_clusters(&conn).unwrap(), 0);
        drop(conn);

        // Reopening should not error or duplicate rows
        let conn2 = open_db(data_dir).expect("open 2");
        assert_eq!(count_clusters(&conn2).unwrap(), 0);
    }

    #[test]
    fn embedding_roundtrip() {
        let v = vec![0.0_f32, 1.0, -1.5, 3.14159, f32::MIN, f32::MAX];
        let bytes = encode_embedding(&v);
        assert_eq!(bytes.len(), v.len() * 4);
        let back = decode_embedding(&bytes).expect("decode");
        assert_eq!(back, v);
    }

    #[test]
    fn decode_rejects_misaligned_bytes() {
        assert!(decode_embedding(&[1, 2, 3]).is_none());
    }

    fn make_detection(
        id: &str,
        photo_hash: &str,
        photo_path: &str,
        bbox: [f64; 4],
        crop_path: &str,
    ) -> FaceDetection {
        FaceDetection {
            id: id.to_string(),
            photo_hash: photo_hash.to_string(),
            photo_path: photo_path.to_string(),
            bbox,
            crop_path: crop_path.to_string(),
            embedding: Some(vec![0.1_f32, 0.2, 0.3]),
            category: "male".to_string(),
            cluster_id: None,
            detected_at: Utc::now().to_rfc3339(),
            synced_at: None,
            data_url: None,
        }
    }

    #[test]
    fn insert_detection_is_idempotent_on_same_bbox() {
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().to_str().unwrap();
        let conn = open_db(data_dir).unwrap();

        let det = make_detection(
            "det-1",
            "cafebabe00000001",
            "/photos/a.jpg",
            [0.1, 0.2, 0.3, 0.4],
            "/crops/a-1.jpg",
        );

        assert!(insert_detection(&conn, &det).unwrap(), "first insert");
        assert!(
            !insert_detection(&conn, &det).unwrap(),
            "dupe should be skipped by UNIQUE constraint"
        );

        let rows = detections_for_hash(&conn, "cafebabe00000001").unwrap();
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn round_bbox_normalizes_float_drift() {
        // Gemini might return 0.12345678 on one run and 0.12345123 on another
        let a = round_bbox(&[0.12345678, 0.2, 0.3, 0.4]);
        let b = round_bbox(&[0.12345123, 0.2, 0.3, 0.4]);
        assert_eq!(a, b, "4-decimal rounding collapses sub-decimal drift");
        assert_eq!(a, [0.1235, 0.2, 0.3, 0.4]);
    }

    #[test]
    fn bbox_drift_below_rounding_threshold_dedupes() {
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().to_str().unwrap();
        let conn = open_db(data_dir).unwrap();

        let d1 = make_detection(
            "det-A",
            "abcd0000",
            "/p.jpg",
            [0.10001, 0.2, 0.3, 0.4], // rounds to 0.1000
            "/crops/a.jpg",
        );
        let d2 = make_detection(
            "det-B", // different id, same rounded bbox
            "abcd0000",
            "/p.jpg",
            [0.10004, 0.2, 0.3, 0.4], // rounds to 0.1000
            "/crops/a.jpg",
        );

        assert!(insert_detection(&conn, &d1).unwrap());
        assert!(
            !insert_detection(&conn, &d2).unwrap(),
            "bbox drift within 4-decimal grid must dedupe"
        );
        assert_eq!(detections_for_hash(&conn, "abcd0000").unwrap().len(), 1);
    }

    #[test]
    fn detections_for_hash_roundtrips_embedding() {
        let tmp = TempDir::new().unwrap();
        let conn = open_db(tmp.path().to_str().unwrap()).unwrap();

        let mut det = make_detection(
            "det-1",
            "ff00",
            "/p.jpg",
            [0.1, 0.2, 0.3, 0.4],
            "/c.jpg",
        );
        det.embedding = Some(vec![0.5, -0.25, 1.0, 0.0]);
        insert_detection(&conn, &det).unwrap();

        let rows = detections_for_hash(&conn, "ff00").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].embedding, Some(vec![0.5, -0.25, 1.0, 0.0]));
    }

    #[test]
    fn delete_detections_removes_rows_and_unlinks_files() {
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().to_str().unwrap();
        let conn = open_db(data_dir).unwrap();

        // Write a real crop file so we can verify unlink
        let crop = tmp.path().join("fake_crop.jpg");
        std::fs::write(&crop, b"\x89PNG\x0d\x0a\x1a\x0a").unwrap();
        assert!(crop.exists());

        let det = make_detection(
            "det-1",
            "deadbeef",
            "/p.jpg",
            [0.1, 0.2, 0.3, 0.4],
            crop.to_str().unwrap(),
        );
        insert_detection(&conn, &det).unwrap();

        let n = delete_detections_for_hash(&conn, "deadbeef").unwrap();
        assert_eq!(n, 1);
        assert_eq!(detections_for_hash(&conn, "deadbeef").unwrap().len(), 0);
        assert!(!crop.exists(), "crop file should be unlinked on delete");
    }

    // ---- Clustering: pure math ----

    fn unit(v: Vec<f32>) -> Vec<f32> {
        let mut v = v;
        l2_normalize(&mut v);
        v
    }

    fn near_vec(base: &[f32], jitter: f32, seed: u32) -> Vec<f32> {
        // Deterministic pseudo-noise for tests
        let mut s = seed.wrapping_mul(2654435761);
        let mut out = Vec::with_capacity(base.len());
        for &b in base {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = ((s as i32) as f32) / (i32::MAX as f32); // in [-1, 1]
            out.push(b + jitter * n);
        }
        unit(out)
    }

    #[test]
    fn hac_groups_clearly_separated_identities() {
        // Two tight groups: "Alice" around e1, "Bob" around e2, 4 samples each
        let alice_base = unit(vec![1.0, 0.1, 0.0, 0.0, 0.0]);
        let bob_base = unit(vec![0.0, 0.0, 1.0, 0.1, 0.0]);
        let mut embs: Vec<Vec<f32>> = Vec::new();
        for s in 0..4 {
            embs.push(near_vec(&alice_base, 0.05, s));
        }
        for s in 100..104 {
            embs.push(near_vec(&bob_base, 0.05, s));
        }

        let groups = hac_cluster(&embs, 0.42);
        assert_eq!(groups.len(), 2, "should produce exactly 2 clusters");

        // Each cluster should contain exactly one identity's indices
        for g in &groups {
            let all_alice = g.iter().all(|&i| i < 4);
            let all_bob = g.iter().all(|&i| i >= 4);
            assert!(
                all_alice || all_bob,
                "cluster mixed Alice+Bob: {:?}",
                g
            );
        }
    }

    #[test]
    fn hac_keeps_singletons_below_threshold() {
        // 3 orthogonal identities — all distances near zero, no merges
        let a = unit(vec![1.0, 0.0, 0.0, 0.0]);
        let b = unit(vec![0.0, 1.0, 0.0, 0.0]);
        let c = unit(vec![0.0, 0.0, 1.0, 0.0]);
        let groups = hac_cluster(&[a, b, c], 0.42);
        assert_eq!(groups.len(), 3);
        for g in groups {
            assert_eq!(g.len(), 1);
        }
    }

    #[test]
    fn hac_handles_empty_and_single_inputs() {
        assert!(hac_cluster(&[], 0.5).is_empty());
        let one = hac_cluster(&[unit(vec![1.0, 0.0])], 0.5);
        assert_eq!(one, vec![vec![0]]);
    }

    #[test]
    fn match_to_existing_respects_threshold_and_category() {
        let alice_centroid = unit(vec![1.0, 0.0, 0.0]);
        let bob_centroid = unit(vec![0.0, 1.0, 0.0]);

        let alice_cluster = FaceCluster {
            id: "alice-c".into(),
            label: Some("Alice".into()),
            person_id: Some("alice-p".into()),
            category: "female".into(),
            centroid: Some(alice_centroid.clone()),
            member_count: 5,
            created_at: "t".into(),
            updated_at: "t".into(),
            synced_at: None,
        };
        let bob_cluster = FaceCluster {
            id: "bob-c".into(),
            label: Some("Bob".into()),
            person_id: Some("bob-p".into()),
            category: "male".into(),
            centroid: Some(bob_centroid.clone()),
            member_count: 5,
            created_at: "t".into(),
            updated_at: "t".into(),
            synced_at: None,
        };

        let make = |id: &str, emb: Vec<f32>, cat: &str| FaceDetection {
            id: id.into(),
            photo_hash: "h".into(),
            photo_path: "p".into(),
            bbox: [0.0, 0.0, 0.1, 0.1],
            crop_path: "c".into(),
            embedding: Some(emb),
            category: cat.into(),
            cluster_id: None,
            detected_at: "t".into(),
            synced_at: None,
            data_url: None,
        };

        let detections = vec![
            // Clearly Alice, category matches
            make("d1", near_vec(&alice_centroid, 0.01, 1), "female"),
            // Alice-shaped embedding but category "male" — MUST NOT match
            make("d2", near_vec(&alice_centroid, 0.01, 2), "male"),
            // Way off — below threshold
            make("d3", unit(vec![0.0, 0.0, 1.0]), "female"),
            // No embedding
            FaceDetection {
                embedding: None,
                ..make("d4", vec![0.0], "female")
            },
        ];

        let empty_members: std::collections::HashMap<String, Vec<Vec<f32>>> = Default::default();
        let results = match_to_existing_clusters(
            &detections,
            &[alice_cluster.clone(), bob_cluster.clone()],
            &empty_members,
            0.55,
        );

        assert_eq!(results.len(), 4);
        assert_eq!(
            results[0].as_ref().unwrap().0,
            "alice-c",
            "centroid fallback should match Alice when members are unloaded"
        );
        assert!(results[1].is_none(), "cross-category match should be rejected");
        assert!(results[2].is_none(), "below-threshold should not match");
        assert!(results[3].is_none(), "no-embedding should not match");

        // Max-over-members: a detection that's far from the mean but near ONE
        // member should still match. Synthesize a "young Alice" far from the
        // centroid but include it as a library member — a new photo near
        // young-Alice should land in the Alice cluster even though it's
        // below threshold vs the centroid.
        let young_alice = unit(vec![0.3, 0.95, 0.0]);
        let new_photo_near_young = near_vec(&young_alice, 0.01, 9);
        let new_det = make("d5", new_photo_near_young, "female");

        // Centroid is still the old alice centroid; without members, this won't match
        let without_members: Vec<Option<(String, f32)>> = match_to_existing_clusters(
            &[new_det.clone()],
            &[alice_cluster.clone()],
            &empty_members,
            0.55,
        );
        assert!(
            without_members[0].is_none(),
            "centroid-only: young-Alice photo should NOT match old-centroid Alice"
        );

        // With young_alice loaded as a member of alice_cluster, the same
        // detection MUST match via max-over-members.
        let mut members: std::collections::HashMap<String, Vec<Vec<f32>>> = Default::default();
        members.insert("alice-c".to_string(), vec![young_alice]);
        let with_members: Vec<Option<(String, f32)>> = match_to_existing_clusters(
            &[new_det],
            &[alice_cluster],
            &members,
            0.55,
        );
        assert_eq!(
            with_members[0].as_ref().unwrap().0,
            "alice-c",
            "max-over-members: young-Alice photo should match via library crop"
        );
    }

    // ---- Clustering: orchestrator + DB ----

    fn make_det(id: &str, photo_hash: &str, emb: Vec<f32>, category: &str) -> FaceDetection {
        FaceDetection {
            id: id.into(),
            photo_hash: photo_hash.into(),
            photo_path: format!("/photos/{}.jpg", photo_hash),
            bbox: [0.1, 0.2, 0.3, 0.4],
            crop_path: format!("/crops/{}.jpg", id),
            embedding: Some(emb),
            category: category.into(),
            cluster_id: None,
            detected_at: Utc::now().to_rfc3339(),
            synced_at: None,
            data_url: None,
        }
    }

    fn unique_bbox(i: usize) -> [f64; 4] {
        [0.1 + (i as f64) * 0.01, 0.2, 0.3, 0.4]
    }

    #[test]
    fn orchestrator_creates_new_clusters_and_stamps_detections() {
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().to_str().unwrap();
        let mut conn = open_db(data_dir).unwrap();

        // Two identities, 3 samples each. Unique bbox per det to respect UNIQUE.
        let alice = unit(vec![1.0, 0.1, 0.0, 0.0]);
        let bob = unit(vec![0.0, 0.0, 1.0, 0.1]);

        let mut ids = Vec::new();
        for i in 0..3 {
            let mut d = make_det(
                &format!("a-{}", i),
                &format!("h-a-{}", i),
                near_vec(&alice, 0.05, i as u32 + 1),
                "female",
            );
            d.bbox = unique_bbox(i);
            insert_detection(&conn, &d).unwrap();
            ids.push(d.id);
        }
        for i in 0..3 {
            let mut d = make_det(
                &format!("b-{}", i),
                &format!("h-b-{}", i),
                near_vec(&bob, 0.05, 100 + i as u32),
                "male",
            );
            d.bbox = unique_bbox(i + 10);
            insert_detection(&conn, &d).unwrap();
            ids.push(d.id);
        }

        let review =
            cluster_detections_by_ids(&mut conn, &ids, &ClusterThresholds::default()).unwrap();

        assert!(review.matched.is_empty(), "no existing clusters to match");
        assert!(review.orphans.is_empty());
        assert_eq!(
            review.new_clusters.len(),
            2,
            "should produce 2 new clusters (alice, bob)"
        );

        // Each new cluster has 3 members
        for nc in &review.new_clusters {
            assert_eq!(nc.detection_ids.len(), 3);
        }
        // Categories are preserved and not mixed
        let has_female = review.new_clusters.iter().any(|c| c.category == "female");
        let has_male = review.new_clusters.iter().any(|c| c.category == "male");
        assert!(has_female && has_male);

        // Detection rows now have cluster_id set
        let row_cluster_id: String = conn
            .query_row(
                "SELECT cluster_id FROM detections WHERE id = ?1",
                params!["a-0"],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!row_cluster_id.is_empty());

        // Cluster rows were written
        assert_eq!(count_clusters(&conn).unwrap(), 2);

        // member_count is maintained
        let mc: i64 = conn
            .query_row(
                "SELECT member_count FROM clusters WHERE id = ?1",
                params![row_cluster_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(mc, 3);
    }

    #[test]
    fn labeled_cluster_survives_force_rescan_and_re_collects_members() {
        // This is the exact bug the user reported: after labeling a cluster
        // and then doing a "force rescan," the labeled cluster disappeared
        // from the UI. Verifies that:
        //   1. Labeled clusters persist in the DB when their detections are deleted
        //   2. Re-detected embeddings re-match to the labeled cluster via centroid
        //   3. The ClusterReview response surfaces the labeled cluster with its label
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().to_str().unwrap();
        let mut conn = open_db(data_dir).unwrap();

        let alice = unit(vec![1.0, 0.1, 0.0, 0.0]);

        // Round 1: scan 3 photos with embeddings near alice's centroid
        let round1_ids: Vec<String> = (0..3)
            .map(|i| {
                let mut d = make_det(
                    &format!("r1-{}", i),
                    &format!("h-{}", i),
                    near_vec(&alice, 0.03, i as u32 + 1),
                    "female",
                );
                d.bbox = unique_bbox(i);
                insert_detection(&conn, &d).unwrap();
                d.id
            })
            .collect();

        let review1 = cluster_detections_by_ids(
            &mut conn,
            &round1_ids,
            &ClusterThresholds::default(),
        )
        .unwrap();
        assert_eq!(review1.new_clusters.len(), 1);
        let cluster_id = review1.new_clusters[0].cluster_id.clone();

        // User labels the cluster "Alice"
        label_cluster_in_db(&mut conn, &cluster_id, "Alice", None).unwrap();

        // Round 2: force-rescan — delete the photo_hash → detections for each photo
        for i in 0..3 {
            delete_detections_for_hash(&conn, &format!("h-{}", i)).unwrap();
        }

        // Labeled cluster's ROW must still exist even though its detections are gone
        let still_there: Option<String> = conn
            .query_row(
                "SELECT label FROM clusters WHERE id = ?1",
                params![cluster_id],
                |r| r.get(0),
            )
            .optional()
            .unwrap();
        assert_eq!(
            still_there.as_deref(),
            Some("Alice"),
            "labeled cluster should persist in DB across force-rescan"
        );

        // Insert fresh detections (simulating the post-rescan state)
        let round2_ids: Vec<String> = (0..3)
            .map(|i| {
                let mut d = make_det(
                    &format!("r2-{}", i),
                    &format!("h-{}", i), // SAME photo_hash as round 1
                    near_vec(&alice, 0.03, 100 + i as u32),
                    "female",
                );
                d.bbox = unique_bbox(i);
                insert_detection(&conn, &d).unwrap();
                d.id
            })
            .collect();

        // Cluster the new detections
        let review2 = cluster_detections_by_ids(
            &mut conn,
            &round2_ids,
            &ClusterThresholds::default(),
        )
        .unwrap();

        // All 3 new detections should have matched the existing labeled cluster
        assert_eq!(
            review2.matched.len(),
            3,
            "all 3 new detections should auto-match Alice's labeled cluster"
        );
        assert!(review2.new_clusters.is_empty());

        // The new `clusters` field must include Alice with her 3 new members AND
        // her existing label — this is the fix for the "UI loses my labels" bug.
        assert_eq!(
            review2.clusters.len(),
            1,
            "clusters list should surface the matched labeled cluster"
        );
        let alice_in_review = &review2.clusters[0];
        assert_eq!(alice_in_review.cluster_id, cluster_id);
        assert_eq!(alice_in_review.label.as_deref(), Some("Alice"));
        assert_eq!(alice_in_review.detections.len(), 3);
    }

    #[test]
    fn orchestrator_matches_new_detections_to_existing_labeled_cluster() {
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().to_str().unwrap();
        let mut conn = open_db(data_dir).unwrap();

        let alice = unit(vec![1.0, 0.1, 0.0, 0.0]);

        // Seed an already-labeled cluster (emulating user's prior work)
        let cluster_id = uuid::Uuid::new_v4().to_string();
        let centroid_blob = encode_embedding(&alice);
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO clusters (id, label, person_id, category, centroid, member_count, created_at, updated_at, synced_at)
             VALUES (?1, 'Alice', 'alice-p', 'female', ?2, 5, ?3, ?3, NULL)",
            params![cluster_id, centroid_blob, now],
        )
        .unwrap();

        // New detection that's clearly Alice
        let mut d = make_det(
            "new-alice",
            "h-new",
            near_vec(&alice, 0.02, 7),
            "female",
        );
        d.bbox = unique_bbox(99);
        insert_detection(&conn, &d).unwrap();

        let review = cluster_detections_by_ids(
            &mut conn,
            &["new-alice".to_string()],
            &ClusterThresholds::default(),
        )
        .unwrap();

        assert_eq!(review.matched.len(), 1);
        assert_eq!(review.matched[0].cluster_id, cluster_id);
        assert!(review.new_clusters.is_empty());
        assert!(review.matched[0].similarity >= 0.55);

        // Detection got stamped with the EXISTING cluster_id
        let stamped: String = conn
            .query_row(
                "SELECT cluster_id FROM detections WHERE id = 'new-alice'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stamped, cluster_id);

        // member_count refreshed: 1 new detection was added
        let mc: i64 = conn
            .query_row(
                "SELECT member_count FROM clusters WHERE id = ?1",
                params![cluster_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(mc, 1, "member_count reflects actual detections pointing here");
    }

    #[test]
    fn orchestrator_handles_orphans_without_embedding() {
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().to_str().unwrap();
        let mut conn = open_db(data_dir).unwrap();

        let mut d = make_det("orphan-1", "hh", vec![], "male");
        d.embedding = None;
        d.bbox = unique_bbox(0);
        insert_detection(&conn, &d).unwrap();

        let review = cluster_detections_by_ids(
            &mut conn,
            &["orphan-1".to_string()],
            &ClusterThresholds::default(),
        )
        .unwrap();

        assert_eq!(review.orphans, vec!["orphan-1".to_string()]);
        assert!(review.matched.is_empty());
        assert!(review.new_clusters.is_empty());
    }

    #[test]
    fn orchestrator_empty_input_is_noop() {
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().to_str().unwrap();
        let mut conn = open_db(data_dir).unwrap();

        let review =
            cluster_detections_by_ids(&mut conn, &[], &ClusterThresholds::default()).unwrap();
        assert!(review.matched.is_empty());
        assert!(review.new_clusters.is_empty());
        assert!(review.orphans.is_empty());
    }

    // ---- CRUD: label_cluster ----

    /// Helper that performs a full scan + cluster cycle in the DB and
    /// returns the newly-created cluster IDs. Keeps the CRUD tests short.
    fn seed_two_clusters(data_dir: &str) -> (Connection, String, String) {
        let mut conn = open_db(data_dir).unwrap();
        let alice = unit(vec![1.0, 0.1, 0.0, 0.0]);
        let bob = unit(vec![0.0, 0.0, 1.0, 0.1]);

        let mut ids = Vec::new();
        for i in 0..3 {
            let mut d = make_det(
                &format!("a-{}", i),
                &format!("h-a-{}", i),
                near_vec(&alice, 0.05, i as u32 + 1),
                "female",
            );
            d.bbox = unique_bbox(i);
            insert_detection(&conn, &d).unwrap();
            ids.push(d.id);
        }
        for i in 0..3 {
            let mut d = make_det(
                &format!("b-{}", i),
                &format!("h-b-{}", i),
                near_vec(&bob, 0.05, 100 + i as u32),
                "male",
            );
            d.bbox = unique_bbox(i + 10);
            insert_detection(&conn, &d).unwrap();
            ids.push(d.id);
        }

        let review =
            cluster_detections_by_ids(&mut conn, &ids, &ClusterThresholds::default()).unwrap();
        assert_eq!(review.new_clusters.len(), 2);

        // Return in a stable order: female first, male second
        let female = review
            .new_clusters
            .iter()
            .find(|c| c.category == "female")
            .unwrap()
            .cluster_id
            .clone();
        let male = review
            .new_clusters
            .iter()
            .find(|c| c.category == "male")
            .unwrap()
            .cluster_id
            .clone();
        (conn, female, male)
    }

    #[test]
    fn label_cluster_sets_name_and_generates_person_id() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, _) = seed_two_clusters(tmp.path().to_str().unwrap());

        label_cluster_in_db(&mut conn, &female_id, "Alice", None).unwrap();

        let (label, person_id): (Option<String>, Option<String>) = conn
            .query_row(
                "SELECT label, person_id FROM clusters WHERE id = ?1",
                params![female_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(label.as_deref(), Some("Alice"));
        let person_id = person_id.expect("person_id generated");
        assert!(!person_id.is_empty());
        assert!(
            uuid::Uuid::parse_str(&person_id).is_ok(),
            "person_id should be a UUID: {}",
            person_id
        );
    }

    #[test]
    fn label_cluster_is_idempotent_and_preserves_person_id() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, _) = seed_two_clusters(tmp.path().to_str().unwrap());

        label_cluster_in_db(&mut conn, &female_id, "Alice", None).unwrap();
        let pid1: String = conn
            .query_row(
                "SELECT person_id FROM clusters WHERE id = ?1",
                params![female_id],
                |r| r.get(0),
            )
            .unwrap();

        label_cluster_in_db(&mut conn, &female_id, "Alice Smith", None).unwrap();
        let (label, pid2): (String, String) = conn
            .query_row(
                "SELECT label, person_id FROM clusters WHERE id = ?1",
                params![female_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();

        assert_eq!(label, "Alice Smith", "rename should update label");
        assert_eq!(pid1, pid2, "person_id must be stable across renames");
    }

    #[test]
    fn label_cluster_rejects_empty_name() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, _) = seed_two_clusters(tmp.path().to_str().unwrap());
        let err = label_cluster_in_db(&mut conn, &female_id, "   ", None).unwrap_err();
        assert!(err.contains("empty"));
    }

    #[test]
    fn label_cluster_rejects_missing_cluster() {
        let tmp = TempDir::new().unwrap();
        let mut conn = open_db(tmp.path().to_str().unwrap()).unwrap();
        let err = label_cluster_in_db(&mut conn, "does-not-exist", "X", None).unwrap_err();
        assert!(err.contains("not found"));
    }

    // ---- CRUD: update_cluster_category ----

    #[test]
    fn update_cluster_category_cascades_to_all_detections() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, _male_id) =
            seed_two_clusters(tmp.path().to_str().unwrap());

        // Before: cluster is "female", its 3 detections are "female"
        let cat_before: String = conn
            .query_row(
                "SELECT category FROM clusters WHERE id = ?1",
                params![female_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cat_before, "female");

        update_cluster_category_in_db(&mut conn, &female_id, "male").unwrap();

        let cat_after: String = conn
            .query_row(
                "SELECT category FROM clusters WHERE id = ?1",
                params![female_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cat_after, "male");

        // All detections in that cluster now report "male" too
        let mut stmt = conn
            .prepare("SELECT category FROM detections WHERE cluster_id = ?1")
            .unwrap();
        let rows: Vec<String> = stmt
            .query_map(params![female_id], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|c| c == "male"));
    }

    #[test]
    fn update_cluster_category_rejects_bad_category() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, _) = seed_two_clusters(tmp.path().to_str().unwrap());
        let err = update_cluster_category_in_db(&mut conn, &female_id, "alien").unwrap_err();
        assert!(err.to_lowercase().contains("invalid"));
    }

    #[test]
    fn update_cluster_category_rejects_missing_cluster() {
        let tmp = TempDir::new().unwrap();
        let mut conn = open_db(tmp.path().to_str().unwrap()).unwrap();
        let err = update_cluster_category_in_db(&mut conn, "nope", "male").unwrap_err();
        assert!(err.contains("not found"));
    }

    #[test]
    fn update_cluster_category_is_noop_when_same() {
        // Setting the SAME category shouldn't break anything.
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, _) = seed_two_clusters(tmp.path().to_str().unwrap());
        update_cluster_category_in_db(&mut conn, &female_id, "female").unwrap();
        let cat: String = conn
            .query_row(
                "SELECT category FROM clusters WHERE id = ?1",
                params![female_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cat, "female");
    }

    // ---- CRUD: move_face_to_cluster ----

    #[test]
    fn move_face_updates_cluster_id_and_refreshes_both_centroids() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, male_id) =
            seed_two_clusters(tmp.path().to_str().unwrap());

        // Before: female cluster has 3, male has 3
        let (f_before, m_before): (i64, i64) = (
            conn.query_row(
                "SELECT member_count FROM clusters WHERE id = ?1",
                params![female_id],
                |r| r.get(0),
            )
            .unwrap(),
            conn.query_row(
                "SELECT member_count FROM clusters WHERE id = ?1",
                params![male_id],
                |r| r.get(0),
            )
            .unwrap(),
        );
        assert_eq!((f_before, m_before), (3, 3));

        // Move a-0 (in female cluster) to... wait, categories mismatch.
        // Use same-category move: move a-0 (female) to itself = no-op, so
        // instead test cross-cluster *same-category* by splitting first.
        // Use the simpler path: null the cluster_id first, then assign.
        move_face_to_cluster_in_db(&mut conn, "a-0", None).unwrap();
        let f_after: i64 = conn
            .query_row(
                "SELECT member_count FROM clusters WHERE id = ?1",
                params![female_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(f_after, 2, "moving a face out drops the count");

        // Move a-0 back to female cluster — count returns to 3
        move_face_to_cluster_in_db(&mut conn, "a-0", Some(&female_id)).unwrap();
        let f_final: i64 = conn
            .query_row(
                "SELECT member_count FROM clusters WHERE id = ?1",
                params![female_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(f_final, 3);
    }

    #[test]
    fn move_face_realigns_category_on_cross_category_move() {
        // The user routinely needs to fix Gemini's mis-gendered detections
        // by dragging a face into the right person's cluster — even when
        // that target cluster has a different category. The move is
        // permitted, and the detection's stored `category` is realigned
        // to match the destination so the row is internally consistent.
        let tmp = TempDir::new().unwrap();
        let (mut conn, _female_id, male_id) =
            seed_two_clusters(tmp.path().to_str().unwrap());

        move_face_to_cluster_in_db(&mut conn, "a-0", Some(&male_id))
            .expect("cross-category move must succeed");

        let (cid, cat): (Option<String>, String) = conn
            .query_row(
                "SELECT cluster_id, category FROM detections WHERE id = ?1",
                params!["a-0"],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(cid.as_deref(), Some(male_id.as_str()));
        assert_eq!(cat, "male", "category realigns to destination cluster");
    }

    #[test]
    fn move_face_deletes_source_cluster_when_it_empties() {
        let tmp = TempDir::new().unwrap();
        let mut conn = open_db(tmp.path().to_str().unwrap()).unwrap();

        // One detection → one cluster
        let alice = unit(vec![1.0, 0.0, 0.0]);
        let mut d = make_det("solo", "h-solo", alice, "female");
        d.bbox = unique_bbox(0);
        insert_detection(&conn, &d).unwrap();

        let review = cluster_detections_by_ids(
            &mut conn,
            &["solo".to_string()],
            &ClusterThresholds::default(),
        )
        .unwrap();
        assert_eq!(review.new_clusters.len(), 1);
        let cid = review.new_clusters[0].cluster_id.clone();
        assert_eq!(count_clusters(&conn).unwrap(), 1);

        // Move the one detection out — cluster should be deleted
        move_face_to_cluster_in_db(&mut conn, "solo", None).unwrap();
        assert_eq!(
            count_clusters(&conn).unwrap(),
            0,
            "empty cluster must be auto-deleted"
        );

        // And the cluster row is truly gone
        let gone: Option<String> = conn
            .query_row(
                "SELECT id FROM clusters WHERE id = ?1",
                params![cid],
                |r| r.get(0),
            )
            .optional()
            .unwrap();
        assert!(gone.is_none());
    }

    #[test]
    fn move_face_rejects_missing_detection() {
        let tmp = TempDir::new().unwrap();
        let mut conn = open_db(tmp.path().to_str().unwrap()).unwrap();
        let err = move_face_to_cluster_in_db(&mut conn, "nope", None).unwrap_err();
        assert!(err.contains("not found"));
    }

    // ---- CRUD: split_cluster ----

    #[test]
    fn split_cluster_creates_new_cluster_and_recomputes_source() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, _) = seed_two_clusters(tmp.path().to_str().unwrap());

        let before = count_clusters(&conn).unwrap();
        let new_id = split_cluster_in_db(
            &mut conn,
            &["a-0".to_string(), "a-1".to_string()],
        )
        .unwrap();

        assert_eq!(count_clusters(&conn).unwrap(), before + 1);

        // The new cluster has the 2 moved faces; the source has 1 left
        let new_count: i64 = conn
            .query_row(
                "SELECT member_count FROM clusters WHERE id = ?1",
                params![new_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(new_count, 2);

        let src_count: i64 = conn
            .query_row(
                "SELECT member_count FROM clusters WHERE id = ?1",
                params![female_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(src_count, 1);

        // The new cluster inherits category from the faces
        let new_cat: String = conn
            .query_row(
                "SELECT category FROM clusters WHERE id = ?1",
                params![new_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(new_cat, "female");
    }

    #[test]
    fn split_cluster_deletes_source_when_fully_drained() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, _) = seed_two_clusters(tmp.path().to_str().unwrap());

        split_cluster_in_db(
            &mut conn,
            &[
                "a-0".to_string(),
                "a-1".to_string(),
                "a-2".to_string(),
            ],
        )
        .unwrap();

        // Source cluster had exactly these 3 members → now empty → gone
        let src_exists: Option<String> = conn
            .query_row(
                "SELECT id FROM clusters WHERE id = ?1",
                params![female_id],
                |r| r.get(0),
            )
            .optional()
            .unwrap();
        assert!(src_exists.is_none());
    }

    #[test]
    fn split_cluster_rejects_mixed_categories() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, _, _) = seed_two_clusters(tmp.path().to_str().unwrap());
        // a-0 is female, b-0 is male — mixing categories is not allowed
        let err = split_cluster_in_db(
            &mut conn,
            &["a-0".to_string(), "b-0".to_string()],
        )
        .unwrap_err();
        assert!(err.contains("categories"));
    }

    #[test]
    fn split_cluster_rejects_empty_input() {
        let tmp = TempDir::new().unwrap();
        let mut conn = open_db(tmp.path().to_str().unwrap()).unwrap();
        let err = split_cluster_in_db(&mut conn, &[]).unwrap_err();
        assert!(err.contains("at least one"));
    }

    // ---- CRUD: merge_clusters ----

    #[test]
    fn merge_clusters_moves_detections_and_deletes_source() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, _) = seed_two_clusters(tmp.path().to_str().unwrap());

        // Create a second female cluster via split, then merge it back
        let split_id =
            split_cluster_in_db(&mut conn, &["a-0".to_string()]).unwrap();
        assert_eq!(count_clusters(&conn).unwrap(), 3); // female, male, split

        merge_clusters_in_db(&mut conn, &split_id, &female_id).unwrap();

        // Source cluster is gone
        let src_exists: Option<String> = conn
            .query_row(
                "SELECT id FROM clusters WHERE id = ?1",
                params![split_id],
                |r| r.get(0),
            )
            .optional()
            .unwrap();
        assert!(src_exists.is_none());

        // Destination now has all 3 female detections
        let count: i64 = conn
            .query_row(
                "SELECT member_count FROM clusters WHERE id = ?1",
                params![female_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 3);
    }

    #[test]
    fn merge_clusters_rejects_cross_category() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, male_id) =
            seed_two_clusters(tmp.path().to_str().unwrap());
        let err = merge_clusters_in_db(&mut conn, &male_id, &female_id).unwrap_err();
        assert!(err.contains("category"));
    }

    #[test]
    fn merge_clusters_rejects_self_merge() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, _) = seed_two_clusters(tmp.path().to_str().unwrap());
        let err = merge_clusters_in_db(&mut conn, &female_id, &female_id).unwrap_err();
        assert!(err.contains("itself"));
    }

    // ---- CRUD: remove_detection ----

    #[test]
    fn remove_detection_detaches_from_cluster_but_keeps_row() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, _) = seed_two_clusters(tmp.path().to_str().unwrap());

        remove_detection_in_db(&mut conn, "a-0").unwrap();

        // Row still exists, but with cluster_id = NULL
        let cluster_id: Option<String> = conn
            .query_row(
                "SELECT cluster_id FROM detections WHERE id = ?1",
                params!["a-0"],
                |r| r.get(0),
            )
            .unwrap();
        assert!(cluster_id.is_none());

        // Source cluster member_count dropped
        let count: i64 = conn
            .query_row(
                "SELECT member_count FROM clusters WHERE id = ?1",
                params![female_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn remove_detection_deletes_cluster_if_last_member() {
        let tmp = TempDir::new().unwrap();
        let mut conn = open_db(tmp.path().to_str().unwrap()).unwrap();
        let alice = unit(vec![1.0, 0.0, 0.0]);
        let mut d = make_det("solo", "h-solo", alice, "female");
        d.bbox = unique_bbox(0);
        insert_detection(&conn, &d).unwrap();
        cluster_detections_by_ids(
            &mut conn,
            &["solo".to_string()],
            &ClusterThresholds::default(),
        )
        .unwrap();
        assert_eq!(count_clusters(&conn).unwrap(), 1);

        remove_detection_in_db(&mut conn, "solo").unwrap();
        assert_eq!(count_clusters(&conn).unwrap(), 0);
    }

    // ---- CRUD: remove_cluster ----

    #[test]
    fn remove_cluster_deletes_cluster_and_detaches_all_members() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, male_id) =
            seed_two_clusters(tmp.path().to_str().unwrap());
        assert_eq!(count_clusters(&conn).unwrap(), 2);

        let detached = remove_cluster_in_db(&mut conn, &female_id).unwrap();
        assert_eq!(detached, 3);

        // Cluster is gone
        assert_eq!(count_clusters(&conn).unwrap(), 1);
        let gone: Option<String> = conn
            .query_row(
                "SELECT id FROM clusters WHERE id = ?1",
                params![female_id],
                |r| r.get(0),
            )
            .optional()
            .unwrap();
        assert!(gone.is_none());

        // But detection rows still exist with cluster_id = NULL
        let orphaned: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM detections WHERE cluster_id IS NULL AND id LIKE 'a-%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(orphaned, 3, "detections kept but detached");

        // Other cluster untouched
        let mc: i64 = conn
            .query_row(
                "SELECT member_count FROM clusters WHERE id = ?1",
                params![male_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(mc, 3);
    }

    #[test]
    fn remove_cluster_rejects_missing_cluster() {
        let tmp = TempDir::new().unwrap();
        let mut conn = open_db(tmp.path().to_str().unwrap()).unwrap();
        let err = remove_cluster_in_db(&mut conn, "nope").unwrap_err();
        assert!(err.contains("not found"));
    }

    // ---- get_people_for_photo ----

    #[test]
    fn get_people_for_photo_returns_labeled_cluster_names() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, male_id) =
            seed_two_clusters(tmp.path().to_str().unwrap());

        // Label both
        label_cluster_in_db(&mut conn, &female_id, "Alice", None).unwrap();
        label_cluster_in_db(&mut conn, &male_id, "Bob", None).unwrap();

        // Put both in the SAME photo by rewriting photo_path on one row
        // (seed_two_clusters gave each detection its own photo_path).
        conn.execute(
            "UPDATE detections SET photo_path = '/photos/group.jpg' WHERE id IN ('a-0', 'b-0')",
            [],
        )
        .unwrap();

        let names =
            get_people_for_photo_in_db(&conn, "/photos/group.jpg", 3).unwrap();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"Alice".to_string()));
        assert!(names.contains(&"Bob".to_string()));
    }

    #[test]
    fn get_people_for_photo_ignores_unlabeled_clusters() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, _) = seed_two_clusters(tmp.path().to_str().unwrap());

        // Label only one of the two clusters
        label_cluster_in_db(&mut conn, &female_id, "Alice", None).unwrap();

        // a-0 is in labeled cluster; b-0 is in unlabeled cluster. Both in same photo.
        conn.execute(
            "UPDATE detections SET photo_path = '/photos/mix.jpg' WHERE id IN ('a-0', 'b-0')",
            [],
        )
        .unwrap();

        let names = get_people_for_photo_in_db(&conn, "/photos/mix.jpg", 3).unwrap();
        assert_eq!(names, vec!["Alice".to_string()]);
    }

    #[test]
    fn get_people_for_photo_deduplicates_same_label_across_detections() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, _) = seed_two_clusters(tmp.path().to_str().unwrap());
        label_cluster_in_db(&mut conn, &female_id, "Alice", None).unwrap();

        // All three Alice detections in one photo
        conn.execute(
            "UPDATE detections SET photo_path = '/photos/alice_trio.jpg'
             WHERE id IN ('a-0', 'a-1', 'a-2')",
            [],
        )
        .unwrap();

        let names =
            get_people_for_photo_in_db(&conn, "/photos/alice_trio.jpg", 3).unwrap();
        assert_eq!(names, vec!["Alice".to_string()], "SELECT DISTINCT collapses duplicates");
    }

    #[test]
    fn get_people_for_photo_caps_at_max_people() {
        let tmp = TempDir::new().unwrap();
        let (mut conn, female_id, male_id) =
            seed_two_clusters(tmp.path().to_str().unwrap());
        label_cluster_in_db(&mut conn, &female_id, "Alice", None).unwrap();
        label_cluster_in_db(&mut conn, &male_id, "Bob", None).unwrap();

        conn.execute(
            "UPDATE detections SET photo_path = '/photos/duo.jpg' WHERE id IN ('a-0', 'b-0')",
            [],
        )
        .unwrap();

        let names = get_people_for_photo_in_db(&conn, "/photos/duo.jpg", 1).unwrap();
        assert_eq!(names.len(), 1);
    }

    #[test]
    fn get_people_for_photo_empty_when_no_detections() {
        let tmp = TempDir::new().unwrap();
        let conn = open_db(tmp.path().to_str().unwrap()).unwrap();
        let names =
            get_people_for_photo_in_db(&conn, "/nonexistent.jpg", 3).unwrap();
        assert!(names.is_empty());
    }

    #[test]
    fn photo_hash_is_stable_and_content_based() {
        let tmp = TempDir::new().unwrap();
        let a = tmp.path().join("a.bin");
        let b = tmp.path().join("b.bin");
        let c = tmp.path().join("c.bin");
        std::fs::write(&a, b"hello world").unwrap();
        std::fs::write(&b, b"hello world").unwrap(); // same content, different path
        std::fs::write(&c, b"different").unwrap();

        let ha = compute_photo_hash_from_path(&a).unwrap();
        let hb = compute_photo_hash_from_path(&b).unwrap();
        let hc = compute_photo_hash_from_path(&c).unwrap();

        assert_eq!(ha, hb, "identical content must hash identically");
        assert_ne!(ha, hc, "different content must hash differently");
        assert_eq!(ha.len(), 16, "hash should be 16 hex chars (64-bit)");
    }
}
