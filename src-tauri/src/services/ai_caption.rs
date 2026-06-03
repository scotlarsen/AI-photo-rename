use base64::Engine;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

/// Caption + rotation result from AI
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptionResult {
    pub caption: String,
    pub rotation: u32, // 0, 90, 180, or 270
}

/// In-memory caption cache keyed by file content hash
static CAPTION_CACHE: Mutex<Option<HashMap<String, CaptionResult>>> = Mutex::new(None);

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

const CAPTION_PROMPT: &str = "Analyze this photo and respond with exactly two lines:\n\
Line 1: Describe the photo in 3-8 words suitable for a filename. \
Focus on the main subject, action, and setting. Use lowercase words separated by spaces. \
Do not use articles (a, an, the). Do not include file extensions.\n\
Line 2: If the photo appears to be incorrectly rotated (sideways, upside down), \
respond with the clockwise rotation in degrees needed to fix it (90, 180, or 270). \
If the photo is correctly oriented, respond with 0.\n\
Examples:\n\
sunset over golden gate bridge\n\
0\n\
\n\
child playing in park\n\
90\n\
\n\
Respond with ONLY the two lines, nothing else.";

/// Generate an AI caption for a single photo via the Gemini proxy endpoint.
/// Returns the caption string (for backwards compat). Use generate_caption_with_rotation for full result.
#[tauri::command]
pub async fn generate_caption(file_path: String, api_endpoint: String) -> Result<String, String> {
    let result = generate_caption_full(file_path, api_endpoint).await?;
    Ok(result.caption)
}

/// Generate AI caption + orientation detection for a single photo.
#[tauri::command]
pub async fn generate_caption_with_rotation(
    file_path: String,
    api_endpoint: String,
) -> Result<CaptionResult, String> {
    generate_caption_full(file_path, api_endpoint).await
}

