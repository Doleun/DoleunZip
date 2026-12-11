use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::archive::{self, CompressOptions, CompressionLevel, Event, ZipTask};
use crate::util::unique_zip_destination;

pub fn compress_now(paths: Vec<PathBuf>) -> Result<usize, String> {
    let mut seen = HashSet::new();
    let paths: Vec<PathBuf> = paths
        .into_iter()
        .filter(|path| path.exists() && seen.insert(path.clone()))
        .collect();
    if paths.is_empty() {
        return Err("압축할 폴더를 찾지 못했습니다.".to_string());
    }

    let mut completed = 0usize;
    let mut errors = Vec::new();

    for path in paths {
        match compress_one(&path) {
            Ok(()) => completed += 1,
            Err(error) => errors.push(format!("{}: {error}", path.display())),
        }
    }

    if errors.is_empty() {
        Ok(completed)
    } else {
        Err(errors.join("\n"))
    }
}

fn compress_one(path: &Path) -> Result<(), String> {
    let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
        return Err("이름을 찾지 못했습니다.".to_string());
    };
    let name = if path.is_dir() {
        file_name.to_string()
    } else {
        path.file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or(file_name)
            .to_string()
    };
    let location = path.parent().unwrap_or_else(|| Path::new("."));
    let destination = unique_zip_destination(location, &name);

    let task = archive::start_compress(
        vec![path.to_path_buf()],
        destination,
        CompressOptions {
            password: None,
            split_mb: None,
            level: CompressionLevel::Normal,
        },
    );
    wait_for(&task)
}

fn wait_for(task: &ZipTask) -> Result<(), String> {
    loop {
        match task.rx.recv() {
            Ok(Event::Progress(_)) => {}
            Ok(Event::Done(result)) => return result,
            Err(_) => return Err("압축 작업이 중단되었습니다.".to_string()),
        }
    }
}
