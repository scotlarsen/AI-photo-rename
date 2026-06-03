use base64::Engine;
use image::GenericImageView;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::ai_caption::prepare_image;
// face_embedding module no longer used — Gemini handles face matching visually
use crate::commands::thumbnail::{apply_orientation, read_exif_orientation};

/// Global lock for manifest file access to prevent concurrent read-modify-write corruption.
static MANIFEST_LOCK: Mutex<()> = Mutex::new(());

/// Category for a face in the library — used to reduce comparison set during recognition
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum FaceCategory {
    Male,
    Female,
    Pet,
}

/// A named face in the user's face library (stored on disk)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceEntry {
    pub id: String,
    /// Groups photos of the SAME individual. Multiple entries with same person_id = same person.
    /// Same name + different person_id = different people who share a name.
    #[serde(default)]
    pub person_id: Option<String>,
    pub name: String,
    /// Path to the cropped face image file
    pub image_path: String,
    pub created_at: String,
    /// 512-dim ArcFace embedding for local face recognition
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedding: Option<Vec<f32>>,
    /// Category: male, female, or pet
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<FaceCategory>,
    /// Persisted quality score for this saved sample so the UI does not need to
    /// rescore every library face on startup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_score: Option<FaceSampleScore>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_score_version: Option<String>,
}

/// A named face with embedded image data for the frontend
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceEntryWithImage {
    pub id: String,
    pub person_id: String,
    pub name: String,
    pub image_path: String,
    pub data_url: String,
    pub created_at: String,
    /// Category: "male", "female", "pet", or null for uncategorized
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_score: Option<FaceSampleScore>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage_score: Option<PersonCoverageScore>,
}

/// Face library manifest stored as JSON
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FaceLibrary {
    pub faces: Vec<FaceEntry>,
    /// Model identifier used to compute embeddings. When this changes,
    /// all embeddings are invalidated and recomputed.
    #[serde(default)]
    pub embedding_model: Option<String>,
}

/// A detected face bounding box from Gemini
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedFace {
    /// Unique ID for this detection
    pub id: String,
    /// Path to the cropped face image (ALIGNED for human faces)
    pub crop_path: String,
    /// Base64 data URL of the cropped face image
    pub data_url: String,
    /// Bounding box as fractions of image dimensions [x, y, width, height]
    pub bbox: [f64; 4],
    /// Category: "male", "female", or "pet"
    pub category: String,
}

