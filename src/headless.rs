use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use interprocess::local_socket::{GenericNamespaced, ListenerOptions, Stream, prelude::*};

use crate::archive::{self, CompressOptions, CompressionLevel, Event, ZipTask};
use crate::util::unique_zip_destination;

const COALESCE_SOCKET: &str = "doleunzip-compress-now-v1";
const COALESCE_QUIET: Duration = Duration::from_millis(600);
const COALESCE_MAX: Duration = Duration::from_secs(8);
const COALESCE_RETRY: Duration = Duration::from_millis(25);
const COALESCE_TRIES: usize = 120;

pub fn compress_now(paths: Vec<PathBuf>) -> Result<usize, String> {
    let paths = dedupe_existing(paths);
    if paths.is_empty() {
        return Err("압축할 항목을 찾지 못했습니다.".to_string());
    }

    match coalesce(paths)? {
        Some(paths) => compress_batch(paths),
        None => Ok(0),
    }
}

/// 탐색기는 다중 선택 시 파일마다 프로세스를 하나씩 띄운다.
/// 먼저 뜬 프로세스가 잠깐 기다리며 나머지 경로를 모아 하나의 ZIP으로 묶는다.
fn coalesce(paths: Vec<PathBuf>) -> Result<Option<Vec<PathBuf>>, String> {
    let name = COALESCE_SOCKET
        .to_ns_name::<GenericNamespaced>()
        .map_err(|error| format!("압축 모음 소켓 이름을 만들지 못했습니다: {error}"))?;

    for _ in 0..COALESCE_TRIES {
        if let Ok(stream) = Stream::connect(name.clone()) {
            if forward(stream, &paths) {
                return Ok(None);
            }
        }

        match ListenerOptions::new().name(name.clone()).create_sync() {
            Ok(listener) => return collect(listener, paths).map(Some),
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                thread::sleep(COALESCE_RETRY);
            }
            Err(error) => {
                return Err(format!("압축 모음 소켓을 만들지 못했습니다: {error}"));
            }
        }
    }

    Ok(Some(paths))
}

fn forward(stream: Stream, paths: &[PathBuf]) -> bool {
    let Ok(text) = serde_json::to_string(paths) else {
        return false;
    };

    let mut stream = stream;
    if stream.write_all(text.as_bytes()).is_err() || stream.write_all(b"\n").is_err() {
        return false;
    }

    let mut reader = BufReader::new(stream);
    let mut answer = String::new();
    reader.read_line(&mut answer).is_ok() && answer.trim() == "ok"
}

fn collect(
    listener: LocalSocketListener,
    mut paths: Vec<PathBuf>,
) -> Result<Vec<PathBuf>, String> {
    let accepting = Arc::new(AtomicBool::new(true));
    let (tx, rx) = mpsc::channel();
    let accept_flag = accepting.clone();

    thread::spawn(move || {
        for connection in listener.incoming().flatten() {
            let mut reader = BufReader::new(connection);
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() {
                continue;
            }

            let accepted = accept_flag.load(Ordering::SeqCst);
            let _ = reader
                .get_mut()
                .write_all(if accepted { b"ok\n" } else { b"no\n" });
            if !accepted {
                continue;
            }

            if let Ok(incoming) = serde_json::from_str::<Vec<PathBuf>>(line.trim()) {
                if tx.send(incoming).is_err() {
                    break;
                }
            }
        }
    });

    let started = Instant::now();
    loop {
        let remaining = COALESCE_MAX.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            break;
        }
        match rx.recv_timeout(COALESCE_QUIET.min(remaining)) {
            Ok(more) => paths.extend(more),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    accepting.store(false, Ordering::SeqCst);

    Ok(dedupe_existing(paths))
}

fn dedupe_existing(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    paths
        .into_iter()
        .filter(|path| path.exists())
        .filter(|path| seen.insert(path_key(path)))
        .collect()
}

fn path_key(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_ascii_lowercase()
}

fn compress_batch(paths: Vec<PathBuf>) -> Result<usize, String> {
    let mut groups: BTreeMap<String, (PathBuf, Vec<PathBuf>)> = BTreeMap::new();
    for path in paths {
        let parent = absolute_parent(&path);
        groups
            .entry(parent.to_string_lossy().to_ascii_lowercase())
            .or_insert_with(|| (parent, Vec::new()))
            .1
            .push(path);
    }

    let mut completed = 0usize;
    let mut errors = Vec::new();
    for (_, (parent, items)) in groups {
        let result = if items.len() == 1 {
            compress_one(&items[0])
        } else {
            compress_group(&parent, &items)
        };
        match result {
            Ok(()) => completed += 1,
            Err(error) => errors.push(format!("{}: {error}", parent.display())),
        }
    }

    if errors.is_empty() {
        Ok(completed)
    } else {
        Err(errors.join("\n"))
    }
}

fn absolute_parent(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    absolute.parent().map(Path::to_path_buf).unwrap_or(absolute)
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
    compress_to(vec![path.to_path_buf()], destination)
}

fn compress_group(parent: &Path, items: &[PathBuf]) -> Result<(), String> {
    let name = parent
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("선택한 항목");
    let destination = unique_zip_destination(parent, name);
    compress_to(items.to_vec(), destination)
}

fn compress_to(paths: Vec<PathBuf>, destination: PathBuf) -> Result<(), String> {
    let task = archive::start_compress(
        paths,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn groups_multiple_files_into_one_zip() {
        let root = std::env::temp_dir().join(format!(
            "doleunzip-headless-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let mut paths = Vec::new();
        for index in 0..3 {
            let path = root.join(format!("{index}.txt"));
            fs::write(&path, b"x").unwrap();
            paths.push(path);
        }

        let created = compress_batch(paths).unwrap();
        assert_eq!(created, 1);

        let folder_name = root.file_name().unwrap().to_string_lossy();
        let zip_path = root.join(format!("{folder_name}.zip"));
        assert!(zip_path.exists());

        let file = fs::File::open(&zip_path).unwrap();
        let archive = zip::ZipArchive::new(file).unwrap();
        assert_eq!(archive.len(), 3);

        let _ = fs::remove_dir_all(&root);
    }
}
