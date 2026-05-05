//! Structural test: every Tauri command invoked from the frontend must be
//! registered in lib.rs. Catches stale binary / missing registration bugs
//! BEFORE the user encounters "unknown command" errors at runtime.
//!
//! How it works: reads tauri-commands.ts for every `invoke("command_name"...)`
//! call, then reads lib.rs for every entry in `generate_handler![...]`, and
//! asserts every frontend invoke has a matching backend registration.

use std::collections::HashSet;
use std::fs;

fn extract_frontend_invokes() -> HashSet<String> {
    let source = fs::read_to_string("../src/lib/tauri-commands.ts")
        .expect("Failed to read tauri-commands.ts");
    let re = regex::Regex::new(r#"invoke\("(\w+)""#).unwrap();
    re.captures_iter(&source)
        .map(|c| c[1].to_string())
        .collect()
}

fn extract_registered_commands() -> HashSet<String> {
    let source =
        fs::read_to_string("src/lib.rs").expect("Failed to read lib.rs");

    // Find the generate_handler![...] block and extract every path's final
    // segment (the command function name).
    let handler_start = source
        .find("generate_handler![")
        .expect("generate_handler! not found in lib.rs");
    let handler_block = &source[handler_start..];
    let end = handler_block
        .find(']')
        .expect("closing ] not found for generate_handler!");
    let block = &handler_block[..end];

    let mut commands = HashSet::new();
    for line in block.lines() {
        let trimmed = line.trim().trim_end_matches(',');
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        // Extract the last segment: `face_clustering::remove_cluster` → `remove_cluster`
        if let Some(name) = trimmed.rsplit("::").next() {
            let name = name.trim();
            if !name.is_empty()
                && name != "generate_handler!["
                && !name.starts_with("//")
            {
                commands.insert(name.to_string());
            }
        }
    }
    commands
}

#[test]
fn every_frontend_invoke_has_a_registered_backend_command() {
    let frontend = extract_frontend_invokes();
    let backend = extract_registered_commands();

    let mut missing: Vec<&str> = Vec::new();
    for cmd in &frontend {
        if !backend.contains(cmd.as_str()) {
            missing.push(cmd);
        }
    }

    assert!(
        missing.is_empty(),
        "Frontend invokes commands that are NOT registered in lib.rs generate_handler!:\n  {}\n\n\
         Registered commands: {:?}\n\
         Frontend invokes: {:?}",
        missing.join("\n  "),
        backend,
        frontend,
    );
}

#[test]
fn registered_commands_cover_all_clustering_operations() {
    let backend = extract_registered_commands();

    // Every clustering command that the design doc specifies must be registered
    let required = [
        "compute_photo_hash",
        "scan_photo_for_faces",
        "scan_photos_for_faces_batch",
        "cluster_detections",
        "label_cluster",
        "update_cluster_category",
        "move_face_to_cluster",
        "split_cluster",
        "merge_clusters",
        "remove_cluster",
        "remove_detection",
        "get_people_for_photo",
    ];

    let mut missing: Vec<&&str> = Vec::new();
    for cmd in &required {
        if !backend.contains(*cmd) {
            missing.push(cmd);
        }
    }

    assert!(
        missing.is_empty(),
        "Required clustering commands missing from lib.rs:\n  {}",
        missing
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .join("\n  "),
    );
}
