use std::collections::HashSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use sevenz_rust2::{ArchiveReader, Password};

use super::model::Entry;
use super::path_guard::safe_relative_path;
use super::zip_archive::{Event, ZipTask};

pub fn list(path: &Path, password: Option<&str>) -> Result<Vec<Entry>, String> {
    let reader =
        ArchiveReader::open(path, Password::new(password.unwrap_or(""))).map_err(map_error)?;
    let archive = reader.archive();

    let mut entries = Vec::with_capacity(archive.files.len());
    for (index, entry) in archive.files.iter().enumerate() {
        entries.push(Entry {
            name: entry.name.clone(),
            is_dir: entry.is_directory,
            size: entry.size,
            compressed_size: entry.compressed_size,
            modified: format_time(entry.last_modified_date, entry.has_last_modified_date),
            encrypted: archive.is_file_encrypted(index),
        });
    }

    Ok(entries)
}

pub fn start_extract(
    archive: PathBuf,
    destination: PathBuf,
    selected: Option<Vec<usize>>,
    password: Option<String>,
) -> ZipTask {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_thread = cancel.clone();

    thread::spawn(move || {
        let result = extract_inner(
            &archive,
            &destination,
            selected.as_deref(),
            password.as_deref(),
            &cancel_thread,
            &tx,
        );
        let _ = tx.send(Event::Done(result));
    });

    ZipTask::from_parts(rx, cancel)
}

fn extract_inner(
    archive_path: &Path,
    destination: &Path,
    selected: Option<&[usize]>,
    password: Option<&str>,
    cancel: &AtomicBool,
    tx: &mpsc::Sender<Event>,
) -> Result<(), String> {
    let mut reader = ArchiveReader::open(archive_path, Password::new(password.unwrap_or("")))
        .map_err(map_error)?;

    let selected_set = selected.map(|indices| indices.iter().copied().collect::<HashSet<_>>());
    let info = reader.archive();

    let mut total = 0u64;
    for (index, entry) in info.files.iter().enumerate() {
        if selected_set
            .as_ref()
            .is_none_or(|selected| selected.contains(&index))
        {
            if safe_relative_path(&entry.name).is_none() {
                return Err("경로 탈출 항목이 있어 압축을 풀지 않았습니다.".to_string());
            }
            if info.is_file_encrypted(index) && password.unwrap_or("").is_empty() {
                return Err("암호가 필요합니다.".to_string());
            }
            if !entry.is_directory {
                total = total.saturating_add(entry.size);
            }
        }
    }

    fs::create_dir_all(destination)
        .map_err(|error| format!("풀 폴더를 만들지 못했습니다: {error}"))?;

    let mut processed = 0u64;
    let mut last_percent = 0u8;
    let mut entry_index = 0usize;

    reader
        .for_each_entries(|entry, data| {
            let index = entry_index;
            entry_index += 1;

            if let Some(selected) = &selected_set {
                if !selected.contains(&index) {
                    return Ok(true);
                }
            }

            if cancel.load(Ordering::SeqCst) {
                return Err(sevenz_rust2::Error::from(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "취소됨",
                )));
            }

            let Some(relative) = safe_relative_path(&entry.name) else {
                return Err(sevenz_rust2::Error::from(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "경로 탈출 항목",
                )));
            };

            let output = destination.join(relative);
            let _ = tx.send(Event::Entry(entry.name.clone()));
            if entry.is_directory {
                fs::create_dir_all(&output)?;
                let _ = tx.send(Event::EntryProgress(100));
                return Ok(true);
            }

            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut file = fs::File::create(&output)?;
            let mut buffer = [0u8; 64 * 1024];
            let mut entry_processed = 0u64;
            let mut entry_percent_last = 0u8;
            loop {
                if cancel.load(Ordering::SeqCst) {
                    return Err(sevenz_rust2::Error::from(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "취소됨",
                    )));
                }
                let read = data.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                file.write_all(&buffer[..read])?;
                processed = processed.saturating_add(read as u64);
                let percent = if total == 0 {
                    100
                } else {
                    (processed.saturating_mul(100) / total).min(100) as u8
                };
                if percent != last_percent {
                    last_percent = percent;
                    let _ = tx.send(Event::Progress(percent));
                }

                entry_processed = entry_processed.saturating_add(read as u64);
                let entry_percent = if entry.size == 0 {
                    100
                } else {
                    (entry_processed.saturating_mul(100) / entry.size).min(100) as u8
                };
                if entry_percent != entry_percent_last {
                    entry_percent_last = entry_percent;
                    let _ = tx.send(Event::EntryProgress(entry_percent));
                }
            }
            let _ = tx.send(Event::EntryProgress(100));

            Ok(true)
        })
        .map_err(|error| {
            if cancel.load(Ordering::SeqCst) {
                "취소됨".to_string()
            } else {
                map_error(error)
            }
        })?;

    let _ = tx.send(Event::Progress(100));
    Ok(())
}

