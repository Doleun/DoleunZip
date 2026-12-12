use std::fs;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use super::model::Entry;
use super::path_guard::safe_relative_path;

#[derive(Debug)]
pub enum Event {
    Progress(u8),
    Entry(String),
    EntryProgress(u8),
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

    pub(crate) fn from_parts(rx: Receiver<Event>, cancel: Arc<AtomicBool>) -> Self {
        Self { rx, cancel }
    }
}

impl Drop for ZipTask {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub fn list(path: &Path) -> Result<Vec<Entry>, String> {
    let (prepared, temp) = prepare_archive(path)?;
    let result = list_prepared(&prepared);
    if let Some(temp) = temp {
        let _ = fs::remove_file(temp);
    }
    result
}

/// Reads several files from a ZIP in one pass, opening split archives only once.
pub fn read_entries(
    path: &Path,
    targets: &[(usize, usize)],
    password: Option<&str>,
) -> Vec<(usize, Result<Vec<u8>, String>)> {
    let (prepared, temp) = match prepare_archive(path) {
        Ok(prepared) => prepared,
        Err(error) => {
            return targets
                .iter()
                .map(|(position, _)| (*position, Err(error.clone())))
                .collect();
        }
    };

    let opened = fs::File::open(&prepared)
        .map_err(|error| format!("ZIP 파일을 열지 못했습니다: {error}"))
        .and_then(|file| {
            zip::ZipArchive::new(file).map_err(|error| format!("ZIP을 읽지 못했습니다: {error}"))
        });

    let results = match opened {
        Ok(mut archive) => targets
            .iter()
            .map(|(position, index)| (*position, read_entry_in(&mut archive, *index, password)))
            .collect(),
        Err(error) => targets
            .iter()
            .map(|(position, _)| (*position, Err(error.clone())))
            .collect(),
    };

    if let Some(temp) = temp {
        let _ = fs::remove_file(temp);
    }
    results
}

fn read_entry_in(
    archive: &mut zip::ZipArchive<fs::File>,
    index: usize,
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    let mut entry = match password {
        Some(password) => archive
            .by_index_decrypt(index, password.as_bytes())
            .map_err(|error| format!("암호를 확인하지 못했습니다: {error}"))?,
        None => archive
            .by_index(index)
            .map_err(|error| format!("ZIP 항목을 읽지 못했습니다: {error}"))?,
    };

    let mut buffer = Vec::with_capacity(entry.size().min(32 * 1024 * 1024) as usize);
    entry
        .read_to_end(&mut buffer)
        .map_err(|error| format!("ZIP 데이터를 읽지 못했습니다: {error}"))?;
    Ok(buffer)
}

fn list_prepared(path: &Path) -> Result<Vec<Entry>, String> {
    let file =
        fs::File::open(path).map_err(|error| format!("ZIP 파일을 열지 못했습니다: {error}"))?;
    let archive =
        zip::ZipArchive::new(file).map_err(|error| format!("ZIP을 읽지 못했습니다: {error}"))?;

    let mut entries = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let file = archive
            .by_index_data(index)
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
            encrypted: file.encrypted(),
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
        let result = (|| {
            let (prepared, temp) = prepare_archive(&archive)?;
            let result = extract_inner(
                &prepared,
                &destination,
                selected.as_deref(),
                password.as_deref(),
                &cancel_thread,
                &tx,
            );
            if let Some(temp) = temp {
                let _ = fs::remove_file(temp);
            }
            result
        })();
        let _ = tx.send(Event::Done(result));
    });

    ZipTask { rx, cancel }
}

fn prepare_archive(path: &Path) -> Result<(PathBuf, Option<PathBuf>), String> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if extension == "zip" {
        return Ok((path.to_path_buf(), None));
    }

    if extension == "001"
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.to_ascii_lowercase().ends_with(".zip.001"))
    {
        let temp = join_split(path)?;
        return Ok((temp.clone(), Some(temp)));
    }

    Err("ZIP(.zip) 또는 분할 ZIP(.zip.001)만 열 수 있습니다.".to_string())
}

