use std::path::Path;
use walkdir::WalkDir;

const SUPPORTED_EXTENSIONS: &[&str] = &[
    // Standard formats
    "jpg", "jpeg", "png", "gif", "bmp", "tiff", "tif", "webp", "heic", "heif", "avif",
    // RAW formats
    "cr2", "cr3", "nef", "nrw", "arw", "srf", "sr2", "dng", "orf", "rw2", "pef", "raf",
    "3fr", "mos", "mrw", "x3f", "erf", "kdc", "dcr",
];

#[derive(serde::Serialize)]
pub struct ScanResult {
    pub files: Vec<String>,
    pub total_count: usize,
    pub skipped_count: usize,
}

#[tauri::command]
pub async fn scan_folder(path: String, recursive: bool) -> Result<ScanResult, String> {
    let root = Path::new(&path);
    if !root.exists() {
        return Err(format!("Directory does not exist: {}", path));
    }
    if !root.is_dir() {
        return Err(format!("Path is not a directory: {}", path));
    }

    let mut files = Vec::new();
    let mut skipped = 0;

    let walker = if recursive {
        WalkDir::new(&path).follow_links(true)
    } else {
        WalkDir::new(&path).max_depth(1).follow_links(true)
    };

    for entry in walker.into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_file() {
            if let Some(ext) = entry.path().extension() {
                let ext_lower = ext.to_string_lossy().to_lowercase();
                if SUPPORTED_EXTENSIONS.contains(&ext_lower.as_str()) {
                    files.push(entry.path().to_string_lossy().to_string());
                } else {
                    skipped += 1;
                }
            } else {
                skipped += 1;
            }
        }
    }

    // Sort by filename for consistent ordering
    files.sort();

    let total = files.len();
    Ok(ScanResult {
        files,
        total_count: total,
        skipped_count: skipped,
    })
}

#[tauri::command]
pub async fn get_supported_extensions() -> Vec<String> {
    SUPPORTED_EXTENSIONS.iter().map(|s| s.to_string()).collect()
}
