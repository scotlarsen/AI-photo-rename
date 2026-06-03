//! Face embedding via InsightFace REST API.
//! Sends images to a local or remote InsightFace server for face detection,
//! alignment, and 512-dim embedding computation.

use base64::Engine;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};

/// Embedding dimension from InsightFace buffalo_l model
pub const EMBEDDING_DIM: usize = 512;

/// Current model identifier — when this changes, all embeddings are recomputed
pub const MODEL_ID: &str = "insightface-buffalo-l-v1";

/// Default InsightFace server URL
pub const DEFAULT_ENDPOINT: &str = "http://localhost:18081";

#[derive(Debug, Serialize)]
struct ExtractRequest {
    images: ExtractImages,
    extract_embedding: bool,
}

#[derive(Debug, Serialize)]
struct ExtractImages {
    data: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct DetectedFaceResult {
    pub bbox: Vec<f64>,
    pub prob: f64,
    pub embedding: Option<Vec<f32>>,
    pub gender: Option<String>,
    pub age: Option<i32>,
}

/// Send an image to the InsightFace server and get detected faces with embeddings.
/// This is a blocking call — must be wrapped in spawn_blocking.
pub fn extract_faces(image_path: &str, endpoint: &str) -> Result<Vec<DetectedFaceResult>, String> {
    let image_data = std::fs::read(image_path)
        .map_err(|e| format!("Failed to read image '{}': {}", image_path, e))?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&image_data);

    extract_faces_from_base64(&b64, endpoint)
}

/// Quick health probe: returns Ok(()) if the InsightFace server's `/health`
/// endpoint responds with HTTP 200 within 2 seconds. This lets the UI fail
/// fast with a clear error instead of silently producing 0 clusters from N
/// detections when the server isn't running.
#[tauri::command]
pub async fn check_insightface_health(endpoint: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let client = Client::builder()
            .timeout(std::time::Duration::from_secs(2))
            .build()
            .map_err(|e| format!("client build: {}", e))?;
        let url = format!("{}/health", endpoint.trim_end_matches('/'));
        let resp = client.get(&url).send().map_err(|e| {
            format!(
                "InsightFace service unreachable at {}: {}. \
                The face-recognition service must be running for face scanning to work.",
                endpoint, e
            )
        })?;
        if !resp.status().is_success() {
            return Err(format!(
                "InsightFace service at {} returned HTTP {}",
                endpoint,
                resp.status()
            ));
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("health check task join: {}", e))?
}

/// Send a base64-encoded image to InsightFace and get detected faces with embeddings.
/// This is a blocking call — must be wrapped in spawn_blocking.
pub fn extract_faces_from_base64(
    image_b64: &str,
    endpoint: &str,
) -> Result<Vec<DetectedFaceResult>, String> {
    let client = Client::new();
    let url = format!("{}/extract", endpoint.trim_end_matches('/'));

    let request = ExtractRequest {
        images: ExtractImages {
            data: vec![image_b64.to_string()],
        },
        extract_embedding: true,
    };

    let response = client
        .post(&url)
        .json(&request)
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .map_err(|e| format!("InsightFace API request failed: {}", e))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().unwrap_or_default();
        return Err(format!("InsightFace API error {}: {}", status, body));
    }

    // Response is Vec<Vec<DetectedFaceResult>> — one inner vec per image
    let result: Vec<Vec<DetectedFaceResult>> = response
        .json()
        .map_err(|e| format!("Failed to parse InsightFace response: {}", e))?;

    Ok(result.into_iter().next().unwrap_or_default())
}

/// Cosine similarity between two L2-normalized embeddings
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Match a query embedding against a library of named embeddings.
/// Returns names of faces that exceed the similarity threshold, with scores.
pub fn match_face(
    query_embedding: &[f32],
    library_embeddings: &[(String, Vec<f32>)],
    threshold: f32,
) -> Vec<(String, f32)> {
    let mut matches: Vec<(String, f32)> = Vec::new();

    for (name, lib_embedding) in library_embeddings {
        let similarity = cosine_similarity(query_embedding, lib_embedding);
        if similarity >= threshold {
            if let Some(existing) = matches.iter_mut().find(|(n, _)| n == name) {
                if similarity > existing.1 {
                    existing.1 = similarity;
                }
            } else {
                matches.push((name.clone(), similarity));
            }
        }
    }

    matches.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    matches.truncate(5);
    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    fn normalized_vec(values: &[f32]) -> Vec<f32> {
        let norm: f32 = values.iter().map(|x| x * x).sum::<f32>().sqrt();
        values.iter().map(|x| x / norm).collect()
    }

    #[test]
    fn test_cosine_similarity_identical() {
        let a = normalized_vec(&[1.0, 0.0, 0.0]);
        let b = normalized_vec(&[1.0, 0.0, 0.0]);
        assert!((cosine_similarity(&a, &b) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn test_cosine_similarity_orthogonal() {
        let a = normalized_vec(&[1.0, 0.0, 0.0]);
        let b = normalized_vec(&[0.0, 1.0, 0.0]);
        assert!(cosine_similarity(&a, &b).abs() < 1e-6);
    }

    #[test]
    fn test_match_face_above_threshold() {
        let query = normalized_vec(&[1.0, 0.1, 0.05]);
        let library = vec![
            ("Alice".to_string(), normalized_vec(&[1.0, 0.1, 0.05])),
            ("Bob".to_string(), normalized_vec(&[0.0, 1.0, 0.0])),
        ];
        let matches = match_face(&query, &library, 0.68);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].0, "Alice");
    }

    #[test]
    fn test_match_face_none_above_threshold() {
        let query = normalized_vec(&[1.0, 0.0, 0.0]);
        let library = vec![("Alice".to_string(), normalized_vec(&[0.0, 1.0, 0.0]))];
        assert!(match_face(&query, &library, 0.68).is_empty());
    }

    #[test]
    fn test_match_face_empty_library() {
        let query = normalized_vec(&[1.0, 0.0, 0.0]);
        assert!(match_face(&query, &Vec::new(), 0.68).is_empty());
    }
}