fn join_split(first: &Path) -> Result<PathBuf, String> {
    let base = first.with_extension("");
    let temp = temp_path("split");

    let result = (|| {
        let mut output = fs::File::create(&temp)
            .map_err(|error| format!("분할 ZIP 임시 파일을 만들지 못했습니다: {error}"))?;

        for index in 1.. {
            let part = if index == 1 {
                first.to_path_buf()
            } else {
                PathBuf::from(format!("{}.{index:03}", base.display()))
            };
            if !part.is_file() {
                if index == 1 {
                    return Err("분할 ZIP의 첫 조각을 찾지 못했습니다.".to_string());
                }
                break;
            }
            let mut input = fs::File::open(&part)
                .map_err(|error| format!("분할 조각을 열지 못했습니다: {error}"))?;
            io::copy(&mut input, &mut output)
                .map_err(|error| format!("분할 ZIP을 합치지 못했습니다: {error}"))?;
        }

        Ok(temp.clone())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn temp_path(prefix: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "doleunzip-{prefix}-{}-{unique}.zip",
        std::process::id()
    ))
}

fn extract_inner(
    archive_path: &Path,
    destination: &Path,
    selected: Option<&[usize]>,
    password: Option<&str>,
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
            .by_index_data(index)
            .map_err(|error| format!("ZIP 항목을 읽지 못했습니다: {error}"))?;
        let name = decode_name(entry.name_raw())
            .or_else(|| entry.name().ok().map(|name| name.into_owned()))
            .unwrap_or_else(|| String::from_utf8_lossy(entry.name_raw()).into_owned());
        let Some(relative) = safe_relative_path(&name) else {
            return Err("경로 탈출 항목이 있어 압축을 풀지 않았습니다.".to_string());
        };
        if entry.encrypted() && password.is_none() {
            return Err("암호가 필요합니다.".to_string());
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

    for (index, relative, is_dir, size) in plan {
        if cancel.load(Ordering::SeqCst) {
            return Err("취소됨".to_string());
        }

        let display_name = relative.to_string_lossy().replace('\\', "/");
        let _ = tx.send(Event::Entry(display_name));

        let output = destination.join(&relative);
        if is_dir {
            fs::create_dir_all(&output)
                .map_err(|error| format!("폴더를 만들지 못했습니다: {error}"))?;
            let _ = tx.send(Event::EntryProgress(100));
            continue;
        }

        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("폴더를 만들지 못했습니다: {error}"))?;
        }

        let mut entry = match password {
            Some(password) => archive
                .by_index_decrypt(index, password.as_bytes())
                .map_err(|error| format!("암호를 확인하지 못했습니다: {error}"))?,
            None => archive
                .by_index(index)
                .map_err(|error| format!("ZIP 항목을 읽지 못했습니다: {error}"))?,
        };
        let mut out = fs::File::create(&output)
            .map_err(|error| format!("파일을 만들지 못했습니다: {error}"))?;

        let mut buffer = [0u8; 64 * 1024];
        let mut entry_processed = 0u64;
        let mut entry_percent_last = 0u8;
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

            entry_processed += read as u64;
            let entry_percent = if size == 0 {
                100
            } else {
                ((entry_processed.saturating_mul(100) / size).min(100)) as u8
            };
            if entry_percent != entry_percent_last {
                entry_percent_last = entry_percent;
                let _ = tx.send(Event::EntryProgress(entry_percent));
            }
        }
        let _ = tx.send(Event::EntryProgress(100));
    }

    let _ = tx.send(Event::Progress(100));
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressionLevel {
    Store,
    Normal,
    Max,
}

#[derive(Debug, Clone)]
pub struct CompressOptions {
    pub password: Option<String>,
    pub split_mb: Option<u64>,
    pub level: CompressionLevel,
}

