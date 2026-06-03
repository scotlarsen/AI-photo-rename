use serde_json::Value;

use crate::commands::process::no_window_command;
use crate::models::photo::PhotoMetadata;

/// Extract EXIF metadata from a single photo using exiftool sidecar.
/// Falls back to basic file info if exiftool is not available.
#[tauri::command]
pub async fn extract_metadata(file_path: String) -> Result<PhotoMetadata, String> {
    let path = std::path::Path::new(&file_path);
    if !path.exists() {
        return Err(format!("File does not exist: {}", file_path));
    }

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();

    let file_extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    let file_size = std::fs::metadata(&file_path).map(|m| m.len()).unwrap_or(0);

    // Try exiftool first
    match run_exiftool(&file_path) {
        Ok(exif_data) => Ok(parse_exiftool_output(
            exif_data,
            file_path,
            file_name,
            file_extension,
            file_size,
        )),
        Err(_) => {
            // Return basic metadata without EXIF
            Ok(PhotoMetadata {
                file_path,
                file_name,
                file_extension,
                file_size,
                date_taken: None,
                time_taken: None,
                datetime_original: None,
                camera_make: None,
                camera_model: None,
                lens_model: None,
                focal_length: None,
                aperture: None,
                shutter_speed: None,
                iso: None,
                gps_latitude: None,
                gps_longitude: None,
                gps_altitude: None,
                city: None,
                region: None,
                country: None,
                ai_description: None,
                ai_rotation: None,
                detected_people: None,
                width: None,
                height: None,
                thumbnail_path: None,
                photo_hash: None,
            })
        }
    }
}

/// Extract metadata for multiple photos in a single exiftool invocation.
/// This is dramatically faster than one-by-one (1 process vs N processes).
#[tauri::command]
pub async fn extract_metadata_batch(file_paths: Vec<String>) -> Vec<Option<PhotoMetadata>> {
    if file_paths.is_empty() {
        return Vec::new();
    }

    let exiftool_path = find_exiftool();

    // Build args: -json -n -G <file1> <file2> ... <fileN>
    let mut args = vec!["-json".to_string(), "-n".to_string(), "-G".to_string()];
    // Collect file info upfront
    let mut file_infos: Vec<(String, String, String, u64)> = Vec::new();
    for file_path in &file_paths {
        let path = std::path::Path::new(file_path);
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        let file_extension = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        let file_size = std::fs::metadata(file_path).map(|m| m.len()).unwrap_or(0);
        file_infos.push((file_path.clone(), file_name, file_extension, file_size));
        args.push(file_path.clone());
    }

    // Run exiftool once for all files
    let output = no_window_command(&exiftool_path).args(&args).output();

    match output {
        Ok(output) if output.status.success() || !output.stdout.is_empty() => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            match serde_json::from_str::<Vec<Value>>(&stdout) {
                Ok(parsed) => {
                    // exiftool returns one JSON object per file, in order
                    let mut results = Vec::with_capacity(file_paths.len());
                    for (i, (file_path, file_name, file_extension, file_size)) in
                        file_infos.into_iter().enumerate()
                    {
                        if let Some(data) = parsed.get(i) {
                            results.push(Some(parse_exiftool_output(
                                data.clone(),
                                file_path,
                                file_name,
                                file_extension,
                                file_size,
                            )));
                        } else {
                            results.push(Some(basic_metadata(
                                file_path,
                                file_name,
                                file_extension,
                                file_size,
                            )));
                        }
                    }
                    results
                }
                Err(e) => {
                    log::warn!(
                        "[exif] Batch JSON parse failed, falling back to individual: {}",
                        e
                    );
                    let mut results = Vec::new();
                    for path in file_paths {
                        match extract_metadata(path).await {
                            Ok(m) => results.push(Some(m)),
                            Err(_) => results.push(None),
                        }
                    }
                    results
                }
            }
        }
        _ => {
            log::warn!("[exif] Batch exiftool failed, falling back to individual extraction");
            let mut results = Vec::new();
            for path in file_paths {
                match extract_metadata(path).await {
                    Ok(m) => results.push(Some(m)),
                    Err(_) => results.push(None),
                }
            }
            results
        }
    }
}

