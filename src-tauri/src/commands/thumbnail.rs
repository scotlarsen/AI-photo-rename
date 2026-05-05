use base64::Engine;
use image::{DynamicImage, GenericImageView};
use std::path::{Path, PathBuf};

const THUMBNAIL_MAX_WIDTH: u32 = 300;
#[allow(dead_code)]
const THUMBNAIL_QUALITY: u8 = 80;

/// Read EXIF orientation tag (1-8) from a JPEG file.
/// Returns 1 (normal) if not found or on error.
pub fn read_exif_orientation(file_path: &str) -> u32 {
    let file = match std::fs::File::open(file_path) {
        Ok(f) => f,
        Err(_) => return 1,
    };
    let mut bufreader = std::io::BufReader::new(file);
    let exif_reader = exif::Reader::new();
    let exif = match exif_reader.read_from_container(&mut bufreader) {
        Ok(e) => e,
        Err(_) => return 1,
    };
    exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .unwrap_or(1)
}

/// Apply EXIF orientation transform to an image.
/// See: https://sirv.com/help/articles/rotate-photos-to-be-upright/
pub fn apply_orientation(img: DynamicImage, orientation: u32) -> DynamicImage {
    match orientation {
        1 => img, // Normal
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

/// Generate a thumbnail for a photo and return it as a base64 data URL.
/// Thumbnails are cached on disk keyed by file path hash.
#[tauri::command]
pub async fn generate_thumbnail(file_path: String, cache_dir: String) -> Result<String, String> {
    let source = Path::new(&file_path);
    if !source.exists() {
        return Err(format!("File does not exist: {}", file_path));
    }

    // Create cache directory if it doesn't exist
    let cache = Path::new(&cache_dir);
    std::fs::create_dir_all(cache).map_err(|e| format!("Failed to create cache dir: {}", e))?;

    // Generate a hash-based filename for the thumbnail
    let thumb_name = generate_thumb_name(&file_path);
    let thumb_path = cache.join(&thumb_name);

    // Return cached thumbnail if it exists
    if thumb_path.exists() {
        return read_as_data_url(&thumb_path);
    }

    // Try to open and resize the image
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    // For RAW files, try to extract embedded JPEG preview via exiftool
    if is_raw_format(&ext) {
        generate_raw_thumbnail(&file_path, &thumb_path).await?;
    } else {
        // For standard formats, use the image crate
        generate_standard_thumbnail_file(&file_path, &thumb_path)?;
    }

    read_as_data_url(&thumb_path)
}

/// Read a file and return it as a base64 data URL
fn read_as_data_url(path: &Path) -> Result<String, String> {
    let data = std::fs::read(path).map_err(|e| format!("Failed to read thumbnail: {}", e))?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&data);
    Ok(format!("data:image/jpeg;base64,{}", b64))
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

fn generate_standard_thumbnail_file(file_path: &str, thumb_path: &PathBuf) -> Result<(), String> {
    let img =
        image::open(file_path).map_err(|e| format!("Failed to open image {}: {}", file_path, e))?;

    // Apply EXIF orientation correction
    let orientation = read_exif_orientation(file_path);
    let img = apply_orientation(img, orientation);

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

    Ok(())
}

async fn generate_raw_thumbnail(file_path: &str, thumb_path: &PathBuf) -> Result<(), String> {
    // Use exiftool to extract the embedded preview image from RAW files
    let output = std::process::Command::new("exiftool")
        .args(["-b", "-PreviewImage", file_path])
        .output()
        .map_err(|e| format!("Failed to run exiftool for RAW thumbnail: {}", e))?;

    if output.status.success() && !output.stdout.is_empty() {
        let temp_preview = thumb_path.with_extension("preview.jpg");
        std::fs::write(&temp_preview, &output.stdout)
            .map_err(|e| format!("Failed to write preview: {}", e))?;

        let result = generate_standard_thumbnail_file(&temp_preview.to_string_lossy(), thumb_path);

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

        let result = generate_standard_thumbnail_file(&temp_preview.to_string_lossy(), thumb_path);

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
        "cr2"
            | "cr3"
            | "nef"
            | "nrw"
            | "arw"
            | "srf"
            | "sr2"
            | "dng"
            | "orf"
            | "rw2"
            | "pef"
            | "raf"
            | "3fr"
            | "mos"
            | "mrw"
            | "x3f"
            | "erf"
            | "kdc"
            | "dcr"
    )
}