pub fn start_compress(
    paths: Vec<PathBuf>,
    destination: PathBuf,
    options: CompressOptions,
) -> ZipTask {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_thread = cancel.clone();

    thread::spawn(move || {
        let result = create_inner(&paths, &destination, &options, &cancel_thread, &tx);
        let _ = tx.send(Event::Done(result));
    });

    ZipTask { rx, cancel }
}

struct InputEntry {
    source: PathBuf,
    name: String,
    is_dir: bool,
    size: u64,
}

fn create_inner(
    paths: &[PathBuf],
    destination: &Path,
    options: &CompressOptions,
    cancel: &AtomicBool,
    tx: &mpsc::Sender<Event>,
) -> Result<(), String> {
    let base = common_parent(paths);
    let inputs = collect_inputs(paths, &base)?;
    let total: u64 = inputs
        .iter()
        .filter(|input| !input.is_dir)
        .map(|input| input.size)
        .sum();

    let split_writer = SplitWriter::new(destination, options.split_mb)
        .map_err(|error| format!("ZIP 파일을 만들지 못했습니다: {error}"))?;
    let mut writer = zip::ZipWriter::new_stream(split_writer);
    let password = options
        .password
        .as_deref()
        .filter(|value| !value.is_empty());
    let mut processed = 0u64;
    let mut last_percent = 0u8;

    for input in inputs {
        if cancel.load(Ordering::SeqCst) {
            return Err("취소됨".to_string());
        }

        let display_name = input.name.trim_end_matches('/').to_string();
        let _ = tx.send(Event::Entry(display_name));

        if input.is_dir {
            let mut options = zip::write::SimpleFileOptions::default();
            if let Ok(metadata) = fs::metadata(&input.source) {
                if let Some(datetime) = zip_datetime(&metadata) {
                    options = options.last_modified_time(datetime);
                }
            }
            writer
                .add_directory(input.name, options)
                .map_err(|error| format!("ZIP 폴더 항목을 쓰지 못했습니다: {error}"))?;
            let _ = tx.send(Event::EntryProgress(100));
            continue;
        }

        let metadata = fs::metadata(&input.source)
            .map_err(|error| format!("파일 정보를 읽지 못했습니다: {error}"))?;
        let mut file_options = zip::write::SimpleFileOptions::default()
            .compression_method(match options.level {
                CompressionLevel::Store => zip::CompressionMethod::Stored,
                CompressionLevel::Normal | CompressionLevel::Max => {
                    zip::CompressionMethod::Deflated
                }
            })
            .large_file(input.size >= 4 * 1024 * 1024 * 1024);

        if options.level != CompressionLevel::Store {
            let level = if options.level == CompressionLevel::Max {
                9
            } else {
                5
            };
            file_options = file_options.compression_level(Some(level));
        }
        if let Some(datetime) = zip_datetime(&metadata) {
            file_options = file_options.last_modified_time(datetime);
        }
        if let Some(password) = password {
            file_options = file_options.with_aes_encryption(zip::AesMode::Aes256, password);
        }

        writer
            .start_file(input.name, file_options)
            .map_err(|error| format!("ZIP 파일 항목을 시작하지 못했습니다: {error}"))?;

        let mut source = fs::File::open(&input.source)
            .map_err(|error| format!("파일을 열지 못했습니다: {error}"))?;
        let mut buffer = [0u8; 64 * 1024];
        let mut entry_processed = 0u64;
        let mut entry_percent_last = 0u8;
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err("취소됨".to_string());
            }
            let read = source
                .read(&mut buffer)
                .map_err(|error| format!("파일을 읽지 못했습니다: {error}"))?;
            if read == 0 {
                break;
            }
            writer
                .write_all(&buffer[..read])
                .map_err(|error| format!("ZIP에 쓰지 못했습니다: {error}"))?;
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

            entry_processed += read as u64;
            let entry_percent = if input.size == 0 {
                100
            } else {
                ((entry_processed.saturating_mul(100) / input.size).min(100)) as u8
            };
            if entry_percent != entry_percent_last {
                entry_percent_last = entry_percent;
                let _ = tx.send(Event::EntryProgress(entry_percent));
            }
        }
        let _ = tx.send(Event::EntryProgress(100));
    }

    let mut inner = writer
        .finish()
        .map_err(|error| format!("ZIP 마무리를 하지 못했습니다: {error}"))?;
    inner
        .flush()
        .map_err(|error| format!("ZIP 파일을 저장하지 못했습니다: {error}"))?;
    let _ = tx.send(Event::Progress(100));
    Ok(())
}

