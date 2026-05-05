use std::path::Path;
use std::sync::Mutex;

use crate::models::photo::PhotoMetadata;
use crate::models::rename_plan::{RenamePlan, RenameStatus};
use crate::models::template::Template;

/// Sanitize a fully rendered filename, stripping characters illegal on Windows/macOS/Linux.
/// Preserves the extension (last `.xxx` segment) and only cleans the stem.
fn sanitize_rendered_filename(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            _ if c.is_ascii_control() => '-',
            _ => c,
        })
        .collect();
    // Collapse repeated separators from empty tokens, trim trailing separator before extension
    let s = s.replace("--", "-");
    let s = s.replace("__", "_");
    if let Some(dot_pos) = s.rfind('.') {
        let stem = s[..dot_pos].trim_end_matches(|c: char| c == '_' || c == '-');
        format!("{}{}", stem, &s[dot_pos..])
    } else {
        s
    }
}

/// Global undo stack — stores the last rename plan for undo operations
static UNDO_STACK: Mutex<Option<RenamePlan>> = Mutex::new(None);

/// Generate a rename plan from photos and a template pattern.
/// Does NOT execute any renames — just computes the plan.
#[tauri::command]
pub async fn generate_rename_plan(
    photos: Vec<PhotoMetadata>,
    template_pattern: String,
) -> Result<RenamePlan, String> {
    let template = Template::parse(&template_pattern);
    let mut plan = RenamePlan::new(template_pattern);

    for (i, photo) in photos.iter().enumerate() {
        let new_name = sanitize_rendered_filename(&template.render(photo, i + 1));
        let parent = Path::new(&photo.file_path)
            .parent()
            .unwrap_or(Path::new(""));
        let new_path = parent.join(&new_name).to_string_lossy().to_string();

        plan.add_entry(photo.file_path.clone(), new_path);
    }

    plan.resolve_collisions();
    Ok(plan)
}

/// Generate a rename plan that places copies in a destination directory.
#[tauri::command]
pub async fn generate_copy_plan(
    photos: Vec<PhotoMetadata>,
    template_pattern: String,
    destination: String,
) -> Result<RenamePlan, String> {
    let template = Template::parse(&template_pattern);
    let mut plan = RenamePlan::new(template_pattern);
    plan.is_copy = true;

    let dest_dir = Path::new(&destination);
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create destination directory: {}", e))?;

    for (i, photo) in photos.iter().enumerate() {
        let new_name = sanitize_rendered_filename(&template.render(photo, i + 1));
        let new_path = dest_dir.join(&new_name).to_string_lossy().to_string();

        plan.add_entry(photo.file_path.clone(), new_path);
    }

    plan.resolve_collisions();
    Ok(plan)
}

/// Execute a rename plan — actually renames files on disk.
/// Stores the plan in the undo stack for reversal.
#[tauri::command]
pub async fn execute_rename_plan(mut plan: RenamePlan) -> Result<RenamePlan, String> {
    let mut success_count = 0;
    let mut _fail_count = 0;
    let is_copy = plan.is_copy;

    for entry in &mut plan.entries {
        if entry.status != RenameStatus::Pending {
            continue;
        }

        let old_path = Path::new(&entry.original_path);
        let new_path = Path::new(&entry.new_path);
        log::info!(
            "[rename] processing: {} -> {}",
            old_path.display(),
            new_path.display()
        );

        // Create parent directory if needed
        if let Some(parent) = new_path.parent() {
            if !parent.exists() {
                let _ = std::fs::create_dir_all(parent);
            }
        }

        // If source and target are the same file, skip (already has the right name)
        if old_path == new_path {
            entry.status = RenameStatus::Skipped;
            continue;
        }

        // Safety check: don't overwrite a DIFFERENT existing file
        if new_path.exists() {
            entry.status =
                RenameStatus::Failed(format!("Target file already exists: {}", entry.new_name));
            _fail_count += 1;
            continue;
        }

        // Verify source exists before attempting operation
        if !old_path.exists() {
            entry.status =
                RenameStatus::Failed(format!("Source file not found: {}", entry.original_path));
            _fail_count += 1;
            continue;
        }

        let result = if is_copy {
            std::fs::copy(old_path, new_path).map(|_| ())
        } else {
            std::fs::rename(old_path, new_path)
        };

        match result {
            Ok(()) => {
                entry.status = RenameStatus::Completed;
                success_count += 1;
            }
            Err(e) => {
                entry.status = RenameStatus::Failed(format!(
                    "{} (src: {}, dst: {})",
                    e, entry.original_path, entry.new_path
                ));
                _fail_count += 1;
            }
        }
    }

    // Store in undo stack (only if at least one succeeded)
    if success_count > 0 {
        if let Ok(mut stack) = UNDO_STACK.lock() {
            *stack = Some(plan.clone());
        }
    }

    // Always return the plan so the frontend can show per-entry results
    Ok(plan)
}

/// Undo the last rename operation — reverses all completed renames.
#[tauri::command]
pub async fn undo_last_rename() -> Result<RenamePlan, String> {
    let plan = {
        let mut stack = UNDO_STACK.lock().map_err(|e| e.to_string())?;
        stack.take()
    };

    match plan {
        Some(mut plan) => {
            for entry in &mut plan.entries {
                if entry.status != RenameStatus::Completed {
                    continue;
                }

                if plan.is_copy {
                    // For copies, delete the copied file
                    match std::fs::remove_file(&entry.new_path) {
                        Ok(()) => {
                            entry.status = RenameStatus::Undone;
                        }
                        Err(e) => {
                            entry.status = RenameStatus::Failed(format!("Undo failed: {}", e));
                        }
                    }
                } else {
                    // For renames, move back to original
                    let new_path = Path::new(&entry.new_path);
                    let old_path = Path::new(&entry.original_path);

                    match std::fs::rename(new_path, old_path) {
                        Ok(()) => {
                            entry.status = RenameStatus::Undone;
                        }
                        Err(e) => {
                            entry.status = RenameStatus::Failed(format!("Undo failed: {}", e));
                        }
                    }
                }
            }
            Ok(plan)
        }
        None => Err("No rename operation to undo".to_string()),
    }
}

/// Check if there's a rename operation available to undo
#[tauri::command]
pub async fn can_undo() -> bool {
    UNDO_STACK
        .lock()
        .map(|stack| stack.is_some())
        .unwrap_or(false)
}