fn format_time(time: sevenz_rust2::NtTime, present: bool) -> String {
    if !present {
        return String::new();
    }
    let system: SystemTime = time.into();
    let local: chrono::DateTime<chrono::Local> = system.into();
    local.format("%Y-%m-%d %H:%M").to_string()
}

fn map_error(error: sevenz_rust2::Error) -> String {
    match error {
        sevenz_rust2::Error::PasswordRequired => "암호가 필요합니다.".to_string(),
        sevenz_rust2::Error::MaybeBadPassword(_) => "암호가 올바르지 않습니다.".to_string(),
        other => format!("7z을 읽지 못했습니다: {other}"),
    }
}

#[allow(dead_code)]
fn temp_path(prefix: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "doleunzip-{prefix}-{}-{unique}",
        std::process::id()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    use sevenz_rust2::encoder_options::AesEncoderOptions;
    use sevenz_rust2::{ArchiveEntry, ArchiveWriter, Password};

    fn make_7z(files: &[(&str, &str)], archive: &Path, password: Option<&str>) {
        let source = archive.parent().unwrap().join("src");
        fs::create_dir_all(&source).unwrap();

        let mut writer = ArchiveWriter::create(archive).unwrap();
        if let Some(password) = password {
            writer
                .set_content_methods(vec![AesEncoderOptions::new(Password::new(password)).into()]);
        }
        for (index, (name, content)) in files.iter().enumerate() {
            let file = source.join(format!("{index}.bin"));
            fs::write(&file, content).unwrap();
            let entry = ArchiveEntry::from_path(&file, (*name).to_string());
            writer
                .push_archive_entry(entry, Some(fs::File::open(&file).unwrap()))
                .unwrap();
        }
        writer.finish().unwrap();
    }

    fn wait_for(task: &ZipTask) -> Result<(), String> {
        for _ in 0..600 {
            match task.rx.recv_timeout(std::time::Duration::from_millis(100)) {
                Ok(Event::Progress(_)) | Ok(Event::Entry(_)) | Ok(Event::EntryProgress(_)) => {}
                Ok(Event::Done(done)) => return done,
                Err(_) => {}
            }
        }
        Err("시간 초과".to_string())
    }

    #[test]
    fn korean_round_trip() {
        let base = temp_path("sevenz-korean");
        fs::create_dir_all(&base).unwrap();
        let archive = base.join("한글.7z");
        make_7z(
            &[("보고서.txt", "보고서 내용"), ("사진/단체.jpg", "fake")],
            &archive,
            None,
        );

        let entries = list(&archive, None).unwrap();
        assert!(entries.iter().any(|entry| entry.name == "보고서.txt"));
        assert!(!entries[0].encrypted);

        let out = base.join("out");
        let task = start_extract(archive.clone(), out.clone(), None, None);
        wait_for(&task).unwrap();
        assert_eq!(
            fs::read_to_string(out.join("보고서.txt")).unwrap(),
            "보고서 내용"
        );

        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn password_round_trip() {
        let base = temp_path("sevenz-password");
        fs::create_dir_all(&base).unwrap();
        let archive = base.join("암호.7z");
        make_7z(&[("비밀.txt", "비밀 내용")], &archive, Some("한글암호"));

        assert!(list(&archive, None).is_err());

        let entries = list(&archive, Some("한글암호")).unwrap();
        assert!(entries[0].encrypted);

        let out = base.join("out");
        let task = start_extract(
            archive.clone(),
            out.clone(),
            None,
            Some("한글암호".to_string()),
        );
        wait_for(&task).unwrap();
        assert_eq!(
            fs::read_to_string(out.join("비밀.txt")).unwrap(),
            "비밀 내용"
        );

        let wrong = base.join("wrong");
        let task = start_extract(
            archive.clone(),
            wrong.clone(),
            None,
            Some("틀린암호".to_string()),
        );
        assert!(wait_for(&task).is_err());
        assert!(!wrong.join("비밀.txt").exists());

        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn selected_only() {
        let base = temp_path("sevenz-selected");
        fs::create_dir_all(&base).unwrap();
        let archive = base.join("선택.7z");
        make_7z(
            &[
                ("첫.txt", "first"),
                ("가운데.txt", "middle"),
                ("끝.txt", "last"),
            ],
            &archive,
            None,
        );

        let entries = list(&archive, None).unwrap();
        let index = entries
            .iter()
            .position(|entry| entry.name == "가운데.txt")
            .unwrap();

        let out = base.join("out");
        let task = start_extract(archive.clone(), out.clone(), Some(vec![index]), None);
        wait_for(&task).unwrap();
        assert_eq!(
            fs::read_to_string(out.join("가운데.txt")).unwrap(),
            "middle"
        );
        assert!(!out.join("첫.txt").exists());
        assert!(!out.join("끝.txt").exists());

        fs::remove_dir_all(base).unwrap();
    }
}