fn collect_inputs(paths: &[PathBuf], base: &Path) -> Result<Vec<InputEntry>, String> {
    let mut inputs = Vec::new();
    for path in paths {
        let absolute = absolute_path(path);
        let relative = absolute.strip_prefix(base).unwrap_or(&absolute);
        add_input(&absolute, relative, &mut inputs)?;
    }
    Ok(inputs)
}

fn add_input(source: &Path, relative: &Path, inputs: &mut Vec<InputEntry>) -> Result<(), String> {
    let mut name = relative.to_string_lossy().replace('\\', "/");
    if name.is_empty() {
        name = source
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("파일")
            .to_string();
    }

    if source.is_dir() {
        inputs.push(InputEntry {
            source: source.to_path_buf(),
            name: format!("{name}/"),
            is_dir: true,
            size: 0,
        });

        let mut children = fs::read_dir(source)
            .map_err(|error| format!("폴더를 읽지 못했습니다: {error}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("폴더 항목을 읽지 못했습니다: {error}"))?;
        children.sort_by_key(|entry| entry.file_name());

        for child in children {
            add_input(&child.path(), &relative.join(child.file_name()), inputs)?;
        }
    } else {
        let size = fs::metadata(source)
            .map_err(|error| format!("파일 정보를 읽지 못했습니다: {error}"))?
            .len();
        inputs.push(InputEntry {
            source: source.to_path_buf(),
            name,
            is_dir: false,
            size,
        });
    }

    Ok(())
}

fn absolute_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn common_parent(paths: &[PathBuf]) -> PathBuf {
    if paths.is_empty() {
        return std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    }

    let mut base = paths
        .iter()
        .map(|path| {
            let absolute = absolute_path(path);
            absolute
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| absolute.clone())
        })
        .min_by_key(|path| path.components().count())
        .unwrap_or_else(|| PathBuf::from("."));

    while !paths
        .iter()
        .all(|path| absolute_path(path).starts_with(&base))
    {
        if !base.pop() {
            break;
        }
    }

    base
}

fn zip_datetime(metadata: &fs::Metadata) -> Option<zip::DateTime> {
    let modified = metadata.modified().ok()?;
    let local: chrono::DateTime<chrono::Local> = modified.into();
    zip::DateTime::try_from(local.naive_local()).ok()
}

struct SplitWriter {
    base: PathBuf,
    part_size: Option<u64>,
    index: u32,
    current_size: u64,
    current: BufWriter<fs::File>,
}

impl SplitWriter {
    fn new(base: &Path, split_mb: Option<u64>) -> io::Result<Self> {
        let part_size = split_mb.filter(|mb| *mb > 0).map(|mb| mb * 1024 * 1024);
        let index = if part_size.is_some() { 1 } else { 0 };
        let path = part_path(base, index);
        let current = BufWriter::new(fs::File::create(path)?);
        Ok(Self {
            base: base.to_path_buf(),
            part_size,
            index,
            current_size: 0,
            current,
        })
    }

    fn rotate(&mut self) -> io::Result<()> {
        self.current.flush()?;
        self.index += 1;
        self.current_size = 0;
        self.current = BufWriter::new(fs::File::create(part_path(&self.base, self.index))?);
        Ok(())
    }
}

impl Write for SplitWriter {
    fn write(&mut self, mut buffer: &[u8]) -> io::Result<usize> {
        let original = buffer.len();
        while !buffer.is_empty() {
            if let Some(limit) = self.part_size {
                if self.current_size >= limit {
                    self.rotate()?;
                }
                let remaining = (limit - self.current_size) as usize;
                let take = buffer.len().min(remaining);
                self.current.write_all(&buffer[..take])?;
                self.current_size += take as u64;
                buffer = &buffer[take..];
            } else {
                self.current.write_all(buffer)?;
                self.current_size += buffer.len() as u64;
                break;
            }
        }
        Ok(original)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.current.flush()
    }
}

impl Drop for SplitWriter {
    fn drop(&mut self) {
        let _ = self.current.flush();
    }
}

fn part_path(base: &Path, index: u32) -> PathBuf {
    if index == 0 {
        base.to_path_buf()
    } else {
        PathBuf::from(format!("{}.{:03}", base.display(), index))
    }
}

pub fn delete_entries(archive: &Path, indices: &[usize]) -> Result<(), String> {
    rewrite(archive, indices, None)
}

pub fn rename_entry(archive: &Path, index: usize, new_name: &str) -> Result<(), String> {
    if safe_relative_path(new_name).is_none() {
        return Err("새 이름이 올바르지 않습니다.".to_string());
    }
    rewrite(archive, &[], Some((index, new_name)))
}

fn rewrite(archive: &Path, delete: &[usize], rename: Option<(usize, &str)>) -> Result<(), String> {
    let extension = archive
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if extension != "zip" {
        return Err("분할 ZIP은 내부 편집을 지원하지 않습니다.".to_string());
    }

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = archive.with_file_name(format!(
        ".doleunzip-tmp-{}-{unique}.zip",
        std::process::id()
    ));
    let backup = archive.with_file_name(format!(
        ".doleunzip-old-{}-{unique}.zip",
        std::process::id()
    ));

    let result = (|| {
        let input = fs::File::open(archive)
            .map_err(|error| format!("ZIP 파일을 열지 못했습니다: {error}"))?;
        let mut reader = zip::ZipArchive::new(input)
            .map_err(|error| format!("ZIP을 읽지 못했습니다: {error}"))?;
        let output = fs::File::create(&temp)
            .map_err(|error| format!("임시 ZIP을 만들지 못했습니다: {error}"))?;
        let mut writer = zip::ZipWriter::new(output);

        for index in 0..reader.len() {
            if delete.contains(&index) {
                continue;
            }
            let entry = reader
                .by_index(index)
                .map_err(|error| format!("ZIP 항목을 읽지 못했습니다: {error}"))?;

            if let Some((rename_index, new_name)) = rename {
                if index == rename_index {
                    writer
                        .raw_copy_file_rename(entry, new_name)
                        .map_err(|error| format!("이름을 바꾸지 못했습니다: {error}"))?;
                    continue;
                }
            }

            writer
                .raw_copy_file(entry)
                .map_err(|error| format!("ZIP 항목을 복사하지 못했습니다: {error}"))?;
        }

        writer
            .finish()
            .map_err(|error| format!("ZIP을 저장하지 못했습니다: {error}"))?;

        fs::rename(archive, &backup)
            .map_err(|error| format!("원본 ZIP을 백업하지 못했습니다: {error}"))?;
        match fs::rename(&temp, archive) {
            Ok(()) => {
                let _ = fs::remove_file(&backup);
                Ok(())
            }
            Err(error) => {
                let _ = fs::rename(&backup, archive);
                let _ = fs::remove_file(&temp);
                Err(format!("ZIP을 교체하지 못했습니다: {error}"))
            }
        }
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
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
                Ok(Event::Progress(_)) | Ok(Event::Entry(_)) | Ok(Event::EntryProgress(_)) => {}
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
        let task = start_extract(archive, destination.clone(), None, None);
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
        let task = start_extract(archive, destination.clone(), None, None);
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
        let task = start_extract(archive, destination, None, None);
        std::thread::sleep(Duration::from_millis(5));
        task.cancel();
        let result = wait_for(&task);
        assert_eq!(result.unwrap_err(), "취소됨");

        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn delete_and_rename_entries() {
        let base = temp_dir();
        let source = base.join("src");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("첫 번째.txt"), "first").unwrap();
        fs::write(source.join("두 번째.txt"), "second").unwrap();

        let archive = base.join("edit.zip");
        make_zip(&source, &archive);
        let entries = list(&archive).unwrap();
        let first_index = entries
            .iter()
            .position(|entry| entry.name == "첫 번째.txt")
            .unwrap();
        delete_entries(&archive, &[first_index]).unwrap();
        let entries = list(&archive).unwrap();
        assert!(!entries.iter().any(|entry| entry.name == "첫 번째.txt"));

        let second_index = entries
            .iter()
            .position(|entry| entry.name == "두 번째.txt")
            .unwrap();
        rename_entry(&archive, second_index, "새 이름.txt").unwrap();
        let entries = list(&archive).unwrap();
        assert!(entries.iter().any(|entry| entry.name == "새 이름.txt"));

        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    #[ignore = "4GB ZIP64 수동 검증 (디스크·시간 필요)"]
    fn zip64_round_trip() {
        let base = temp_dir();
        let source = base.join("src");
        fs::create_dir_all(&source).unwrap();
        let big = source.join("big.bin");
        let file = fs::File::create(&big).unwrap();
        file.set_len(4 * 1024 * 1024 * 1024 + 1024).unwrap();
        drop(file);

        let archive = base.join("big64.zip");
        let task = start_compress(
            vec![big.clone()],
            archive.clone(),
            CompressOptions {
                password: None,
                split_mb: None,
                level: CompressionLevel::Store,
            },
        );
        wait_for(&task).expect("zip64 compress");

        let entries = list(&archive).unwrap();
        assert_eq!(entries[0].size, 4 * 1024 * 1024 * 1024 + 1024);

        let out = base.join("out");
        let task = start_extract(archive, out.clone(), None, None);
        wait_for(&task).expect("zip64 extract");
        assert_eq!(
            fs::metadata(out.join("big.bin")).unwrap().len(),
            entries[0].size
        );

        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn compress_password_split_round_trip() {
        let base = temp_dir();
        let source = base.join("src");
        fs::create_dir_all(&source).unwrap();
        let text = source.join("한글 파일.txt");
        fs::write(&text, "암호와 분할 테스트").unwrap();
        let big = source.join("big.bin");
        fs::write(&big, vec![7u8; 2 * 1024 * 1024]).unwrap();

        let archive = base.join("결과.zip");
        let task = start_compress(
            vec![text, big],
            archive.clone(),
            CompressOptions {
                password: Some("비밀 123".to_string()),
                split_mb: Some(1),
                level: CompressionLevel::Normal,
            },
        );
        wait_for(&task).expect("compress ok");

        let first_part = PathBuf::from(format!("{}.001", archive.display()));
        assert!(first_part.is_file(), "첫 조각이 없다: {first_part:?}");
        assert!(!archive.is_file(), "분할인데 단일 zip이 생겼다");

        let entries = list(&first_part).expect("list split");
        assert!(
            entries.iter().any(|entry| entry.name == "한글 파일.txt"),
            "{entries:?}"
        );

        let out = base.join("out");
        let task = start_extract(
            first_part.clone(),
            out.clone(),
            None,
            Some("비밀 123".to_string()),
        );
        wait_for(&task).expect("extract encrypted split");
        assert_eq!(
            fs::read(out.join("한글 파일.txt")).unwrap(),
            "암호와 분할 테스트".as_bytes()
        );
        assert_eq!(
            fs::read(out.join("big.bin")).unwrap().len(),
            2 * 1024 * 1024
        );

        let wrong_out = base.join("wrong");
        let task = start_extract(first_part, wrong_out, None, Some("wrong".to_string()));
        assert!(wait_for(&task).is_err());

        fs::remove_dir_all(base).unwrap();
    }
}