async fn generate_caption_full(
    file_path: String,
    api_endpoint: String,
) -> Result<CaptionResult, String> {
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

    // Send to Gemini with retry on transient errors (503, 429, timeouts).
    let gemini_response = call_gemini_with_retry(&api_endpoint, &request).await?;

    let raw_text = gemini_response
        .candidates
        .and_then(|c| c.into_iter().next())
        .and_then(|c| c.content.parts.into_iter().next())
        .and_then(|p| p.text)
        .ok_or("No caption generated")?;

    // Parse two-line response: line 1 = caption, line 2 = rotation degrees
    let lines: Vec<&str> = raw_text.trim().lines().collect();
    let caption = lines.first().unwrap_or(&"").trim().to_lowercase();
    let rotation = lines
        .get(1)
        .and_then(|s| s.trim().parse::<u32>().ok())
        .and_then(|r| {
            if r == 0 || r == 90 || r == 180 || r == 270 {
                Some(r)
            } else {
                None
            }
        })
        .unwrap_or(0);

    let result = CaptionResult { caption, rotation };

    // Cache the result
    {
        let mut cache = CAPTION_CACHE.lock().map_err(|e| e.to_string())?;
        if let Some(ref mut map) = *cache {
            map.insert(file_hash, result.clone());
        }
    }

    Ok(result)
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

/// Error prefix that marks a failure as "we gave up after N retries on a
/// transient condition." The frontend can group these and offer a single
/// "retry failed files" action instead of surfacing each one individually.
pub const TRANSIENT_ERROR_PREFIX: &str = "TRANSIENT: ";

const MAX_RETRIES: u32 = 3;
const INITIAL_BACKOFF_MS: u64 = 1000;

/// Classify an error string as transient (worth retrying) or permanent.
/// Matches the same predicates the e2e tests use — keep in sync.
pub fn is_transient_error(err: &str) -> bool {
    let s = err.to_ascii_lowercase();
    s.contains("503")
        || s.contains("unavailable")
        || s.contains("high demand")
        || s.contains("rate limit")
        || s.contains("429")
        || s.contains("too many requests")
        || s.contains("timed out")
        || s.contains("timeout")
        || s.contains("connection reset")
}

/// POST to Gemini with exponential backoff on transient errors. Returns a
/// parsed GeminiResponse on success. On failure:
/// - Permanent errors return `Err("API error ...")` as-is.
/// - Transient errors that exhaust retries return `Err("TRANSIENT: ...")` so
///   the frontend can distinguish "overloaded, try later" from "broken".
async fn call_gemini_with_retry(
    api_endpoint: &str,
    request: &GeminiRequest,
) -> Result<GeminiResponse, String> {
    let client = Client::new();
    let mut last_error = String::from("No attempts made");

    for attempt in 0..=MAX_RETRIES {
        let response_result = client.post(api_endpoint).json(request).send().await;

        match response_result {
            Ok(response) if response.status().is_success() => {
                return response
                    .json::<GeminiResponse>()
                    .await
                    .map_err(|e| format!("Failed to parse API response: {}", e));
            }
            Ok(response) => {
                let status = response.status();
                let body = response.text().await.unwrap_or_default();
                last_error = format!("API error {}: {}", status, body);
            }
            Err(e) => {
                last_error = format!("API request failed: {}", e);
            }
        }

        // Permanent error → don't retry, return immediately
        if !is_transient_error(&last_error) {
            return Err(last_error);
        }

        // Transient → retry with backoff, if we have attempts left
        if attempt < MAX_RETRIES {
            let backoff_ms = INITIAL_BACKOFF_MS << attempt; // 1s, 2s, 4s
            log::warn!(
                "[ai_caption] transient error on attempt {}/{}; retrying in {}ms: {}",
                attempt + 1,
                MAX_RETRIES + 1,
                backoff_ms,
                last_error
            );
            tokio::time::sleep(std::time::Duration::from_millis(backoff_ms)).await;
        }
    }

    // All retries exhausted on a transient error — tag it
    Err(format!("{}{}", TRANSIENT_ERROR_PREFIX, last_error))
}

fn hash_file(file_path: &str) -> Result<String, String> {
    let data =
        std::fs::read(file_path).map_err(|e| format!("Failed to read file for hashing: {}", e))?;
    let mut hasher = Sha256::new();
    hasher.update(&data);
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn prepare_image(file_path: &str) -> Result<String, String> {
    // Read the image, apply EXIF orientation, and resize to max 1024px for API efficiency.
    // open_image_any_format routes HEIC/AVIF/RAW through exiftool so we still
    // get pixels for formats the `image` crate can't decode natively.
    let raw_img = crate::commands::thumbnail::open_image_any_format(file_path)?;

    // Apply EXIF orientation so Gemini sees the image upright
    let orientation = crate::commands::thumbnail::read_exif_orientation(file_path);
    let img = crate::commands::thumbnail::apply_orientation(raw_img, orientation);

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

pub fn get_mime_type(file_path: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_transient_error_recognizes_503_and_variants() {
        assert!(is_transient_error("API error 503 Service Unavailable: {}"));
        assert!(is_transient_error("503 UNAVAILABLE"));
        assert!(is_transient_error(
            "This model is currently experiencing high demand"
        ));
    }

    #[test]
    fn is_transient_error_recognizes_rate_limits() {
        assert!(is_transient_error("API error 429 Too Many Requests"));
        assert!(is_transient_error("rate limit exceeded"));
        assert!(is_transient_error("too many requests"));
    }

    #[test]
    fn is_transient_error_recognizes_network_timeouts() {
        assert!(is_transient_error("request timed out"));
        assert!(is_transient_error("connection timeout"));
        assert!(is_transient_error("connection reset by peer"));
    }

    #[test]
    fn is_transient_error_rejects_permanent_errors() {
        assert!(!is_transient_error("API error 400 Bad Request"));
        assert!(!is_transient_error("API error 401 Unauthorized"));
        assert!(!is_transient_error("API error 403 Forbidden"));
        assert!(!is_transient_error("API error 404 Not Found"));
        assert!(!is_transient_error("Failed to parse API response"));
    }

    #[test]
    fn transient_error_prefix_format_is_identifiable() {
        let err = format!("{}API error 503", TRANSIENT_ERROR_PREFIX);
        assert!(err.starts_with(TRANSIENT_ERROR_PREFIX));
        assert!(err.contains("503"));
        // Stripping the prefix gives back the original error
        let stripped = err.strip_prefix(TRANSIENT_ERROR_PREFIX).unwrap();
        assert_eq!(stripped, "API error 503");
    }

    #[tokio::test]
    async fn retry_eventually_succeeds_when_server_recovers() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        // Spin up a tiny test server that returns 503 twice, then 200
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_clone = attempts.clone();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = tokio::spawn(async move {
            loop {
                let (mut socket, _) = match listener.accept().await {
                    Ok(p) => p,
                    Err(_) => break,
                };
                let n = attempts_clone.fetch_add(1, Ordering::SeqCst);
                use tokio::io::{AsyncReadExt, AsyncWriteExt};

                // Read request headers (ignore body)
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;

                let body_json = if n < 2 {
                    r#"{"error":{"code":503,"status":"UNAVAILABLE"}}"#
                } else {
                    r#"{"candidates":[{"content":{"parts":[{"text":"test caption\n0"}]}}]}"#
                };
                let status_line = if n < 2 {
                    "HTTP/1.1 503 Service Unavailable\r\n"
                } else {
                    "HTTP/1.1 200 OK\r\n"
                };
                let response = format!(
                    "{}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status_line,
                    body_json.len(),
                    body_json
                );
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        // Shorter backoff for test speed
        // (we can't override the const easily — just use the default and accept 3s)
        let request = GeminiRequest {
            contents: vec![GeminiContent {
                parts: vec![GeminiPart::Text {
                    text: "test".into(),
                }],
            }],
        };
        let url = format!("http://{}/", addr);
        let result = call_gemini_with_retry(&url, &request).await;

        handle.abort();

        assert!(result.is_ok(), "should succeed after 2 retries: {:?}", result.err());
        assert_eq!(attempts.load(Ordering::SeqCst), 3, "expected 3 HTTP attempts");
    }

    #[tokio::test]
    async fn retry_returns_transient_prefix_when_server_stays_down() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_clone = attempts.clone();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = tokio::spawn(async move {
            loop {
                let (mut socket, _) = match listener.accept().await {
                    Ok(p) => p,
                    Err(_) => break,
                };
                attempts_clone.fetch_add(1, Ordering::SeqCst);
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let body = r#"{"error":{"code":503}}"#;
                let resp = format!(
                    "HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        let request = GeminiRequest {
            contents: vec![GeminiContent {
                parts: vec![GeminiPart::Text {
                    text: "test".into(),
                }],
            }],
        };
        let url = format!("http://{}/", addr);
        let result = call_gemini_with_retry(&url, &request).await;

        handle.abort();

        let err = result.expect_err("should fail after MAX_RETRIES");
        assert!(
            err.starts_with(TRANSIENT_ERROR_PREFIX),
            "error should have transient prefix: {}",
            err
        );
        // MAX_RETRIES + 1 total attempts
        assert_eq!(
            attempts.load(Ordering::SeqCst),
            (MAX_RETRIES + 1) as usize,
            "expected {} total attempts",
            MAX_RETRIES + 1
        );
    }

    #[tokio::test]
    async fn retry_does_not_retry_permanent_errors() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_clone = attempts.clone();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = tokio::spawn(async move {
            loop {
                let (mut socket, _) = match listener.accept().await {
                    Ok(p) => p,
                    Err(_) => break,
                };
                attempts_clone.fetch_add(1, Ordering::SeqCst);
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let body = r#"{"error":{"code":400,"message":"bad request"}}"#;
                let resp = format!(
                    "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        let request = GeminiRequest {
            contents: vec![GeminiContent {
                parts: vec![GeminiPart::Text {
                    text: "test".into(),
                }],
            }],
        };
        let url = format!("http://{}/", addr);
        let result = call_gemini_with_retry(&url, &request).await;

        handle.abort();

        let err = result.expect_err("should fail");
        assert!(
            !err.starts_with(TRANSIENT_ERROR_PREFIX),
            "permanent error should NOT have transient prefix: {}",
            err
        );
        assert!(err.contains("400"));
        assert_eq!(
            attempts.load(Ordering::SeqCst),
            1,
            "permanent errors should NOT be retried"
        );
    }
}
