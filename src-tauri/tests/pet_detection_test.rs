//! E2E tests verifying that face/pet detection prompts include animals.
//!
//! The face detection system must detect both human faces AND pet faces (dogs, cats,
//! birds, etc.) so users can name and recognize their pets in photos.

use std::fs;

#[test]
fn face_detect_prompt_includes_pets() {
    let source = fs::read_to_string("src/services/face_recognition.rs")
        .expect("Failed to read face_recognition.rs");

    // Extract the FACE_DETECT_PROMPT string
    let prompt_start = source
        .find("FACE_DETECT_PROMPT")
        .expect("FACE_DETECT_PROMPT not found");
    let prompt_section =
        &source[prompt_start..prompt_start + 2000.min(source.len() - prompt_start)];

    // Must mention pets/animals, not just humans
    assert!(
        prompt_section.contains("pet")
            || prompt_section.contains("animal")
            || prompt_section.contains("dog")
            || prompt_section.contains("cat"),
        "FACE_DETECT_PROMPT must include pets/animals, not just human faces. \
         Users need to detect and name their dogs, cats, birds, etc."
    );

    // Should still include humans
    assert!(
        prompt_section.contains("human")
            || prompt_section.contains("person")
            || prompt_section.contains("people"),
        "FACE_DETECT_PROMPT must still include human face detection"
    );
}

#[test]
fn face_validate_prompt_includes_pets() {
    let source = fs::read_to_string("src/services/face_recognition.rs")
        .expect("Failed to read face_recognition.rs");

    let prompt_start = source
        .find("FACE_VALIDATE_PROMPT")
        .expect("FACE_VALIDATE_PROMPT not found");
    let prompt_section =
        &source[prompt_start..prompt_start + 1000.min(source.len() - prompt_start)];

    // Validation must accept animal faces too, not reject them as "not a face"
    assert!(
        prompt_section.contains("pet")
            || prompt_section.contains("animal")
            || prompt_section.contains("dog")
            || prompt_section.contains("cat"),
        "FACE_VALIDATE_PROMPT must accept pet/animal faces as valid, not reject them"
    );
}

#[test]
fn detect_prompt_does_not_say_human_only() {
    let source = fs::read_to_string("src/services/face_recognition.rs")
        .expect("Failed to read face_recognition.rs");

    let prompt_start = source
        .find("FACE_DETECT_PROMPT")
        .expect("FACE_DETECT_PROMPT not found");
    // Get just the prompt string content (up to the next const or fn)
    let prompt_end = source[prompt_start..].find(";\n").unwrap_or(2000) + prompt_start;
    let prompt_section = &source[prompt_start..prompt_end];

    // Should NOT say "human faces" exclusively — it must be inclusive of animals
    assert!(
        !prompt_section.contains("Detect all clearly visible human faces in this photo"),
        "FACE_DETECT_PROMPT should not detect ONLY human faces — it must include pets too"
    );
}