/// Result of face recognition on a single photo
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecognitionResult {
    pub file_path: String,
    pub people: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecognitionDiagnosticsReport {
    pub generated_at: String,
    pub file_path: String,
    pub matched_people: Vec<String>,
    pub summary: RecognitionDiagnosticsSummary,
    pub decisions: Vec<RecognitionDecision>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecognitionDecision {
    pub face_index: usize,
    pub source: String,
    pub detected_category: Option<String>,
    pub accepted_name: Option<String>,
    pub accepted_score: Option<f32>,
    pub acceptance_mode: Option<String>,
    pub added_to_output: bool,
    pub rejection_reason: Option<String>,
    pub top_candidates: Vec<RecognitionCandidateSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecognitionDiagnosticsSummary {
    pub primary_gemini_detections: usize,
    pub second_pass_gemini_detections: usize,
    pub direct_insightface_detections: usize,
    pub accepted_primary_gemini_matches: usize,
    pub accepted_second_pass_gemini_matches: usize,
    pub accepted_direct_matches: usize,
    pub accepted_borderline_matches: usize,
    pub rejected_faces: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecognitionCandidateSnapshot {
    pub name: String,
    pub score: f32,
    pub best_sample: f32,
    pub centroid_similarity: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceLibraryQualityReport {
    pub generated_at: String,
    pub summary: FaceLibraryQualitySummary,
    pub people: Vec<PersonQualityReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceSampleScore {
    pub rating: String,
    pub score: u8,
    pub summary: String,
    pub reasons: Vec<String>,
    pub warnings: Vec<String>,
    pub detected_face_count: usize,
    pub has_embedding: bool,
    pub target_person_name: Option<String>,
    pub target_score: Option<f32>,
    pub nearest_other_name: Option<String>,
    pub nearest_other_score: Option<f32>,
    pub margin_to_other: Option<f32>,
    pub is_outlier_for_target: bool,
    pub is_ambiguous_with_other: bool,
}

const FACE_SAMPLE_SCORE_VERSION: &str = "2026-04-05-v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceLibraryQualitySummary {
    pub total_faces: usize,
    pub total_people: usize,
    pub people_with_single_sample: usize,
    pub people_with_missing_embeddings: usize,
    pub people_with_outliers: usize,
    pub faces_missing_embeddings: usize,
    pub outlier_faces: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonQualityReport {
    pub person_id: String,
    pub name: String,
    pub face_count: usize,
    pub embedded_face_count: usize,
    pub missing_embedding_face_ids: Vec<String>,
    pub category: Option<String>,
    pub centroid_available: bool,
    pub mean_pairwise_similarity: Option<f32>,
    pub min_pairwise_similarity: Option<f32>,
    pub max_pairwise_similarity: Option<f32>,
    pub coverage_score: PersonCoverageScore,
    pub flags: Vec<String>,
    pub samples: Vec<FaceSampleQuality>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonCoverageScore {
    pub rating: String,
    pub score: u8,
    pub sample_count: usize,
    pub reasons: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceSampleQuality {
    pub face_id: String,
    pub image_path: String,
    pub category: Option<String>,
    pub has_embedding: bool,
    pub centroid_similarity: Option<f32>,
    pub is_outlier: bool,
}

// ===== Gemini request/response types (reused from ai_caption pattern) =====

#[derive(Debug, Serialize)]
struct GeminiRequest {
    contents: Vec<GeminiContent>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "generationConfig")]
    generation_config: Option<GenerationConfig>,
}

#[derive(Debug, Serialize)]
struct GenerationConfig {
    temperature: f32,
}

#[derive(Debug, Serialize)]
struct GeminiContent {
    parts: Vec<GeminiPart>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum GeminiPart {
    Text { text: String },
    InlineData { inline_data: InlineData },
}

#[derive(Debug, Serialize)]
struct InlineData {
    mime_type: String,
    data: String,
}

#[derive(Debug, Deserialize)]
struct GeminiResponse {
    candidates: Option<Vec<GeminiCandidate>>,
}

#[derive(Debug, Deserialize)]
struct GeminiCandidate {
    content: GeminiResponseContent,
}

#[derive(Debug, Deserialize)]
struct GeminiResponseContent {
    parts: Vec<GeminiResponsePart>,
}

#[derive(Debug, Deserialize)]
struct GeminiResponsePart {
    text: Option<String>,
}

/// Read a JPEG file and return as a base64 data URL
fn file_to_data_url(path: &str) -> String {
    match std::fs::read(path) {
        Ok(data) => {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&data);
            format!("data:image/jpeg;base64,{}", b64)
        }
        Err(e) => {
            log::warn!("[face] Failed to read face image '{}': {}", path, e);
            String::new()
        }
    }
}

// ONNX embedding code removed — Gemini handles face matching visually.
// See recognize_faces() below for the Gemini-based approach.

// ===== Face Library CRUD =====

fn library_path(data_dir: &str) -> std::path::PathBuf {
    Path::new(data_dir).join("face_library")
}

fn manifest_path(data_dir: &str) -> std::path::PathBuf {
    library_path(data_dir).join("manifest.json")
}

fn load_library(data_dir: &str) -> Result<FaceLibrary, String> {
    let path = manifest_path(data_dir);
    if !path.exists() {
        return Ok(FaceLibrary::default());
    }
    let data = std::fs::read_to_string(&path)
        .map_err(|e| format!("Failed to read face library: {}", e))?;
    let mut library: FaceLibrary =
        serde_json::from_str(&data).map_err(|e| format!("Failed to parse face library: {}", e))?;

    // Migration: assign person_id to entries that don't have one.
    // Group existing entries by name — assume same name = same person for migration.
    let mut needs_save = false;
    let mut name_to_person: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for face in &mut library.faces {
        if face.person_id.is_none() {
            let person_id = name_to_person
                .entry(face.name.clone())
                .or_insert_with(|| uuid::Uuid::new_v4().to_string())
                .clone();
            face.person_id = Some(person_id);
            needs_save = true;
        }
    }
    if needs_save {
        log::info!(
            "[face] Migrated {} faces to person_id model",
            library.faces.len()
        );
        let _ = save_library(data_dir, &library);
    }

    Ok(library)
}

/// Read-only view of the face library for sibling modules (e.g. face_clustering).
/// Returns the library as-is after any lazy person_id migration that `load_library`
/// performs. Kept as a thin wrapper so the private `load_library` internals stay
/// local to this module.
pub(super) fn load_library_for_seed(data_dir: &str) -> Result<FaceLibrary, String> {
    load_library(data_dir)
}

fn save_library(data_dir: &str, library: &FaceLibrary) -> Result<(), String> {
    let dir = library_path(data_dir);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create face library dir: {}", e))?;
    let json = serde_json::to_string_pretty(library)
        .map_err(|e| format!("Failed to serialize face library: {}", e))?;
    std::fs::write(manifest_path(data_dir), json)
        .map_err(|e| format!("Failed to write face library: {}", e))
}

fn diagnostics_dir(data_dir: &str) -> PathBuf {
    library_path(data_dir).join("diagnostics")
}

fn ensure_diagnostics_dir(data_dir: &str) -> Result<PathBuf, String> {
    let dir = diagnostics_dir(data_dir);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create diagnostics dir: {}", e))?;
    Ok(dir)
}

fn sanitize_for_filename(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
        } else if ch == '-' || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

fn category_to_string(category: Option<&FaceCategory>) -> Option<String> {
    category.map(|c| match c {
        FaceCategory::Male => "male".to_string(),
        FaceCategory::Female => "female".to_string(),
        FaceCategory::Pet => "pet".to_string(),
    })
}

fn write_json_file<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let json = serde_json::to_string_pretty(value)
        .map_err(|e| format!("Failed to serialize JSON: {}", e))?;
    std::fs::write(path, json).map_err(|e| format!("Failed to write {}: {}", path.display(), e))
}

fn face_entry_to_with_image(
    f: FaceEntry,
    coverage_scores: &std::collections::HashMap<String, PersonCoverageScore>,
) -> FaceEntryWithImage {
    let data_url = file_to_data_url(&f.image_path);
    let person_id = f.person_id.unwrap_or_else(|| f.id.clone());
    let category = f.category.map(|c| match c {
        FaceCategory::Male => "male".to_string(),
        FaceCategory::Female => "female".to_string(),
        FaceCategory::Pet => "pet".to_string(),
    });
    FaceEntryWithImage {
        id: f.id,
        person_id: person_id.clone(),
        name: f.name,
        image_path: f.image_path,
        data_url,
        created_at: f.created_at,
        category,
        sample_score: f.sample_score,
        coverage_score: coverage_scores.get(&person_id).cloned(),
    }
}

fn compute_face_sample_score(
    library: &FaceLibrary,
    image_path: &str,
    person_id: Option<&str>,
    category: Option<&str>,
) -> FaceSampleScore {
    let person_profiles = build_person_profiles(library);
    let detected_category = category;

    let detected_faces =
        super::face_embedding::extract_faces(image_path, super::face_embedding::DEFAULT_ENDPOINT)
            .unwrap_or_default();

    let detected_face_count = detected_faces.len();
    let best_face = detected_faces.iter().max_by(|a, b| {
        a.prob
            .partial_cmp(&b.prob)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let Some(best_face) = best_face else {
        if matches!(detected_category, Some("pet")) {
            return score_pet_sample_without_embedding(image_path, library, person_id);
        }
        return FaceSampleScore {
            rating: "poor".to_string(),
            score: 0,
            summary: "No usable face could be extracted from this sample.".to_string(),
            reasons: Vec::new(),
            warnings: vec![
                "InsightFace could not extract a face embedding from this crop.".to_string(),
            ],
            detected_face_count: 0,
            has_embedding: false,
            target_person_name: None,
            target_score: None,
            nearest_other_name: None,
            nearest_other_score: None,
            margin_to_other: None,
            is_outlier_for_target: false,
            is_ambiguous_with_other: false,
        };
    };

    let Some(embedding) = best_face.embedding.as_ref() else {
        if matches!(detected_category, Some("pet")) {
            return score_pet_sample_without_embedding(image_path, library, person_id);
        }
        return FaceSampleScore {
            rating: "poor".to_string(),
            score: 10,
            summary: "This crop did not produce a usable face embedding.".to_string(),
            reasons: Vec::new(),
            warnings: vec![
                "The face detector found a face, but embedding extraction failed.".to_string(),
            ],
            detected_face_count,
            has_embedding: false,
            target_person_name: None,
            target_score: None,
            nearest_other_name: None,
            nearest_other_score: None,
            margin_to_other: None,
            is_outlier_for_target: false,
            is_ambiguous_with_other: false,
        };
    };

    score_face_sample_against_library(
        embedding,
        detected_category,
        &person_profiles,
        person_id,
        detected_face_count,
        Some(best_face.prob),
    )
}

fn invalidate_all_persisted_sample_scores(library: &mut FaceLibrary) {
    for face in &mut library.faces {
        face.sample_score = None;
        face.sample_score_version = None;
    }
}

fn persist_recognition_diagnostics(
    data_dir: &str,
    report: &RecognitionDiagnosticsReport,
) -> Result<(), String> {
    let dir = ensure_diagnostics_dir(data_dir)?.join("recognition");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create recognition diagnostics dir: {}", e))?;

    let stem = Path::new(&report.file_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("photo");
    let safe_stem = sanitize_for_filename(stem);
    let timestamp = chrono::Utc::now().format("%Y%m%dT%H%M%S%.3fZ");
    let report_path = dir.join(format!("{}_{}.json", timestamp, safe_stem));
    write_json_file(&report_path, report)?;
    write_json_file(&dir.join("latest.json"), report)?;
    Ok(())
}

/// List all faces in the library with embedded image data
#[tauri::command]
pub async fn list_faces(data_dir: String) -> Result<Vec<FaceEntryWithImage>, String> {
    // Load library under lock, rescore stale faces in-memory, then merge
    // scores back safely without overwriting concurrent changes.
    let library = tokio::task::spawn_blocking({
        let data_dir = data_dir.clone();
        move || {
            let _lock = MANIFEST_LOCK
                .lock()
                .map_err(|e| format!("Lock error: {}", e))?;
            load_library(&data_dir)
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))??;

    // Return immediately with whatever scores are available.
    // Stale scores will be recomputed in the background and persisted for next load.
    let has_stale = library
        .faces
        .iter()
        .any(|f| {
            f.sample_score.is_none()
                || f.sample_score_version.as_deref() != Some(FACE_SAMPLE_SCORE_VERSION)
        });

    let result = tokio::task::spawn_blocking({
        let library = library.clone();
        move || {
            let coverage_scores = build_person_coverage_scores(&library);
            Ok::<Vec<FaceEntryWithImage>, String>(
                library
                    .faces
                    .into_iter()
                    .map(|face| face_entry_to_with_image(face, &coverage_scores))
                    .collect(),
            )
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))??;

    // Fire-and-forget: rescore stale faces in background and persist
    if has_stale {
        let stale_ids: Vec<String> = library
            .faces
            .iter()
            .filter(|f| {
                f.sample_score.is_none()
                    || f.sample_score_version.as_deref() != Some(FACE_SAMPLE_SCORE_VERSION)
            })
            .map(|f| f.id.clone())
            .collect();

        tokio::spawn(async move {
            let lib_snapshot = library;
            let computed = tokio::task::spawn_blocking(move || {
                let mut scores = Vec::new();
                for face in &lib_snapshot.faces {
                    if !stale_ids.contains(&face.id) {
                        continue;
                    }
                    let category = category_to_string(face.category.as_ref());
                    let score = compute_face_sample_score(
                        &lib_snapshot,
                        &face.image_path,
                        face.person_id.as_deref(),
                        category.as_deref(),
                    );
                    scores.push((face.id.clone(), score));
                }
                scores
            })
            .await;

            if let Ok(scores) = computed {
                if scores.is_empty() {
                    return;
                }
                let _ = tokio::task::spawn_blocking(move || {
                    let _lock = match MANIFEST_LOCK.lock() {
                        Ok(l) => l,
                        Err(_) => return,
                    };
                    let mut current = match load_library(&data_dir) {
                        Ok(lib) => lib,
                        Err(_) => return,
                    };
                    let mut changed = false;
                    for (id, score) in scores {
                        if let Some(face) = current.faces.iter_mut().find(|f| f.id == id) {
                            face.sample_score = Some(score);
                            face.sample_score_version =
                                Some(FACE_SAMPLE_SCORE_VERSION.to_string());
                            changed = true;
                        }
                    }
                    if changed {
                        let _ = save_library(&data_dir, &current);
                    }
                })
                .await;
            }
        });
    }

    Ok(result)
}

/// Add a face to the library from a cropped image path.
/// If person_id is provided, adds as another photo of that person.
/// If person_id is null, creates a new person.
/// Category should be "male", "female", or "pet".
#[tauri::command]
pub async fn add_face(
    data_dir: String,
    name: String,
    source_image_path: String,
    person_id: Option<String>,
    category: Option<String>,
) -> Result<FaceEntryWithImage, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let resolved_person_id =
        person_id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let parsed_category = parse_category(category.as_deref());

    // Step 1: Copy and orient the image (no lock needed)
    let (image_path, category_str) = tokio::task::spawn_blocking({
        let data_dir = data_dir.clone();
        let name = name.clone();
        let id = id.clone();
        let parsed_category = parsed_category.clone();
        move || -> Result<(String, Option<String>), String> {
            let face_dir = library_path(&data_dir);
            std::fs::create_dir_all(&face_dir)
                .map_err(|e| format!("Failed to create face library dir: {}", e))?;

            let dest_path = face_dir.join(format!("{}.jpg", id));
            // Use the polymorphic loader so HEIC/AVIF/RAW source photos
            // are decoded via exiftool's embedded preview.
            let source_img =
                crate::commands::thumbnail::open_image_any_format(&source_image_path)?;
            let orientation = read_exif_orientation(&source_image_path);
            let oriented = apply_orientation(source_img, orientation);
            oriented
                .save(&dest_path)
                .map_err(|e| format!("Failed to save face image: {}", e))?;

            let image_path = dest_path.to_string_lossy().to_string();
            let category_str = parsed_category.as_ref().map(|c| match c {
                FaceCategory::Male => "male".to_string(),
                FaceCategory::Female => "female".to_string(),
                FaceCategory::Pet => "pet".to_string(),
            });

            log::info!("[face] Prepared face image for '{}' at {}", name, image_path);
            Ok((image_path, category_str))
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))??;

    // Step 2: Compute embedding without holding the lock (HTTP call)
    let embedding = tokio::task::spawn_blocking({
        let image_path = image_path.clone();
        let name = name.clone();
        move || -> Option<Vec<f32>> {
            match super::face_embedding::extract_faces(
                &image_path,
                super::face_embedding::DEFAULT_ENDPOINT,
            ) {
                Ok(faces) => {
                    if let Some(face) = faces.first() {
                        if let Some(ref emb) = face.embedding {
                            log::info!(
                                "[face] Computed InsightFace embedding for '{}' ({}D)",
                                name,
                                emb.len()
                            );
                            Some(emb.clone())
                        } else {
                            log::warn!("[face] InsightFace returned no embedding for '{}'", name);
                            None
                        }
                    } else {
                        log::warn!("[face] InsightFace detected no face in crop for '{}'", name);
                        None
                    }
                }
                Err(e) => {
                    log::warn!(
                        "[face] InsightFace unavailable, skipping embedding for '{}': {}",
                        name,
                        e
                    );
                    None
                }
            }
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?;

    // Step 3: Save to library under lock (fast — no HTTP calls)
    let result = tokio::task::spawn_blocking(move || {
        let _lock = MANIFEST_LOCK
            .lock()
            .map_err(|e| format!("Lock error: {}", e))?;
        let mut library = load_library(&data_dir)?;

        if library.faces.len() >= 50 {
            return Err("Maximum 50 faces per library".to_string());
        }

        let created_at = chrono::Utc::now().to_rfc3339();
        let entry = FaceEntry {
            id: id.clone(),
            person_id: Some(resolved_person_id.clone()),
            name: name.clone(),
            image_path,
            created_at,
            embedding,
            category: parsed_category,
            sample_score: None,
            sample_score_version: None,
        };

        library.faces.push(entry);
        invalidate_all_persisted_sample_scores(&mut library);
        save_library(&data_dir, &library)?;
        let saved_entry = library
            .faces
            .iter()
            .find(|face| face.id == id)
            .cloned()
            .ok_or_else(|| "Saved face missing after write".to_string())?;
        let coverage_scores = build_person_coverage_scores(&library);
        log::info!(
            "[face] Saved face '{}' (person_id={}, category={:?}) to library",
            name,
            resolved_person_id,
            category_str
        );

        Ok(face_entry_to_with_image(saved_entry, &coverage_scores))
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?;

    result
}

/// Parse a category string into a FaceCategory
fn parse_category(category: Option<&str>) -> Option<FaceCategory> {
    match category {
        Some("male") => Some(FaceCategory::Male),
        Some("female") => Some(FaceCategory::Female),
        Some("pet") => Some(FaceCategory::Pet),
        _ => None,
    }
}

/// Update the category of a face in the library
#[tauri::command]
pub async fn update_face_category(
    data_dir: String,
    face_id: String,
    category: String,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let _lock = MANIFEST_LOCK
            .lock()
            .map_err(|e| format!("Lock error: {}", e))?;
        let mut library = load_library(&data_dir)?;
        if let Some(face) = library.faces.iter_mut().find(|f| f.id == face_id) {
            face.category = parse_category(Some(&category));
            invalidate_all_persisted_sample_scores(&mut library);
            save_library(&data_dir, &library)?;
            Ok(())
        } else {
            Err("Face not found".to_string())
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Remove a face from the library
#[tauri::command]
pub async fn remove_face(data_dir: String, face_id: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let _lock = MANIFEST_LOCK
            .lock()
            .map_err(|e| format!("Lock error: {}", e))?;
        let mut library = load_library(&data_dir)?;
        if let Some(pos) = library.faces.iter().position(|f| f.id == face_id) {
            let entry = library.faces.remove(pos);
            let _ = std::fs::remove_file(&entry.image_path);
            invalidate_all_persisted_sample_scores(&mut library);
            save_library(&data_dir, &library)?;
            Ok(())
        } else {
            Err("Face not found".to_string())
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Rename a face in the library and optionally assign it to an existing person group.
#[tauri::command]
pub async fn rename_face(
    data_dir: String,
    face_id: String,
    new_name: String,
    person_id: Option<String>,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let _lock = MANIFEST_LOCK
            .lock()
            .map_err(|e| format!("Lock error: {}", e))?;
        let mut library = load_library(&data_dir)?;
        if let Some(face) = library.faces.iter_mut().find(|f| f.id == face_id) {
            face.name = new_name;
            if let Some(pid) = person_id {
                face.person_id = Some(pid);
            }
            invalidate_all_persisted_sample_scores(&mut library);
            save_library(&data_dir, &library)?;
            Ok(())
        } else {
            Err("Face not found".to_string())
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

// ===== Face Detection (Gemini) =====

const FACE_DETECT_PROMPT: &str = "Your task: EXHAUSTIVELY enumerate every real human face and every pet/animal face physically present in this photo. Missing a face is worse than flagging an ambiguous one — downstream filters handle borderline cases. \
Photos frequently contain MULTIPLE faces: couples, families, groups, bystanders. Do NOT stop after finding one — keep scanning the ENTIRE frame, edge to edge, foreground and background. \
Include: people turned in profile, people partially behind objects, faces that are small in the frame, faces in the background, faces partially cropped at an edge, faces with sunglasses or hats (as long as the head/hair is visible), sleeping faces, kids, babies in arms. \
Also include pets (dogs, cats, birds, other animals) when the animal's head is visible.\n\
DO NOT detect faces from: book covers, posters, illustrations, drawings, paintings, photos-within-photos, album art, product packaging, magazine covers, TV/monitor screens, printed photos, statues, mannequins, dolls, toys, or any printed/displayed media.\n\
Skip ONLY faces that are truly unusable: pixel-level tiny (smaller than ~1% of image), completely blurred beyond recognition, or nearly entirely occluded (e.g. back of a head only).\n\
Think step by step: before responding, imagine pointing at every person/animal in the scene one by one and making sure each has a line below. A dual-portrait photo must produce TWO detections, not one.\n\
For each face, output:\n\
1. Bounding box around the HEAD ONLY (top of head/hair to chin, ear to ear)\n\
2. LEFT EYE center position (normalized fraction of image)\n\
3. RIGHT EYE center position (normalized fraction of image)\n\
Use MALE for male human faces, FEMALE for female human faces, PET for animal faces.\n\
Respond with ONLY lines in this exact format, one per detection:\n\
MALE bbox_x bbox_y bbox_w bbox_h left_eye_x left_eye_y right_eye_x right_eye_y\n\
FEMALE bbox_x bbox_y bbox_w bbox_h left_eye_x left_eye_y right_eye_x right_eye_y\n\
PET bbox_x bbox_y bbox_w bbox_h left_eye_x left_eye_y right_eye_x right_eye_y\n\
All values are normalized fractions of the image dimensions (0.0 to 1.0).\n\
For pets, approximate eye centers as best you can.\n\
If no faces exist at all, respond with:\nNO_FACES\n\
Example for a photo with a man, a woman, and a dog:\n\
MALE 0.15 0.22 0.12 0.15 0.19 0.27 0.24 0.27\n\
FEMALE 0.55 0.20 0.11 0.14 0.58 0.25 0.63 0.25\n\
PET 0.35 0.60 0.10 0.12 0.38 0.64 0.42 0.64";

const FACE_DETECT_SECOND_PASS_PROMPT: &str = "Detect all REAL human faces AND pet/animal faces that are physically present in this photo. \
Include strong, obvious faces first, but also include borderline faces when they still appear likely recognizable to a person viewing the photo.\n\
IMPORTANT: Do NOT detect faces from book covers, posters, illustrations, drawings, paintings, \
photos-within-photos, album art, product packaging, magazine covers, TV/monitor screens, \
or any other printed/displayed media visible in the image. Only detect faces of real beings physically in the scene.\n\
Include slightly blurry, somewhat small, mildly occluded, profile, or partially visible faces when they still appear to be real individuals or pets that could plausibly be recognized.\n\
Skip only faces that are extremely tiny, severely blurred, mostly hidden, or too incomplete to be meaningful.\n\
For each face, provide:\n\
1. A bounding box around the HEAD ONLY (top of head to chin, ear to ear)\n\
2. The LEFT EYE center position (as fraction of image dimensions)\n\
3. The RIGHT EYE center position (as fraction of image dimensions)\n\
Use MALE for male human faces, FEMALE for female human faces, and PET for animal faces.\n\
Respond with ONLY lines in this exact format, one per detection:\n\
MALE bbox_x bbox_y bbox_w bbox_h left_eye_x left_eye_y right_eye_x right_eye_y\n\
FEMALE bbox_x bbox_y bbox_w bbox_h left_eye_x left_eye_y right_eye_x right_eye_y\n\
PET bbox_x bbox_y bbox_w bbox_h left_eye_x left_eye_y right_eye_x right_eye_y\n\
All values are normalized fractions of the image dimensions (0.0 to 1.0).\n\
For pets, use the center of each eye as best you can.\n\
If no clear faces are found, respond with:\n\
NO_FACES";

const PRIMARY_MIN_FACE_FRACTION: f64 = 0.025;
const SECOND_PASS_MIN_FACE_FRACTION: f64 = 0.02;
const SECOND_PASS_SPARSE_FACE_THRESHOLD: usize = 2;
const SECOND_PASS_MAX_EXTRA_FACES: usize = 2;
const DUPLICATE_BBOX_IOU_THRESHOLD: f64 = 0.30;
const DUPLICATE_CENTER_DISTANCE_THRESHOLD: f64 = 0.05;

/// Rotate an image around its center by the given angle (radians).
/// Used for face alignment — rotating to make eyes horizontal.
fn rotate_image_center(img: &image::DynamicImage, angle: f32) -> image::DynamicImage {
    use image::{GenericImageView, Rgba, RgbaImage};

    let (w, h) = img.dimensions();
    let cx = w as f32 / 2.0;
    let cy = h as f32 / 2.0;
    let cos_a = angle.cos();
    let sin_a = angle.sin();

    let mut output = RgbaImage::new(w, h);
    for out_y in 0..h {
        for out_x in 0..w {
            // Inverse rotation: find source pixel for this output pixel
            let dx = out_x as f32 - cx;
            let dy = out_y as f32 - cy;
            let src_x = (cos_a * dx + sin_a * dy + cx) as i32;
            let src_y = (-sin_a * dx + cos_a * dy + cy) as i32;

            if src_x >= 0 && src_x < w as i32 && src_y >= 0 && src_y < h as i32 {
                output.put_pixel(out_x, out_y, img.get_pixel(src_x as u32, src_y as u32));
            } else {
                output.put_pixel(out_x, out_y, Rgba([0, 0, 0, 255]));
            }
        }
    }

    image::DynamicImage::ImageRgba8(output)
}

/// Load an image, apply EXIF orientation, and encode to base64 JPEG.
/// Returns (oriented DynamicImage at full res, base64-encoded resized JPEG for API).
fn load_and_orient_image(file_path: &str) -> Result<(image::DynamicImage, String), String> {
    // HEIC/AVIF/RAW go through exiftool's embedded preview because the
    // `image` crate can't decode them natively.
    let raw_img = crate::commands::thumbnail::open_image_any_format(file_path)?;
    let orientation = read_exif_orientation(file_path);
    let img = apply_orientation(raw_img, orientation);

    // Resize for API (max 1280px, preserve aspect ratio). A bit more detail
    // helps Gemini recover smaller or softer faces in group shots.
    let (w, h) = img.dimensions();
    let max_dim: u32 = 1280;
    let resized = if w > max_dim || h > max_dim {
        let ratio = max_dim as f64 / w.max(h) as f64;
        let new_w = (w as f64 * ratio) as u32;
        let new_h = (h as f64 * ratio) as u32;
        img.resize(new_w, new_h, image::imageops::FilterType::Triangle)
    } else {
        img.clone()
    };

    let mut buf = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut buf);
    resized
        .write_to(&mut cursor, image::ImageFormat::Jpeg)
        .map_err(|e| format!("Failed to encode image: {}", e))?;

    let b64 = base64::engine::general_purpose::STANDARD.encode(&buf);
    Ok((img, b64))
}

fn bbox_iou(a: [f64; 4], b: [f64; 4]) -> f64 {
    let ax2 = a[0] + a[2];
    let ay2 = a[1] + a[3];
    let bx2 = b[0] + b[2];
    let by2 = b[1] + b[3];

    let inter_w = (ax2.min(bx2) - a[0].max(b[0])).max(0.0);
    let inter_h = (ay2.min(by2) - a[1].max(b[1])).max(0.0);
    let inter_area = inter_w * inter_h;
    if inter_area <= 0.0 {
        return 0.0;
    }

    let a_area = a[2].max(0.0) * a[3].max(0.0);
    let b_area = b[2].max(0.0) * b[3].max(0.0);
    let union = a_area + b_area - inter_area;
    if union <= 0.0 {
        0.0
    } else {
        inter_area / union
    }
}

fn bbox_center_distance(a: [f64; 4], b: [f64; 4]) -> f64 {
    let a_cx = a[0] + a[2] / 2.0;
    let a_cy = a[1] + a[3] / 2.0;
    let b_cx = b[0] + b[2] / 2.0;
    let b_cy = b[1] + b[3] / 2.0;
    let dx = a_cx - b_cx;
    let dy = a_cy - b_cy;
    (dx * dx + dy * dy).sqrt()
}

fn is_duplicate_detection(face: &DetectedFace, existing: &[DetectedFace]) -> bool {
    existing.iter().any(|candidate| {
        bbox_iou(face.bbox, candidate.bbox) >= DUPLICATE_BBOX_IOU_THRESHOLD
            || bbox_center_distance(face.bbox, candidate.bbox)
                <= DUPLICATE_CENTER_DISTANCE_THRESHOLD
    })
}

/// Detect faces in a photo using Gemini and save crops to a temp directory.
async fn detect_faces_with_settings(
    file_path: String,
    api_endpoint: String,
    output_dir: String,
    prompt: &str,
    min_face_fraction: f64,
) -> Result<Vec<DetectedFace>, String> {
    // Load image on blocking thread (file I/O + image decoding can be slow)
    let file_path_clone = file_path.clone();
    let (img, image_data) =
        tokio::task::spawn_blocking(move || load_and_orient_image(&file_path_clone))
            .await
            .map_err(|e| format!("Task join error: {}", e))??;
    let (img_w, img_h) = img.dimensions();

    let request = GeminiRequest {
        contents: vec![GeminiContent {
            parts: vec![
                GeminiPart::InlineData {
                    inline_data: InlineData {
                        mime_type: "image/jpeg".to_string(),
                        data: image_data,
                    },
                },
                GeminiPart::Text {
                    text: prompt.to_string(),
                },
            ],
        }],
        generation_config: None,
    };

    let client = gemini_client()?;

    // Retry with exponential backoff on transient upstream errors (503
    // UNAVAILABLE, 429 rate-limit, connection resets). The retry budget is
    // tight on purpose — `detect_faces` already chains four detection paths
    // (primary → 2nd-pass → tiled → InsightFace), so each individual call
    // doesn't need to be heroic. Worst case per call is now ~94s
    // (3 attempts × 30s timeout + 4s of backoffs).
    let backoffs_ms: [u64; 2] = [1000, 3000];
    let mut last_err = String::new();
    let mut gemini_response: Option<GeminiResponse> = None;
    for (attempt, delay_ms) in std::iter::once(0u64)
        .chain(backoffs_ms.iter().copied())
        .enumerate()
    {
        if delay_ms > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            log::info!(
                "[face-detect] retry {} after {}ms (previous: {})",
                attempt,
                delay_ms,
                last_err
            );
        }
        let send_result = client.post(&api_endpoint).json(&request).send().await;
        let response = match send_result {
            Ok(r) => r,
            Err(e) => {
                last_err = format!("network: {}", e);
                // reqwest network errors (timeouts, connection reset) are
                // transient — retry.
                continue;
            }
        };
        if response.status().is_success() {
            match response.json::<GeminiResponse>().await {
                Ok(parsed) => {
                    gemini_response = Some(parsed);
                    break;
                }
                Err(e) => {
                    last_err = format!("parse: {}", e);
                    // Malformed JSON is unusual but not semantically retryable.
                    // Still retry once — sometimes Gemini returns truncated
                    // bodies under load — but cap there.
                    continue;
                }
            }
        }
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        let status_u16 = status.as_u16();
        let transient = status_u16 == 503
            || status_u16 == 429
            || status_u16 == 502
            || status_u16 == 504
            || body.to_ascii_lowercase().contains("unavailable")
            || body.to_ascii_lowercase().contains("high demand");
        if !transient {
            // 4xx that isn't a rate-limit = our request is malformed/unauth
            // → no point retrying
            return Err(format!(
                "Face detection API error {} (non-transient): {}",
                status, body
            ));
        }
        last_err = format!("HTTP {}: {}", status, body);
        // keep retrying
    }
    let gemini_response = gemini_response
        .ok_or_else(|| format!("Face detection API error (after retries): {}", last_err))?;

    let raw_text = gemini_response
        .candidates
        .and_then(|c| c.into_iter().next())
        .and_then(|c| c.content.parts.into_iter().next())
        .and_then(|p| p.text)
        .ok_or("No face detection response")?;

    let text = raw_text.trim();
    if text == "NO_FACES" || text.is_empty() {
        return Ok(Vec::new());
    }

    // Run CPU-intensive cropping/alignment on a blocking thread
    let text = text.to_string();
    let faces = tokio::task::spawn_blocking(
        move || -> Result<Vec<(String, String, [f64; 4], String)>, String> {
            std::fs::create_dir_all(&output_dir)
                .map_err(|e| format!("Failed to create face output dir: {}", e))?;

            let mut faces = Vec::new();
            for line in text.lines() {
                let line = line.trim();
                let (category, coords_str) = if line.starts_with("PET ") {
                    ("pet", &line[4..])
                } else if line.starts_with("MALE ") {
                    ("male", &line[5..])
                } else if line.starts_with("FEMALE ") {
                    ("female", &line[7..])
                } else if line.starts_with("FACE ") {
                    // Backward compatibility
                    ("male", &line[5..])
                } else {
                    continue;
                };
                let parts: Vec<f64> = coords_str
                    .split_whitespace()
                    .filter_map(|s| s.parse().ok())
                    .collect();
                // Accept 4 values (bbox only, backward compat) or 8 values (bbox + eyes)
                if parts.len() < 4 {
                    continue;
                }

                let (x_frac, y_frac, w_frac, h_frac) = (parts[0], parts[1], parts[2], parts[3]);
                // Eye positions (optional — for face alignment)
                let eye_positions: Option<((f64, f64), (f64, f64))> = if parts.len() >= 8 {
                    Some(((parts[4], parts[5]), (parts[6], parts[7])))
                } else {
                    None
                };

                // Filter out non-face detections:
                // - Face bbox should be at least 2.5% of image dimension
                // - Face bbox aspect ratio should be reasonable (0.5 to 2.0)
                // - Bbox coordinates should be within image bounds
                if w_frac < min_face_fraction || h_frac < min_face_fraction {
                    continue; // Too small to be a recognizable face
                }
                if x_frac < 0.0 || y_frac < 0.0 || x_frac + w_frac > 1.05 || y_frac + h_frac > 1.05
                {
                    continue; // Out of bounds
                }
                let aspect = w_frac / h_frac;
                if aspect < 0.4 || aspect > 2.5 {
                    continue; // Extreme aspect ratio — not a face
                }

                // Make the crop square (use the larger of w/h) and add generous padding
                let face_size = w_frac.max(h_frac);
                let padding = face_size * 0.2; // 20% padding — tight crop showing one face only
                let crop_size = face_size + padding * 2.0;

                // Center the square crop on the face center
                let center_x = x_frac + w_frac / 2.0;
                let center_y = y_frac + h_frac / 2.0;
                let crop_x = (center_x - crop_size / 2.0).max(0.0);
                let crop_y = (center_y - crop_size / 2.0).max(0.0);

                // Convert to pixel coordinates
                let x = (crop_x * img_w as f64) as u32;
                let y = (crop_y * img_h as f64) as u32;
                let w = (crop_size * img_w as f64) as u32;
                let h = (crop_size * img_h as f64) as u32;

                // Ensure we don't go out of bounds
                let w = w.min(img_w.saturating_sub(x));
                let h = h.min(img_h.saturating_sub(y));

                if w < 20 || h < 20 {
                    continue; // Skip tiny detections
                }

                let id = uuid::Uuid::new_v4().to_string();
                let crop = img.crop_imm(x, y, w, h);

                // Apply face alignment if eye positions are available
                let aligned = if let Some(((le_x, le_y), (re_x, re_y))) = eye_positions {
                    // Convert eye positions from image-fraction to crop-relative pixels
                    let le_px = ((le_x - crop_x) / crop_size * 256.0) as f32;
                    let le_py = ((le_y - crop_y) / crop_size * 256.0) as f32;
                    let re_px = ((re_x - crop_x) / crop_size * 256.0) as f32;
                    let re_py = ((re_y - crop_y) / crop_size * 256.0) as f32;

                    // Compute rotation angle to make eyes horizontal
                    let dy = re_py - le_py;
                    let dx = re_px - le_px;
                    let angle = dy.atan2(dx);

                    if angle.abs() > 0.01 {
                        // Rotate the crop to align eyes horizontally
                        let resized =
                            crop.resize_exact(256, 256, image::imageops::FilterType::Lanczos3);
                        rotate_image_center(&resized, -angle)
                    } else {
                        crop.resize_exact(256, 256, image::imageops::FilterType::Lanczos3)
                    }
                } else {
                    crop.resize_exact(256, 256, image::imageops::FilterType::Lanczos3)
                };

                let crop_path = Path::new(&output_dir).join(format!("{}.jpg", id));
                aligned
                    .save(&crop_path)
                    .map_err(|e| format!("Failed to save face crop: {}", e))?;

                let crop_path_str = crop_path.to_string_lossy().to_string();

                faces.push((
                    id,
                    crop_path_str,
                    [x_frac, y_frac, w_frac, h_frac],
                    category.to_string(),
                ));
            }

            Ok(faces)
        },
    )
    .await
    .map_err(|e| format!("Task join error: {}", e))??;

    if faces.is_empty() {
        return Ok(Vec::new());
    }

    // Second pass: validate each crop is actually a face and detect rotation
    let validated = validate_face_crops(&faces, &api_endpoint).await?;

    Ok(validated)
}

/// Merge two detection lists, keeping every unique face and dropping duplicates
/// by IoU + center-distance (same thresholds as within-prompt dedup). Primary
/// results win on ties so the fallback is strictly additive.
fn merge_detections(primary: Vec<DetectedFace>, fallback: Vec<DetectedFace>) -> Vec<DetectedFace> {
    let mut out = primary;
    for f in fallback {
        if !is_duplicate_detection(&f, &out) {
            out.push(f);
        }
    }
    out
}

/// Tile a photo into a 2×2 overlapping grid and run detection on each tile
/// separately, then transform bboxes back into full-image normalized
/// coordinates and dedup. Used as a second-chance path for photos where the
/// full-frame detector returned nothing — a face that's only 3% of the full
/// image is ~10% of a tile, well above the detector's attention threshold.
async fn detect_faces_tiled(
    file_path: &str,
    api_endpoint: &str,
    output_dir: &str,
) -> Result<Vec<DetectedFace>, String> {
    // Tile layout: 2×2 with ~10% overlap (each tile 55% of a dimension).
    // Coverage: [0,0.55] ∪ [0.45,1.0] fully covers 0..1 in both axes.
    let tile_rects: [(f64, f64, f64, f64); 4] = [
        (0.0, 0.0, 0.55, 0.55),
        (0.45, 0.0, 0.55, 0.55),
        (0.0, 0.45, 0.55, 0.55),
        (0.45, 0.45, 0.55, 0.55),
    ];

    // Load the full image once (for cropping tiles). The orientation fix
    // inside load_and_orient_image makes tile coordinates match what Gemini
    // would "see" on the full image.
    let file_path_owned = file_path.to_string();
    let (full_img, _) = tokio::task::spawn_blocking(move || load_and_orient_image(&file_path_owned))
        .await
        .map_err(|e| format!("Task join error: {}", e))??;
    let (img_w, img_h) = full_img.dimensions();

    // Temp dir for tile JPEGs (cleaned up when we're done).
    let tile_temp = std::env::temp_dir().join(format!("tile_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&tile_temp)
        .map_err(|e| format!("Failed to create tile temp dir: {}", e))?;

    let mut all: Vec<DetectedFace> = Vec::new();
    for (tx, ty, tw, th) in tile_rects {
        // Crop tile and write to a temp file
        let crop_x = (tx * img_w as f64).round() as u32;
        let crop_y = (ty * img_h as f64).round() as u32;
        let crop_w = ((tw * img_w as f64).round() as u32).min(img_w.saturating_sub(crop_x));
        let crop_h = ((th * img_h as f64).round() as u32).min(img_h.saturating_sub(crop_y));
        if crop_w < 32 || crop_h < 32 {
            continue;
        }
        let tile_img = full_img.crop_imm(crop_x, crop_y, crop_w, crop_h);
        let tile_path = tile_temp.join(format!(
            "tile_{}_{}.jpg",
            (tx * 100.0) as i32,
            (ty * 100.0) as i32
        ));
        if let Err(e) = tile_img.save(&tile_path) {
            log::warn!("[face-detect-tiled] Failed to save tile: {}", e);
            continue;
        }

        // Run the second-pass prompt on this tile — we've already tried the
        // primary on the full image. Use the looser min_face_fraction since
        // faces are comparatively larger inside a tile.
        let tile_path_str = tile_path.to_string_lossy().to_string();
        let tile_detections = detect_faces_with_settings(
            tile_path_str,
            api_endpoint.to_string(),
            output_dir.to_string(),
            FACE_DETECT_SECOND_PASS_PROMPT,
            SECOND_PASS_MIN_FACE_FRACTION,
        )
        .await;

        let tile_detections = match tile_detections {
            Ok(list) => list,
            Err(e) => {
                log::warn!("[face-detect-tiled] Tile ({},{}) errored: {}", tx, ty, e);
                continue;
            }
        };

        // Transform each detection's bbox from tile-space back to full-image
        // normalized coordinates. The tile-space bbox [fx, fy, fw, fh] maps
        // to [tx + fx*tw, ty + fy*th, fw*tw, fh*th].
        for mut det in tile_detections {
            let [fx, fy, fw, fh] = det.bbox;
            det.bbox = [tx + fx * tw, ty + fy * th, fw * tw, fh * th];
            // Accept only if the final bbox is sensible; very small faces
            // after transform would still be under the primary threshold.
            let larger = det.bbox[2].max(det.bbox[3]);
            if larger < PRIMARY_MIN_FACE_FRACTION {
                continue;
            }
            if !is_duplicate_detection(&det, &all) {
                all.push(det);
            }
        }
    }

    let _ = std::fs::remove_dir_all(&tile_temp);
    Ok(all)
}

/// Ask InsightFace (the local embedding server) to detect faces. Used as a
/// last-resort fallback when Gemini returns nothing — InsightFace uses a
/// pure vision model that often succeeds where the VLM's reasoning-based
/// detection declines. Returns DetectedFaces with crops saved to
/// `output_dir`, bboxes in normalized full-image coordinates, and category
/// inferred from InsightFace's gender output (with "pet" impossible here —
/// InsightFace only detects human faces).
async fn detect_faces_via_insightface(
    file_path: &str,
    output_dir: &str,
) -> Result<Vec<DetectedFace>, String> {
    let file_path_owned = file_path.to_string();
    let output_dir_owned = output_dir.to_string();
    let endpoint = super::face_embedding::DEFAULT_ENDPOINT.to_string();

    tokio::task::spawn_blocking(move || -> Result<Vec<DetectedFace>, String> {
        // Load and orient the image. InsightFace's detector expects an
        // upright face; the EXIF-aware loader handles sideways shots.
        let (img, b64) = load_and_orient_image(&file_path_owned)?;
        let (img_w, img_h) = img.dimensions();

        let results =
            super::face_embedding::extract_faces_from_base64(&b64, &endpoint)?;
        if results.is_empty() {
            return Ok(Vec::new());
        }

        std::fs::create_dir_all(&output_dir_owned)
            .map_err(|e| format!("Failed to create face output dir: {}", e))?;

        // InsightFace was given the 1280-capped image inside load_and_orient_image,
        // but `img` holds the FULL-res oriented image. The bboxes from extract_faces
        // are in pixel coords of whatever image we sent (the 1280-capped). Recompute
        // the scaling ratio so we can map to full-res pixels for crops.
        let capped_max: u32 = 1280;
        let (scan_w, scan_h) = if img_w > capped_max || img_h > capped_max {
            let ratio = capped_max as f64 / img_w.max(img_h) as f64;
            ((img_w as f64 * ratio) as u32, (img_h as f64 * ratio) as u32)
        } else {
            (img_w, img_h)
        };
        let x_scale = img_w as f64 / scan_w as f64;
        let y_scale = img_h as f64 / scan_h as f64;

        let mut faces: Vec<DetectedFace> = Vec::new();
        for det in results {
            if det.prob < 0.5 {
                continue; // low-confidence detection
            }
            if det.bbox.len() < 4 {
                continue;
            }
            // bbox is [x1, y1, x2, y2] in pixel coords of the scanned image
            let x1 = det.bbox[0] * x_scale;
            let y1 = det.bbox[1] * y_scale;
            let x2 = det.bbox[2] * x_scale;
            let y2 = det.bbox[3] * y_scale;
            let bw = (x2 - x1).max(0.0);
            let bh = (y2 - y1).max(0.0);
            if bw < 20.0 || bh < 20.0 {
                continue;
            }

            // Convert to normalized-fraction bbox for the DetectedFace contract
            let x_frac = x1 / img_w as f64;
            let y_frac = y1 / img_h as f64;
            let w_frac = bw / img_w as f64;
            let h_frac = bh / img_h as f64;
            if w_frac < PRIMARY_MIN_FACE_FRACTION || h_frac < PRIMARY_MIN_FACE_FRACTION {
                continue;
            }

            // Crop with 20% padding, same convention as the Gemini path
            let face_size = w_frac.max(h_frac);
            let padding = face_size * 0.2;
            let crop_size = face_size + padding * 2.0;
            let center_x = x_frac + w_frac / 2.0;
            let center_y = y_frac + h_frac / 2.0;
            let crop_x = ((center_x - crop_size / 2.0).max(0.0) * img_w as f64) as u32;
            let crop_y = ((center_y - crop_size / 2.0).max(0.0) * img_h as f64) as u32;
            let crop_w = (crop_size * img_w as f64) as u32;
            let crop_h = (crop_size * img_h as f64) as u32;
            let crop_w = crop_w.min(img_w.saturating_sub(crop_x));
            let crop_h = crop_h.min(img_h.saturating_sub(crop_y));
            if crop_w < 20 || crop_h < 20 {
                continue;
            }

            let id = uuid::Uuid::new_v4().to_string();
            let crop = img.crop_imm(crop_x, crop_y, crop_w, crop_h);
            let resized = crop.resize_exact(256, 256, image::imageops::FilterType::Lanczos3);
            let crop_path = Path::new(&output_dir_owned).join(format!("{}.jpg", id));
            resized
                .save(&crop_path)
                .map_err(|e| format!("Failed to save face crop: {}", e))?;

            // InsightFace-provided category (gender). Defaults to "female"
            // if unknown — the user can correct via the Organize Faces UI.
            let category = match det.gender.as_deref() {
                Some("M") | Some("male") => "male",
                _ => "female",
            };

            let data_url = file_to_data_url(&crop_path.to_string_lossy());
            faces.push(DetectedFace {
                id,
                crop_path: crop_path.to_string_lossy().to_string(),
                data_url,
                bbox: [x_frac, y_frac, w_frac, h_frac],
                category: category.to_string(),
            });
        }

        Ok(faces)
    })
    .await
    .map_err(|e| format!("InsightFace detect task join: {}", e))?
}

#[tauri::command]
pub async fn detect_faces(
    file_path: String,
    api_endpoint: String,
    output_dir: String,
) -> Result<Vec<DetectedFace>, String> {
    // Primary: exhaustive-enumeration prompt. Catches most cases including
    // multi-face photos.
    let primary = detect_faces_with_settings(
        file_path.clone(),
        api_endpoint.clone(),
        output_dir.clone(),
        FACE_DETECT_PROMPT,
        PRIMARY_MIN_FACE_FRACTION,
    )
    .await;

    // Fallback 1: the gentler second-pass prompt. Run it when the primary
    // returned an empty list OR errored — the second prompt phrasing has
    // historically caught faces the primary missed, and sometimes primary
    // hard-fails parse/response on photos the fallback handles.
    let primary_list: Vec<DetectedFace> = match &primary {
        Ok(list) if !list.is_empty() => return primary,
        Ok(_) => Vec::new(),
        Err(_) => Vec::new(),
    };

    let fallback_result = detect_faces_with_settings(
        file_path.clone(),
        api_endpoint.clone(),
        output_dir.clone(),
        FACE_DETECT_SECOND_PASS_PROMPT,
        SECOND_PASS_MIN_FACE_FRACTION,
    )
    .await;

    let combined = match fallback_result {
        Ok(fb) => merge_detections(primary_list, fb),
        Err(_) => primary_list,
    };

    if !combined.is_empty() {
        return Ok(combined);
    }

    // Fallback 2: tile the image and retry. Biggest recovery source for
    // group photos where faces are small in the full frame.
    log::info!(
        "[face-detect] full-frame Gemini returned nothing for {} — trying 2x2 tiling",
        file_path.split(['/', '\\']).last().unwrap_or(&file_path)
    );
    if let Ok(tiled) = detect_faces_tiled(&file_path, &api_endpoint, &output_dir).await {
        if !tiled.is_empty() {
            log::info!("[face-detect] tiling recovered {} face(s)", tiled.len());
            return Ok(tiled);
        }
    }

    // Fallback 3: hand the image to InsightFace's detector. Different
    // architecture (pure vision, not VLM reasoning) — often succeeds where
    // Gemini gives up on single-face / tricky-lighting shots.
    log::info!(
        "[face-detect] tiling also empty for {} — trying InsightFace detection",
        file_path.split(['/', '\\']).last().unwrap_or(&file_path)
    );
    if let Ok(insightface_list) = detect_faces_via_insightface(&file_path, &output_dir).await {
        if !insightface_list.is_empty() {
            log::info!(
                "[face-detect] InsightFace fallback recovered {} face(s)",
                insightface_list.len()
            );
            return Ok(insightface_list);
        }
    }

    // Nothing worked; propagate the original error (if any) so callers see why.
    match primary {
        Ok(_) => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

const FACE_VALIDATE_PROMPT: &str = "For each numbered image below, determine:\n\
1. Is this a clear photo of a human face/head OR a pet/animal face (dog, cat, bird, etc.)? (YES or NO)\n\
2. If YES, does the face need rotation to be upright? (0, 90, 180, or 270 degrees clockwise)\n\
Both human faces and animal faces should be marked YES.\n\
Respond with ONLY one line per image in this exact format:\n\
IMAGE_NUMBER FACE_OR_NOT ROTATION\n\
Examples:\n\
1 YES 0\n\
2 NO 0\n\
3 YES 90";

/// Validate face crops and detect rotation using Gemini.
/// Returns only crops confirmed to be faces, with rotation applied.
async fn validate_face_crops(
    crops: &[(String, String, [f64; 4], String)],
    api_endpoint: &str,
) -> Result<Vec<DetectedFace>, String> {
    // Send all crops to Gemini in one request for validation
    let mut parts: Vec<GeminiPart> = Vec::new();
    for (i, (_, crop_path, _, _)) in crops.iter().enumerate() {
        let crop_data = prepare_image(crop_path)?;
        parts.push(GeminiPart::InlineData {
            inline_data: InlineData {
                mime_type: "image/jpeg".to_string(),
                data: crop_data,
            },
        });
        parts.push(GeminiPart::Text {
            text: format!("Image {}", i + 1),
        });
    }
    parts.push(GeminiPart::Text {
        text: FACE_VALIDATE_PROMPT.to_string(),
    });

    let request = GeminiRequest {
        contents: vec![GeminiContent { parts }],
        generation_config: None,
    };

    let client = gemini_client()?;
    let response = client
        .post(api_endpoint)
        .json(&request)
        .send()
        .await
        .map_err(|e| format!("Face validation API request failed: {}", e))?;

    if !response.status().is_success() {
        // If validation fails, return all crops unvalidated rather than failing entirely
        log::warn!("Face validation API failed, returning unvalidated crops");
        return Ok(crops
            .iter()
            .map(|(id, crop_path, bbox, category)| {
                let data_url = file_to_data_url(crop_path);
                DetectedFace {
                    id: id.clone(),
                    crop_path: crop_path.clone(),
                    data_url,
                    bbox: *bbox,
                    category: category.clone(),
                }
            })
            .collect());
    }

    let gemini_response: GeminiResponse = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse face validation response: {}", e))?;

    let raw_text = gemini_response
        .candidates
        .and_then(|c| c.into_iter().next())
        .and_then(|c| c.content.parts.into_iter().next())
        .and_then(|p| p.text)
        .unwrap_or_default();

    // Parse validation results
    let mut validated = Vec::new();
    for line in raw_text.trim().lines() {
        let tokens: Vec<&str> = line.trim().split_whitespace().collect();
        if tokens.len() < 2 {
            continue;
        }

        let idx: usize = match tokens[0].parse::<usize>() {
            Ok(n) if n >= 1 && n <= crops.len() => n - 1,
            _ => continue,
        };

        let is_face = tokens[1].eq_ignore_ascii_case("YES");
        if !is_face {
            // Not a face — delete the crop file and skip
            let _ = std::fs::remove_file(&crops[idx].1);
            continue;
        }

        let rotation: u32 = tokens
            .get(2)
            .and_then(|s| s.parse().ok())
            .and_then(|r| {
                if r == 0 || r == 90 || r == 180 || r == 270 {
                    Some(r)
                } else {
                    None
                }
            })
            .unwrap_or(0);

        let (ref id, ref crop_path, bbox, ref category) = crops[idx];

        // Apply rotation if needed
        if rotation > 0 {
            if let Ok(crop_img) = image::open(crop_path) {
                let rotated = match rotation {
                    90 => crop_img.rotate90(),
                    180 => crop_img.rotate180(),
                    270 => crop_img.rotate270(),
                    _ => crop_img,
                };
                let _ = rotated.save(crop_path);
            }
        }

        let data_url = file_to_data_url(crop_path);
        validated.push(DetectedFace {
            id: id.clone(),
            crop_path: crop_path.clone(),
            data_url,
            bbox,
            category: category.clone(),
        });
    }

    // Clean up crop files that weren't validated as faces
    for (i, (_, crop_path, _, _)) in crops.iter().enumerate() {
        let was_validated = validated.iter().any(|v| v.crop_path == *crop_path);
        if !was_validated {
            // Not confirmed as a face — delete the crop file
            let _ = std::fs::remove_file(crop_path);
            log::info!("[face] Rejected unvalidated crop {}", i + 1);
        }
    }

    Ok(validated)
}

/// Detect faces across multiple photos, returning all unique face crops.
/// Processes up to 3 photos concurrently to improve throughput.
#[tauri::command]
pub async fn detect_faces_batch(
    file_paths: Vec<String>,
    api_endpoint: String,
    output_dir: String,
) -> Result<Vec<DetectedFace>, String> {
    let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(3));
    let mut handles = Vec::new();

    for path in file_paths {
        let sem = semaphore.clone();
        let endpoint = api_endpoint.clone();
        let dir = output_dir.clone();
        handles.push(tokio::spawn(async move {
            let _permit = sem
                .acquire()
                .await
                .map_err(|e| format!("Semaphore error: {}", e))?;
            detect_faces(path, endpoint, dir).await
        }));
    }

    let mut all_faces = Vec::new();
    for handle in handles {
        match handle.await {
            Ok(Ok(faces)) => all_faces.extend(faces),
            Ok(Err(e)) => log::warn!("Face detection failed for a photo: {}", e),
            Err(e) => log::warn!("Face detection task panicked: {}", e),
        }
    }
    Ok(all_faces)
}

/// Backfill embeddings for all library faces that don't have them yet.
/// Uses InsightFace REST API. Returns the number of faces updated.
#[tauri::command]
pub async fn backfill_embeddings(data_dir: String) -> Result<u32, String> {
    tokio::task::spawn_blocking(move || {
        let _lock = MANIFEST_LOCK
            .lock()
            .map_err(|e| format!("Lock error: {}", e))?;
        let mut library = load_library(&data_dir)?;

        let current_model = super::face_embedding::MODEL_ID;
        let model_changed = library.embedding_model.as_deref() != Some(current_model);
        let mut count = 0u32;

        for face in &mut library.faces {
            if face.embedding.is_some() && !model_changed {
                continue;
            }
            match super::face_embedding::extract_faces(
                &face.image_path,
                super::face_embedding::DEFAULT_ENDPOINT,
            ) {
                Ok(faces) => {
                    if let Some(detected) = faces.first() {
                        if let Some(ref emb) = detected.embedding {
                            face.embedding = Some(emb.clone());
                            count += 1;
                            log::info!(
                                "[face] Backfilled embedding for '{}' ({}D)",
                                face.name,
                                emb.len()
                            );
                        }
                    }
                }
                Err(e) => {
                    log::warn!(
                        "[face] Failed to backfill embedding for '{}': {}",
                        face.name,
                        e
                    );
                }
            }
        }

        if count > 0 {
            library.embedding_model = Some(current_model.to_string());
            invalidate_all_persisted_sample_scores(&mut library);
            save_library(&data_dir, &library)?;
            log::info!("[face] Backfilled {} embeddings via InsightFace", count);
        }

        Ok(count)
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Analyze the enrolled face library for weak identities, missing embeddings,
/// and likely outlier samples. Saves a JSON report in the diagnostics folder.
#[tauri::command]
pub async fn analyze_face_library_quality(
    data_dir: String,
) -> Result<FaceLibraryQualityReport, String> {
    tokio::task::spawn_blocking(move || {
        let _lock = MANIFEST_LOCK
            .lock()
            .map_err(|e| format!("Lock error: {}", e))?;
        let library = load_library(&data_dir)?;
        let report = build_face_library_quality_report(&library);
        let dir = ensure_diagnostics_dir(&data_dir)?;
        write_json_file(&dir.join("library_quality_report.json"), &report)?;
        Ok(report)
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Score whether a face crop is a good enrollment sample before saving it.
#[tauri::command]
pub async fn score_face_sample(
    data_dir: String,
    image_path: String,
    person_id: Option<String>,
    category: Option<String>,
) -> Result<FaceSampleScore, String> {
    // Load library snapshot under lock, then release before expensive compute
    let library = tokio::task::spawn_blocking({
        let data_dir = data_dir.clone();
        move || {
            let _lock = MANIFEST_LOCK
                .lock()
                .map_err(|e| format!("Lock error: {}", e))?;
            load_library(&data_dir)
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))??;

    // Compute score without holding the lock (extract_faces makes HTTP calls)
    tokio::task::spawn_blocking(move || {
        Ok(compute_face_sample_score(
            &library,
            &image_path,
            person_id.as_deref(),
            category.as_deref(),
        ))
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

fn score_pet_sample_without_embedding(
    image_path: &str,
    library: &FaceLibrary,
    target_person_id: Option<&str>,
) -> FaceSampleScore {
    let mut reasons = vec![
        "Pet samples use pet-specific image heuristics when human face embeddings are unavailable."
            .to_string(),
    ];
    let mut warnings = Vec::new();
    let mut score = 58i32;

    let image = match image::open(image_path) {
        Ok(img) => img.to_luma8(),
        Err(_) => {
            return FaceSampleScore {
                rating: "poor".to_string(),
                score: 0,
                summary: "This pet sample could not be read for quality scoring.".to_string(),
                reasons: Vec::new(),
                warnings: vec!["The image file could not be opened.".to_string()],
                detected_face_count: 0,
                has_embedding: false,
                target_person_name: None,
                target_score: None,
                nearest_other_name: None,
                nearest_other_score: None,
                margin_to_other: None,
                is_outlier_for_target: false,
                is_ambiguous_with_other: false,
            };
        }
    };

    let (width, height) = image.dimensions();
    let min_dim = width.min(height);
    if min_dim >= 180 {
        reasons.push("The pet crop is large enough to preserve useful detail.".to_string());
        score += 16;
    } else if min_dim >= 120 {
        reasons.push("The pet crop has a workable amount of detail.".to_string());
        score += 8;
    } else {
        warnings.push("This pet crop is very small, which can hurt matching.".to_string());
        score -= 18;
    }

    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    for pixel in image.pixels() {
        let value = pixel[0] as f64;
        sum += value;
        sum_sq += value * value;
    }
    let pixel_count = (width as f64) * (height as f64);
    let mean = if pixel_count > 0.0 {
        sum / pixel_count
    } else {
        0.0
    };
    let variance = if pixel_count > 0.0 {
        (sum_sq / pixel_count) - (mean * mean)
    } else {
        0.0
    };
    let contrast = variance.max(0.0).sqrt();

    if contrast >= 45.0 {
        reasons.push("The pet photo has strong contrast.".to_string());
        score += 10;
    } else if contrast >= 28.0 {
        reasons.push("The pet photo has decent contrast.".to_string());
        score += 4;
    } else {
        warnings.push("The pet photo is dark or low-contrast.".to_string());
        score -= 12;
    }

    let mut edge_sum = 0.0f64;
    let mut edge_count = 0.0f64;
    if width > 1 && height > 1 {
        for y in 0..(height - 1) {
            for x in 0..(width - 1) {
                let center = image.get_pixel(x, y)[0] as f64;
                let right = image.get_pixel(x + 1, y)[0] as f64;
                let down = image.get_pixel(x, y + 1)[0] as f64;
                edge_sum += (center - right).abs() + (center - down).abs();
                edge_count += 2.0;
            }
        }
    }
    let edge_strength = if edge_count > 0.0 {
        edge_sum / edge_count
    } else {
        0.0
    };

    if edge_strength >= 18.0 {
        reasons.push("The pet sample appears reasonably sharp.".to_string());
        score += 12;
    } else if edge_strength >= 10.0 {
        reasons.push("The pet sample has acceptable sharpness.".to_string());
        score += 5;
    } else {
        warnings.push("The pet photo looks soft or blurry.".to_string());
        score -= 14;
    }

    let aspect_ratio = if height > 0 {
        width as f64 / height as f64
    } else {
        1.0
    };
    if !(0.55..=1.8).contains(&aspect_ratio) {
        warnings.push("The pet crop is unusually narrow or wide.".to_string());
        score -= 8;
    }

    let target_person_name = target_person_id.and_then(|target_id| {
        library
            .faces
            .iter()
            .find(|face| face.person_id.as_deref() == Some(target_id))
            .map(|face| face.name.clone())
    });

    if let Some(target_id) = target_person_id {
        let sample_count = library
            .faces
            .iter()
            .filter(|face| face.person_id.as_deref() == Some(target_id))
            .count();
        if sample_count >= 3 {
            reasons.push("This pet already has multiple saved reference photos.".to_string());
            score += 6;
        } else if sample_count == 2 {
            reasons.push("This pet already has another saved reference photo.".to_string());
            score += 3;
        } else {
            warnings.push(
                "This pet has only one saved reference photo so far, so matching may be less stable."
                    .to_string(),
            );
            score -= 6;
        }
    } else {
        reasons.push(
            "This pet sample is being judged on crop quality rather than identity match."
                .to_string(),
        );
    }

    score = score.clamp(0, 100);
    let rating = if score >= 80 {
        "good"
    } else if score >= 55 {
        "usable"
    } else {
        "poor"
    }
    .to_string();

    let summary = match rating.as_str() {
        "good" => "Strong pet sample for recognition.".to_string(),
        "usable" => "Usable pet sample, but not ideal.".to_string(),
        _ => "Weak pet sample for reliable matching.".to_string(),
    };

    FaceSampleScore {
        rating,
        score: score as u8,
        summary,
        reasons,
        warnings,
        detected_face_count: 1,
        has_embedding: false,
        target_person_name,
        target_score: None,
        nearest_other_name: None,
        nearest_other_score: None,
        margin_to_other: None,
        is_outlier_for_target: false,
        is_ambiguous_with_other: false,
    }
}

// ===== Face Recognition (InsightFace Embeddings) =====

/// Cosine similarity threshold for face matching.
/// InsightFace buffalo_l with proper alignment: same person >0.4, different person <0.2.
/// Gemini crop matches can be accepted a bit more easily than direct full-photo
/// detections because the crop/validate path is already a strong filter. Direct
/// detections use stricter thresholds to preserve precision.
const GEMINI_MATCH_THRESHOLD: f32 = 0.39;
const GEMINI_HIGH_CONFIDENCE_MATCH_THRESHOLD: f32 = 0.53;
const GEMINI_MATCH_MARGIN_THRESHOLD: f32 = 0.02;
const GEMINI_SECOND_PASS_MATCH_THRESHOLD: f32 = 0.41;
const GEMINI_SECOND_PASS_HIGH_CONFIDENCE_MATCH_THRESHOLD: f32 = 0.55;
const GEMINI_SECOND_PASS_MATCH_MARGIN_THRESHOLD: f32 = 0.03;
const GEMINI_BORDERLINE_MATCH_FLOOR: f32 = 0.37;
const GEMINI_BORDERLINE_BEST_SAMPLE_THRESHOLD: f32 = 0.50;
const GEMINI_BORDERLINE_CENTROID_THRESHOLD: f32 = 0.30;
const GEMINI_BORDERLINE_MARGIN_THRESHOLD: f32 = 0.06;
const GEMINI_SECOND_PASS_BORDERLINE_MATCH_FLOOR: f32 = 0.39;
const GEMINI_SECOND_PASS_BORDERLINE_BEST_SAMPLE_THRESHOLD: f32 = 0.52;
const GEMINI_SECOND_PASS_BORDERLINE_CENTROID_THRESHOLD: f32 = 0.32;
const GEMINI_SECOND_PASS_BORDERLINE_MARGIN_THRESHOLD: f32 = 0.07;
const DIRECT_MATCH_THRESHOLD: f32 = 0.50;
const DIRECT_HIGH_CONFIDENCE_MATCH_THRESHOLD: f32 = 0.62;
const DIRECT_MATCH_MARGIN_THRESHOLD: f32 = 0.08;
const LIBRARY_OUTLIER_THRESHOLD: f32 = 0.22;
const CATEGORY_MISMATCH_PENALTY: f32 = 0.02;
const GEMINI_REQUEST_TIMEOUT_SECS: u64 = 30;

#[derive(Debug, Clone)]
struct PersonProfile {
    name: String,
    embeddings: Vec<Vec<f32>>,
    centroid: Vec<f32>,
    category: Option<FaceCategory>,
}

#[derive(Debug, Clone)]
struct MatchCandidate {
    name: String,
    score: f32,
    best_sample: f32,
    centroid_similarity: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MatchSource {
    GeminiCrop,
    GeminiSecondPass,
    DirectInsightFace,
}

fn gemini_client() -> Result<Client, String> {
    Client::builder()
        .timeout(std::time::Duration::from_secs(GEMINI_REQUEST_TIMEOUT_SECS))
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| format!("Failed to build Gemini HTTP client: {}", e))
}

fn normalized_average_embedding(embeddings: &[Vec<f32>]) -> Option<Vec<f32>> {
    let first = embeddings.first()?;
    let dim = first.len();
    if dim == 0 {
        return None;
    }

    let mut avg = vec![0.0f32; dim];
    for emb in embeddings {
        if emb.len() != dim {
            return None;
        }
        for (i, value) in emb.iter().enumerate() {
            avg[i] += value;
        }
    }

    let norm = avg.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm <= f32::EPSILON {
        return None;
    }

    for value in &mut avg {
        *value /= norm;
    }
    Some(avg)
}

fn prune_outlier_embeddings(embeddings: &[Vec<f32>]) -> Vec<Vec<f32>> {
    if embeddings.len() < 3 {
        return embeddings.to_vec();
    }

    let Some(centroid) = normalized_average_embedding(embeddings) else {
        return embeddings.to_vec();
    };

    let filtered: Vec<Vec<f32>> = embeddings
        .iter()
        .filter(|emb| {
            super::face_embedding::cosine_similarity(emb, &centroid) >= LIBRARY_OUTLIER_THRESHOLD
        })
        .cloned()
        .collect();

    if filtered.len() >= 2 {
        filtered
    } else {
        embeddings.to_vec()
    }
}

fn category_penalty(
    detected_category: Option<&str>,
    library_category: Option<&FaceCategory>,
) -> f32 {
    match (detected_category, library_category) {
        (Some("male"), Some(FaceCategory::Female)) => CATEGORY_MISMATCH_PENALTY,
        (Some("female"), Some(FaceCategory::Male)) => CATEGORY_MISMATCH_PENALTY,
        _ => 0.0,
    }
}

fn score_person_match(
    query_embedding: &[f32],
    detected_category: Option<&str>,
    profile: &PersonProfile,
) -> MatchCandidate {
    let best_sample = profile
        .embeddings
        .iter()
        .map(|lib_emb| super::face_embedding::cosine_similarity(query_embedding, lib_emb))
        .fold(0.0f32, |a, b| a.max(b));

    let centroid_similarity =
        super::face_embedding::cosine_similarity(query_embedding, &profile.centroid);

    let mut score = if profile.embeddings.len() >= 2 {
        0.45 * centroid_similarity + 0.55 * best_sample
    } else {
        best_sample
    };

    score -= category_penalty(detected_category, profile.category.as_ref());

    MatchCandidate {
        name: profile.name.clone(),
        score,
        best_sample,
        centroid_similarity,
    }
}

fn should_accept_match(
    best: &MatchCandidate,
    second_best: Option<&MatchCandidate>,
    source: MatchSource,
) -> bool {
    let (match_threshold, high_confidence_threshold, margin_threshold) = match source {
        MatchSource::GeminiCrop => (
            GEMINI_MATCH_THRESHOLD,
            GEMINI_HIGH_CONFIDENCE_MATCH_THRESHOLD,
            GEMINI_MATCH_MARGIN_THRESHOLD,
        ),
        MatchSource::GeminiSecondPass => (
            GEMINI_SECOND_PASS_MATCH_THRESHOLD,
            GEMINI_SECOND_PASS_HIGH_CONFIDENCE_MATCH_THRESHOLD,
            GEMINI_SECOND_PASS_MATCH_MARGIN_THRESHOLD,
        ),
        MatchSource::DirectInsightFace => (
            DIRECT_MATCH_THRESHOLD,
            DIRECT_HIGH_CONFIDENCE_MATCH_THRESHOLD,
            DIRECT_MATCH_MARGIN_THRESHOLD,
        ),
    };

    if best.score < match_threshold {
        return false;
    }

    if best.score >= high_confidence_threshold {
        return true;
    }

    let margin = second_best
        .map(|candidate| best.score - candidate.score)
        .unwrap_or(best.score);

    margin >= margin_threshold
}

fn should_accept_borderline_match(
    best: &MatchCandidate,
    second_best: Option<&MatchCandidate>,
    source: MatchSource,
) -> bool {
    let (score_floor, best_sample_threshold, centroid_threshold, margin_threshold) = match source {
        MatchSource::GeminiCrop => (
            GEMINI_BORDERLINE_MATCH_FLOOR,
            GEMINI_BORDERLINE_BEST_SAMPLE_THRESHOLD,
            GEMINI_BORDERLINE_CENTROID_THRESHOLD,
            GEMINI_BORDERLINE_MARGIN_THRESHOLD,
        ),
        MatchSource::GeminiSecondPass => (
            GEMINI_SECOND_PASS_BORDERLINE_MATCH_FLOOR,
            GEMINI_SECOND_PASS_BORDERLINE_BEST_SAMPLE_THRESHOLD,
            GEMINI_SECOND_PASS_BORDERLINE_CENTROID_THRESHOLD,
            GEMINI_SECOND_PASS_BORDERLINE_MARGIN_THRESHOLD,
        ),
        MatchSource::DirectInsightFace => return false,
    };

    if best.score < score_floor
        || best.best_sample < best_sample_threshold
        || best.centroid_similarity < centroid_threshold
    {
        return false;
    }

    let margin = second_best
        .map(|candidate| best.score - candidate.score)
        .unwrap_or(best.score);

    margin >= margin_threshold
}

fn source_to_string(source: MatchSource) -> String {
    match source {
        MatchSource::GeminiCrop => "gemini_crop".to_string(),
        MatchSource::GeminiSecondPass => "gemini_second_pass".to_string(),
        MatchSource::DirectInsightFace => "direct_insightface".to_string(),
    }
}

fn candidate_snapshot(candidate: &MatchCandidate) -> RecognitionCandidateSnapshot {
    RecognitionCandidateSnapshot {
        name: candidate.name.clone(),
        score: candidate.score,
        best_sample: candidate.best_sample,
        centroid_similarity: candidate.centroid_similarity,
    }
}

fn build_person_profiles(library: &FaceLibrary) -> Vec<(String, PersonProfile)> {
    let mut grouped_people: std::collections::HashMap<
        String,
        (String, Vec<Vec<f32>>, Option<FaceCategory>),
    > = std::collections::HashMap::new();

    for face in &library.faces {
        if face.category == Some(FaceCategory::Pet) {
            continue;
        }
        let pid = face.person_id.clone().unwrap_or_else(|| face.id.clone());
        if let Some(ref emb) = face.embedding {
            let entry = grouped_people
                .entry(pid)
                .or_insert_with(|| (face.name.clone(), Vec::new(), face.category.clone()));
            entry.1.push(emb.clone());
            if face.name.len() > entry.0.len() {
                entry.0 = face.name.clone();
            }
            if entry.2.is_none() {
                entry.2 = face.category.clone();
            }
        }
    }

    grouped_people
        .into_iter()
        .filter_map(|(person_id, (name, embeddings, category))| {
            if embeddings.is_empty() {
                return None;
            }
            let filtered = prune_outlier_embeddings(&embeddings);
            let centroid = normalized_average_embedding(&filtered)
                .or_else(|| normalized_average_embedding(&embeddings))
                .unwrap_or_else(|| filtered[0].clone());

            Some((
                person_id,
                PersonProfile {
                    name,
                    embeddings: filtered,
                    centroid,
                    category,
                },
            ))
        })
        .collect()
}

fn score_face_sample_against_library(
    query_embedding: &[f32],
    detected_category: Option<&str>,
    person_profiles: &[(String, PersonProfile)],
    target_person_id: Option<&str>,
    detected_face_count: usize,
    detection_prob: Option<f64>,
) -> FaceSampleScore {
    let mut reasons = Vec::new();
    let mut warnings = Vec::new();
    let mut score = 70i32;

    if detected_face_count == 0 {
        return FaceSampleScore {
            rating: "poor".to_string(),
            score: 0,
            summary: "No recognizable face embedding could be extracted.".to_string(),
            reasons: vec!["InsightFace could not extract a face embedding.".to_string()],
            warnings: Vec::new(),
            detected_face_count,
            has_embedding: false,
            target_person_name: None,
            target_score: None,
            nearest_other_name: None,
            nearest_other_score: None,
            margin_to_other: None,
            is_outlier_for_target: false,
            is_ambiguous_with_other: false,
        };
    }

    if detected_face_count > 1 {
        warnings.push(
            "Multiple faces were detected in this crop; matching may be unstable.".to_string(),
        );
        score -= 18;
    } else {
        reasons.push("A single clear face embedding was extracted.".to_string());
    }

    if let Some(prob) = detection_prob {
        if prob < 0.65 {
            warnings.push("The face detector confidence is low for this sample.".to_string());
            score -= 10;
        } else {
            reasons.push("The face detector confidence is solid.".to_string());
            score += 5;
        }
    }

    let mut scored_people: Vec<(String, MatchCandidate)> = person_profiles
        .iter()
        .map(|(person_id, profile)| {
            (
                person_id.clone(),
                score_person_match(query_embedding, detected_category, profile),
            )
        })
        .collect();
    scored_people.sort_by(|a, b| {
        b.1.score
            .partial_cmp(&a.1.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut target_person_name = None;
    let mut target_score = None;
    let mut nearest_other_name = None;
    let mut nearest_other_score = None;
    let mut margin_to_other = None;
    let mut is_outlier_for_target = false;
    let mut is_ambiguous_with_other = false;

    if let Some(target_id) = target_person_id {
        if let Some((_, target_candidate)) = scored_people.iter().find(|(pid, _)| pid == target_id)
        {
            target_person_name = Some(target_candidate.name.clone());
            target_score = Some(target_candidate.score);

            let nearest_other = scored_people.iter().find(|(pid, _)| pid != target_id);
            if let Some((_, other_candidate)) = nearest_other {
                nearest_other_name = Some(other_candidate.name.clone());
                nearest_other_score = Some(other_candidate.score);
                margin_to_other = Some(target_candidate.score - other_candidate.score);
            }

            match target_candidate.score {
                s if s >= 0.52 => {
                    reasons.push(format!(
                        "This sample aligns well with {}'s saved face set.",
                        target_candidate.name
                    ));
                    score += 18;
                }
                s if s >= 0.42 => {
                    reasons.push(format!(
                        "This sample is reasonably consistent with {}.",
                        target_candidate.name
                    ));
                    score += 6;
                }
                _ => {
                    warnings.push(format!(
                        "This sample does not look strongly consistent with {}'s existing photos.",
                        target_candidate.name
                    ));
                    score -= 28;
                    is_outlier_for_target = true;
                }
            }

            if let Some(margin) = margin_to_other {
                if margin < 0.03 {
                    warnings.push(
                        "This sample is too close to another person in the library.".to_string(),
                    );
                    score -= 20;
                    is_ambiguous_with_other = true;
                } else if margin < 0.07 {
                    warnings.push(
                        "This sample is only moderately separated from another person.".to_string(),
                    );
                    score -= 8;
                } else {
                    reasons
                        .push("This sample is well separated from other saved people.".to_string());
                    score += 8;
                }
            }
        } else {
            warnings.push("The selected person does not have usable embeddings yet.".to_string());
            score -= 10;
        }
    } else if let Some((_, best_candidate)) = scored_people.first() {
        nearest_other_name = Some(best_candidate.name.clone());
        nearest_other_score = Some(best_candidate.score);

        if best_candidate.score >= 0.52 {
            warnings.push(format!(
                "This sample already looks very similar to {} in your library. It may belong to that person.",
                best_candidate.name
            ));
            score -= 22;
            is_ambiguous_with_other = true;
        } else if best_candidate.score >= 0.44 {
            warnings.push(format!(
                "This sample is somewhat close to {}. Double-check before saving as a new person.",
                best_candidate.name
            ));
            score -= 10;
            is_ambiguous_with_other = true;
        } else {
            reasons.push("This sample is not unusually close to another saved person.".to_string());
            score += 6;
        }
    }

    score = score.clamp(0, 100);
    let rating = if score >= 80 {
        "good"
    } else if score >= 55 {
        "usable"
    } else {
        "poor"
    }
    .to_string();

    let summary = if target_person_id.is_some() {
        match rating.as_str() {
            "good" => "Strong sample for this person.".to_string(),
            "usable" => "Usable sample, but not ideal for this person.".to_string(),
            _ => "Risky sample for this person; it may hurt matching.".to_string(),
        }
    } else {
        match rating.as_str() {
            "good" => "Strong starter sample for a new person.".to_string(),
            "usable" => "Usable starter sample, but a clearer photo would be better.".to_string(),
            _ => "Weak or ambiguous sample; likely to hurt matching.".to_string(),
        }
    };

    FaceSampleScore {
        rating,
        score: score as u8,
        summary,
        reasons,
        warnings,
        detected_face_count,
        has_embedding: true,
        target_person_name,
        target_score,
        nearest_other_name,
        nearest_other_score,
        margin_to_other,
        is_outlier_for_target,
        is_ambiguous_with_other,
    }
}

fn pairwise_similarity_stats(embeddings: &[Vec<f32>]) -> (Option<f32>, Option<f32>, Option<f32>) {
    if embeddings.len() < 2 {
        return (None, None, None);
    }

    let mut total = 0.0f32;
    let mut count = 0usize;
    let mut min_sim = f32::INFINITY;
    let mut max_sim = f32::NEG_INFINITY;

    for i in 0..embeddings.len() {
        for j in (i + 1)..embeddings.len() {
            let sim = super::face_embedding::cosine_similarity(&embeddings[i], &embeddings[j]);
            total += sim;
            count += 1;
            min_sim = min_sim.min(sim);
            max_sim = max_sim.max(sim);
        }
    }

    if count == 0 {
        (None, None, None)
    } else {
        (Some(total / count as f32), Some(min_sim), Some(max_sim))
    }
}

fn build_person_coverage_scores(
    library: &FaceLibrary,
) -> std::collections::HashMap<String, PersonCoverageScore> {
    let mut grouped_people: std::collections::HashMap<String, Vec<&FaceEntry>> =
        std::collections::HashMap::new();
    for face in &library.faces {
        let pid = face.person_id.clone().unwrap_or_else(|| face.id.clone());
        grouped_people.entry(pid).or_default().push(face);
    }

    let mut coverage = std::collections::HashMap::new();

    for (person_id, faces) in grouped_people {
        let sample_count = faces.len();
        let mut reasons = Vec::new();
        let mut warnings = Vec::new();
        let mut score = 35i32;

        let embeddings: Vec<Vec<f32>> = faces
            .iter()
            .filter_map(|face| face.embedding.clone())
            .collect();
        let (mean_pairwise, min_pairwise, _) = pairwise_similarity_stats(&embeddings);
        let low_quality_count = faces
            .iter()
            .filter(|face| {
                face.sample_score
                    .as_ref()
                    .map(|score| score.rating == "poor")
                    .unwrap_or(false)
            })
            .count();
        let usable_count = faces
            .iter()
            .filter(|face| {
                face.sample_score
                    .as_ref()
                    .map(|score| score.rating == "usable")
                    .unwrap_or(false)
            })
            .count();

        match sample_count {
            0 | 1 => {
                warnings.push(
                    "Only one saved sample is available, so this person is fragile to match."
                        .to_string(),
                );
                score -= 12;
            }
            2 => {
                reasons.push("There are at least two saved samples for this person.".to_string());
                score += 8;
            }
            3 => {
                reasons.push("There are three saved samples for this person.".to_string());
                score += 16;
            }
            _ => {
                reasons.push("There are multiple saved samples covering this person.".to_string());
                score += 24;
            }
        }

        if embeddings.len() >= 2 {
            if let Some(mean) = mean_pairwise {
                if mean > 0.75 {
                    warnings.push(
                        "Saved samples are very similar to each other; add more variety in angle, distance, or age."
                            .to_string(),
                    );
                    score -= 12;
                } else if mean > 0.58 {
                    reasons.push(
                        "Saved samples are reasonably consistent without being overly repetitive."
                            .to_string(),
                    );
                    score += 10;
                } else if mean > 0.36 {
                    reasons.push(
                        "Saved samples show some useful variety for recognition.".to_string(),
                    );
                    score += 16;
                } else {
                    warnings.push(
                        "Saved samples vary a lot; some may be mismatched, very old, or low quality."
                            .to_string(),
                    );
                    score -= 8;
                }
            }

            if let Some(min_pairwise) = min_pairwise {
                if min_pairwise < 0.18 {
                    warnings.push(
                        "At least one saved sample looks far from the rest of this person's set."
                            .to_string(),
                    );
                    score -= 12;
                }
            }
        } else {
            warnings.push(
                "Not enough usable embeddings are available yet to judge variation strongly."
                    .to_string(),
            );
            score -= 6;
        }

        if low_quality_count > 0 {
            warnings.push(format!(
                "{} saved sample{} for this person look weak and may not help recognition.",
                low_quality_count,
                if low_quality_count == 1 { "" } else { "s" }
            ));
            score -= (low_quality_count as i32) * 8;
        } else if usable_count > 0 {
            reasons.push(format!(
                "{} saved sample{} are usable but could still be improved.",
                usable_count,
                if usable_count == 1 { "" } else { "s" }
            ));
            score += 2;
        } else {
            reasons.push("The saved samples for this person are individually strong.".to_string());
            score += 8;
        }

        score = score.clamp(0, 100);
        let rating = if score >= 80 {
            "strong"
        } else if score >= 55 {
            "medium"
        } else {
            "weak"
        }
        .to_string();

        coverage.insert(
            person_id,
            PersonCoverageScore {
                rating,
                score: score as u8,
                sample_count,
                reasons,
                warnings,
            },
        );
    }

    coverage
}

fn build_face_library_quality_report(library: &FaceLibrary) -> FaceLibraryQualityReport {
    let coverage_scores = build_person_coverage_scores(library);
    let mut grouped_people: std::collections::HashMap<String, Vec<&FaceEntry>> =
        std::collections::HashMap::new();
    for face in &library.faces {
        let pid = face.person_id.clone().unwrap_or_else(|| face.id.clone());
        grouped_people.entry(pid).or_default().push(face);
    }

    let mut people_reports: Vec<PersonQualityReport> = Vec::new();
    let mut people_with_single_sample = 0usize;
    let mut people_with_missing_embeddings = 0usize;
    let mut people_with_outliers = 0usize;
    let mut faces_missing_embeddings = 0usize;
    let mut outlier_faces = 0usize;

    for (person_id, faces) in grouped_people {
        let mut sorted_faces = faces;
        sorted_faces.sort_by(|a, b| a.created_at.cmp(&b.created_at));

        let name = sorted_faces
            .iter()
            .max_by_key(|f| f.name.len())
            .map(|f| f.name.clone())
            .unwrap_or_else(|| "Unknown".to_string());
        let category = sorted_faces
            .iter()
            .find_map(|f| f.category.as_ref())
            .and_then(|c| category_to_string(Some(c)));

        let missing_embedding_face_ids: Vec<String> = sorted_faces
            .iter()
            .filter(|f| f.embedding.is_none())
            .map(|f| f.id.clone())
            .collect();
        faces_missing_embeddings += missing_embedding_face_ids.len();

        let embedded_faces: Vec<&FaceEntry> = sorted_faces
            .iter()
            .copied()
            .filter(|f| f.embedding.is_some())
            .collect();
        let embeddings: Vec<Vec<f32>> = embedded_faces
            .iter()
            .filter_map(|f| f.embedding.clone())
            .collect();

        let centroid = normalized_average_embedding(&embeddings);
        let (mean_pairwise_similarity, min_pairwise_similarity, max_pairwise_similarity) =
            pairwise_similarity_stats(&embeddings);

        let mut flags = Vec::new();
        if sorted_faces.len() == 1 {
            people_with_single_sample += 1;
            flags.push("single_sample_only".to_string());
        }
        if !missing_embedding_face_ids.is_empty() {
            people_with_missing_embeddings += 1;
            flags.push("missing_embeddings".to_string());
        }
        if let Some(min_pairwise) = min_pairwise_similarity {
            if min_pairwise < LIBRARY_OUTLIER_THRESHOLD {
                flags.push("inconsistent_embeddings".to_string());
            }
        }
        if embeddings.len() >= 2 {
            let distinct_categories: std::collections::HashSet<String> = sorted_faces
                .iter()
                .filter_map(|f| category_to_string(f.category.as_ref()))
                .collect();
            if distinct_categories.len() > 1 {
                flags.push("mixed_categories".to_string());
            }
        }

        let mut samples = Vec::new();
        let mut person_has_outlier = false;
        for face in sorted_faces {
            let centroid_similarity = match (&centroid, &face.embedding) {
                (Some(center), Some(emb)) => {
                    Some(super::face_embedding::cosine_similarity(emb, center))
                }
                _ => None,
            };
            let is_outlier = centroid_similarity
                .map(|sim| embeddings.len() >= 3 && sim < LIBRARY_OUTLIER_THRESHOLD)
                .unwrap_or(false);
            if is_outlier {
                outlier_faces += 1;
                person_has_outlier = true;
            }

            samples.push(FaceSampleQuality {
                face_id: face.id.clone(),
                image_path: face.image_path.clone(),
                category: category_to_string(face.category.as_ref()),
                has_embedding: face.embedding.is_some(),
                centroid_similarity,
                is_outlier,
            });
        }

        if person_has_outlier {
            people_with_outliers += 1;
            flags.push("outlier_samples".to_string());
        }

        let coverage_score =
            coverage_scores
                .get(&person_id)
                .cloned()
                .unwrap_or(PersonCoverageScore {
                    rating: "weak".to_string(),
                    score: 0,
                    sample_count: samples.len(),
                    reasons: Vec::new(),
                    warnings: vec!["Coverage could not be computed.".to_string()],
                });
        if coverage_score.rating == "weak" {
            flags.push("weak_coverage".to_string());
        }

        people_reports.push(PersonQualityReport {
            person_id,
            name,
            face_count: samples.len(),
            embedded_face_count: embeddings.len(),
            missing_embedding_face_ids,
            category,
            centroid_available: centroid.is_some(),
            mean_pairwise_similarity,
            min_pairwise_similarity,
            max_pairwise_similarity,
            coverage_score,
            flags,
            samples,
        });
    }

    people_reports.sort_by(|a, b| {
        b.flags
            .len()
            .cmp(&a.flags.len())
            .then_with(|| a.name.cmp(&b.name))
    });

    FaceLibraryQualityReport {
        generated_at: chrono::Utc::now().to_rfc3339(),
        summary: FaceLibraryQualitySummary {
            total_faces: library.faces.len(),
            total_people: people_reports.len(),
            people_with_single_sample,
            people_with_missing_embeddings,
            people_with_outliers,
            faces_missing_embeddings,
            outlier_faces,
        },
        people: people_reports,
    }
}

/// Recognize known faces in a photo using hybrid approach:
/// 1. Gemini detects faces (better recall than InsightFace alone)
/// 2. Each Gemini crop is sent to InsightFace for embedding computation
/// 3. Embeddings matched against library via cosine similarity with abstain logic
/// Falls back to InsightFace-only detection if Gemini yields no usable embeddings.
#[tauri::command]
pub async fn recognize_faces(
    file_path: String,
    data_dir: String,
    api_endpoint: String,
) -> Result<Vec<String>, String> {
    log::info!("[face] recognize_faces called for {}", file_path);

    let library = load_library(&data_dir)?;
    if library.faces.is_empty() {
        return Ok(Vec::new());
    }

    let has_embeddings = library.faces.iter().any(|f| f.embedding.is_some());
    if !has_embeddings {
        log::warn!("[face] No embeddings in library — faces need to be re-added or backfilled");
        return Ok(Vec::new());
    }

    // Step 1: Detect faces via Gemini (better recall for small/angled faces)
    let temp_dir = std::env::temp_dir().join("scenestamp_recognize_crops");
    let _ = std::fs::create_dir_all(&temp_dir);
    let temp_dir_str = temp_dir.to_string_lossy().to_string();

    let primary_gemini_crops = detect_faces(
        file_path.clone(),
        api_endpoint.clone(),
        temp_dir_str.clone(),
    )
    .await
    .unwrap_or_default();

    let mut gemini_detections: Vec<(DetectedFace, MatchSource)> = primary_gemini_crops
        .into_iter()
        .map(|face| (face, MatchSource::GeminiCrop))
        .collect();

    if gemini_detections.len() <= SECOND_PASS_SPARSE_FACE_THRESHOLD {
        let second_pass = detect_faces_with_settings(
            file_path.clone(),
            api_endpoint.clone(),
            temp_dir_str.clone(),
            FACE_DETECT_SECOND_PASS_PROMPT,
            SECOND_PASS_MIN_FACE_FRACTION,
        )
        .await
        .unwrap_or_default();

        let mut added_second_pass = 0usize;
        for face in second_pass {
            let existing_faces: Vec<DetectedFace> = gemini_detections
                .iter()
                .map(|(existing, _)| existing.clone())
                .collect();
            if is_duplicate_detection(&face, &existing_faces) {
                continue;
            }
            gemini_detections.push((face, MatchSource::GeminiSecondPass));
            added_second_pass += 1;
            if added_second_pass >= SECOND_PASS_MAX_EXTRA_FACES {
                break;
            }
        }

        if added_second_pass > 0 {
            log::info!(
                "[face] Added {} second-pass Gemini detections for sparse photo {}",
                added_second_pass,
                file_path
            );
        }
    }

    // Step 2: For each Gemini crop, get InsightFace embedding
    let crops_for_blocking: Vec<(String, String, MatchSource)> = gemini_detections
        .iter()
        .map(|(face, source)| (face.crop_path.clone(), face.category.clone(), *source))
        .collect();

    let detected_faces =
        tokio::task::spawn_blocking(move || -> Vec<(Option<Vec<f32>>, String, MatchSource)> {
            crops_for_blocking
                .iter()
                .map(|(crop_path, category, source)| {
                    let emb = super::face_embedding::extract_faces(
                        crop_path,
                        super::face_embedding::DEFAULT_ENDPOINT,
                    )
                    .ok()
                    .and_then(|faces| faces.into_iter().next())
                    .and_then(|f| f.embedding);
                    (emb, category.clone(), *source)
                })
                .collect()
        })
        .await
        .map_err(|e| format!("Task join error: {}", e))?;

    // Also try InsightFace directly on the full photo, but only as a fallback if
    // Gemini yields no usable embeddings. Merging both detectors increased false
    // positives on crowded scenes and lookalikes.
    let file_path_for_direct = file_path.clone();
    let direct_faces = tokio::task::spawn_blocking(move || {
        super::face_embedding::extract_faces(
            &file_path_for_direct,
            super::face_embedding::DEFAULT_ENDPOINT,
        )
        .unwrap_or_default()
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?;

    // Merge: Gemini crops with InsightFace embeddings + direct InsightFace detections
    let mut all_embeddings: Vec<(Vec<f32>, String, MatchSource)> = Vec::new();

    for (emb_opt, category, source) in &detected_faces {
        if let Some(emb) = emb_opt {
            all_embeddings.push((emb.clone(), category.clone(), *source));
        }
    }

    let gemini_found_face = !gemini_detections.is_empty();
    if gemini_found_face {
        for direct in &direct_faces {
            if let Some(ref emb) = direct.embedding {
                let is_duplicate = all_embeddings.iter().any(|(existing, _, _)| {
                    super::face_embedding::cosine_similarity(emb, existing) > 0.85
                });
                if is_duplicate {
                    continue;
                }

                let category = match direct.gender.as_deref() {
                    Some("F") => "female",
                    Some("M") => "male",
                    _ => "unknown",
                };
                all_embeddings.push((
                    emb.clone(),
                    category.to_string(),
                    MatchSource::DirectInsightFace,
                ));
            }
        }
    }

    if all_embeddings.is_empty() {
        log::info!("[face] No face embeddings computed for {}", file_path);
        // Clean up Gemini crops
        for (face, _) in &gemini_detections {
            let _ = std::fs::remove_file(&face.crop_path);
        }
        let diagnostics = RecognitionDiagnosticsReport {
            generated_at: chrono::Utc::now().to_rfc3339(),
            file_path: file_path.clone(),
            matched_people: Vec::new(),
            summary: RecognitionDiagnosticsSummary {
                primary_gemini_detections: gemini_detections
                    .iter()
                    .filter(|(_, source)| *source == MatchSource::GeminiCrop)
                    .count(),
                second_pass_gemini_detections: gemini_detections
                    .iter()
                    .filter(|(_, source)| *source == MatchSource::GeminiSecondPass)
                    .count(),
                direct_insightface_detections: direct_faces.len(),
                accepted_primary_gemini_matches: 0,
                accepted_second_pass_gemini_matches: 0,
                accepted_direct_matches: 0,
                accepted_borderline_matches: 0,
                rejected_faces: 0,
            },
            decisions: Vec::new(),
        };
        if let Err(e) = persist_recognition_diagnostics(&data_dir, &diagnostics) {
            log::warn!("[face] Failed to persist recognition diagnostics: {}", e);
        }
        return Ok(Vec::new());
    }

    log::info!(
        "[face] {} embeddings ({} from Gemini crops, {} direct) for {}",
        all_embeddings.len(),
        detected_faces
            .iter()
            .filter(|(e, _, _)| e.is_some())
            .count(),
        direct_faces.len(),
        file_path
    );

    let person_data: Vec<PersonProfile> = build_person_profiles(&library)
        .into_iter()
        .map(|(_, profile)| profile)
        .collect();

    // Match each detected face against library
    let mut matched: Vec<String> = Vec::new();
    let mut decision_reports: Vec<RecognitionDecision> = Vec::new();
    let mut accepted_primary_gemini_matches = 0usize;
    let mut accepted_second_pass_gemini_matches = 0usize;
    let mut accepted_direct_matches = 0usize;
    let mut accepted_borderline_matches = 0usize;
    let mut rejected_faces = 0usize;

    for (face_idx, (query_emb, crop_category, source)) in all_embeddings.iter().enumerate() {
        let detected_category = match crop_category.as_str() {
            "female" => Some("female"),
            "male" => Some("male"),
            _ => None,
        };

        let mut all_scores: Vec<MatchCandidate> = person_data
            .iter()
            .map(|profile| score_person_match(query_emb, detected_category, profile))
            .filter(|candidate| candidate.score > 0.15)
            .collect();

        all_scores.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let top3: Vec<String> = all_scores
            .iter()
            .take(3)
            .map(|candidate| {
                format!(
                    "{}={:.3} (sample={:.3}, centroid={:.3})",
                    candidate.name,
                    candidate.score,
                    candidate.best_sample,
                    candidate.centroid_similarity
                )
            })
            .collect();
        log::info!(
            "[face] Face {} (category={:?}, source={:?}): top candidates: [{}]",
            face_idx,
            detected_category,
            source,
            top3.join(", ")
        );

        let top_candidates: Vec<RecognitionCandidateSnapshot> =
            all_scores.iter().take(5).map(candidate_snapshot).collect();
        let mut accepted_name = None;
        let mut accepted_score = None;
        let mut acceptance_mode = None;
        let mut added_to_output = false;
        let mut rejection_reason = Some("no_candidates_above_debug_floor".to_string());

        if let Some(best) = all_scores.first() {
            let second_best = all_scores.get(1);
            if should_accept_match(best, second_best, *source)
                || should_accept_borderline_match(best, second_best, *source)
            {
                let accepted_via_borderline = !should_accept_match(best, second_best, *source)
                    && should_accept_borderline_match(best, second_best, *source);
                log::info!(
                    "[face] Match: '{}' (score={:.3}, borderline={}) in {}",
                    best.name,
                    best.score,
                    accepted_via_borderline,
                    file_path
                );
                accepted_name = Some(best.name.clone());
                accepted_score = Some(best.score);
                acceptance_mode = Some(if accepted_via_borderline {
                    "borderline".to_string()
                } else {
                    "standard".to_string()
                });
                if !matched.contains(&best.name) {
                    matched.push(best.name.clone());
                    added_to_output = true;
                    rejection_reason = None;
                    match source {
                        MatchSource::GeminiCrop => accepted_primary_gemini_matches += 1,
                        MatchSource::GeminiSecondPass => accepted_second_pass_gemini_matches += 1,
                        MatchSource::DirectInsightFace => accepted_direct_matches += 1,
                    }
                    if accepted_via_borderline {
                        accepted_borderline_matches += 1;
                    }
                } else {
                    rejection_reason = Some("duplicate_name_already_matched".to_string());
                }
            } else {
                rejection_reason = Some("below_threshold_or_margin".to_string());
                rejected_faces += 1;
                log::info!("[face] Rejected tentative match for face {} in {} due to low confidence/margin", face_idx, file_path);
            }
        } else {
            rejected_faces += 1;
        }

        decision_reports.push(RecognitionDecision {
            face_index: face_idx,
            source: source_to_string(*source),
            detected_category: detected_category.map(|s| s.to_string()),
            accepted_name,
            accepted_score,
            acceptance_mode,
            added_to_output,
            rejection_reason,
            top_candidates,
        });
    }

    // Clean up temp Gemini crops
    for (face, _) in &gemini_detections {
        let _ = std::fs::remove_file(&face.crop_path);
    }

    let diagnostics = RecognitionDiagnosticsReport {
        generated_at: chrono::Utc::now().to_rfc3339(),
        file_path: file_path.clone(),
        matched_people: matched.clone(),
        summary: RecognitionDiagnosticsSummary {
            primary_gemini_detections: all_embeddings
                .iter()
                .filter(|(_, _, source)| *source == MatchSource::GeminiCrop)
                .count(),
            second_pass_gemini_detections: all_embeddings
                .iter()
                .filter(|(_, _, source)| *source == MatchSource::GeminiSecondPass)
                .count(),
            direct_insightface_detections: all_embeddings
                .iter()
                .filter(|(_, _, source)| *source == MatchSource::DirectInsightFace)
                .count(),
            accepted_primary_gemini_matches,
            accepted_second_pass_gemini_matches,
            accepted_direct_matches,
            accepted_borderline_matches,
            rejected_faces,
        },
        decisions: decision_reports,
    };
    if let Err(e) = persist_recognition_diagnostics(&data_dir, &diagnostics) {
        log::warn!("[face] Failed to persist recognition diagnostics: {}", e);
    }

    log::info!("[face] Final matches for {}: {:?}", file_path, matched);
    Ok(matched)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn normalized(values: &[f32]) -> Vec<f32> {
        let norm: f32 = values.iter().map(|v| v * v).sum::<f32>().sqrt();
        values.iter().map(|v| v / norm).collect()
    }

    #[test]
    fn normalized_average_embedding_returns_unit_vector() {
        let avg = normalized_average_embedding(&[
            normalized(&[1.0, 0.0, 0.0]),
            normalized(&[0.9, 0.1, 0.0]),
        ])
        .expect("average embedding");

        let norm = avg.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-5);
    }

    #[test]
    fn prune_outlier_embeddings_drops_distant_sample() {
        let kept = prune_outlier_embeddings(&[
            normalized(&[1.0, 0.0, 0.0]),
            normalized(&[0.99, 0.01, 0.0]),
            normalized(&[-1.0, 0.0, 0.0]),
        ]);

        assert_eq!(kept.len(), 2);
    }

    #[test]
    fn duplicate_detection_rejects_overlapping_boxes() {
        let existing = vec![DetectedFace {
            id: "a".to_string(),
            crop_path: "a.jpg".to_string(),
            data_url: String::new(),
            bbox: [0.10, 0.10, 0.20, 0.20],
            category: "female".to_string(),
        }];
        let duplicate = DetectedFace {
            id: "b".to_string(),
            crop_path: "b.jpg".to_string(),
            data_url: String::new(),
            bbox: [0.11, 0.11, 0.19, 0.19],
            category: "female".to_string(),
        };

        assert!(is_duplicate_detection(&duplicate, &existing));
    }

    #[test]
    fn second_pass_matches_require_more_margin() {
        let best = MatchCandidate {
            name: "Scot".to_string(),
            score: 0.42,
            best_sample: 0.43,
            centroid_similarity: 0.41,
        };
        let second = MatchCandidate {
            name: "Sophie".to_string(),
            score: 0.40,
            best_sample: 0.41,
            centroid_similarity: 0.39,
        };

        assert!(!should_accept_match(
            &best,
            Some(&second),
            MatchSource::GeminiSecondPass
        ));
    }

    #[test]
    fn borderline_gemini_match_can_pass_with_strong_sample_and_margin() {
        let best = MatchCandidate {
            name: "Sophie".to_string(),
            score: 0.38,
            best_sample: 0.54,
            centroid_similarity: 0.33,
        };
        let second = MatchCandidate {
            name: "Scot".to_string(),
            score: 0.31,
            best_sample: 0.33,
            centroid_similarity: 0.29,
        };

        assert!(should_accept_borderline_match(
            &best,
            Some(&second),
            MatchSource::GeminiCrop
        ));
    }

    #[test]
    fn coverage_score_penalizes_single_sample_people() {
        let library = FaceLibrary {
            faces: vec![FaceEntry {
                id: "1".to_string(),
                person_id: Some("p1".to_string()),
                name: "Sophie".to_string(),
                image_path: "a.jpg".to_string(),
                created_at: "2026-04-02T00:00:00Z".to_string(),
                embedding: Some(normalized(&[1.0, 0.0, 0.0])),
                category: Some(FaceCategory::Female),
                sample_score: Some(FaceSampleScore {
                    rating: "good".to_string(),
                    score: 100,
                    summary: "Strong sample".to_string(),
                    reasons: Vec::new(),
                    warnings: Vec::new(),
                    detected_face_count: 1,
                    has_embedding: true,
                    target_person_name: Some("Sophie".to_string()),
                    target_score: Some(0.75),
                    nearest_other_name: None,
                    nearest_other_score: None,
                    margin_to_other: None,
                    is_outlier_for_target: false,
                    is_ambiguous_with_other: false,
                }),
                sample_score_version: Some(FACE_SAMPLE_SCORE_VERSION.to_string()),
            }],
            embedding_model: Some("test".to_string()),
        };

        let coverage = build_person_coverage_scores(&library);
        let sophie = coverage.get("p1").unwrap();
        assert_eq!(sophie.rating, "weak");
        assert!(sophie.score < 55);
    }

    #[test]
    fn borderline_match_requires_margin() {
        let best = MatchCandidate {
            name: "Scot".to_string(),
            score: 0.41,
            best_sample: 0.42,
            centroid_similarity: 0.40,
        };
        let second = MatchCandidate {
            name: "Sophie".to_string(),
            score: 0.40,
            best_sample: 0.41,
            centroid_similarity: 0.39,
        };

        assert!(!should_accept_match(
            &best,
            Some(&second),
            MatchSource::GeminiCrop
        ));
    }

    #[test]
    fn high_confidence_match_can_pass_without_large_margin() {
        let best = MatchCandidate {
            name: "Scot".to_string(),
            score: 0.60,
            best_sample: 0.61,
            centroid_similarity: 0.59,
        };
        let second = MatchCandidate {
            name: "Sophie".to_string(),
            score: 0.57,
            best_sample: 0.58,
            centroid_similarity: 0.56,
        };

        assert!(should_accept_match(
            &best,
            Some(&second),
            MatchSource::GeminiCrop
        ));
    }

    #[test]
    fn direct_matches_require_higher_confidence() {
        let best = MatchCandidate {
            name: "Scot".to_string(),
            score: 0.49,
            best_sample: 0.51,
            centroid_similarity: 0.47,
        };
        let second = MatchCandidate {
            name: "Sophie".to_string(),
            score: 0.34,
            best_sample: 0.35,
            centroid_similarity: 0.33,
        };

        assert!(!should_accept_match(
            &best,
            Some(&second),
            MatchSource::DirectInsightFace
        ));
    }

    #[test]
    fn gemini_matches_can_still_pass_at_lower_threshold() {
        let best = MatchCandidate {
            name: "Scot".to_string(),
            score: 0.41,
            best_sample: 0.43,
            centroid_similarity: 0.39,
        };
        let second = MatchCandidate {
            name: "Sophie".to_string(),
            score: 0.37,
            best_sample: 0.38,
            centroid_similarity: 0.36,
        };

        assert!(should_accept_match(
            &best,
            Some(&second),
            MatchSource::GeminiCrop
        ));
    }

    #[test]
    fn library_quality_report_flags_outliers_and_missing_embeddings() {
        let library = FaceLibrary {
            faces: vec![
                FaceEntry {
                    id: "1".to_string(),
                    person_id: Some("p1".to_string()),
                    name: "Scot".to_string(),
                    image_path: "a.jpg".to_string(),
                    created_at: "2026-04-02T00:00:00Z".to_string(),
                    embedding: Some(normalized(&[1.0, 0.0, 0.0])),
                    category: Some(FaceCategory::Male),
                    sample_score: None,
                    sample_score_version: None,
                },
                FaceEntry {
                    id: "2".to_string(),
                    person_id: Some("p1".to_string()),
                    name: "Scot".to_string(),
                    image_path: "b.jpg".to_string(),
                    created_at: "2026-04-02T00:00:01Z".to_string(),
                    embedding: Some(normalized(&[0.98, 0.02, 0.0])),
                    category: Some(FaceCategory::Male),
                    sample_score: None,
                    sample_score_version: None,
                },
                FaceEntry {
                    id: "3".to_string(),
                    person_id: Some("p1".to_string()),
                    name: "Scot".to_string(),
                    image_path: "c.jpg".to_string(),
                    created_at: "2026-04-02T00:00:02Z".to_string(),
                    embedding: Some(normalized(&[-1.0, 0.0, 0.0])),
                    category: Some(FaceCategory::Male),
                    sample_score: None,
                    sample_score_version: None,
                },
                FaceEntry {
                    id: "4".to_string(),
                    person_id: Some("p2".to_string()),
                    name: "Sophie".to_string(),
                    image_path: "d.jpg".to_string(),
                    created_at: "2026-04-02T00:00:03Z".to_string(),
                    embedding: None,
                    category: Some(FaceCategory::Female),
                    sample_score: None,
                    sample_score_version: None,
                },
            ],
            embedding_model: Some("test".to_string()),
        };

        let report = build_face_library_quality_report(&library);
        assert_eq!(report.summary.total_faces, 4);
        assert_eq!(report.summary.total_people, 2);
        assert_eq!(report.summary.people_with_missing_embeddings, 1);
        assert_eq!(report.summary.people_with_outliers, 1);

        let scot = report.people.iter().find(|p| p.name == "Scot").unwrap();
        assert!(scot.flags.iter().any(|f| f == "outlier_samples"));
        assert!(scot.samples.iter().any(|s| s.is_outlier));

        let sophie = report.people.iter().find(|p| p.name == "Sophie").unwrap();
        assert!(sophie.flags.iter().any(|f| f == "single_sample_only"));
        assert!(sophie.flags.iter().any(|f| f == "missing_embeddings"));
    }

    #[test]
    fn sample_score_marks_good_match_for_target_person() {
        let library = FaceLibrary {
            faces: vec![
                FaceEntry {
                    id: "1".to_string(),
                    person_id: Some("p1".to_string()),
                    name: "Scot".to_string(),
                    image_path: "a.jpg".to_string(),
                    created_at: "2026-04-02T00:00:00Z".to_string(),
                    embedding: Some(normalized(&[1.0, 0.0, 0.0])),
                    category: Some(FaceCategory::Male),
                    sample_score: None,
                    sample_score_version: None,
                },
                FaceEntry {
                    id: "2".to_string(),
                    person_id: Some("p1".to_string()),
                    name: "Scot".to_string(),
                    image_path: "b.jpg".to_string(),
                    created_at: "2026-04-02T00:00:01Z".to_string(),
                    embedding: Some(normalized(&[0.98, 0.02, 0.0])),
                    category: Some(FaceCategory::Male),
                    sample_score: None,
                    sample_score_version: None,
                },
                FaceEntry {
                    id: "3".to_string(),
                    person_id: Some("p2".to_string()),
                    name: "Sophie".to_string(),
                    image_path: "c.jpg".to_string(),
                    created_at: "2026-04-02T00:00:02Z".to_string(),
                    embedding: Some(normalized(&[0.0, 1.0, 0.0])),
                    category: Some(FaceCategory::Female),
                    sample_score: None,
                    sample_score_version: None,
                },
            ],
            embedding_model: Some("test".to_string()),
        };

        let profiles = build_person_profiles(&library);
        let score = score_face_sample_against_library(
            &normalized(&[0.99, 0.01, 0.0]),
            Some("male"),
            &profiles,
            Some("p1"),
            1,
            Some(0.95),
        );

        assert_eq!(score.rating, "good");
        assert!(score.score >= 80);
        assert_eq!(score.target_person_name.as_deref(), Some("Scot"));
    }

    #[test]
    fn sample_score_marks_ambiguous_new_person() {
        let library = FaceLibrary {
            faces: vec![FaceEntry {
                id: "1".to_string(),
                person_id: Some("p1".to_string()),
                name: "Sadie".to_string(),
                image_path: "a.jpg".to_string(),
                created_at: "2026-04-02T00:00:00Z".to_string(),
                embedding: Some(normalized(&[1.0, 0.0, 0.0])),
                category: Some(FaceCategory::Female),
                sample_score: None,
                sample_score_version: None,
            }],
            embedding_model: Some("test".to_string()),
        };

        let profiles = build_person_profiles(&library);
        let score = score_face_sample_against_library(
            &normalized(&[0.995, 0.005, 0.0]),
            Some("female"),
            &profiles,
            None,
            1,
            Some(0.9),
        );

        assert!(score.is_ambiguous_with_other);
        assert_eq!(score.rating, "poor");
        assert_eq!(score.nearest_other_name.as_deref(), Some("Sadie"));
    }

    #[test]
    fn pet_sample_fallback_scores_clear_pet_crop_without_embedding() {
        let dir = tempfile::tempdir().unwrap();
        let image_path = dir.path().join("pet.jpg");

        let mut img = image::GrayImage::new(220, 220);
        for y in 0..220 {
            for x in 0..220 {
                let value = if (x / 20 + y / 20) % 2 == 0 { 30 } else { 220 };
                img.put_pixel(x, y, image::Luma([value]));
            }
        }
        img.save(&image_path).unwrap();

        let library = FaceLibrary {
            faces: vec![FaceEntry {
                id: "1".to_string(),
                person_id: Some("pet1".to_string()),
                name: "Sadie".to_string(),
                image_path: "saved.jpg".to_string(),
                created_at: "2026-04-02T00:00:00Z".to_string(),
                embedding: None,
                category: Some(FaceCategory::Pet),
                sample_score: None,
                sample_score_version: None,
            }],
            embedding_model: Some("test".to_string()),
        };

        let score = score_pet_sample_without_embedding(
            image_path.to_str().unwrap(),
            &library,
            Some("pet1"),
        );

        assert_ne!(score.rating, "poor");
        assert!(score.score >= 55);
        assert_eq!(score.target_person_name.as_deref(), Some("Sadie"));
    }

    #[test]
    fn pet_sample_fallback_marks_tiny_blurry_crop_as_poor() {
        let dir = tempfile::tempdir().unwrap();
        let image_path = dir.path().join("pet-small.jpg");

        let mut img = image::GrayImage::new(60, 60);
        for y in 0..60 {
            for x in 0..60 {
                img.put_pixel(x, y, image::Luma([90]));
            }
        }
        img.save(&image_path).unwrap();

        let score = score_pet_sample_without_embedding(
            image_path.to_str().unwrap(),
            &FaceLibrary::default(),
            None,
        );

        assert_eq!(score.rating, "poor");
        assert!(score.score < 55);
    }
}

/// Recognize faces in multiple photos.
/// Processes up to 3 photos concurrently to improve throughput.
#[tauri::command]
pub async fn recognize_faces_batch(
    file_paths: Vec<String>,
    data_dir: String,
    api_endpoint: String,
) -> Result<Vec<RecognitionResult>, String> {
    let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(3));
    let mut handles = Vec::new();

    for path in file_paths {
        let sem = semaphore.clone();
        let dir = data_dir.clone();
        let endpoint = api_endpoint.clone();
        let p = path.clone();
        handles.push(tokio::spawn(async move {
            let _permit = sem
                .acquire()
                .await
                .map_err(|e| format!("Semaphore error: {}", e))?;
            let people = recognize_faces(p.clone(), dir, endpoint)
                .await
                .unwrap_or_else(|e| {
                    log::warn!("Face recognition failed for {}: {}", p, e);
                    Vec::new()
                });
            Ok::<RecognitionResult, String>(RecognitionResult {
                file_path: p,
                people,
            })
        }));
    }

    let mut results = Vec::new();
    for handle in handles {
        match handle.await {
            Ok(Ok(result)) => results.push(result),
            Ok(Err(e)) => log::warn!("Recognition task error: {}", e),
            Err(e) => log::warn!("Recognition task panicked: {}", e),
        }
    }
    Ok(results)
}
