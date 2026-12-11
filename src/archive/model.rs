#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub compressed_size: u64,
    pub modified: String,
    pub encrypted: bool,
}

impl Entry {
    pub fn display_name(&self) -> String {
        if self.is_dir && !self.name.ends_with('\\') {
            format!("{}\\", self.name)
        } else {
            self.name.clone()
        }
    }

    pub fn contains_path(&self, candidate: &str) -> bool {
        let folder = self.name.trim_end_matches(['/', '\\']);
        let trimmed = candidate.trim_end_matches(['/', '\\']);
        trimmed == folder
            || candidate.starts_with(&format!("{folder}/"))
            || candidate.starts_with(&format!("{folder}\\"))
    }
}

#[cfg(test)]
mod tests {
    use super::Entry;

    fn entry(name: &str, is_dir: bool) -> Entry {
        Entry {
            name: name.to_string(),
            is_dir,
            size: 0,
            compressed_size: 0,
            modified: String::new(),
            encrypted: false,
        }
    }

    #[test]
    fn folder_matches_both_separators() {
        let folder = entry("사진", true);
        assert!(folder.contains_path("사진"));
        assert!(folder.contains_path("사진/"));
        assert!(folder.contains_path("사진\\"));
        assert!(folder.contains_path("사진/단체.jpg"));
        assert!(folder.contains_path("사진\\단체.jpg"));
        assert!(!folder.contains_path("사진들/단체.jpg"));
        assert!(!folder.contains_path("다른/사진.jpg"));
    }
}
