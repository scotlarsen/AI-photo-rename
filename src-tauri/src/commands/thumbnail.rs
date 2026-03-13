use image::GenericImageView;
use std::path::{Path, PathBuf};

const THUMBNAIL_MAX_WIDTH: u32 = 300;
#[allow(dead_code)]
const THUMBNAIL_QUALITY: u8 = 80;

/// Generate a thumbnail for a photo and return the path to the thumbnail file.
/// Thumbnails are cached in a temp directory keyed by file path hash.
#[tauri::command]
pub async fn generate_thumbnail(
    file_path: String,
    cache_dir: String,
) -> Result<String, String> {
    let source = Path::new(&file_path);
    if !source.exists() {
        return Err(format!("File does not exist: {}", file_path));
    }

    // Create cache directory if it doesn't exist
    let cache = Path::new(&cache_dir);
    std::fs::create_dir_all(cache)
        .map_err(|e| format!("Failed to create cache dir: {}", e))?;

    // Generate a hash-based filename for the thumbnail
    let thumb_name = generate_thumb_name(&file_path);
    let thumb_path = cache.join(&thumb_name);

    // Return cached thumbnail if it exists
    if thumb_path.exists() {
        return Ok(thumb_path.to_string_lossy().to_string());
    }

    // Try to open and resize the image
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    // For RAW files, try to extract embedded JPEG preview via exiftool
    if is_raw_format(&ext) {
        return generate_raw_thumbnail(&file_path, &thumb_path).await;
    }

    // For standard formats, use the image crate
    generate_standard_thumbnail(&file_path, &thumb_path)
}

/// Generate thumbnails for multiple photos in batch
#[tauri::command]
pub async fn generate_thumbnails_batch(
    file_paths: Vec<String>,
    cache_dir: String,
) -> Vec<Result<String, String>> {
    let mut results = Vec::new();
    for path in file_paths {
        results.push(generate_thumbnail(path, cache_dir.clone()).await);
    }
    results
}

fn generate_standard_thumbnail(
    file_path: &str,
    thumb_path: &PathBuf,
) -> Result<String, String> {
    let img = image::open(file_path)
        .map_err(|e| format!("Failed to open image {}: {}", file_path, e))?;

    let (width, height) = img.dimensions();
    let ratio = THUMBNAIL_MAX_WIDTH as f64 / width as f64;
    let new_height = (height as f64 * ratio) as u32;

    let thumbnail = img.resize(
        THUMBNAIL_MAX_WIDTH,
        new_height,
        image::imageops::FilterType::Triangle,
    );

    // Save as JPEG
    thumbnail
        .save(thumb_path)
        .map_err(|e| format!("Failed to save thumbnail: {}", e))?;

    Ok(thumb_path.to_string_lossy().to_string())
}

async fn generate_raw_thumbnail(
    file_path: &str,
    thumb_path: &PathBuf,
) -> Result<String, String> {
    // Use exiftool to extract the embedded preview image from RAW files
    let output = std::process::Command::new("exiftool")
        .args([
            "-b",
            "-PreviewImage",
            file_path,
        ])
        .output()
        .map_err(|e| format!("Failed to run exiftool for RAW thumbnail: {}", e))?;

    if output.status.success() && !output.stdout.is_empty() {
        // Write the extracted preview to a temp file
        let temp_preview = thumb_path.with_extension("preview.jpg");
        std::fs::write(&temp_preview, &output.stdout)
            .map_err(|e| format!("Failed to write preview: {}", e))?;

        // Resize the preview
        let result = generate_standard_thumbnail(
            &temp_preview.to_string_lossy(),
            thumb_path,
        );

        // Clean up temp preview
        let _ = std::fs::remove_file(&temp_preview);

        return result;
    }

    // Fallback: try JpgFromRaw tag
    let output = std::process::Command::new("exiftool")
        .args(["-b", "-JpgFromRaw", file_path])
        .output()
        .map_err(|e| format!("Failed to extract JpgFromRaw: {}", e))?;

    if output.status.success() && !output.stdout.is_empty() {
        let temp_preview = thumb_path.with_extension("preview.jpg");
        std::fs::write(&temp_preview, &output.stdout)
            .map_err(|e| format!("Failed to write JpgFromRaw: {}", e))?;

        let result = generate_standard_thumbnail(
            &temp_preview.to_string_lossy(),
            thumb_path,
        );

        let _ = std::fs::remove_file(&temp_preview);
        return result;
    }

    Err(format!(
        "Could not generate thumbnail for RAW file: {}",
        file_path
    ))
}

fn generate_thumb_name(file_path: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(file_path.as_bytes());
    let hash = hasher.finalize();
    format!("{:x}.jpg", hash)
}

fn is_raw_format(ext: &str) -> bool {
    matches!(
        ext,
        "cr2" | "cr3" | "nef" | "nrw" | "arw" | "srf" | "sr2" | "dng"
            | "orf" | "rw2" | "pef" | "raf" | "3fr" | "mos"
            | "mrw" | "x3f" | "erf" | "kdc" | "dcr"
    )
}
