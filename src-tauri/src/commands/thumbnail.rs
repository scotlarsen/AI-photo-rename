use base64::Engine;
use image::{DynamicImage, GenericImageView};
use std::path::{Path, PathBuf};

use crate::commands::process::no_window_command;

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

    // Generation is CPU/IO-heavy — subprocess (exiftool/ffmpeg) plus image
    // decode + resize. Run it off the tokio worker so a batch of thumbnails
    // doesn't stall the command pipeline.
    let fp = file_path.clone();
    let tp = thumb_path.clone();
    tokio::task::spawn_blocking(move || generate_thumbnail_file(&fp, &tp))
        .await
        .map_err(|e| format!("Thumbnail task join error: {}", e))??;

    read_as_data_url(&thumb_path)
}

/// Decode + resize a single image into `thumb_path`. Routes formats the
/// `image` crate can't decode natively (RAW, HEIC, AVIF) through the
/// preview/ffmpeg fallback; everything else goes straight through the
/// `image` crate.
fn generate_thumbnail_file(file_path: &str, thumb_path: &PathBuf) -> Result<(), String> {
    let ext = Path::new(file_path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    if needs_exiftool_preview(&ext) {
        generate_preview_thumbnail(file_path, thumb_path)
    } else {
        generate_standard_thumbnail_file(file_path, thumb_path)
    }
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

/// Decode a file the `image` crate can't read natively (RAW, HEIC, AVIF) to
/// JPEG bytes, then downscale into `thumb_path`.
fn generate_preview_thumbnail(file_path: &str, thumb_path: &PathBuf) -> Result<(), String> {
    let jpeg = decode_non_native_to_jpeg(file_path)?;
    let temp_preview = thumb_path.with_extension("preview.jpg");
    std::fs::write(&temp_preview, &jpeg)
        .map_err(|e| format!("Failed to write preview: {}", e))?;
    let result = generate_standard_thumbnail_file(&temp_preview.to_string_lossy(), thumb_path);
    let _ = std::fs::remove_file(&temp_preview);
    result
}

/// Decode a non-native format (HEIC/AVIF/RAW) into JPEG-encoded bytes.
///
/// Two-stage strategy:
/// 1. Fast path — pull an embedded JPEG preview via exiftool. iPhone HEIC and
///    most RAW files carry one, and it's far cheaper than a full decode.
/// 2. Fallback — decode the actual image data with ffmpeg. Required for
///    Android HEICs, which are HEVC still images with NO embedded preview
///    (exiftool returns nothing, so stage 1 fails). exiftool cannot transcode
///    HEVC; ffmpeg can.
pub fn decode_non_native_to_jpeg(file_path: &str) -> Result<Vec<u8>, String> {
    match extract_preview_via_exiftool(file_path) {
        Ok(bytes) => Ok(bytes),
        Err(preview_err) => decode_via_ffmpeg(file_path).map_err(|ffmpeg_err| {
            format!(
                "No embedded preview ({}); ffmpeg decode also failed ({})",
                preview_err, ffmpeg_err
            )
        }),
    }
}

/// Decode the first frame of an image to JPEG bytes using the bundled ffmpeg.
/// Handles HEIC/HEVC stills with no embedded preview. ffmpeg applies the
/// file's rotation/mirror transform properties during decode, so the output
/// is already upright.
pub fn decode_via_ffmpeg(file_path: &str) -> Result<Vec<u8>, String> {
    let ffmpeg = find_ffmpeg();
    let output = no_window_command(&ffmpeg)
        .args([
            "-v",
            "error",
            "-i",
            file_path,
            "-frames:v",
            "1",
            "-f",
            "image2pipe",
            "-vcodec",
            "mjpeg",
            "-q:v",
            "3",
            "-",
        ])
        .output()
        .map_err(|e| format!("Failed to run ffmpeg ({}): {}", ffmpeg, e))?;

    if output.status.success() && !output.stdout.is_empty() {
        return Ok(output.stdout);
    }

    Err(format!(
        "ffmpeg failed to decode {}: {}",
        file_path,
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

/// Resolve the bundled ffmpeg sidecar (Tauri externalBin `binaries/ffmpeg`).
/// Mirrors `exif::find_exiftool`: the sidecar sits next to the app exe in a
/// production install, under `binaries/` during `tauri dev`, and we fall back
/// to PATH as a last resort.
pub fn find_ffmpeg() -> String {
    let sidecar_name = if cfg!(target_os = "windows") {
        "ffmpeg-x86_64-pc-windows-msvc.exe"
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "ffmpeg-aarch64-apple-darwin"
        } else {
            "ffmpeg-x86_64-apple-darwin"
        }
    } else {
        "ffmpeg-x86_64-unknown-linux-gnu"
    };

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            // Production: sidecar next to the app exe.
            let prod = exe_dir.join(sidecar_name);
            if prod.exists() {
                return prod.to_string_lossy().to_string();
            }
            // Dev: src-tauri/binaries/ relative to target/debug (or one deeper).
            let dev_candidates = [
                exe_dir.join(format!("../../binaries/{}", sidecar_name)),
                exe_dir.join(format!("../../../binaries/{}", sidecar_name)),
            ];
            for candidate in &dev_candidates {
                if candidate.exists() {
                    return candidate
                        .canonicalize()
                        .unwrap_or_else(|_| candidate.clone())
                        .to_string_lossy()
                        .to_string();
                }
            }
        }
    }

    // Fall back to PATH.
    if cfg!(target_os = "windows") {
        "ffmpeg.exe".to_string()
    } else {
        "ffmpeg".to_string()
    }
}

/// Pull an embedded JPEG preview out of a non-natively-decodable image
/// (RAW / HEIC / AVIF) using exiftool. Tries `-PreviewImage` first (HEIC
/// + most RAW), then `-JpgFromRaw` (older RAW formats).
pub fn extract_preview_via_exiftool(file_path: &str) -> Result<Vec<u8>, String> {
    // Resolve the bundled exiftool — it is NOT on the system PATH, which is
    // the whole reason we ship it. A bare "exiftool" call here fails on every
    // machine that lacks a system install, leaving the grid stuck on
    // "Loading…" even though exif.rs (which uses find_exiftool) works fine.
    let exiftool = crate::commands::exif::find_exiftool();

    let output = no_window_command(&exiftool)
        .args(["-b", "-PreviewImage", file_path])
        .output()
        .map_err(|e| format!("Failed to run exiftool for preview: {}", e))?;
    if output.status.success() && !output.stdout.is_empty() {
        return Ok(output.stdout);
    }

    let output = no_window_command(&exiftool)
        .args(["-b", "-JpgFromRaw", file_path])
        .output()
        .map_err(|e| format!("Failed to extract JpgFromRaw: {}", e))?;
    if output.status.success() && !output.stdout.is_empty() {
        return Ok(output.stdout);
    }

    Err(format!(
        "Could not extract embedded preview for: {}",
        file_path
    ))
}

/// Open an image of any supported format into a `DynamicImage`. For HEIC,
/// AVIF, and RAW — formats the `image` crate doesn't decode natively — we
/// extract the embedded JPEG preview via exiftool and decode that instead.
/// This is the helper that `ai_caption::prepare_image` and the rotation
/// fallback in `exif.rs` use so AI captioning and face detection work on
/// iPhone HEIC photos.
pub fn open_image_any_format(file_path: &str) -> Result<DynamicImage, String> {
    let ext = Path::new(file_path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if needs_exiftool_preview(&ext) {
        let bytes = decode_non_native_to_jpeg(file_path)?;
        image::load_from_memory(&bytes)
            .map_err(|e| format!("Failed to decode image data for {}: {}", file_path, e))
    } else {
        image::open(file_path).map_err(|e| format!("Failed to open image {}: {}", file_path, e))
    }
}

fn generate_thumb_name(file_path: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(file_path.as_bytes());
    let hash = hasher.finalize();
    format!("{:x}.jpg", hash)
}

/// True for formats the `image` crate can't decode natively, so we need
/// to fall back to exiftool to pull an embedded JPEG preview. Covers RAW
/// camera formats plus the HEIC/HEIF/AVIF family used by iPhone and
/// modern Android cameras.
pub fn needs_exiftool_preview(ext: &str) -> bool {
    matches!(
        ext,
        // RAW camera formats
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
            // HEIC family (iPhone) — image crate has no built-in decoder
            | "heic"
            | "heif"
            | "heics"
            | "heifs"
            // AVIF (newer Android) — same story
            | "avif"
    )
}

#[cfg(test)]
mod tests {
    use super::{find_ffmpeg, needs_exiftool_preview};

    #[test]
    fn find_ffmpeg_resolves_to_an_ffmpeg_path() {
        // In a unit-test process there's no bundled sidecar, so this exercises
        // the resolver's fallback path. It must never panic and must always
        // name an ffmpeg binary for the platform.
        let path = find_ffmpeg();
        assert!(
            path.ends_with("ffmpeg") || path.ends_with("ffmpeg.exe"),
            "unexpected ffmpeg path: {}",
            path
        );
    }

    #[test]
    fn needs_exiftool_preview_routes_heic_family() {
        // iPhone shoots HEIC; before this fix those photos never produced
        // a thumbnail and the grid showed a "Loading…" tile forever.
        assert!(needs_exiftool_preview("heic"));
        assert!(needs_exiftool_preview("heif"));
        assert!(needs_exiftool_preview("heics"));
        assert!(needs_exiftool_preview("heifs"));
    }

    #[test]
    fn needs_exiftool_preview_routes_avif() {
        assert!(needs_exiftool_preview("avif"));
    }

    #[test]
    fn needs_exiftool_preview_still_routes_raw_formats() {
        // Regression guard: the function used to be is_raw_format; HEIC
        // shouldn't accidentally displace the RAW coverage.
        assert!(needs_exiftool_preview("cr2"));
        assert!(needs_exiftool_preview("nef"));
        assert!(needs_exiftool_preview("arw"));
        assert!(needs_exiftool_preview("dng"));
    }

    #[test]
    fn needs_exiftool_preview_does_not_route_native_formats() {
        // The `image` crate decodes these directly — sending them through
        // exiftool would be a slow regression.
        assert!(!needs_exiftool_preview("jpg"));
        assert!(!needs_exiftool_preview("jpeg"));
        assert!(!needs_exiftool_preview("png"));
        assert!(!needs_exiftool_preview("webp"));
        assert!(!needs_exiftool_preview("tiff"));
        assert!(!needs_exiftool_preview(""));
    }
}
