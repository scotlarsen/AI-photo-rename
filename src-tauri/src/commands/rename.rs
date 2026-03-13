use std::path::Path;
use std::sync::Mutex;

use crate::models::photo::PhotoMetadata;
use crate::models::rename_plan::{RenamePlan, RenameStatus};
use crate::models::template::Template;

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
        let new_name = template.render(photo, i + 1);
        let parent = Path::new(&photo.file_path)
            .parent()
            .unwrap_or(Path::new(""));
        let new_path = parent.join(&new_name).to_string_lossy().to_string();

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
    let mut fail_count = 0;

    for entry in &mut plan.entries {
        if entry.status != RenameStatus::Pending {
            continue;
        }

        let old_path = Path::new(&entry.original_path);
        let new_path = Path::new(&entry.new_path);

        // Safety check: don't overwrite existing files
        if new_path.exists() && old_path != new_path {
            entry.status = RenameStatus::Failed(format!(
                "Target file already exists: {}",
                entry.new_name
            ));
            fail_count += 1;
            continue;
        }

        match std::fs::rename(old_path, new_path) {
            Ok(()) => {
                entry.status = RenameStatus::Completed;
                success_count += 1;
            }
            Err(e) => {
                entry.status = RenameStatus::Failed(e.to_string());
                fail_count += 1;
            }
        }
    }

    // Store in undo stack
    if let Ok(mut stack) = UNDO_STACK.lock() {
        *stack = Some(plan.clone());
    }

    if fail_count > 0 && success_count == 0 {
        Err(format!("All {} renames failed", fail_count))
    } else {
        Ok(plan)
    }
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
