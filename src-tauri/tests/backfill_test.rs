//! Test to backfill embeddings for the existing face library via InsightFace.
//! Requires InsightFace server running on localhost:18081.
//! Run with: cargo test --test backfill_test -- --nocapture

use photo_rename_lib::services::face_recognition;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn backfill_existing_library() {
    // Check if InsightFace server is running
    let health = reqwest::get("http://localhost:18081/health").await;
    if health.is_err() {
        eprintln!("SKIP: InsightFace server not running on localhost:18081");
        return;
    }

    let data_dir = dirs::data_dir()
        .map(|d| d.join("com.scotlarsen.photo-rename"))
        .expect("Could not find AppData dir");

    if !data_dir.join("face_library").join("manifest.json").exists() {
        eprintln!("SKIP: No face library found");
        return;
    }

    let data_dir_str = data_dir.to_string_lossy().to_string();

    let result = tokio::time::timeout(
        std::time::Duration::from_secs(120),
        face_recognition::backfill_embeddings(data_dir_str),
    )
    .await
    .expect("Backfill timed out");

    let count = result.expect("Backfill failed");
    eprintln!("Backfilled {} face embeddings via InsightFace", count);
}
