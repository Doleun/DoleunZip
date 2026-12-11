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
}
