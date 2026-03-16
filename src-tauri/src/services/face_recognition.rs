use base64::Engine;
use image::GenericImageView;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::path::Path;

use super::ai_caption::{get_mime_type, prepare_image};
use crate::commands::thumbnail::{apply_orientation, read_exif_orientation};

/// A named face in the user's face library (stored on disk)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceEntry {
    pub id: String,
    pub name: String,
    /// Path to the cropped face image file
    pub image_path: String,
    pub created_at: String,
}

/// A named face with embedded image data for the frontend
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceEntryWithImage {
    pub id: String,
    pub name: String,
    pub image_path: String,
    pub data_url: String,
    pub created_at: String,
}

/// Face library manifest stored as JSON
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FaceLibrary {
    pub faces: Vec<FaceEntry>,
}

/// A detected face bounding box from Gemini
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedFace {
    /// Unique ID for this detection
    pub id: String,
    /// Path to the cropped face image
    pub crop_path: String,
    /// Base64 data URL of the cropped face image
    pub data_url: String,
    /// Bounding box as fractions of image dimensions [x, y, width, height]
    pub bbox: [f64; 4],
}

/// Result of face recognition on a single photo
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecognitionResult {
    pub file_path: String,
    pub people: Vec<String>,
}

// ===== Gemini request/response types (reused from ai_caption pattern) =====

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

/// Read a JPEG file and return as a base64 data URL
fn file_to_data_url(path: &str) -> String {
    match std::fs::read(path) {
        Ok(data) => {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&data);
            format!("data:image/jpeg;base64,{}", b64)
        }
        Err(_) => String::new(),
    }
}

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
    serde_json::from_str(&data)
        .map_err(|e| format!("Failed to parse face library: {}", e))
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

/// List all faces in the library with embedded image data
#[tauri::command]
pub async fn list_faces(data_dir: String) -> Result<Vec<FaceEntryWithImage>, String> {
    let library = load_library(&data_dir)?;
    Ok(library.faces.into_iter().map(|f| {
        let data_url = file_to_data_url(&f.image_path);
        FaceEntryWithImage {
            id: f.id,
            name: f.name,
            image_path: f.image_path,
            data_url,
            created_at: f.created_at,
        }
    }).collect())
}

/// Add a face to the library from a cropped image path.
/// If a face with the same name exists, it will be replaced with the new image.
#[tauri::command]
pub async fn add_face(data_dir: String, name: String, source_image_path: String) -> Result<FaceEntryWithImage, String> {
    let mut library = load_library(&data_dir)?;

    // Allow multiple faces with the same name (e.g., same person at different ages,
    // or different people with the same name)
    if library.faces.len() >= 25 {
        return Err("Maximum 25 faces per library".to_string());
    }

    let id = uuid::Uuid::new_v4().to_string();
    let face_dir = library_path(&data_dir);
    std::fs::create_dir_all(&face_dir)
        .map_err(|e| format!("Failed to create face library dir: {}", e))?;

    // Copy the source image to the face library, applying EXIF orientation correction
    let dest_path = face_dir.join(format!("{}.jpg", id));
    let source_img = image::open(&source_image_path)
        .map_err(|e| format!("Failed to open face image: {}", e))?;
    let orientation = read_exif_orientation(&source_image_path);
    let oriented = apply_orientation(source_img, orientation);
    oriented.save(&dest_path)
        .map_err(|e| format!("Failed to save face image: {}", e))?;

    let image_path = dest_path.to_string_lossy().to_string();
    let data_url = file_to_data_url(&image_path);

    let entry = FaceEntry {
        id: id.clone(),
        name: name.clone(),
        image_path: image_path.clone(),
        created_at: chrono::Utc::now().to_rfc3339(),
    };

    library.faces.push(entry.clone());
    save_library(&data_dir, &library)?;

    Ok(FaceEntryWithImage {
        id: entry.id,
        name: entry.name,
        image_path: entry.image_path,
        data_url,
        created_at: entry.created_at,
    })
}

