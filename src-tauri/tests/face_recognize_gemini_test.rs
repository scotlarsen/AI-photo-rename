//! Tests verifying face recognition uses the hybrid architecture:
//! - Gemini for face DETECTION (bounding boxes, gender classification)
//! - InsightFace for MATCHING (embeddings + cosine similarity)

use std::fs;

#[test]
fn recognize_faces_uses_insightface_embeddings() {
    let source = fs::read_to_string("src/services/face_recognition.rs")
        .expect("Failed to read face_recognition.rs");

    let fn_start = source
        .find("pub async fn recognize_faces(")
        .expect("recognize_faces not found");
    let fn_body = &source[fn_start..fn_start + 8000.min(source.len() - fn_start)];

    // Must use InsightFace embeddings, not Gemini visual matching
    assert!(
        fn_body.contains("extract_faces")
            || fn_body.contains("cosine_similarity")
            || fn_body.contains("embedding"),
        "recognize_faces must use InsightFace embeddings for matching"
    );

    // Must NOT send library images to Gemini for matching
    assert!(
        !fn_body.contains("FACE_MATCH_PROMPT"),
        "recognize_faces should not use Gemini prompt-based matching"
    );
}

#[test]
fn face_embedding_module_uses_insightface_api() {
    let source = fs::read_to_string("src/services/face_embedding.rs")
        .expect("Failed to read face_embedding.rs");

    assert!(
        source.contains("insightface")
            || source.contains("InsightFace")
            || source.contains("/extract"),
        "face_embedding must use InsightFace REST API"
    );

    assert!(
        source.contains("cosine_similarity"),
        "face_embedding must have cosine_similarity for local matching"
    );
}

#[test]
fn no_ort_dependency() {
    let cargo = fs::read_to_string("Cargo.toml").expect("Failed to read Cargo.toml");

    assert!(
        !cargo.contains("\"ort\"") && !cargo.contains("ort ="),
        "Should not depend on ort crate — it deadlocks on Windows"
    );
}
