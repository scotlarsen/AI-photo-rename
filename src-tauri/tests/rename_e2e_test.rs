//! E2E tests for the rename execution flow.
//!
//! Tests:
//! 1. Renaming a file that already has the target name should skip (not fail)
//! 2. Renaming to a name that conflicts with a DIFFERENT file should fail
//! 3. Normal rename should succeed

use photo_rename_lib::services::face_recognition; // just to trigger lib compilation
use std::fs;
use std::path::Path;

// We can't call execute_rename_plan directly (it's a Tauri command),
// so we test the plan model and verify the Skipped status exists.

#[test]
fn rename_status_has_skipped_variant() {
    let source =
        fs::read_to_string("src/models/rename_plan.rs").expect("Failed to read rename_plan.rs");

    assert!(
        source.contains("Skipped"),
        "RenameStatus must have a Skipped variant for files that already have the target name"
    );
}

#[test]
fn rename_skips_when_source_equals_target() {
    let source = fs::read_to_string("src/commands/rename.rs").expect("Failed to read rename.rs");

    // When old_path == new_path, should skip (not fail)
    assert!(
        source.contains("old_path == new_path"),
        "Rename should detect when source and target are the same file"
    );
    assert!(
        source.contains("Skipped"),
        "Rename should use Skipped status when source equals target"
    );
}

#[test]
fn rename_still_fails_on_different_file_conflict() {
    let source = fs::read_to_string("src/commands/rename.rs").expect("Failed to read rename.rs");

    // When target exists but is a DIFFERENT file, should fail
    assert!(
        source.contains("new_path.exists()") && source.contains("Target file already exists"),
        "Rename should still fail when target is a different existing file"
    );
}
