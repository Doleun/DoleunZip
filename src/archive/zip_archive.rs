use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use super::model::Entry;
use super::path_guard::safe_relative_path;

#[derive(Debug)]
pub enum Event {
    Progress(u8),
    Done(Result<(), String>),
}

pub struct ZipTask {
    pub rx: Receiver<Event>,
    cancel: Arc<AtomicBool>,
}

impl ZipTask {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

impl Drop for ZipTask {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub fn list(path: &Path) -> Result<Vec<Entry>, String> {
    let file =
        fs::File::open(path).map_err(|error| format!("ZIP 파일을 열지 못했습니다: {error}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|error| format!("ZIP을 읽지 못했습니다: {error}"))?;

    let mut entries = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let file = archive
            .by_index(index)
            .map_err(|error| format!("ZIP 항목을 읽지 못했습니다: {error}"))?;

        let name = decode_name(file.name_raw())
            .or_else(|| file.name().ok().map(|name| name.into_owned()))
            .unwrap_or_else(|| String::from_utf8_lossy(file.name_raw()).into_owned());

        entries.push(Entry {
            name,
            is_dir: file.is_dir(),
            size: file.size(),
            compressed_size: file.compressed_size(),
            modified: format_datetime(file.last_modified()),
        });
    }

    Ok(entries)
}

pub fn start_extract(
    archive: PathBuf,
    destination: PathBuf,
    selected: Option<Vec<usize>>,
) -> ZipTask {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_thread = cancel.clone();

    thread::spawn(move || {
        let result = extract_inner(
            &archive,
            &destination,
            selected.as_deref(),
            &cancel_thread,
            &tx,
        );
        let _ = tx.send(Event::Done(result));
    });

    ZipTask { rx, cancel }
}

fn extract_inner(
    archive_path: &Path,
    destination: &Path,
    selected: Option<&[usize]>,
    cancel: &AtomicBool,
    tx: &mpsc::Sender<Event>,
) -> Result<(), String> {
    let file = fs::File::open(archive_path)
        .map_err(|error| format!("ZIP 파일을 열지 못했습니다: {error}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|error| format!("ZIP을 읽지 못했습니다: {error}"))?;

    let indices: Vec<usize> = match selected {
        Some(indices) => indices
            .iter()
            .copied()
            .filter(|index| *index < archive.len())
            .collect(),
        None => (0..archive.len()).collect(),
    };

    // 먼저 모든 대상 경로를 검증한다. 하나라도 탈출 경로면 아무것도 풀지 않는다.
    let mut plan = Vec::with_capacity(indices.len());
    for index in indices {
        let entry = archive
            .by_index(index)
            .map_err(|error| format!("ZIP 항목을 읽지 못했습니다: {error}"))?;
        let name = decode_name(entry.name_raw())
            .or_else(|| entry.name().ok().map(|name| name.into_owned()))
            .unwrap_or_else(|| String::from_utf8_lossy(entry.name_raw()).into_owned());
        let Some(relative) = safe_relative_path(&name) else {
            return Err("경로 탈출 항목이 있어 압축을 풀지 않았습니다.".to_string());
        };
        if entry.encrypted() {
            return Err("암호가 걸린 ZIP은 다음 단계에서 지원합니다.".to_string());
        }
        plan.push((index, relative, entry.is_dir(), entry.size()));
    }

    fs::create_dir_all(destination)
        .map_err(|error| format!("풀 폴더를 만들지 못했습니다: {error}"))?;

    let total: u64 = plan
        .iter()
        .filter(|(_, _, is_dir, _)| !is_dir)
        .map(|(_, _, _, size)| *size)
        .sum();
    let mut processed = 0u64;
    let mut last_percent = 0u8;

    for (index, relative, is_dir, _) in plan {
        if cancel.load(Ordering::SeqCst) {
            return Err("취소됨".to_string());
        }

        let output = destination.join(&relative);
        if is_dir {
            fs::create_dir_all(&output)
                .map_err(|error| format!("폴더를 만들지 못했습니다: {error}"))?;
            continue;
        }

        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("폴더를 만들지 못했습니다: {error}"))?;
        }

        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("ZIP 항목을 읽지 못했습니다: {error}"))?;
        let mut out = fs::File::create(&output)
            .map_err(|error| format!("파일을 만들지 못했습니다: {error}"))?;

        let mut buffer = [0u8; 64 * 1024];
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err("취소됨".to_string());
            }
            let read = entry
                .read(&mut buffer)
                .map_err(|error| format!("ZIP 데이터를 읽지 못했습니다: {error}"))?;
            if read == 0 {
                break;
            }
            out.write_all(&buffer[..read])
                .map_err(|error| format!("파일을 쓰지 못했습니다: {error}"))?;
            processed += read as u64;
            let percent = if total == 0 {
                100
            } else {
                ((processed.saturating_mul(100) / total).min(100)) as u8
            };
            if percent != last_percent {
                last_percent = percent;
                let _ = tx.send(Event::Progress(percent));
            }
        }
    }

