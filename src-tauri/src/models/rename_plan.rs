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
    Skipped,
    Failed(String),
    Undone,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenamePlan {
    pub entries: Vec<RenameEntry>,
    pub template_pattern: String,
    pub created_at: String,
    #[serde(default)]
    pub is_copy: bool,
}

impl RenamePlan {
    pub fn new(template_pattern: String) -> Self {
        Self {
            entries: Vec::new(),
            template_pattern,
            created_at: chrono::Utc::now().to_rfc3339(),
            is_copy: false,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_add_entry_extracts_names() {
        let mut plan = RenamePlan::new("test".to_string());
        plan.add_entry(
            "/photos/IMG_001.jpg".to_string(),
            "/photos/2024-03-15_paris.jpg".to_string(),
        );
        assert_eq!(plan.entries[0].original_name, "IMG_001.jpg");
        assert_eq!(plan.entries[0].new_name, "2024-03-15_paris.jpg");
        assert_eq!(plan.entries[0].status, RenameStatus::Pending);
    }

    #[test]
    fn test_no_collision_when_unique() {
        let mut plan = RenamePlan::new("test".to_string());
        plan.add_entry("/a/IMG_001.jpg".to_string(), "/a/photo1.jpg".to_string());
        plan.add_entry("/a/IMG_002.jpg".to_string(), "/a/photo2.jpg".to_string());
        plan.resolve_collisions();
        assert_eq!(plan.entries[0].new_name, "photo1.jpg");
        assert_eq!(plan.entries[1].new_name, "photo2.jpg");
    }

    #[test]
    fn test_collision_resolution_appends_suffix() {
        let mut plan = RenamePlan::new("test".to_string());
        plan.add_entry("/a/IMG_001.jpg".to_string(), "/a/same-name.jpg".to_string());
        plan.add_entry("/a/IMG_002.jpg".to_string(), "/a/same-name.jpg".to_string());
        plan.add_entry("/a/IMG_003.jpg".to_string(), "/a/same-name.jpg".to_string());
        plan.resolve_collisions();
        assert_eq!(plan.entries[0].new_name, "same-name.jpg");
        assert_eq!(plan.entries[1].new_name, "same-name_1.jpg");
        assert_eq!(plan.entries[2].new_name, "same-name_2.jpg");
    }

    #[test]
    fn test_collision_case_insensitive() {
        let mut plan = RenamePlan::new("test".to_string());
        plan.add_entry("/a/a.jpg".to_string(), "/a/Photo.jpg".to_string());
        plan.add_entry("/a/b.jpg".to_string(), "/a/photo.jpg".to_string());
        plan.resolve_collisions();
        // Second entry should get a suffix since it collides case-insensitively
        assert_eq!(plan.entries[1].new_name, "photo_1.jpg");
    }

    #[test]
    fn test_is_copy_defaults_false() {
        let plan = RenamePlan::new("test".to_string());
        assert!(!plan.is_copy);
    }

    #[test]
    fn test_is_copy_serde_default() {
        // Simulates deserializing old JSON without is_copy field
        let json = r#"{"entries":[],"template_pattern":"test","created_at":"2024-01-01"}"#;
        let plan: RenamePlan = serde_json::from_str(json).unwrap();
        assert!(!plan.is_copy);
    }
}