/// Remove a face from the library
#[tauri::command]
pub async fn remove_face(data_dir: String, face_id: String) -> Result<(), String> {
    let mut library = load_library(&data_dir)?;

    if let Some(pos) = library.faces.iter().position(|f| f.id == face_id) {
        let entry = library.faces.remove(pos);
        // Delete the image file
        let _ = std::fs::remove_file(&entry.image_path);
        save_library(&data_dir, &library)?;
        Ok(())
    } else {
        Err("Face not found".to_string())
    }
}

/// Rename a face in the library
#[tauri::command]
pub async fn rename_face(data_dir: String, face_id: String, new_name: String) -> Result<(), String> {
    let mut library = load_library(&data_dir)?;

    if let Some(face) = library.faces.iter_mut().find(|f| f.id == face_id) {
        face.name = new_name;
        save_library(&data_dir, &library)?;
        Ok(())
    } else {
        Err("Face not found".to_string())
    }
}

// ===== Face Detection (Gemini) =====

const FACE_DETECT_PROMPT: &str = "Detect all clearly visible human faces in this photo. \
Only include faces where you can see the person's eyes, nose, and mouth. \
Skip any face that is too blurry, too small, obscured, or only partially visible.\n\
For each face, provide a tight bounding box around the HEAD ONLY — from the top of the forehead/hair \
to the bottom of the chin, and from ear to ear. Do NOT include shoulders, body, or torso.\n\
Respond with ONLY lines in this exact format, one per face:\n\
FACE x y width height\n\
Where x,y is the top-left corner and width,height are the dimensions, \
all as normalized fractions of the image dimensions (0.0 to 1.0). \
The width and height should be roughly similar (faces are approximately square).\n\
If no clear faces are found, respond with:\nNO_FACES\n\
Example for two faces:\n\
FACE 0.25 0.10 0.10 0.12\n\
FACE 0.60 0.15 0.08 0.10";

/// Load an image, apply EXIF orientation, and encode to base64 JPEG.
/// Returns (oriented DynamicImage at full res, base64-encoded resized JPEG for API).
fn load_and_orient_image(file_path: &str) -> Result<(image::DynamicImage, String), String> {
    let raw_img = image::open(file_path)
        .map_err(|e| format!("Failed to open image: {}", e))?;
    let orientation = read_exif_orientation(file_path);
    let img = apply_orientation(raw_img, orientation);

    // Resize for API (max 1024px, preserve aspect ratio)
    let (w, h) = img.dimensions();
    let max_dim: u32 = 1024;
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

/// Detect faces in a photo using Gemini and save crops to a temp directory.
#[tauri::command]
pub async fn detect_faces(
    file_path: String,
    api_endpoint: String,
    output_dir: String,
) -> Result<Vec<DetectedFace>, String> {
    // Load image ONCE: apply EXIF orientation, use same image for Gemini AND cropping
    let (img, image_data) = load_and_orient_image(&file_path)?;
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
                    text: FACE_DETECT_PROMPT.to_string(),
                },
            ],
        }],
    };

    let client = Client::new();
    let response = client
        .post(&api_endpoint)
        .json(&request)
        .send()
        .await
        .map_err(|e| format!("Face detection API request failed: {}", e))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("Face detection API error {}: {}", status, body));
    }

    let gemini_response: GeminiResponse = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse face detection response: {}", e))?;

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

    std::fs::create_dir_all(&output_dir)
        .map_err(|e| format!("Failed to create face output dir: {}", e))?;

    let mut faces = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with("FACE ") {
            continue;
        }
        let parts: Vec<f64> = line[5..]
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        if parts.len() != 4 {
            continue;
        }

        let (x_frac, y_frac, w_frac, h_frac) = (parts[0], parts[1], parts[2], parts[3]);

        // Filter out non-face detections:
        // - Face bbox should be at least 3% of image dimension
        // - Face bbox aspect ratio should be reasonable (0.5 to 2.0)
        // - Bbox coordinates should be within image bounds
        if w_frac < 0.03 || h_frac < 0.03 {
            continue; // Too small to be a recognizable face
        }
        if x_frac < 0.0 || y_frac < 0.0 || x_frac + w_frac > 1.05 || y_frac + h_frac > 1.05 {
            continue; // Out of bounds
        }
        let aspect = w_frac / h_frac;
        if aspect < 0.4 || aspect > 2.5 {
            continue; // Extreme aspect ratio — not a face
        }

        // Make the crop square (use the larger of w/h) and add generous padding
        let face_size = w_frac.max(h_frac);
        let padding = face_size * 0.5; // 50% padding for head + shoulders context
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

        // Resize crop to 256x256 square for consistency
        let resized = crop.resize_exact(256, 256, image::imageops::FilterType::Lanczos3);
        let crop_path = Path::new(&output_dir).join(format!("{}.jpg", id));

        resized
            .save(&crop_path)
            .map_err(|e| format!("Failed to save face crop: {}", e))?;

        let crop_path_str = crop_path.to_string_lossy().to_string();

        faces.push((id, crop_path_str, [x_frac, y_frac, w_frac, h_frac]));
    }

    if faces.is_empty() {
        return Ok(Vec::new());
    }

    // Second pass: validate each crop is actually a face and detect rotation
    let validated = validate_face_crops(&faces, &api_endpoint).await?;

    Ok(validated)
}

