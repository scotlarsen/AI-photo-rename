use base64::Engine;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

/// In-memory caption cache keyed by file content hash
static CAPTION_CACHE: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

#[derive(Debug, Serialize)]
struct GeminiRequest {
    contents: Vec<GeminiContent>,
}

#[derive(Debug, Serialize)]
struct GeminiContent {
    parts: Vec<GeminiPart>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum GeminiPart {
    Text {
        text: String,
    },
    InlineData {
        inline_data: InlineData,
    },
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

const CAPTION_PROMPT: &str = "Describe this photo in 3-8 words suitable for a filename. \
Focus on the main subject, action, and setting. Use lowercase words separated by spaces. \
Do not use articles (a, an, the). Do not include file extensions. \
Examples: 'sunset over golden gate bridge', 'child playing in park', 'mountain lake reflection autumn'. \
Respond with ONLY the description, nothing else.";

/// Generate an AI caption for a single photo via the Gemini proxy endpoint.
#[tauri::command]
pub async fn generate_caption(
    file_path: String,
    api_endpoint: String,
) -> Result<String, String> {
    // Initialize cache if needed
    {
        let mut cache = CAPTION_CACHE.lock().map_err(|e| e.to_string())?;
        if cache.is_none() {
            *cache = Some(HashMap::new());
        }
    }

    // Check cache first
    let file_hash = hash_file(&file_path)?;
    {
        let cache = CAPTION_CACHE.lock().map_err(|e| e.to_string())?;
        if let Some(ref map) = *cache {
            if let Some(cached) = map.get(&file_hash) {
                return Ok(cached.clone());
            }
        }
    }

    // Read and resize image for API call
    let image_data = prepare_image(&file_path)?;
    let mime_type = get_mime_type(&file_path);

    // Build Gemini request
    let request = GeminiRequest {
        contents: vec![GeminiContent {
            parts: vec![
                GeminiPart::InlineData {
                    inline_data: InlineData {
                        mime_type,
                        data: image_data,
                    },
                },
                GeminiPart::Text {
                    text: CAPTION_PROMPT.to_string(),
                },
            ],
        }],
    };

    // Send to Gemini proxy endpoint
    let client = Client::new();
    let response = client
        .post(&api_endpoint)
        .json(&request)
        .send()
        .await
        .map_err(|e| format!("API request failed: {}", e))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("API error {}: {}", status, body));
    }

    let gemini_response: GeminiResponse = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse API response: {}", e))?;

    let caption = gemini_response
        .candidates
        .and_then(|c| c.into_iter().next())
        .and_then(|c| c.content.parts.into_iter().next())
        .and_then(|p| p.text)
        .ok_or("No caption generated")?
        .trim()
        .to_lowercase();

    // Cache the result
    {
        let mut cache = CAPTION_CACHE.lock().map_err(|e| e.to_string())?;
        if let Some(ref mut map) = *cache {
            map.insert(file_hash, caption.clone());
        }
    }

    Ok(caption)
}

/// Generate captions for multiple photos with progress reporting
#[tauri::command]
pub async fn generate_captions_batch(
    file_paths: Vec<String>,
    api_endpoint: String,
) -> Vec<Result<String, String>> {
    let mut results = Vec::new();
    for path in file_paths {
        results.push(generate_caption(path, api_endpoint.clone()).await);
    }
    results
}

fn hash_file(file_path: &str) -> Result<String, String> {
    let data = std::fs::read(file_path)
        .map_err(|e| format!("Failed to read file for hashing: {}", e))?;
    let mut hasher = Sha256::new();
    hasher.update(&data);
    Ok(format!("{:x}", hasher.finalize()))
}

fn prepare_image(file_path: &str) -> Result<String, String> {
    // Read the image and resize to max 1024px for API efficiency
    let img = image::open(file_path)
        .map_err(|e| format!("Failed to open image: {}", e))?;

    let (w, h) = img.dimensions();
    let max_dim = 1024;

    let resized = if w > max_dim || h > max_dim {
        let ratio = max_dim as f64 / w.max(h) as f64;
        let new_w = (w as f64 * ratio) as u32;
        let new_h = (h as f64 * ratio) as u32;
        img.resize(new_w, new_h, image::imageops::FilterType::Triangle)
    } else {
        img
    };

    // Encode as JPEG
    let mut buf = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut buf);
    resized
        .write_to(&mut cursor, image::ImageFormat::Jpeg)
        .map_err(|e| format!("Failed to encode image: {}", e))?;

    Ok(base64::engine::general_purpose::STANDARD.encode(&buf))
}

fn get_mime_type(file_path: &str) -> String {
    let ext = Path::new(file_path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" | "heif" => "image/heic",
        "tiff" | "tif" => "image/tiff",
        _ => "image/jpeg", // Default for processed images
    }
    .to_string()
}

use image::GenericImageView;
