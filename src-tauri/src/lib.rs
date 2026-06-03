/// Public for integration tests
pub mod commands;
mod db;
mod models;
/// Public for integration tests — face_recognition::add_face etc.
pub mod services;

use commands::{exif, filesystem, geocode, rename, thumbnail};
use services::{ai_caption, face_clustering, face_embedding, face_recognition};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .invoke_handler(tauri::generate_handler![
            // Filesystem
            filesystem::scan_folder,
            filesystem::get_supported_extensions,
            filesystem::pick_folder,
            filesystem::list_subdirectories,
            filesystem::list_quick_locations,
            // EXIF
            exif::extract_metadata,
            exif::extract_metadata_batch,
            exif::fix_orientation,
            exif::rotate_image,
            exif::rotate_images_batch,
            // Thumbnails
            thumbnail::generate_thumbnail,
            thumbnail::generate_thumbnails_batch,
            // Geocoding
            geocode::reverse_geocode,
            // Rename
            rename::generate_rename_plan,
            rename::generate_copy_plan,
            rename::execute_rename_plan,
            rename::undo_last_rename,
            rename::can_undo,
            // AI Caption
            ai_caption::generate_caption,
            ai_caption::generate_caption_with_rotation,
            ai_caption::generate_captions_batch,
            // Face Recognition
            face_recognition::list_faces,
            face_recognition::add_face,
            face_recognition::remove_face,
            face_recognition::rename_face,
            face_recognition::update_face_category,
            face_recognition::backfill_embeddings,
            face_recognition::analyze_face_library_quality,
            face_recognition::score_face_sample,
            face_recognition::detect_faces,
            face_recognition::detect_faces_batch,
            face_recognition::recognize_faces,
            face_recognition::recognize_faces_batch,
            // Face Clustering (cluster-first workflow — see docs/facial_recognition.md)
            face_clustering::compute_photo_hash,
            face_clustering::scan_photo_for_faces,
            face_clustering::scan_photos_for_faces_batch,
            face_clustering::cluster_detections,
            face_clustering::label_cluster,
            face_clustering::update_cluster_category,
            face_clustering::move_face_to_cluster,
            face_clustering::split_cluster,
            face_clustering::merge_clusters,
            face_clustering::remove_cluster,
            face_clustering::remove_detection,
            face_clustering::get_people_for_photo,
            // Face Embedding (InsightFace REST sidecar)
            face_embedding::check_insightface_health,
        ])
        .setup(|_app| {
            // No logger is initialized for this app, so log::warn!/info!
            // calls go to /dev/null. Startup actions write to a dedicated
            // file the user can inspect to diagnose silent failures
            // (exiftool DLL missing, sidecar wouldn't start, etc.).
            startup_log("===== startup =====");
            startup_log(&format!(
                "exe: {}",
                std::env::current_exe()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|e| format!("(current_exe error: {})", e))
            ));

            // exiftool ships as a tiny launcher exe + a 34MB exiftool_files/
            // folder of Perl runtime. externalBin only copies the .exe;
            // the folder lives under resources/. Copy it next to the exe
            // on first launch so the launcher can find its companions.
            match ensure_exiftool_files_in_place() {
                Ok(true) => startup_log("[exiftool] staged exiftool_files OK"),
                Ok(false) => startup_log("[exiftool] exiftool_files already in place — skipped"),
                Err(e) => startup_log(&format!(
                    "[exiftool] FAILED to stage exiftool_files: {} — EXIF extraction will fail, dates/times will show as 'unknown'.",
                    e
                )),
            }

            // Spawn the bundled InsightFace REST sidecar at app startup.
            // Resolution and spawn errors are logged into the app data dir
            // so we can debug failed installs (the user can't see stdout
            // from a windowed Tauri exe).
            match spawn_insightface_sidecar() {
                Ok(path) => startup_log(&format!("[insightface] sidecar spawned: {}", path.display())),
                Err(e) => startup_log(&format!(
                    "[insightface] FAILED to spawn bundled sidecar: {} — face recognition will be unavailable until a server is started manually.",
                    e
                )),
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Ensure `<exe_dir>/exiftool_files/` exists. Tauri bundles the launcher exe
/// (externalBin) at the install root and the supporting Perl runtime
/// folder under `resources/binaries/exiftool_files/`. The launcher only
/// works when those files are *siblings* of the exe, so on first launch we
/// copy them into place.
///
/// Returns Ok(true) if it just staged a fresh copy, Ok(false) if the
/// destination already existed (no work done), Err for I/O failures.
fn ensure_exiftool_files_in_place() -> Result<bool, String> {
    let exe_dir = std::env::current_exe()
        .map_err(|e| format!("current_exe: {}", e))?
        .parent()
        .ok_or("current_exe has no parent")?
        .to_path_buf();

    let dest = exe_dir.join("exiftool_files");
    if dest.is_dir() {
        startup_log(&format!(
            "[exiftool] destination exists: {}",
            dest.display()
        ));
        return Ok(false);
    }

    // Look for the bundled copy. Tauri places resources at
    // <install>/resources/<original-path>, and in `tauri dev` they live
    // alongside the dev exe under target/debug/resources/ — same suffix.
    // We also check parent walks for dev mode where the working tree's
    // src-tauri/binaries lives outside target/debug/.
    let resource_candidates = [
        // Production (NSIS install): resources land at <install>/resources/
        exe_dir.join("resources/exiftool_files"),
        // Dev (`tauri dev`): Tauri stages resources next to the dev exe.
        exe_dir.join("resources/exiftool_files"),
        // Dev fallback: source tree under src-tauri/resources or
        // src-tauri/binaries (the original location).
        exe_dir.join("../../resources/exiftool_files"),
        exe_dir.join("../../../resources/exiftool_files"),
        exe_dir.join("../../binaries/exiftool_files"),
        exe_dir.join("../../../binaries/exiftool_files"),
    ];
    startup_log(&format!(
        "[exiftool] checking candidates: [{}]",
        resource_candidates
            .iter()
            .map(|p| format!(
                "{} (exists={})",
                p.display(),
                p.is_dir()
            ))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    let source = resource_candidates
        .iter()
        .find(|p| p.is_dir())
        .ok_or_else(|| {
            format!(
                "no bundled exiftool_files found near {}",
                exe_dir.display(),
            )
        })?;

    startup_log(&format!(
        "[exiftool] copying {} → {}",
        source.display(),
        dest.display()
    ));
    copy_dir_recursive(source, &dest)?;
    Ok(true)
}

/// Append a line to the startup log file in APPDATA. Used to surface
/// silent failures from the windowed Tauri app where `log::warn!` and
/// stdout go nowhere visible to the user. Best-effort — if the file
/// can't be opened, the line is dropped rather than panicking.
fn startup_log(msg: &str) {
    let appdata = match std::env::var_os("APPDATA") {
        Some(p) => std::path::PathBuf::from(p),
        None => return,
    };
    let dir = appdata.join("com.scotlarsen.photo-rename");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join("startup.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        use std::io::Write;
        let _ = writeln!(
            f,
            "{} {}",
            chrono::Utc::now().to_rfc3339(),
            msg
        );
    }
}

/// Plain recursive copy. Uses only std::fs so we don't pull in another
/// dependency. Errors propagate the offending path for easier diagnosis.
fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dst)
        .map_err(|e| format!("create_dir_all {}: {}", dst.display(), e))?;
    for entry in std::fs::read_dir(src)
        .map_err(|e| format!("read_dir {}: {}", src.display(), e))?
    {
        let entry = entry.map_err(|e| format!("dir entry under {}: {}", src.display(), e))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let file_type = entry
            .file_type()
            .map_err(|e| format!("file_type {}: {}", from.display(), e))?;
        if file_type.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)
                .map_err(|e| format!("copy {} → {}: {}", from.display(), to.display(), e))?;
        }
    }
    Ok(())
}