const FACE_VALIDATE_PROMPT: &str = "For each numbered image below, determine:\n\
1. Is this a clear photo of a human face/head? (YES or NO)\n\
2. If YES, does the face need rotation to be upright? (0, 90, 180, or 270 degrees clockwise)\n\
Respond with ONLY one line per image in this exact format:\n\
IMAGE_NUMBER FACE_OR_NOT ROTATION\n\
Examples:\n\
1 YES 0\n\
2 NO 0\n\
3 YES 90";

/// Validate face crops and detect rotation using Gemini.
/// Returns only crops confirmed to be faces, with rotation applied.
async fn validate_face_crops(
    crops: &[(String, String, [f64; 4])],
    api_endpoint: &str,
) -> Result<Vec<DetectedFace>, String> {
    // Send all crops to Gemini in one request for validation
    let mut parts: Vec<GeminiPart> = Vec::new();
    for (i, (_, crop_path, _)) in crops.iter().enumerate() {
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
    };

    let client = Client::new();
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
            .map(|(id, crop_path, bbox)| {
                let data_url = file_to_data_url(crop_path);
                DetectedFace {
                    id: id.clone(),
                    crop_path: crop_path.clone(),
                    data_url,
                    bbox: *bbox,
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

        let (ref id, ref crop_path, bbox) = crops[idx];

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
        });
    }

    // Clean up any crop files that weren't in the validation response
    for (i, (_, crop_path, _)) in crops.iter().enumerate() {
        let was_validated = validated.iter().any(|v| v.crop_path == *crop_path);
        let was_rejected = raw_text
            .lines()
            .any(|line| {
                let tokens: Vec<&str> = line.trim().split_whitespace().collect();
                tokens.first().and_then(|s| s.parse::<usize>().ok()) == Some(i + 1)
                    && tokens.get(1).map_or(false, |s| s.eq_ignore_ascii_case("NO"))
            });
        if !was_validated && !was_rejected {
            // Wasn't mentioned — include it as unvalidated rather than losing it
            let data_url = file_to_data_url(crop_path);
            validated.push(DetectedFace {
                id: crops[i].0.clone(),
                crop_path: crop_path.clone(),
                data_url,
                bbox: crops[i].2,
            });
        }
    }

    Ok(validated)
}

