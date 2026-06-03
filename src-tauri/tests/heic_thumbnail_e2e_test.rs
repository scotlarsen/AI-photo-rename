//! E2E test for HEIC thumbnail generation.
//!
//! Exercises the ACTUAL `generate_thumbnail` command against real HEIC files
//! with a tokio runtime and a timeout (deadlock/hang = timeout, not a silent
//! pass). The test files in `test_photos/heic/` are Android-style HEVC stills
//! with NO embedded JPEG preview — exiftool returns nothing, so producing a
//! thumbnail depends entirely on the ffmpeg decode fallback.
//!
//! ffmpeg is a build artifact (bundled via Tauri externalBin), not checked
//! into the repo. When it can't be resolved we skip LOUDLY with instructions
//! rather than fail — but when it IS present this asserts a real decode.

use photo_rename_lib::commands::thumbnail::{decode_non_native_to_jpeg, find_ffmpeg, generate_thumbnail};
use std::path::PathBuf;
use std::time::Duration;

fn test_heic() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test_photos/heic/1000002677.heic")
}

/// True if a usable ffmpeg is resolvable (bundled sidecar or PATH).
fn ffmpeg_available() -> bool {
    let ffmpeg = find_ffmpeg();
    std::process::Command::new(&ffmpeg)
        .arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn generate_thumbnail_decodes_preview_less_heic() {
    let heic = test_heic();
    if !heic.exists() {
        eprintln!("SKIP: test HEIC missing at {}", heic.display());
        return;
    }
    if !ffmpeg_available() {
        eprintln!(
            "SKIP: ffmpeg not resolvable ({}). These HEICs have no embedded \
             preview, so decoding needs ffmpeg. Place \
             ffmpeg-x86_64-pc-windows-msvc.exe in src-tauri/binaries/ to run \
             this test.",
            find_ffmpeg()
        );
        return;
    }

    let cache = std::env::temp_dir().join(format!("ss_thumb_test_{}", std::process::id()));

    let result = tokio::time::timeout(
        Duration::from_secs(30),
        generate_thumbnail(
            heic.to_string_lossy().to_string(),
            cache.to_string_lossy().to_string(),
        ),
    )
    .await
    .expect("generate_thumbnail timed out (possible deadlock)");

    let data_url = result.expect("thumbnail generation failed for HEIC");
    assert!(
        data_url.starts_with("data:image/jpeg;base64,"),
        "expected a JPEG data URL, got: {}",
        &data_url[..data_url.len().min(60)]
    );
    // A real decoded thumbnail is several KB of base64; a near-empty string
    // would mean we produced a blank/zero-byte image.
    assert!(
        data_url.len() > 2000,
        "thumbnail data URL suspiciously small ({} bytes) — likely a blank decode",
        data_url.len()
    );

    let _ = std::fs::remove_dir_all(&cache);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn decode_non_native_yields_valid_jpeg_for_heic() {
    let heic = test_heic();
    if !heic.exists() {
        eprintln!("SKIP: test HEIC missing at {}", heic.display());
        return;
    }
    if !ffmpeg_available() {
        eprintln!("SKIP: ffmpeg not resolvable ({})", find_ffmpeg());
        return;
    }

    let path = heic.to_string_lossy().to_string();
    let jpeg = tokio::task::spawn_blocking(move || decode_non_native_to_jpeg(&path))
        .await
        .expect("decode task join error")
        .expect("decode_non_native_to_jpeg failed for preview-less HEIC");

    // JPEG SOI marker.
    assert_eq!(&jpeg[..2], &[0xFF, 0xD8], "output is not a JPEG (bad SOI)");
    // And it must actually be decodable by the image crate.
    let img = image::load_from_memory(&jpeg).expect("decoded bytes are not a valid image");
    assert!(img.width() > 0 && img.height() > 0);
}
