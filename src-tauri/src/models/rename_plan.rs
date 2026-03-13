use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenameEntry {
    pub original_path: String,
    pub new_path: String,
    pub original_name: String,
    pub new_name: String,
    pub status: RenameStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum RenameStatus {
    Pending,
    Completed,
    Failed(String),
    Undone,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenamePlan {
    pub entries: Vec<RenameEntry>,
    pub template_pattern: String,
    pub created_at: String,
}

impl RenamePlan {
    pub fn new(template_pattern: String) -> Self {
        Self {
            entries: Vec::new(),
            template_pattern,
            created_at: chrono::Utc::now().to_rfc3339(),
        }
    }

    pub fn add_entry(&mut self, original_path: String, new_path: String) {
        let original_name = std::path::Path::new(&original_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();

        let new_name = std::path::Path::new(&new_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();

        self.entries.push(RenameEntry {
            original_path,
            new_path,
            original_name,
            new_name,
            status: RenameStatus::Pending,
        });
    }

    /// Resolve filename collisions by appending _1, _2, etc.
    pub fn resolve_collisions(&mut self) {
        let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();

        for entry in &mut self.entries {
            let path = std::path::Path::new(&entry.new_path);
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
            let parent = path.parent().unwrap_or(std::path::Path::new(""));

            let key = entry.new_path.to_lowercase();
            let count = seen.entry(key).or_insert(0);
            *count += 1;

            if *count > 1 {
                let new_stem = format!("{}_{}", stem, *count - 1);
                let new_filename = if ext.is_empty() {
                    new_stem
                } else {
                    format!("{}.{}", new_stem, ext)
                };
                entry.new_path = parent.join(&new_filename).to_string_lossy().to_string();
                entry.new_name = new_filename;
            }
        }
    }
}