/// Detect faces across multiple photos, returning all unique face crops
#[tauri::command]
pub async fn detect_faces_batch(
    file_paths: Vec<String>,
    api_endpoint: String,
    output_dir: String,
) -> Result<Vec<DetectedFace>, String> {
    let mut all_faces = Vec::new();
    for path in file_paths {
        match detect_faces(path, api_endpoint.clone(), output_dir.clone()).await {
            Ok(faces) => all_faces.extend(faces),
            Err(e) => log::warn!("Face detection failed for a photo: {}", e),
        }
    }
    Ok(all_faces)
}

// ===== Face Recognition (Gemini) =====

/// Recognize known faces in a photo by sending reference face images + target photo to Gemini.
#[tauri::command]
pub async fn recognize_faces(
    file_path: String,
    data_dir: String,
    api_endpoint: String,
) -> Result<Vec<String>, String> {
    let library = load_library(&data_dir)?;
    if library.faces.is_empty() {
        return Ok(Vec::new());
    }

    // Prepare target photo
    let target_data = prepare_image(&file_path)?;
    let target_mime = get_mime_type(&file_path);

    // Build parts: first all reference faces, then the target photo, then the prompt
    let mut parts: Vec<GeminiPart> = Vec::new();

    // Add each known face as a reference image
    let mut face_names = Vec::new();
    for face in &library.faces {
        if let Ok(face_data) = prepare_image(&face.image_path) {
            parts.push(GeminiPart::InlineData {
                inline_data: InlineData {
                    mime_type: "image/jpeg".to_string(),
                    data: face_data,
                },
            });
            parts.push(GeminiPart::Text {
                text: format!("This is a reference photo of: {}", face.name),
            });
            face_names.push(face.name.clone());
        }
    }

    // Add the target photo
    parts.push(GeminiPart::InlineData {
        inline_data: InlineData {
            mime_type: target_mime,
            data: target_data,
        },
    });

    // Add the recognition prompt
    let names_list = face_names.join(", ");
    let prompt = format!(
        "Look at the last photo. Do any of these people appear in it: {}?\n\
        Respond with ONLY the names of people you recognize in the photo, \
        one name per line. Use the exact names provided above.\n\
        If none of the known people appear, respond with:\nNONE\n\
        Maximum 3 names. Only include people you are confident about.",
        names_list
    );
    parts.push(GeminiPart::Text { text: prompt });

    let request = GeminiRequest {
        contents: vec![GeminiContent { parts }],
    };

    let client = Client::new();
    let response = client
        .post(&api_endpoint)
        .json(&request)
        .send()
        .await
        .map_err(|e| format!("Face recognition API request failed: {}", e))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("Face recognition API error {}: {}", status, body));
    }

    let gemini_response: GeminiResponse = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse face recognition response: {}", e))?;

    let raw_text = gemini_response
        .candidates
        .and_then(|c| c.into_iter().next())
        .and_then(|c| c.content.parts.into_iter().next())
        .and_then(|p| p.text)
        .ok_or("No face recognition response")?;

    let text = raw_text.trim();
    if text == "NONE" || text.is_empty() {
        return Ok(Vec::new());
    }

    // Parse response: filter to only names that match our library
    let recognized: Vec<String> = text
        .lines()
        .map(|line| line.trim().to_string())
        .filter(|name| {
            face_names.iter().any(|known| known.eq_ignore_ascii_case(name))
        })
        .take(3)
        .collect();

    Ok(recognized)
}

/// Recognize faces in multiple photos
#[tauri::command]
pub async fn recognize_faces_batch(
    file_paths: Vec<String>,
    data_dir: String,
    api_endpoint: String,
) -> Result<Vec<RecognitionResult>, String> {
    let mut results = Vec::new();
    for path in file_paths {
        match recognize_faces(path.clone(), data_dir.clone(), api_endpoint.clone()).await {
            Ok(people) => results.push(RecognitionResult {
                file_path: path,
                people,
            }),
            Err(e) => {
                log::warn!("Face recognition failed for {}: {}", path, e);
                results.push(RecognitionResult {
                    file_path: path,
                    people: Vec::new(),
                });
            }
        }
    }
    Ok(results)
}
