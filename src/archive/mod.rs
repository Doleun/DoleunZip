mod model;
mod path_guard;
mod sevenz;
mod zip_archive;

use std::path::{Path, PathBuf};

pub use model::Entry;
pub use zip_archive::{CompressOptions, CompressionLevel, Event, ZipTask, start_compress};

pub fn list_with_password(path: &Path, password: Option<&str>) -> Result<Vec<Entry>, String> {
    match extension(path).as_str() {
        "7z" => sevenz::list(path, password),
        "zip" | "001" => zip_archive::list(path),
        "rar" => Err("RAR은 1차에서 지원하지 않습니다.".to_string()),
        other => Err(format!(".{other} 형식은 지원하지 않습니다.")),
    }
}

pub fn read_entries(
    archive: &Path,
    targets: &[(usize, usize)],
    password: Option<&str>,
) -> Vec<(usize, Result<Vec<u8>, String>)> {
    zip_archive::read_entries(archive, targets, password)
}

pub fn start_extract(
    archive: PathBuf,
    destination: PathBuf,
    selected: Option<Vec<usize>>,
    password: Option<String>,
) -> ZipTask {
    match extension(&archive).as_str() {
        "7z" => sevenz::start_extract(archive, destination, selected, password),
        _ => zip_archive::start_extract(archive, destination, selected, password),
    }
}

pub fn delete_entries(archive: &Path, indices: &[usize]) -> Result<(), String> {
    if extension(archive) != "zip" {
        return Err("내부 편집은 ZIP에서만 지원합니다.".to_string());
    }
    zip_archive::delete_entries(archive, indices)
}

pub fn rename_entry(archive: &Path, index: usize, new_name: &str) -> Result<(), String> {
    if extension(archive) != "zip" {
        return Err("내부 편집은 ZIP에서만 지원합니다.".to_string());
    }
    zip_archive::rename_entry(archive, index, new_name)
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}