    let _ = tx.send(Event::Progress(100));
    Ok(())
}

fn decode_name(raw: &[u8]) -> Option<String> {
    if let Ok(text) = std::str::from_utf8(raw) {
        return Some(text.to_string());
    }

    // UTF-8 플래그가 없는 한국어 ZIP은 CP949(EUC-KR)로 저장된 경우가 많다.
    let (text, had_errors) = encoding_rs::EUC_KR.decode_without_bom_handling(raw);
    if !had_errors {
        Some(text.into_owned())
    } else {
        None
    }
}

fn format_datetime(datetime: Option<zip::DateTime>) -> String {
    match datetime {
        Some(datetime) => format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            datetime.year(),
            datetime.month(),
            datetime.day(),
            datetime.hour(),
            datetime.minute()
        ),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn temp_dir() -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "doleunzip-zip-test-{}-{unique}",
            std::process::id()
        ))
    }

    fn wait_for(task: &ZipTask) -> Result<(), String> {
        for _ in 0..600 {
            match task.rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Event::Progress(_)) => {}
                Ok(Event::Done(done)) => return done,
                Err(_) => {}
            }
        }
        Err("시간 초과".to_string())
    }

    fn make_zip(source: &Path, archive: &Path) {
        let file = fs::File::create(archive).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for entry in fs::read_dir(source).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if path.is_file() {
                writer.start_file(name, options).unwrap();
                let bytes = fs::read(&path).unwrap();
                writer.write_all(&bytes).unwrap();
            }
        }
        writer.finish().unwrap();
    }

    #[test]
    fn korean_round_trip() {
        let base = temp_dir();
        let source = base.join("src");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("한글 파일.txt"), "한글 내용").unwrap();
        fs::write(source.join("공백 있는 이름.txt"), "공백").unwrap();

        let archive = base.join("테스트.zip");
        make_zip(&source, &archive);

        let entries = list(&archive).unwrap();
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert!(names.contains(&"한글 파일.txt"), "{names:?}");

        let destination = base.join("out");
        let task = start_extract(archive, destination.clone(), None);
        wait_for(&task).unwrap();

        assert_eq!(
            fs::read(destination.join("한글 파일.txt")).unwrap(),
            "한글 내용".as_bytes()
        );
        assert_eq!(
            fs::read(destination.join("공백 있는 이름.txt")).unwrap(),
            "공백".as_bytes()
        );

        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn reads_cp949_names() {
        let archive = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("cp949.zip");
        let entries = list(&archive).unwrap();
        assert!(
            entries.iter().any(|entry| entry.name == "한글파일.txt"),
            "{entries:?}"
        );
    }

    #[test]
    fn rejects_path_traversal() {
        let base = temp_dir();
        fs::create_dir_all(&base).unwrap();
        let archive = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("traversal.zip");
        let destination = base.join("out");
        let task = start_extract(archive, destination.clone(), None);
        let result = wait_for(&task);
        assert!(result.is_err());
        assert!(!base.join("evil.txt").exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn cancel_stops_extraction() {
        let base = temp_dir();
        let source = base.join("src");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("big.bin"), vec![0u8; 64 * 1024 * 1024]).unwrap();

        let archive = base.join("big.zip");
        make_zip(&source, &archive);

        let destination = base.join("out");
        let task = start_extract(archive, destination, None);
        std::thread::sleep(Duration::from_millis(5));
        task.cancel();
        let result = wait_for(&task);
        assert_eq!(result.unwrap_err(), "취소됨");

        fs::remove_dir_all(base).unwrap();
    }
}