/// Resolve the path to the bundled InsightFace sidecar exe. Walks the same
/// candidate list used for geonames.db (production install dir, plus dev
/// `target/debug` walks) so the function works in both `tauri dev` and
/// from the installed NSIS bundle.
fn resolve_sidecar_exe() -> Result<std::path::PathBuf, String> {
    let exe_dir = std::env::current_exe()
        .map_err(|e| format!("current_exe: {}", e))?
        .parent()
        .ok_or("current_exe has no parent")?
        .to_path_buf();

    let candidates = [
        exe_dir.join("resources/insightface-server/insightface-server.exe"),
        exe_dir.join("../../resources/insightface-server/insightface-server.exe"),
        exe_dir.join("../resources/insightface-server/insightface-server.exe"),
        exe_dir.join("../../../resources/insightface-server/insightface-server.exe"),
    ];

    for c in &candidates {
        if c.exists() {
            return Ok(c.clone());
        }
    }

    let attempted = candidates
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join("\n  ");
    Err(format!(
        "sidecar exe not found. Tried:\n  {}",
        attempted
    ))
}

/// Launch the bundled InsightFace sidecar (PyInstaller --onedir bundle).
/// Captures the child's stdout/stderr to a log file in the app data dir
/// (`%APPDATA%/com.scotlarsen.photo-rename/insightface-sidecar.log`) so
/// we can post-mortem failures that aren't visible to the user.
fn spawn_insightface_sidecar() -> Result<std::path::PathBuf, String> {
    let exe_path = resolve_sidecar_exe()?;

    // Open a log file for the sidecar's output. Best-effort — if we can't
    // open it, fall back to /dev/null-equivalent so the spawn still works.
    let log_path = std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .map(|p| p.join("com.scotlarsen.photo-rename"))
        .map(|d| {
            let _ = std::fs::create_dir_all(&d);
            d.join("insightface-sidecar.log")
        });

    let stdio_for_log = || -> std::process::Stdio {
        if let Some(ref p) = log_path {
            if let Ok(f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
            {
                return std::process::Stdio::from(f);
            }
        }
        std::process::Stdio::null()
    };

    let mut cmd = commands::process::no_window_command(&exe_path);
    cmd.stdin(std::process::Stdio::null())
        .stdout(stdio_for_log())
        .stderr(stdio_for_log());

    cmd.spawn()
        .map_err(|e| format!("spawn {}: {}", exe_path.display(), e))?;
    Ok(exe_path)
}

#[cfg(test)]
mod tests {
    use super::copy_dir_recursive;
    use std::fs;

    #[test]
    fn copy_dir_recursive_copies_files_and_subdirs() {
        // Build a small source tree:
        //   src/
        //     top.txt
        //     sub/
        //       deep.txt
        let tmp = std::env::temp_dir().join(format!(
            "scenestamp-copy-test-{}",
            std::process::id()
        ));
        let src = tmp.join("src");
        let dst = tmp.join("dst");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("top.txt"), b"hello").unwrap();
        fs::write(src.join("sub/deep.txt"), b"world").unwrap();

        copy_dir_recursive(&src, &dst).unwrap();

        assert_eq!(fs::read(dst.join("top.txt")).unwrap(), b"hello");
        assert_eq!(fs::read(dst.join("sub/deep.txt")).unwrap(), b"world");

        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn copy_dir_recursive_creates_dest_when_missing() {
        let tmp = std::env::temp_dir().join(format!(
            "scenestamp-copy-test-mkdir-{}",
            std::process::id()
        ));
        let src = tmp.join("src");
        let dst = tmp.join("nonexistent/dst");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), b"x").unwrap();

        copy_dir_recursive(&src, &dst).unwrap();

        assert!(dst.is_dir());
        assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"x");

        fs::remove_dir_all(&tmp).unwrap();
    }
}