fn basic_metadata(
    file_path: String,
    file_name: String,
    file_extension: String,
    file_size: u64,
) -> PhotoMetadata {
    PhotoMetadata {
        file_path,
        file_name,
        file_extension,
        file_size,
        date_taken: None,
        time_taken: None,
        datetime_original: None,
        camera_make: None,
        camera_model: None,
        lens_model: None,
        focal_length: None,
        aperture: None,
        shutter_speed: None,
        iso: None,
        gps_latitude: None,
        gps_longitude: None,
        gps_altitude: None,
        city: None,
        region: None,
        country: None,
        ai_description: None,
        ai_rotation: None,
        detected_people: None,
        width: None,
        height: None,
        thumbnail_path: None,
        photo_hash: None,
    }
}

/// Auto-rotate photos based on EXIF orientation tag using exiftool -autorot.
/// This losslessly rotates JPEGs and resets the orientation tag to 1 (normal).
#[tauri::command]
pub async fn fix_orientation(file_paths: Vec<String>) -> Result<u32, String> {
    let exiftool_path = find_exiftool();
    let mut fixed = 0u32;

    for file_path in &file_paths {
        let output = no_window_command(&exiftool_path)
            .args(["-overwrite_original", "-autorot", file_path.as_str()])
            .output()
            .map_err(|e| format!("Failed to run exiftool: {}", e))?;

        if output.status.success() {
            fixed += 1;
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            log::warn!("Failed to auto-rotate {}: {}", file_path, stderr);
        }
    }

    Ok(fixed)
}

/// Rotate an image by the specified degrees (90, 180, 270) and save in place.
/// Uses exiftool to set the EXIF orientation tag and then losslessly auto-rotate,
/// preserving image quality and all metadata.
/// Falls back to image crate pixel rotation if exiftool fails.
#[tauri::command]
pub async fn rotate_image(file_path: String, degrees: u32) -> Result<(), String> {
    if degrees == 0 {
        return Ok(());
    }

    // Map rotation degrees to EXIF Orientation tag value
    let orientation_value = match degrees {
        90 => "6",  // Rotate 90° CW
        180 => "3", // Rotate 180°
        270 => "8", // Rotate 270° CW (= 90° CCW)
        _ => {
            return Err(format!(
                "Invalid rotation degrees: {} (must be 90, 180, or 270)",
                degrees
            ))
        }
    };

    let exiftool_path = find_exiftool();

    // Step 1: Set the EXIF orientation tag
    let set_output = no_window_command(&exiftool_path)
        .args([
            "-overwrite_original",
            &format!("-Orientation={}", orientation_value),
            "-n", // Use numeric value
            file_path.as_str(),
        ])
        .output();

    match set_output {
        Ok(output) if output.status.success() => {
            // Step 2: Use exiftool -autorot for lossless rotation (preserves metadata)
            let rot_output = no_window_command(&exiftool_path)
                .args(["-overwrite_original", "-autorot", file_path.as_str()])
                .output()
                .map_err(|e| format!("Failed to auto-rotate: {}", e))?;

            if rot_output.status.success() {
                log::info!(
                    "[rotate] exiftool lossless rotation {}° for {}",
                    degrees,
                    file_path
                );
                Ok(())
            } else {
                let stderr = String::from_utf8_lossy(&rot_output.stderr);
                log::warn!(
                    "[rotate] exiftool autorot failed for {}: {}",
                    file_path,
                    stderr
                );
                // Fall back to image crate
                rotate_image_fallback(&file_path, degrees)
            }
        }
        _ => {
            log::warn!(
                "[rotate] exiftool set-orientation failed, falling back to image crate for {}",
                file_path
            );
            rotate_image_fallback(&file_path, degrees)
        }
    }
}

/// Fallback pixel-level rotation using the image crate (lossy, strips metadata).
/// Routes HEIC/AVIF/RAW through exiftool's embedded preview so the fallback
/// still works on iPhone photos when exiftool autorot fails for some reason.
fn rotate_image_fallback(file_path: &str, degrees: u32) -> Result<(), String> {
    let img = crate::commands::thumbnail::open_image_any_format(file_path)?;

    let rotated = match degrees {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => return Err(format!("Invalid rotation: {}", degrees)),
    };

    rotated
        .save(file_path)
        .map_err(|e| format!("Failed to save rotated image: {}", e))?;

    Ok(())
}

/// Rotate multiple images based on AI-detected rotation values.
/// Takes a list of (file_path, degrees) pairs.
#[tauri::command]
pub async fn rotate_images_batch(rotations: Vec<(String, u32)>) -> Result<u32, String> {
    let mut fixed = 0u32;
    for (file_path, degrees) in &rotations {
        if *degrees == 0 {
            continue;
        }
        match rotate_image(file_path.clone(), *degrees).await {
            Ok(()) => fixed += 1,
            Err(e) => log::warn!("Failed to rotate {}: {}", file_path, e),
        }
    }
    Ok(fixed)
}

fn run_exiftool(file_path: &str) -> Result<Value, String> {
    // Try to find exiftool - check sidecar location first, then PATH
    let exiftool_path = find_exiftool();

    let output = no_window_command(&exiftool_path)
        .args(["-json", "-n", "-G", file_path])
        .output()
        .map_err(|e| {
            format!(
                "Failed to run exiftool: {}. Path tried: {}",
                e, exiftool_path
            )
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("exiftool failed: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: Vec<Value> = serde_json::from_str(&stdout)
        .map_err(|e| format!("Failed to parse exiftool JSON: {}", e))?;

    parsed
        .into_iter()
        .next()
        .ok_or_else(|| "No EXIF data returned".to_string())
}

pub fn find_exiftool() -> String {
    // Try sidecar location first (next to the current executable)
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            let sidecar = if cfg!(target_os = "windows") {
                exe_dir.join("exiftool-x86_64-pc-windows-msvc.exe")
            } else if cfg!(target_os = "macos") {
                if cfg!(target_arch = "aarch64") {
                    exe_dir.join("exiftool-aarch64-apple-darwin")
                } else {
                    exe_dir.join("exiftool-x86_64-apple-darwin")
                }
            } else {
                exe_dir.join("exiftool-x86_64-unknown-linux-gnu")
            };

            if sidecar.exists() {
                return sidecar.to_string_lossy().to_string();
            }

            // Also check binaries/ subfolder (dev mode)
            // In dev: exe is at src-tauri/target/debug/photo-rename.exe
            // binaries/ is at src-tauri/binaries/
            let sidecar_name = if cfg!(target_os = "windows") {
                "exiftool-x86_64-pc-windows-msvc.exe"
            } else if cfg!(target_os = "macos") {
                if cfg!(target_arch = "aarch64") {
                    "exiftool-aarch64-apple-darwin"
                } else {
                    "exiftool-x86_64-apple-darwin"
                }
            } else {
                "exiftool-x86_64-unknown-linux-gnu"
            };

            let dev_candidates = [
                exe_dir.join(format!("../../binaries/{}", sidecar_name)), // target/debug -> src-tauri/binaries
                exe_dir.join(format!("../../../binaries/{}", sidecar_name)), // one more level
            ];
            for candidate in &dev_candidates {
                if candidate.exists() {
                    return candidate
                        .canonicalize()
                        .unwrap_or(candidate.clone())
                        .to_string_lossy()
                        .to_string();
                }
            }
        }
    }

    // Fall back to PATH
    if cfg!(target_os = "windows") {
        "exiftool.exe".to_string()
    } else {
        "exiftool".to_string()
    }
}

fn parse_exiftool_output(
    data: Value,
    file_path: String,
    file_name: String,
    file_extension: String,
    file_size: u64,
) -> PhotoMetadata {
    // Helper to get string from EXIF JSON (keys are grouped like "EXIF:DateTimeOriginal")
    let get_str = |keys: &[&str]| -> Option<String> {
        for key in keys {
            if let Some(val) = data.get(key) {
                if let Some(s) = val.as_str() {
                    return Some(s.to_string());
                }
                // Handle numeric values
                if let Some(n) = val.as_f64() {
                    return Some(n.to_string());
                }
            }
        }
        None
    };

    let get_f64 = |keys: &[&str]| -> Option<f64> {
        for key in keys {
            if let Some(val) = data.get(key) {
                return val.as_f64();
            }
        }
        None
    };

    let get_u32 = |keys: &[&str]| -> Option<u32> {
        for key in keys {
            if let Some(val) = data.get(key) {
                return val.as_u64().map(|n| n as u32);
            }
        }
        None
    };

    // Parse date/time
    let datetime_original = get_str(&[
        "EXIF:DateTimeOriginal",
        "EXIF:CreateDate",
        "XMP:DateCreated",
        "File:FileModifyDate",
    ]);

    let (date_taken, time_taken) = if let Some(ref dt) = datetime_original {
        // EXIF format: "2024:03:15 14:30:00" or "2024-03-15T14:30:00"
        let cleaned = dt.replace('T', " ");
        let parts: Vec<&str> = cleaned.splitn(2, ' ').collect();
        let date = parts.first().map(|d| d.replace(':', "-"));
        let time = parts.get(1).map(|t| {
            // Remove timezone info if present
            t.split('+').next().unwrap_or(t).trim().to_string()
        });
        (date, time)
    } else {
        (None, None)
    };

    PhotoMetadata {
        file_path,
        file_name,
        file_extension,
        file_size,
        date_taken,
        time_taken,
        datetime_original,
        camera_make: get_str(&["EXIF:Make"]),
        camera_model: get_str(&["EXIF:Model"]),
        lens_model: get_str(&["EXIF:LensModel", "EXIF:Lens", "MakerNotes:LensType"]),
        focal_length: get_str(&["EXIF:FocalLength"]),
        aperture: get_str(&["EXIF:FNumber", "EXIF:ApertureValue"]).map(|a| format!("f{}", a)),
        shutter_speed: get_str(&["EXIF:ExposureTime", "EXIF:ShutterSpeedValue"]),
        iso: get_u32(&["EXIF:ISO", "EXIF:ISOSpeedRatings"]),
        // Use Composite:GPS* tags first — they return signed values (-180 to +180).
        // Raw EXIF:GPS* tags with -n return unsigned magnitudes; the sign is in
        // separate GPSLatitudeRef (N/S) and GPSLongitudeRef (E/W) tags.
        gps_latitude: get_f64(&["Composite:GPSLatitude"]).or_else(|| {
            let lat = get_f64(&["EXIF:GPSLatitude"])?;
            let lat_ref = get_str(&["EXIF:GPSLatitudeRef"]);
            Some(if lat_ref.as_deref() == Some("S") {
                -lat
            } else {
                lat
            })
        }),
        gps_longitude: get_f64(&["Composite:GPSLongitude"]).or_else(|| {
            let lon = get_f64(&["EXIF:GPSLongitude"])?;
            let lon_ref = get_str(&["EXIF:GPSLongitudeRef"]);
            Some(if lon_ref.as_deref() == Some("W") {
                -lon
            } else {
                lon
            })
        }),
        gps_altitude: get_f64(&["EXIF:GPSAltitude"]),
        city: None,
        region: None,
        country: None,
        ai_description: None,
        ai_rotation: None,
        detected_people: None,
        width: get_u32(&["EXIF:ImageWidth", "EXIF:ExifImageWidth", "File:ImageWidth"]),
        height: get_u32(&[
            "EXIF:ImageHeight",
            "EXIF:ExifImageHeight",
            "File:ImageHeight",
        ]),
        thumbnail_path: None,
        photo_hash: None,
    }
}
