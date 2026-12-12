use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_extras::{Column, TableBuilder};

use crate::archive::{self, CompressOptions, CompressionLevel, Entry, Event, ZipTask};
use crate::browse::{self, FolderTree};
use crate::headless;
use crate::instance;
use crate::settings::{Settings, ThemeMode};
use crate::{shell, theme, update, util, viewer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchMode {
    Normal,
    Extract,
    Compress,
    CompressNow,
}

enum TaskKind {
    Extract {
        dest: PathBuf,
        selected: Option<Vec<usize>>,
    },
    Compress {
        dest: PathBuf,
    },
}

struct TaskState {
    task: ZipTask,
    kind: TaskKind,
    progress: u8,
    entry_name: String,
    entry_progress: u8,
    started: Instant,
}

struct CompressDialog {
    open: bool,
    paths: Vec<PathBuf>,
    name: String,
    location: String,
    level: CompressionLevel,
    password: String,
    split_mb: Option<u64>,
    advanced: bool,
    error: Option<String>,
}

impl Default for CompressDialog {
    fn default() -> Self {
        Self {
            open: false,
            paths: Vec::new(),
            name: String::new(),
            location: String::new(),
            level: CompressionLevel::Normal,
            password: String::new(),
            split_mb: None,
            advanced: false,
            error: None,
        }
    }
}

struct InlineRename {
    entry_index: usize,
    text: String,
    focus_requested: bool,
    had_focus: bool,
}

enum ExtractScope {
    All,
    Selected(Vec<usize>),
    ViewImage(usize),
}

#[derive(Default)]
struct PasswordDialog {
    open: bool,
    password: String,
    error: Option<String>,
    scope: Option<ExtractScope>,
    open_path: Option<PathBuf>,
}

pub struct App {
    archive: Option<PathBuf>,
    entries: Vec<Entry>,
    selected: Option<usize>,
    selected_folder: Option<String>,
    current_folder: String,
    folder_tree: Option<FolderTree>,
    expanded: HashSet<String>,
    task: Option<TaskState>,
    queue: VecDeque<PathBuf>,
    batch: VecDeque<headless::BatchItem>,
    auto_mode: bool,
    compact: bool,
    compact_done: bool,
    close_at: Option<Instant>,
    centered: bool,
    mode: LaunchMode,
    status: String,
    error: Option<String>,
    settings: Settings,
    settings_open: bool,
    settings_info: bool,
    compress: CompressDialog,
    inline_rename: Option<InlineRename>,
    pending_rename: Option<(usize, Instant)>,
    password: PasswordDialog,
    archive_password: Option<String>,
    viewer: Option<viewer::Viewer>,
    viewer_focus: bool,
    update: update::UpdateController,
    instance_rx: Option<Receiver<instance::Command>>,
    #[cfg(debug_assertions)]
    update_auto_triggered: bool,
    delete_confirm: bool,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        initial: Option<PathBuf>,
        extract_paths: Vec<PathBuf>,
        compress_paths: Vec<PathBuf>,
        compress_now_paths: Vec<PathBuf>,
        instance: Option<instance::Instance>,
        mode: LaunchMode,
    ) -> Self {
        let settings = Settings::load();
        theme::apply(&cc.egui_ctx, settings.theme);
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
            if let Ok(handle) = cc.window_handle() {
                if let RawWindowHandle::Win32(win32) = handle.as_raw() {
                    crate::titlebar::set_main(
                        win32.hwnd.get(),
                        settings.theme == ThemeMode::Dark,
                    );
                }
            }
        }
        cc.egui_ctx
            .send_viewport_cmd(egui::ViewportCommand::Visible(true));
        let instance_rx = instance.map(|instance| {
            instance.set_context(&cc.egui_ctx);
            instance.into_rx()
        });

        let compact = mode != LaunchMode::Normal;
        let mut error = None;
        if !compact {
            if settings.shell_menu {
                if let Ok(exe) = std::env::current_exe() {
                    if let Err(register_error) = shell::register_all(&exe) {
                        error = Some(register_error);
                    }
                }
            }
            if settings.zip_association {
                if let Ok(exe) = std::env::current_exe() {
                    if let Err(register_error) = shell::register_zip_association(&exe) {
                        if error.is_none() {
                            error = Some(register_error);
                        }
                    }
                }
            }
        }

        let mut app = Self {
            archive: None,
            entries: Vec::new(),
            selected: None,
            selected_folder: None,
            current_folder: String::new(),
            folder_tree: None,
            expanded: HashSet::new(),
            task: None,
            queue: VecDeque::new(),
            batch: VecDeque::new(),
            auto_mode: false,
            compact,
            compact_done: false,
            close_at: None,
            centered: false,
            mode,
            status: String::new(),
            error,
            settings,
            settings_open: false,
            settings_info: false,
            compress: CompressDialog::default(),
            inline_rename: None,
            pending_rename: None,
            password: PasswordDialog::default(),
            archive_password: None,
            viewer: None,
            viewer_focus: false,
            update: update::UpdateController::default(),
            instance_rx,
            #[cfg(debug_assertions)]
            update_auto_triggered: false,
            delete_confirm: false,
        };

        match mode {
            LaunchMode::Normal => {
                if let Some(path) = initial {
                    app.open_archive(&path);
                }
                #[cfg(debug_assertions)]
                if let Some(folder) = std::env::var_os("DOLEUNZIP_OPEN_FOLDER") {
                    app.navigate_to(folder.to_string_lossy().to_string());
                }
                #[cfg(debug_assertions)]
                if let Some(target) = std::env::var_os("DOLEUNZIP_RENAME") {
                    let target = target.to_string_lossy().replace('\\', "/");
                    if let Some(index) = app.entries.iter().position(|entry| {
                        !entry.is_dir && normalize_name(&entry.name) == target
                    }) {
                        app.selected = Some(index);
                        app.start_inline_rename(index);
                    }
                }
                #[cfg(debug_assertions)]
                if std::env::var_os("DOLEUNZIP_OPEN_VIEWER").is_some() {
                    if let Some(index) = app
                        .entries
                        .iter()
                        .position(|entry| !entry.is_dir && viewer::is_image_name(&entry.name))
                    {
                        app.open_viewer(index, &cc.egui_ctx);
                    }
                }
            }
            LaunchMode::Extract => {
                if extract_paths.is_empty() {
                    app.error = Some("풀 압축 파일을 찾지 못했습니다.".to_string());
                } else {
                    app.queue = extract_paths.into();
                    app.auto_mode = true;
                    app.start_next_auto();
                }
            }
            LaunchMode::Compress => {
                if !compress_paths.is_empty() {
                    app.open_compress_dialog(compress_paths);
                }
            }
            LaunchMode::CompressNow => {
                if compress_now_paths.is_empty() {
                    app.error = Some("압축할 항목을 찾지 못했습니다.".to_string());
                } else {
                    app.start_compress_now(compress_now_paths);
                }
            }
        }

        if !compact
            && app.settings.update_check
            && update::update_due(app.settings.last_update_check)
            && update::auto_check_available()
        {
            app.settings.last_update_check = update::now_secs();
            app.settings.save();
            app.update
                .start_check(&cc.egui_ctx, egui::ViewportId::ROOT, false);
        }

        #[cfg(debug_assertions)]
        if std::env::var_os("DOLEUNZIP_OPEN_INFO").is_some() {
            app.settings_open = true;
            app.settings_info = true;
        } else if std::env::var_os("DOLEUNZIP_OPEN_SETTINGS").is_some() {
            app.settings_open = true;
            app.settings_info = false;
        }

        app
    }

    fn open_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("압축 파일 열기")
            .add_filter("압축 파일", &["zip", "001", "7z"])
            .pick_file()
        else {
            return;
        };
        self.open_archive(&path);
    }

    fn open_archive(&mut self, path: &Path) {
        self.open_archive_with_password(path, None);
    }

    fn open_archive_with_password(&mut self, path: &Path, password: Option<&str>) {
        self.viewer = None;
        self.viewer_focus = false;
        self.inline_rename = None;
        self.pending_rename = None;
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_split = extension == "001" && file_name.ends_with(".zip.001");

        if extension != "zip" && extension != "7z" && !is_split {
            self.archive = None;
            self.entries.clear();
            self.selected = None;
            self.selected_folder = None;
            self.current_folder.clear();
            self.folder_tree = None;
            self.expanded.clear();
            self.archive_password = None;
            self.error = Some(match extension.as_str() {
                "rar" => "RAR은 1차에서 지원하지 않습니다.".to_string(),
                "" => "확장자가 없는 파일은 열 수 없습니다.".to_string(),
                other => format!(".{other} 형식은 지원하지 않습니다."),
            });
            return;
        }

        match archive::list_with_password(path, password) {
            Ok(entries) => {
                self.archive = Some(path.to_path_buf());
                self.entries = entries;
                self.selected = None;
                self.selected_folder = None;
                self.current_folder.clear();
                self.rebuild_tree();
                self.archive_password = password.map(str::to_string);
                self.status.clear();
                self.error = None;
                self.password = PasswordDialog::default();
            }
            Err(error) => {
                self.archive = None;
                self.entries.clear();
                self.selected = None;
                self.selected_folder = None;
                self.current_folder.clear();
                self.folder_tree = None;
                self.expanded.clear();
                self.archive_password = None;
                if is_password_error(&error) {
                    self.password = PasswordDialog {
                        open: true,
                        password: String::new(),
                        error: if password.is_some() {
                            Some(error)
                        } else {
                            None
                        },
                        scope: None,
                        open_path: Some(path.to_path_buf()),
                    };
                } else {
                    self.error = Some(error);
                }
            }
        }
    }

    fn refresh_archive(&mut self) {
        self.viewer = None;
        self.viewer_focus = false;
        let Some(path) = self.archive.clone() else {
            return;
        };
        let password = self.archive_password.clone();
        match archive::list_with_password(&path, password.as_deref()) {
            Ok(entries) => {
                self.entries = entries;
                self.selected = None;
                self.selected_folder = None;
                self.rebuild_tree();
                self.error = None;
            }
            Err(error) => {
                self.entries.clear();
                self.selected = None;
                self.selected_folder = None;
                self.current_folder.clear();
                self.folder_tree = None;
                self.expanded.clear();
                self.error = Some(error);
            }
        }
    }

    fn rebuild_tree(&mut self) {
        let tree = FolderTree::build(&self.entries);
        if tree.find(&self.current_folder).is_none() {
            self.current_folder.clear();
        }
        self.folder_tree = Some(tree);
        self.expanded.clear();
        self.expanded
            .extend(browse::ancestors(&self.current_folder));
    }

    fn start_extract(&mut self, selected_only: bool) {
        if self.task.is_some() {
            return;
        }
        if self.archive.is_none() {
            return;
        }

        let selected = if selected_only {
            self.selected_indices()
        } else {
            None
        };

        let needs_password = match &selected {
            Some(indices) => indices.iter().any(|index| {
                self.entries
                    .get(*index)
                    .is_some_and(|entry| entry.encrypted)
            }),
            None => self.entries.iter().any(|entry| entry.encrypted),
        };

        let password = self.archive_password.clone();
        if needs_password && password.is_none() {
            let scope = match selected {
                Some(indices) => ExtractScope::Selected(indices),
                None => ExtractScope::All,
            };
            self.password = PasswordDialog {
                open: true,
                password: String::new(),
                error: None,
                scope: Some(scope),
                open_path: None,
            };
            return;
        }

        self.start_extract_with(selected, password);
    }

    fn start_extract_with(&mut self, selected: Option<Vec<usize>>, password: Option<String>) {
        if self.task.is_some() {
            return;
        }
        let Some(path) = &self.archive else {
            return;
        };

        let destination = util::unique_extract_dir(path);
        if password.is_some() {
            self.archive_password = password.clone();
        }
        let task = archive::start_extract(
            path.clone(),
            destination.clone(),
            selected.clone(),
            password,
        );
        self.task = Some(TaskState {
            task,
            kind: TaskKind::Extract {
                dest: destination,
                selected,
            },
            progress: 0,
            entry_name: String::new(),
            entry_progress: 0,
            started: Instant::now(),
        });
        self.status.clear();
        self.error = None;
    }

    fn open_viewer(&mut self, entry_index: usize, ctx: &egui::Context) {
        let Some(path) = self.archive.clone() else {
            return;
        };

        let images = viewer::image_entries(&self.entries);
        if images.is_empty() {
            self.error = Some("이 압축 파일에는 이미지가 없습니다.".to_string());
            return;
        }
        let Some(position) = images
            .iter()
            .position(|image| image.entry_index == entry_index)
        else {
            return;
        };

        let needs_password = self
            .entries
            .get(entry_index)
            .is_some_and(|entry| entry.encrypted)
            && self.archive_password.is_none();
        if needs_password {
            self.password = PasswordDialog {
                open: true,
                password: String::new(),
                error: None,
                scope: Some(ExtractScope::ViewImage(entry_index)),
                open_path: None,
            };
            return;
        }

        self.viewer = Some(viewer::Viewer::new(
            path,
            self.archive_password.clone(),
            images,
            position,
        ));
        self.viewer_focus = true;
        ctx.request_repaint();
    }

    fn show_viewer(&mut self, ui: &egui::Ui) {
        let active = self.viewer_focus;
        self.viewer_focus = false;

        let Some(viewer) = self.viewer.as_mut() else {
            return;
        };

        let title = viewer.title();
        let mut builder = egui::ViewportBuilder::default()
            .with_title(title.clone())
            .with_inner_size([960.0, 720.0])
            .with_min_inner_size([420.0, 320.0])
            .with_visible(false);
        if active {
            builder = builder.with_active(true);
        }
        let dark = theme::is_dark();
        let mut close = false;
        ui.ctx()
            .show_viewport_immediate(viewer::viewport_id(), builder, |ui, _class| {
                if active {
                    if let Some(hwnd) = crate::titlebar::find_window(&title) {
                        crate::titlebar::set_viewer(hwnd, dark);
                    }
                    ui.ctx().send_viewport_cmd_to(
                        viewer::viewport_id(),
                        egui::ViewportCommand::Visible(true),
                    );
                }
                close = viewer.ui(ui);
            });

        if close {
            self.viewer = None;
            crate::titlebar::clear_viewer();
        }
    }

    fn selected_indices(&self) -> Option<Vec<usize>> {
        if let Some(folder) = &self.selected_folder {
            let tree = self.folder_tree.as_ref()?;
            let indices = tree.entries_under(&self.entries, folder);
            return (!indices.is_empty()).then_some(indices);
        }
        let selected = self.selected?;
        let entry = self.entries.get(selected)?;
        if entry.is_dir {
            Some(
                self.entries
                    .iter()
                    .enumerate()
                    .filter(|(_, candidate)| entry.contains_path(&candidate.name))
                    .map(|(index, _)| index)
                    .collect(),
            )
        } else {
            Some(vec![selected])
        }
    }

    fn open_compress_dialog(&mut self, paths: Vec<PathBuf>) {
        let (name, location) = compress_defaults(&paths);

        self.compress = CompressDialog {
            open: true,
            paths,
            name,
            location: location.to_string_lossy().to_string(),
            level: CompressionLevel::Normal,
            password: String::new(),
            split_mb: None,
            advanced: false,
            error: None,
        };
        self.error = None;
        self.status.clear();
    }

    fn start_compress(&mut self) {
        let Some(paths) = (!self.compress.paths.is_empty()).then(|| self.compress.paths.clone())
        else {
            self.compress.error = Some("압축할 파일이나 폴더가 없습니다.".to_string());
            return;
        };

        let mut name = self.compress.name.trim().to_string();
        if name.to_ascii_lowercase().ends_with(".zip") {
            name.truncate(name.len() - 4);
            name = name.trim().to_string();
        }
        if name.is_empty() {
            self.compress.error = Some("압축 파일 이름을 입력해 주세요.".to_string());
            return;
        }
        if name.chars().any(|ch| {
            matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || ch.is_control()
        }) {
            self.compress.error = Some("이름에 사용할 수 없는 문자가 있습니다.".to_string());
            return;
        }

        let location = PathBuf::from(self.compress.location.trim());
        if !location.is_dir() {
            self.compress.error = Some("압축할 위치가 올바르지 않습니다.".to_string());
            return;
        }

        let destination = util::unique_zip_destination(&location, &name);
        let options = CompressOptions {
            password: (!self.compress.password.is_empty()).then(|| self.compress.password.clone()),
            split_mb: self.compress.split_mb,
            level: self.compress.level,
        };

        let task = archive::start_compress(paths, destination.clone(), options);
        self.task = Some(TaskState {
            task,
            kind: TaskKind::Compress { dest: destination },
            progress: 0,
            entry_name: String::new(),
            entry_progress: 0,
            started: Instant::now(),
        });
        self.compress.open = false;
        self.compress.error = None;
        self.status.clear();
        self.error = None;
    }

    fn start_compress_now(&mut self, paths: Vec<PathBuf>) {
        match headless::plan_batch(paths) {
            Ok(items) => {
                self.batch = items.into();
                self.start_next_batch();
            }
            Err(error) => {
                self.error = Some(error);
            }
        }
    }

    fn start_next_batch(&mut self) {
        let Some(item) = self.batch.pop_front() else {
            self.finish_compact("압축 완료");
            return;
        };

        let destination = item.destination.clone();
        let task = archive::start_compress(
            item.paths,
            destination.clone(),
            CompressOptions {
                password: None,
                split_mb: None,
                level: CompressionLevel::Normal,
            },
        );
        self.task = Some(TaskState {
            task,
            kind: TaskKind::Compress { dest: destination },
            progress: 0,
            entry_name: String::new(),
            entry_progress: 0,
            started: Instant::now(),
        });
        self.status.clear();
        self.error = None;
    }

    fn start_next_auto(&mut self) {
        let Some(path) = self.queue.pop_front() else {
            self.auto_mode = false;
            return;
        };

        self.open_archive(&path);
        if self.password.open {
            return;
        }
        if self.archive.is_some() {
            self.start_extract(false);
        } else if self.auto_mode {
            self.start_next_auto();
        }
    }

    fn cancel_task(&mut self) {
        if let Some(task) = &self.task {
            task.task.cancel();
            self.status = "취소하는 중...".to_string();
            self.auto_mode = false;
            self.queue.clear();
        }
    }

    fn finish_compact(&mut self, message: &str) {
        if self.compact_done {
            return;
        }
        self.compact_done = true;
        self.status = message.to_string();
        self.error = None;
        self.close_at = Some(Instant::now() + Duration::from_millis(1000));
    }

    fn poll_instance(&mut self) {
        let mut compress_paths = Vec::new();
        let mut extract_paths = Vec::new();
        let mut open_paths = Vec::new();

        if let Some(rx) = &self.instance_rx {
            while let Ok(command) = rx.try_recv() {
                match command {
                    instance::Command::Open(paths) => open_paths.extend(paths),
                    instance::Command::Extract(paths) => extract_paths.extend(paths),
                    instance::Command::Compress(paths) => compress_paths.extend(paths),
                }
            }
        }

        if !self.compact {
            if let Some(path) = open_paths.into_iter().find(|path| path.is_file()) {
                self.open_archive(&path);
            }
        }

        if !extract_paths.is_empty() {
            for path in extract_paths {
                if path.is_file() && !self.queue.contains(&path) {
                    self.queue.push_back(path);
                }
            }
            self.auto_mode = true;
            if self.task.is_none() {
                self.start_next_auto();
            }
        }

        if !compress_paths.is_empty() {
            if self.task.is_some() {
                self.error = Some("다른 작업이 끝난 뒤 압축해 주세요.".to_string());
                return;
            }
            let mut known: HashSet<PathBuf> = self.compress.paths.iter().cloned().collect();
            let mut fresh = Vec::new();
            for path in compress_paths {
                if path.exists() && known.insert(path.clone()) {
                    fresh.push(path);
                }
            }
            if self.compress.open {
                self.compress.paths.extend(fresh);
            } else if !fresh.is_empty() {
                self.open_compress_dialog(fresh);
            }
        }
    }

    fn poll_task(&mut self, ctx: &egui::Context) {
        let mut done = None;

        if let Some(task) = &mut self.task {
            loop {
                match task.task.rx.try_recv() {
                    Ok(Event::Progress(progress)) => task.progress = progress,
                    Ok(Event::Entry(name)) => {
                        task.entry_name = name;
                        task.entry_progress = 0;
                    }
                    Ok(Event::EntryProgress(progress)) => task.entry_progress = progress,
                    Ok(Event::Done(result)) => {
                        done = Some(result);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        done = Some(Err("압축 작업과의 연결이 끊겼습니다.".to_string()));
                        break;
                    }
                }
            }
        }

        let had_done = done.is_some();
        if let Some(result) = done {
            if let Some(task) = self.task.take() {
                match result {
                    Ok(()) => match &task.kind {
                        TaskKind::Extract { dest, .. } => {
                            self.status = format!("풀기 완료: {}", dest.display());
                            self.error = None;
                            if self.auto_mode {
                                self.start_next_auto();
                            }
                            if self.compact
                                && self.task.is_none()
                                && !self.password.open
                                && self.error.is_none()
                            {
                                self.finish_compact("풀기 완료");
                            }
                        }
                        TaskKind::Compress { dest } => {
                            if self.compact {
                                self.error = None;
                                if self.mode == LaunchMode::CompressNow && !self.batch.is_empty()
                                {
                                    self.start_next_batch();
                                } else {
                                    self.finish_compact("압축 완료");
                                }
                            } else {
                                let open_path = first_archive_part(dest);
                                self.status = format!("압축 완료: {}", open_path.display());
                                self.error = None;
                                self.open_archive(&open_path);
                            }
                        }
                    },
                    Err(error) if error == "취소됨" => {
                        cleanup_task(&task.kind);
                        self.status = "취소했습니다.".to_string();
                        self.error = None;
                        if self.compact {
                            self.close_at = Some(Instant::now());
                        }
                    }
                    Err(error) => {
                        cleanup_task(&task.kind);
                        self.status.clear();
                        let password_failed = matches!(&task.kind, TaskKind::Extract { .. })
                            && is_password_error(&error);
                        if password_failed && self.archive.is_some() {
                            let scope = match &task.kind {
                                TaskKind::Extract {
                                    selected: Some(indices),
                                    ..
                                } => ExtractScope::Selected(indices.clone()),
                                _ => ExtractScope::All,
                            };
                            self.archive_password = None;
                            self.password = PasswordDialog {
                                open: true,
                                password: String::new(),
                                error: Some(error),
                                scope: Some(scope),
                                open_path: None,
                            };
                        } else {
                            self.error = Some(error);
                            if self.auto_mode && !self.compact {
                                self.start_next_auto();
                            }
                        }
                    }
                }
            }
        }

        if self.task.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if had_done {
            ctx.request_repaint();
        }
    }

    fn open_rename_dialog(&mut self) {
        let Some(index) = self.selected else {
            return;
        };
        self.start_inline_rename(index);
    }

    fn start_inline_rename(&mut self, index: usize) {
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        if entry.is_dir {
            self.error = Some("폴더 이름 변경은 지원하지 않습니다.".to_string());
            return;
        }
        let name = entry
            .name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&entry.name)
            .to_string();
        self.inline_rename = Some(InlineRename {
            entry_index: index,
            text: name,
            focus_requested: true,
            had_focus: false,
        });
        self.pending_rename = None;
        self.error = None;
        self.status.clear();
    }

    fn commit_inline_rename(&mut self) {
        let Some(rename) = self.inline_rename.take() else {
            return;
        };
        let index = rename.entry_index;
        let new_leaf = rename.text.trim().to_string();
        if new_leaf.is_empty()
            || new_leaf.contains('/')
            || new_leaf.contains('\\')
            || new_leaf == ".."
        {
            self.error = Some("파일 이름에는 경로를 넣을 수 없습니다.".to_string());
            self.inline_rename = Some(InlineRename {
                entry_index: rename.entry_index,
                text: rename.text,
                focus_requested: true,
                had_focus: false,
            });
            return;
        }

        let Some(entry) = self.entries.get(index) else {
            return;
        };
        let parent = entry
            .name
            .rsplit_once(['/', '\\'])
            .map(|(parent, _)| parent.to_string());
        let new_name = match parent {
            Some(parent) => format!("{parent}/{new_leaf}"),
            None => new_leaf.clone(),
        };

        let Some(archive_path) = self.archive.clone() else {
            self.inline_rename = Some(InlineRename {
                entry_index: rename.entry_index,
                text: rename.text,
                focus_requested: true,
                had_focus: false,
            });
            return;
        };
        match archive::rename_entry(&archive_path, index, &new_name) {
            Ok(()) => {
                self.refresh_archive();
                if let Some(position) = self
                    .entries
                    .iter()
                    .position(|entry| normalize_name(&entry.name) == normalize_name(&new_name))
                {
                    self.selected = Some(position);
                }
                self.status = "이름을 바꿨습니다.".to_string();
                self.error = None;
            }
            Err(error) => {
                self.error = Some(error);
                self.inline_rename = Some(InlineRename {
                entry_index: rename.entry_index,
                text: rename.text,
                focus_requested: true,
                had_focus: false,
            });
            }
        }
    }

    fn cancel_inline_rename(&mut self) {
        self.inline_rename = None;
        self.pending_rename = None;
    }

    fn poll_pending_rename(&mut self, ctx: &egui::Context) {
        if self.inline_rename.is_some() {
            self.pending_rename = None;
            return;
        }
        if let Some((index, at)) = self.pending_rename {
            let now = Instant::now();
            if now >= at {
                self.pending_rename = None;
                self.start_inline_rename(index);
            } else {
                ctx.request_repaint_after(at - now);
            }
        }
    }

    fn dialog_open(&self) -> bool {
        self.settings_open || self.compress.open || self.password.open || self.delete_confirm
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        if escape {
            if self.inline_rename.is_some() {
                self.cancel_inline_rename();
            } else if self.viewer.is_none() && !self.dialog_open() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }

        if self.inline_rename.is_some() || self.dialog_open() {
            return;
        }

        if ctx.input(|input| input.key_pressed(egui::Key::F2)) {
            self.open_rename_dialog();
        }
        if ctx.input(|input| input.key_pressed(egui::Key::Delete))
            && self.task.is_none()
            && self.selected.is_some()
        {
            self.delete_confirm = true;
        }
    }

    fn delete_selected(&mut self) {
        let Some(index) = self.selected else {
            return;
        };
        let Some(archive_path) = self.archive.clone() else {
            return;
        };
        let indices = self.selected_indices().unwrap_or_else(|| vec![index]);

        match archive::delete_entries(&archive_path, &indices) {
            Ok(()) => {
                self.refresh_archive();
                self.status = "ZIP에서 삭제했습니다.".to_string();
                self.delete_confirm = false;
            }
            Err(error) => {
                self.error = Some(error);
                self.delete_confirm = false;
            }
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let mut open_clicked = false;
        let mut extract_clicked = false;
        let mut extract_all_clicked = false;
        let mut delete_clicked = false;
        let mut rename_clicked = false;
        let mut settings_clicked = false;
        let mut info_clicked = false;
        let mut quit_clicked = false;
        let mut up_clicked = false;
        let mut root_clicked = false;
        let mut refresh_clicked = false;

        egui::Panel::top("menu")
            .exact_size(34.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::bg())
                    .inner_margin(egui::Margin::symmetric(10, 4)),
            )
            .show(ui, |ui| {
                ui.style_mut()
                    .text_styles
                    .insert(egui::TextStyle::Button, theme::regular(13.0));
                ui.spacing_mut().button_padding = egui::vec2(10.0, 3.0);
                ui.spacing_mut().interact_size.y = 24.0;
                egui::MenuBar::new().ui(ui, |ui| {
                    ui.menu_button(
                        egui::RichText::new("파일").font(theme::regular(13.0)),
                        |ui| {
                        menu_style(ui);
                        if ui
                            .add_enabled(self.task.is_none(), egui::Button::new(egui::RichText::new("열기...").font(theme::regular(13.0))))
                            .clicked()
                        {
                            open_clicked = true;
                        }
                        ui.separator();
                        if ui
                            .add_enabled(
                                self.task.is_none()
                                    && self.archive.is_some()
                                    && (self.selected.is_some() || self.selected_folder.is_some()),
                                egui::Button::new(egui::RichText::new("풀기").font(theme::regular(13.0))),
                            )
                            .clicked()
                        {
                            extract_clicked = true;
                        }
                        if ui
                            .add_enabled(
                                self.task.is_none() && self.archive.is_some(),
                                egui::Button::new(egui::RichText::new("전체 풀기").font(theme::regular(13.0))),
                            )
                            .clicked()
                        {
                            extract_all_clicked = true;
                        }
                        ui.separator();
                        if ui.button(egui::RichText::new("설정...").font(theme::regular(13.0))).clicked() {
                            settings_clicked = true;
                        }
                        if ui.button(egui::RichText::new("종료").font(theme::regular(13.0))).clicked() {
                            quit_clicked = true;
                        }
                    });

                    ui.menu_button(
                        egui::RichText::new("편집").font(theme::regular(13.0)),
                        |ui| {
                        menu_style(ui);
                        let edit_enabled = self.task.is_none()
                            && self.archive.is_some()
                            && self.selected.is_some();
                        if ui
                            .add_enabled(edit_enabled, egui::Button::new(egui::RichText::new("삭제").font(theme::regular(13.0))))
                            .clicked()
                        {
                            delete_clicked = true;
                        }
                        if ui
                            .add_enabled(edit_enabled, egui::Button::new(egui::RichText::new("이름변경...").font(theme::regular(13.0))))
                            .clicked()
                        {
                            rename_clicked = true;
                        }
                    });

                    ui.menu_button(
                        egui::RichText::new("보기").font(theme::regular(13.0)),
                        |ui| {
                        menu_style(ui);
                        if ui
                            .add_enabled(
                                self.archive.is_some() && !self.current_folder.is_empty(),
                                egui::Button::new(egui::RichText::new("상위 폴더").font(theme::regular(13.0))),
                            )
                            .clicked()
                        {
                            up_clicked = true;
                        }
                        if ui
                            .add_enabled(
                                self.archive.is_some() && !self.current_folder.is_empty(),
                                egui::Button::new(egui::RichText::new("처음으로").font(theme::regular(13.0))),
                            )
                            .clicked()
                        {
                            root_clicked = true;
                        }
                        if ui
                            .add_enabled(self.archive.is_some(), egui::Button::new(egui::RichText::new("새로고침").font(theme::regular(13.0))))
                            .clicked()
                        {
                            refresh_clicked = true;
                        }
                    });

                    ui.menu_button(
                        egui::RichText::new("도움말").font(theme::regular(13.0)),
                        |ui| {
                        menu_style(ui);
                        if ui.button(egui::RichText::new("정보").font(theme::regular(13.0))).clicked() {
                            info_clicked = true;
                        }
                    });
                });
            });

        if open_clicked {
            self.open_dialog();
        }
        if extract_clicked {
            self.start_extract(true);
        }
        if extract_all_clicked {
            self.start_extract(false);
        }
        if delete_clicked {
            self.delete_confirm = true;
        }
        if rename_clicked {
            self.open_rename_dialog();
        }
        if settings_clicked {
            self.settings_open = true;
            self.settings_info = false;
        }
        if info_clicked {
            self.settings_open = true;
            self.settings_info = true;
        }
        if quit_clicked {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if up_clicked {
            let parent = browse::parent_path(&self.current_folder).to_string();
            self.navigate_to(parent);
        }
        if root_clicked {
            self.navigate_to(String::new());
        }
        if refresh_clicked {
            self.refresh_archive();
        }
    }

    fn navigate_to(&mut self, folder: String) {
        if let Some(tree) = &self.folder_tree {
            if tree.find(&folder).is_none() {
                return;
            }
        } else {
            return;
        }
        self.current_folder = folder;
        self.selected = None;
        self.selected_folder = None;
        self.inline_rename = None;
        self.pending_rename = None;
        self.expanded.clear();
        self.expanded
            .extend(browse::ancestors(&self.current_folder));
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let mut cancel_clicked = false;

        egui::Panel::bottom("status")
            .exact_size(34.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::bg())
                    .inner_margin(egui::Margin::symmetric(12, 4)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let summary = self.summary();
                    if !summary.is_empty() {
                        ui.label(
                            egui::RichText::new(&summary)
                                .font(theme::regular(12.0))
                                .color(theme::text_muted()),
                        );
                    }

                    if !self.status.is_empty() {
                        if !summary.is_empty() {
                            ui.separator();
                        }
                        ui.label(
                            egui::RichText::new(&self.status)
                                .font(theme::regular(12.0))
                                .color(
                                    if self.status.starts_with("풀기 완료")
                                        || self.status.starts_with("압축 완료")
                                    {
                                        theme::SUCCESS
                                    } else {
                                        theme::text()
                                    },
                                ),
                        );
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(task) = &self.task {
                            if ui
                                .add(egui::Button::new("취소").min_size(egui::vec2(60.0, 24.0)))
                                .clicked()
                            {
                                cancel_clicked = true;
                            }
                            ui.add(
                                egui::ProgressBar::new(task.progress as f32 / 100.0)
                                    .desired_width(160.0)
                                    .text(format!("{}%", task.progress)),
                            );
                        }
                    });
                });
            });

        if cancel_clicked {
            self.cancel_task();
        }
    }

    fn summary(&self) -> String {
        if self.archive.is_none() {
            return String::new();
        }
        let files = self.entries.iter().filter(|entry| !entry.is_dir).count();
        let dirs = self
            .folder_tree
            .as_ref()
            .map(|tree| tree.folder_count())
            .unwrap_or_else(|| self.entries.len().saturating_sub(files));
        let total: u64 = self
            .entries
            .iter()
            .filter(|entry| !entry.is_dir)
            .map(|entry| entry.size)
            .sum();
        format!(
            "{files}개 파일 · {dirs}개 폴더 · {}",
            util::format_size(total)
        )
    }

    fn central(&mut self, ui: &mut egui::Ui) {
        let mut clear_error = false;

        if self.archive.is_none() {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(theme::surface()))
                .show(ui, |ui| {
                    if let Some(error) = &self.error {
                        ui.horizontal(|ui| {
                            ui.colored_label(theme::DANGER, format!("오류: {error}"));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("닫기").clicked() {
                                        clear_error = true;
                                    }
                                },
                            );
                        });
                        ui.separator();
                    }
                    self.empty_state(ui);
                });
            if clear_error {
                self.error = None;
            }
            return;
        }

        let mut clicked_folder = None;
        egui::Panel::left("folder_tree")
            .resizable(true)
            .default_size(210.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::bg())
                    .inner_margin(egui::Margin::symmetric(8, 6)),
            )
            .show(ui, |ui| {
                ui.label(theme::strong("폴더", 13.0));
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().interact_size.y = 24.0;
                        ui.spacing_mut().item_spacing = egui::vec2(4.0, 1.0);
                        ui.spacing_mut().indent = 14.0;
                        if let Some(tree) = &self.folder_tree {
                            let root_label = self
                                .archive
                                .as_ref()
                                .and_then(|path| path.file_stem())
                                .and_then(|name| name.to_str())
                                .unwrap_or("압축 파일");
                            draw_folder_tree(
                                ui,
                                &tree.root,
                                root_label,
                                &mut self.expanded,
                                &self.current_folder,
                                &mut clicked_folder,
                            );
                        }
                    });
            });

        if let Some(folder) = clicked_folder {
            self.navigate_to(folder);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::surface()))
            .show(ui, |ui| {
                if let Some(error) = &self.error {
                    ui.horizontal(|ui| {
                        ui.colored_label(theme::DANGER, format!("오류: {error}"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("닫기").clicked() {
                                clear_error = true;
                            }
                        });
                    });
                    ui.separator();
                }

                let mut go_up = false;

                let rows = self
                    .folder_tree
                    .as_ref()
                    .map(|tree| tree.rows(&self.entries, &self.current_folder))
                    .unwrap_or_default();
                let show_parent = !self.current_folder.is_empty();

                if rows.is_empty() && self.current_folder.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(40.0);
                        ui.label(
                            egui::RichText::new("빈 폴더")
                                .font(theme::regular(13.0))
                                .color(theme::text_muted()),
                        );
                    });
                } else {
                    let mut clicked_entry = None;
                    let mut clicked_folder_row = None;
                    let mut enter_folder = None;
                    let mut open_image = None;

                    ui.style_mut().interaction.selectable_labels = false;

                    let rename_index = self.inline_rename.as_ref().map(|rename| rename.entry_index);
                    let mut rename_text = self
                        .inline_rename
                        .as_ref()
                        .map(|rename| rename.text.clone())
                        .unwrap_or_default();
                    let mut rename_focus = self
                        .inline_rename
                        .as_ref()
                        .is_some_and(|rename| rename.focus_requested);
                    let mut rename_had_focus = self
                        .inline_rename
                        .as_ref()
                        .is_some_and(|rename| rename.had_focus);
                    let mut commit_rename = false;
                    let mut pending_rename_click = None;

                    TableBuilder::new(ui)
                        .striped(false)
                        .resizable(false)
                        .sense(egui::Sense::click())
                        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                        .column(Column::remainder().at_least(220.0))
                        .column(Column::exact(90.0))
                        .column(Column::exact(90.0))
                        .column(Column::exact(110.0))
                        .header(26.0, |mut header| {
                            header.col(|ui| {
                                ui.label(theme::strong("이름", 13.0));
                            });
                            header.col(|ui| {
                                ui.label(theme::strong("크기", 13.0));
                            });
                            header.col(|ui| {
                                ui.label(theme::strong("압축 크기", 13.0));
                            });
                            header.col(|ui| {
                                ui.label(theme::strong("수정일", 13.0));
                            });
                        })
                        .body(|body| {
                            body.rows(24.0, rows.len() + usize::from(show_parent), |mut row| {
                                let index = row.index();
                                if show_parent && index == 0 {
                                    row.col(|ui| {
                                        let row_rect = ui.max_rect();
                                        let icon_center_y = row_rect.center().y;
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            draw_icon_at(ui, IconKind::Up, icon_center_y);
                                            ui.label(
                                                egui::RichText::new("..")
                                                    .font(theme::regular(13.0)),
                                            );
                                        });
                                    });
                                    row.col(|_| {});
                                    row.col(|_| {});
                                    row.col(|_| {});
                                    if row
                                        .response()
                                        .on_hover_text("두 번 클릭하여 상위 폴더로")
                                        .double_clicked()
                                    {
                                        go_up = true;
                                    }
                                    return;
                                }

                                let item = &rows[index - usize::from(show_parent)];
                                let selected = if item.is_dir {
                                    self.selected_folder.as_deref() == Some(item.path.as_str())
                                } else {
                                    self.selected == item.entry_index
                                };
                                row.set_selected(selected);

                                row.col(|ui| {
                                    let editing =
                                        rename_index.is_some() && rename_index == item.entry_index;
                                    let row_rect = ui.max_rect();
                                    let icon_center_y = row_rect.center().y;
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        draw_icon_at(
                                            ui,
                                            if item.is_dir {
                                                IconKind::Folder
                                            } else {
                                                IconKind::File
                                            },
                                            icon_center_y,
                                        );
                                        let name_left = ui.cursor().min.x;

                                        if editing {
                                            let edit_id = ui.make_persistent_id((
                                                "inline_rename",
                                                item.entry_index,
                                            ));
                                            let text_width = ui
                                                .painter()
                                                .layout_no_wrap(
                                                    rename_text.clone(),
                                                    theme::regular(13.0),
                                                    theme::text(),
                                                )
                                                .size()
                                                .x;
                                            let box_left = name_left - 4.0;
                                            let box_width = (text_width + 12.0).clamp(
                                                48.0,
                                                (row_rect.right() - box_left).max(48.0),
                                            );
                                            let edit_rect = egui::Rect::from_min_size(
                                                egui::pos2(box_left, row_rect.top()),
                                                egui::vec2(box_width, row_rect.height()),
                                            );
                                            let text_rect = egui::Rect::from_min_size(
                                                egui::pos2(box_left + 4.0, row_rect.top()),
                                                egui::vec2(
                                                    (box_width - 4.0).max(24.0),
                                                    row_rect.height(),
                                                ),
                                            );
                                            ui.spacing_mut().interact_size.y =
                                                row_rect.height();
                                            let painter = ui.painter();
                                            painter.rect_filled(
                                                edit_rect,
                                                egui::CornerRadius::same(2),
                                                theme::surface(),
                                            );
                                            painter.rect_stroke(
                                                edit_rect,
                                                egui::CornerRadius::same(2),
                                                egui::Stroke::new(1.0, theme::PRIMARY),
                                                egui::StrokeKind::Inside,
                                            );
                                            let response = ui.put(
                                                text_rect,
                                                egui::TextEdit::singleline(&mut rename_text)
                                                    .id(edit_id)
                                                    .font(theme::regular(13.0))
                                                    .margin(egui::Margin::same(0))
                                                    .align(egui::Align2::LEFT_CENTER)
                                                    .min_size(egui::vec2(
                                                        text_rect.width(),
                                                        row_rect.height(),
                                                    ))
                                                    .frame(egui::Frame::NONE),
                                            );
                                            if rename_focus {
                                                response.request_focus();
                                                if let Some(mut state) =
                                                    egui::text_edit::TextEditState::load(
                                                        ui.ctx(),
                                                        edit_id,
                                                    )
                                                {
                                                    state.cursor.set_char_range(Some(
                                                        egui::text::CCursorRange::two(
                                                            egui::text::CCursor::new(0),
                                                            egui::text::CCursor::new(
                                                                rename_text.chars().count(),
                                                            ),
                                                        ),
                                                    ));
                                                    state.store(ui.ctx(), edit_id);
                                                }
                                                rename_focus = false;
                                            }
                                            if response.has_focus() {
                                                rename_had_focus = true;
                                            }
                                            if rename_had_focus
                                                && (response.lost_focus()
                                                    || ui.input(|input| {
                                                        input.key_pressed(egui::Key::Enter)
                                                    }))
                                            {
                                                commit_rename = true;
                                            }
                                        } else {
                                            let name_rect = egui::Rect::from_min_max(
                                                egui::pos2(name_left, row_rect.top()),
                                                egui::pos2(
                                                    row_rect.right(),
                                                    row_rect.bottom(),
                                                ),
                                            );
                                            let response = ui.interact(
                                                name_rect,
                                                ui.id().with(("name", item.path.as_str())),
                                                egui::Sense::click(),
                                            );
                                            let galley = egui::WidgetText::from(
                                                egui::RichText::new(item.display_name())
                                                    .font(theme::regular(13.0)),
                                            )
                                            .into_galley(
                                                ui,
                                                Some(egui::TextWrapMode::Truncate),
                                                name_rect.width(),
                                                egui::TextStyle::Body,
                                            );
                                            let text_pos = egui::pos2(
                                                name_rect.left(),
                                                name_rect.center().y - galley.size().y / 2.0,
                                            );
                                            ui.painter().galley(
                                                text_pos,
                                                galley,
                                                theme::text(),
                                            );

                                            if response.clicked() {
                                                if item.is_dir {
                                                    clicked_folder_row =
                                                        Some(item.path.clone());
                                                } else {
                                                    if selected {
                                                        pending_rename_click =
                                                            item.entry_index;
                                                    }
                                                    clicked_entry = item.entry_index;
                                                }
                                            }
                                            if response.double_clicked() {
                                                if item.is_dir {
                                                    enter_folder =
                                                        Some(item.path.clone());
                                                } else if item.entry_index.is_some()
                                                    && viewer::is_image_name(&item.name)
                                                {
                                                    open_image = item.entry_index;
                                                }
                                                pending_rename_click = None;
                                            }
                                        }
                                    });
                                });
                                row.col(|ui| {
                                    ui.label(
                                        egui::RichText::new(item.size_text())
                                            .font(theme::regular(13.0)),
                                    );
                                });
                                row.col(|ui| {
                                    ui.label(
                                        egui::RichText::new(item.compressed_text())
                                            .font(theme::regular(13.0)),
                                    );
                                });
                                row.col(|ui| {
                                    ui.label(
                                        egui::RichText::new(&item.modified)
                                            .font(theme::regular(12.0))
                                            .color(theme::text_muted()),
                                    );
                                });

                                let response = row.response();
                                if response.clicked() {
                                    if item.is_dir {
                                        clicked_folder_row = Some(item.path.clone());
                                    } else {
                                        clicked_entry = item.entry_index;
                                    }
                                }
                                if response.double_clicked() {
                                    if item.is_dir {
                                        enter_folder = Some(item.path.clone());
                                    } else if item.entry_index.is_some()
                                        && viewer::is_image_name(&item.name)
                                    {
                                        open_image = item.entry_index;
                                    }
                                }
                            });
                        });

                    if commit_rename {
                        if let Some(rename) = &mut self.inline_rename {
                            rename.text = rename_text.clone();
                        }
                        self.commit_inline_rename();
                    } else if self.inline_rename.is_some() {
                        if let Some(rename) = &mut self.inline_rename {
                            rename.text = rename_text;
                            rename.focus_requested = rename_focus;
                            rename.had_focus = rename_had_focus;
                        }
                    } else if let Some(index) = pending_rename_click {
                        self.pending_rename =
                            Some((index, Instant::now() + Duration::from_millis(450)));
                    } else if ui.ctx().input(|input| input.pointer.any_click()) {
                        self.pending_rename = None;
                    }

                    if !commit_rename {
                        if open_image.is_some() || enter_folder.is_some() || go_up {
                            self.pending_rename = None;
                        }
                        if go_up {
                            let parent = browse::parent_path(&self.current_folder).to_string();
                            self.navigate_to(parent);
                        }
                        if let Some(index) = clicked_entry {
                            self.selected = Some(index);
                            self.selected_folder = None;
                        }
                        if let Some(folder) = clicked_folder_row {
                            self.selected = None;
                            self.selected_folder = Some(folder);
                        }
                        if let Some(folder) = enter_folder {
                            self.navigate_to(folder);
                        }
                        if let Some(index) = open_image {
                            self.selected = Some(index);
                            self.selected_folder = None;
                            let ctx = ui.ctx().clone();
                            self.open_viewer(index, &ctx);
                        }
                    }
                }
            });

        if clear_error {
            self.error = None;
        }
    }

    fn empty_state(&mut self, ui: &mut egui::Ui) {
        let mut open_clicked = false;
        ui.vertical_centered(|ui| {
            ui.add_space(90.0);
            ui.label(theme::strong("ZIP 또는 7z 파일을 열어 주세요", 18.0));
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new("풀기는 이 창에서, 압축은 탐색기 우클릭으로")
                    .font(theme::regular(13.0))
                    .color(theme::text_muted()),
            );
            ui.add_space(18.0);
            open_clicked = ui
                .add(egui::Button::new("압축 파일 열기").min_size(egui::vec2(150.0, 32.0)))
                .clicked();
        });

        if open_clicked {
            self.open_dialog();
        }
    }

    fn compress_window(&mut self, ctx: &egui::Context) {
        if !self.compress.open {
            return;
        }

        let mut open = self.compress.open;
        let mut start = false;
        let mut cancel = false;

        egui::Window::new("압축하기")
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .collapsible(false)
            .resizable(false)
            .default_width(440.0)
            .open(&mut open)
            .show(ctx, |ui| {
                let (form_start, form_cancel) = compress_form(ui, &mut self.compress);
                start = form_start;
                cancel = form_cancel;
            });

        self.compress.open = open;
        if cancel {
            self.compress.open = false;
        }
        if start {
            self.start_compress();
        }
    }

    fn password_window(&mut self, ctx: &egui::Context) {
        if !self.password.open {
            return;
        }

        let mut open = self.password.open;
        let mut apply = false;
        let mut cancel = false;
        let opening = self.password.open_path.is_some()
            || matches!(&self.password.scope, Some(ExtractScope::ViewImage(_)));

        egui::Window::new("암호 입력")
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .open(&mut open)
            .show(ctx, |ui| {
                if opening {
                    ui.label("암호가 걸린 7z입니다. 암호를 입력해 주세요.");
                } else {
                    ui.label("암호가 걸린 압축 파일입니다. 암호를 입력해 주세요.");
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.password.password)
                        .password(true)
                        .desired_width(300.0),
                );
                if let Some(error) = &self.password.error {
                    ui.colored_label(theme::DANGER, error);
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("취소").clicked() {
                        cancel = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(if opening { "열기" } else { "풀기" })
                                    .min_size(egui::vec2(72.0, 32.0)),
                            )
                            .clicked()
                        {
                            apply = true;
                        }
                    });
                });
            });

        self.password.open = open;
        if !open && self.compact {
            self.close_at = Some(Instant::now());
        }
        if cancel {
            self.password = PasswordDialog::default();
            self.auto_mode = false;
            self.queue.clear();
            self.status = "취소했습니다.".to_string();
            if self.compact {
                self.close_at = Some(Instant::now());
            }
        }
        if apply {
            if self.password.password.is_empty() {
                self.password.error = Some("암호를 입력해 주세요.".to_string());
            } else if let Some(path) = self.password.open_path.clone() {
                let password = self.password.password.clone();
                self.password = PasswordDialog::default();
                self.open_archive_with_password(&path, Some(&password));
                if self.auto_mode && self.archive.is_some() && !self.password.open {
                    self.start_extract(false);
                }
            } else if let Some(scope) = self.password.scope.take() {
                let password = self.password.password.clone();
                self.password = PasswordDialog::default();
                match scope {
                    ExtractScope::All => self.start_extract_with(None, Some(password)),
                    ExtractScope::Selected(indices) => {
                        self.start_extract_with(Some(indices), Some(password))
                    }
                    ExtractScope::ViewImage(entry_index) => {
                        self.archive_password = Some(password);
                        self.open_viewer(entry_index, ctx);
                    }
                }
            }
        }
    }

    fn delete_window(&mut self, ctx: &egui::Context) {
        if !self.delete_confirm {
            return;
        }

        let name = self
            .selected
            .and_then(|index| self.entries.get(index))
            .map(Entry::display_name)
            .unwrap_or_default();
        let mut open = self.delete_confirm;
        let mut apply = false;
        let mut cancel = false;

        egui::Window::new("ZIP에서 삭제")
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(format!("'{name}'을(를) ZIP에서 삭제할까요?"));
                ui.label(
                    egui::RichText::new("원본 ZIP 파일이 다시 작성됩니다.")
                        .font(theme::regular(13.0))
                        .color(theme::text_muted()),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("취소").clicked() {
                        cancel = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new("삭제").min_size(egui::vec2(72.0, 32.0)))
                            .clicked()
                        {
                            apply = true;
                        }
                    });
                });
            });

        self.delete_confirm = open;
        if cancel {
            self.delete_confirm = false;
        }
        if apply {
            self.delete_selected();
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }

        let mut open = self.settings_open;
        let title = if self.settings_info { "정보" } else { "설정" };

        egui::Window::new(title)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .open(&mut open)
            .show(ctx, |ui| {
                if self.settings_info {
                    ui.add_space(4.0);
                    ui.label(theme::strong("DoleunZip", 15.0));
                    ui.label(
                        egui::RichText::new(format!("VERSION {}", env!("CARGO_PKG_VERSION")))
                            .font(theme::regular(13.0)),
                    );
                    ui.hyperlink_to(
                        "https://github.com/Doleun/DoleunZip",
                        "https://github.com/Doleun/DoleunZip",
                    );
                    ui.label(
                        egui::RichText::new("Pretendard · SIL Open Font License 1.1")
                            .font(theme::regular(12.0))
                            .color(theme::text_muted()),
                    );
                } else {
                    ui.label(theme::strong("테마", 15.0));
                ui.add_space(6.0);
                let mut mode = self.settings.theme;
                egui::ComboBox::from_id_salt("theme_mode")
                    .selected_text(egui::RichText::new(theme_label(mode)).font(theme::regular(13.0)))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut mode, ThemeMode::Light, egui::RichText::new("라이트").font(theme::regular(13.0)));
                        ui.selectable_value(&mut mode, ThemeMode::Dark, egui::RichText::new("다크").font(theme::regular(13.0)));
                    });
                if mode != self.settings.theme {
                    self.settings.theme = mode;
                    theme::set_mode(ctx, mode);
                    self.settings.save();
                }

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(theme::strong("탐색기", 15.0));
                ui.add_space(6.0);

                let mut shell_menu = self.settings.shell_menu;
                if ui
                    .checkbox(
                        &mut shell_menu,
                        egui::RichText::new("우클릭 메뉴 (여기에 풀기 · DoleunZip으로 압축 · 폴더명으로 압축)").font(theme::regular(13.0)),
                    )
                    .changed()
                {
                    let result = if shell_menu {
                        std::env::current_exe()
                            .map_err(|error| format!("실행 파일 경로를 찾지 못했습니다: {error}"))
                            .and_then(|exe| shell::register_all(&exe))
                    } else {
                        shell::unregister_all()
                    };

                    match result {
                        Ok(()) => {
                            self.settings.shell_menu = shell_menu;
                            self.settings.save();
                        }
                        Err(error) => {
                            self.error = Some(error);
                        }
                    }
                }
                ui.label(
                    egui::RichText::new(if shell::is_registered() {
                        "현재 등록됨"
                    } else {
                        "현재 등록 안 됨"
                    })
                    .font(theme::regular(12.0))
                    .color(theme::text_muted()),
                );

                ui.add_space(8.0);
                let mut association = self.settings.zip_association;
                if ui.checkbox(&mut association, egui::RichText::new(".zip 파일 연결").font(theme::regular(13.0))).changed() {
                    let result = if association {
                        std::env::current_exe()
                            .map_err(|error| format!("실행 파일 경로를 찾지 못했습니다: {error}"))
                            .and_then(|exe| shell::register_zip_association(&exe))
                    } else {
                        shell::unregister_zip_association()
                    };

                    match result {
                        Ok(()) => {
                            self.settings.zip_association = association;
                            self.settings.save();
                        }
                        Err(error) => {
                            self.error = Some(error);
                        }
                    }
                }
                ui.label(
                    egui::RichText::new(if shell::is_zip_associated() {
                        "현재 연결됨"
                    } else {
                        "현재 연결 안 됨"
                    })
                    .font(theme::regular(12.0))
                    .color(theme::text_muted()),
                );

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(theme::strong("업데이트", 15.0));
                ui.add_space(6.0);

                let mut update_check = self.settings.update_check;
                if ui
                    .checkbox(&mut update_check, egui::RichText::new("시작할 때 업데이트 확인").font(theme::regular(13.0)))
                    .changed()
                {
                    self.settings.update_check = update_check;
                    self.settings.save();
                }

                ui.horizontal(|ui| {
                    let busy = self.update.is_checking() || self.update.is_downloading();
                    if ui
                        .add_enabled(!busy, egui::Button::new(egui::RichText::new("지금 확인").font(theme::regular(13.0))))
                        .clicked()
                    {
                        self.settings.last_update_check = update::now_secs();
                        self.settings.save();
                        self.update.start_check(ctx, egui::ViewportId::ROOT, true);
                    }
                    ui.label(
                        egui::RichText::new(format!("현재 버전 {}", env!("CARGO_PKG_VERSION")))
                            .font(theme::regular(13.0))
                            .color(theme::text_muted()),
                    );
                });

                if let Some(status) = self.update.settings_status() {
                    ui.label(
                        egui::RichText::new(status)
                            .font(theme::regular(12.0))
                            .color(theme::text_muted()),
                    );
                }
                if let Some(error) = self.update.error() {
                    ui.colored_label(theme::DANGER, error);
                }
            }
        });

        self.settings_open = open;
    }

    fn compact_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if !self.centered {
            if let Some(command) = egui::ViewportCommand::center_on_screen(ctx) {
                ctx.send_viewport_cmd(command);
                self.centered = true;
            }
        }

        if let Some(close_at) = self.close_at {
            let now = Instant::now();
            if now >= close_at {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            ctx.request_repaint_after(close_at - now);
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::bg())
                    .inner_margin(egui::Margin {
                        left: 18,
                        right: 18,
                        top: 16,
                        bottom: 20,
                    }),
            )
            .show(ui, |ui| {
                if self.mode == LaunchMode::Compress
                    && self.compress.open
                    && self.task.is_none()
                {
                    let (start, cancel) = compress_form(ui, &mut self.compress);
                    if cancel {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if start {
                        self.start_compress();
                    }
                    return;
                }

                self.compact_progress(ui, ctx);
            });

        self.password_window(ctx);
    }

    fn compact_progress(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut cancel = false;
        let mut close = false;

        let task_info = self.task.as_ref().map(|task| {
            let (verb, dest) = match &task.kind {
                TaskKind::Extract { dest, .. } => ("풀기", dest),
                TaskKind::Compress { dest } => ("압축", dest),
            };
            let target = dest
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_string)
                .unwrap_or_else(|| dest.display().to_string());
            let elapsed = task.started.elapsed();
            let total = estimate_total(elapsed, task.progress);
            (
                verb,
                target,
                task.progress,
                task.entry_progress,
                elapsed,
                total,
                task.entry_name.clone(),
            )
        });

        if let Some((verb, target, overall, entry, elapsed, total, entry_name)) = task_info {
            ui.horizontal(|ui| {
                ui.label(theme::strong(&format!("{verb} 중"), 15.0));
                ui.label(
                    egui::RichText::new(&target)
                        .font(theme::regular(14.0))
                        .color(theme::text()),
                );
            });
            ui.add_space(10.0);
            progress_rows(ui, overall, entry, elapsed, total);

            if !entry_name.is_empty() {
                ui.add_space(6.0);
                let label = egui::Label::new(
                    egui::RichText::new(&entry_name)
                        .font(theme::regular(12.0))
                        .color(theme::text_muted()),
                )
                .truncate();
                ui.add(label).on_hover_text(&entry_name);
            }

            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new("취소").min_size(egui::vec2(84.0, 30.0)))
                    .clicked()
                {
                    cancel = true;
                }
            });
        } else if let Some(error) = &self.error {
            ui.label(theme::strong("작업을 마치지 못했습니다", 15.0));
            ui.add_space(8.0);
            ui.colored_label(theme::DANGER, error);
            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new("닫기").min_size(egui::vec2(84.0, 30.0)))
                    .clicked()
                {
                    close = true;
                }
            });
        } else if self.compact_done {
            ui.label(theme::strong(&self.status, 15.0));
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("잠시 후 창이 닫힙니다.")
                    .font(theme::regular(12.0))
                    .color(theme::text_muted()),
            );
            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new("닫기").min_size(egui::vec2(84.0, 30.0)))
                    .clicked()
                {
                    close = true;
                }
            });
        } else {
            ui.label("준비 중...");
        }

        if cancel {
            self.cancel_task();
        }
        if close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        self.poll_pending_rename(&ctx);
        self.handle_shortcuts(&ctx);

        self.poll_task(&ctx);
        self.poll_instance();
        if self.compact {
            self.compact_ui(ui, &ctx);
            return;
        }
        self.update.poll();
        if self.update.take_retry() {
            self.update.retry_check(&ctx);
        }
        if self.update.is_downloading() {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
        #[cfg(debug_assertions)]
        if !self.update_auto_triggered
            && std::env::var_os("DOLEUNZIP_AUTO_UPDATE").is_some()
            && self.update.has_update()
        {
            self.update_auto_triggered = true;
            self.update.start_download_now(&ctx);
        }
        if let Some(path) = self.update.take_ready() {
            match update::launch_installer(&path) {
                Ok(()) => std::process::exit(0),
                Err(error) => self.update.set_error(error),
            }
        }
        self.top_bar(ui);
        self.status_bar(ui);
        self.central(ui);
        self.compress_window(&ctx);
        self.password_window(&ctx);
        self.delete_window(&ctx);
        self.settings_window(&ctx);
        self.update.window(&ctx);
        self.show_viewer(ui);
    }
}

fn is_password_error(error: &str) -> bool {
    error.contains("암호") || error.to_ascii_lowercase().contains("password")
}

fn theme_label(mode: ThemeMode) -> &'static str {
    match mode {
        ThemeMode::Light => "라이트",
        ThemeMode::Dark => "다크",
    }
}

#[derive(Clone, Copy)]
enum IconKind {
    Archive,
    Folder,
    File,
    Up,
}

fn draw_icon(ui: &mut egui::Ui, kind: IconKind) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
    paint_icon(ui.painter(), rect, kind);
}

/// 아이콘은 16x16 이지만, 가로 행 안에서 아이콘 상자가 행 중심보다
/// 아래에 놓이므로 행 중심선에 맞춰 그린다.
fn draw_icon_at(ui: &mut egui::Ui, kind: IconKind, center_y: f32) {
    let (slot, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
    let rect =
        egui::Rect::from_center_size(egui::pos2(slot.center().x, center_y), slot.size());
    paint_icon(ui.painter(), rect, kind);
}

fn paint_icon(painter: &egui::Painter, rect: egui::Rect, kind: IconKind) {
    let muted = theme::text_muted();
    let stroke = egui::Stroke::new(1.0, muted);
    let fill = theme::surface_2();
    let accent = theme::PRIMARY;

    match kind {
        IconKind::Folder => {
            let tab = egui::Rect::from_min_max(
                rect.min + egui::vec2(1.0, 1.0),
                rect.min + egui::vec2(8.0, 5.0),
            );
            let body = egui::Rect::from_min_max(
                rect.min + egui::vec2(1.0, 3.0),
                rect.max - egui::vec2(1.0, 1.0),
            );
            let tab_radius = egui::CornerRadius {
                nw: 2,
                ne: 2,
                sw: 0,
                se: 0,
            };
            painter.rect_filled(tab, tab_radius, theme::PRIMARY_SOFT);
            painter.rect_stroke(
                tab,
                tab_radius,
                egui::Stroke::new(1.0, accent),
                egui::StrokeKind::Inside,
            );
            painter.rect_filled(body, egui::CornerRadius::same(2), theme::PRIMARY_SOFT);
            painter.rect_stroke(
                body,
                egui::CornerRadius::same(2),
                egui::Stroke::new(1.0, accent),
                egui::StrokeKind::Inside,
            );
        }
        IconKind::File => {
            let page = egui::Rect::from_min_max(
                rect.min + egui::vec2(3.0, 1.0),
                rect.max - egui::vec2(3.0, 1.0),
            );
            painter.rect_filled(page, egui::CornerRadius::same(1), fill);
            painter.rect_stroke(
                page,
                egui::CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    egui::pos2(page.left() + 3.0, page.top() + 6.0),
                    egui::pos2(page.right() - 3.0, page.top() + 6.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(page.left() + 3.0, page.top() + 9.0),
                    egui::pos2(page.right() - 5.0, page.top() + 9.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(page.right() - 4.0, page.top()),
                    egui::pos2(page.right(), page.top() + 4.0),
                ],
                stroke,
            );
        }
        IconKind::Archive => {
            let box_rect = egui::Rect::from_min_max(
                rect.min + egui::vec2(2.0, 2.0),
                rect.max - egui::vec2(2.0, 2.0),
            );
            painter.rect_filled(box_rect, egui::CornerRadius::same(2), fill);
            painter.rect_stroke(
                box_rect,
                egui::CornerRadius::same(2),
                egui::Stroke::new(1.0, accent),
                egui::StrokeKind::Inside,
            );
            let x = box_rect.center().x;
            painter.line_segment(
                [
                    egui::pos2(x, box_rect.top() + 2.0),
                    egui::pos2(x, box_rect.bottom() - 2.0),
                ],
                egui::Stroke::new(1.0, accent),
            );
            for offset in [4.0, 7.0, 10.0] {
                painter.line_segment(
                    [
                        egui::pos2(x - 2.0, box_rect.top() + offset),
                        egui::pos2(x + 2.0, box_rect.top() + offset),
                    ],
                    egui::Stroke::new(1.0, accent),
                );
            }
        }
        IconKind::Up => {
            let center = rect.center();
            let top = rect.top() + 4.0;
            painter.line_segment(
                [
                    egui::pos2(center.x, rect.bottom() - 4.0),
                    egui::pos2(center.x, top),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(center.x - 4.0, top + 4.0),
                    egui::pos2(center.x, top),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(center.x + 4.0, top + 4.0),
                    egui::pos2(center.x, top),
                ],
                stroke,
            );
        }
    }
}

fn draw_folder_tree(
    ui: &mut egui::Ui,
    node: &browse::FolderNode,
    root_label: &str,
    expanded: &mut HashSet<String>,
    current: &str,
    clicked: &mut Option<String>,
) {
    if node.path.is_empty() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            draw_icon(ui, IconKind::Archive);
            if ui
                .selectable_label(
                    current.is_empty(),
                    egui::RichText::new(root_label).font(theme::regular(13.0)),
                )
                .clicked()
            {
                *clicked = Some(String::new());
            }
        });
        for child in &node.children {
            draw_folder_tree(ui, child, root_label, expanded, current, clicked);
        }
        return;
    }

    let has_children = !node.children.is_empty();
    let open = expanded.contains(&node.path);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let arrow = if has_children {
            if open { "▾" } else { "▸" }
        } else {
            " "
        };
        if ui
            .add_enabled(
                has_children,
                egui::Button::new(egui::RichText::new(arrow).size(11.0))
                    .frame(false)
                    .small(),
            )
            .clicked()
        {
            if open {
                expanded.remove(&node.path);
            } else {
                expanded.insert(node.path.clone());
            }
        }
        draw_icon(ui, IconKind::Folder);
        if ui
            .selectable_label(
                current == node.path,
                egui::RichText::new(&node.name).font(theme::regular(13.0)),
            )
            .clicked()
        {
            *clicked = Some(node.path.clone());
        }
    });

    if has_children && open {
        ui.indent(node.path.as_str(), |ui| {
            for child in &node.children {
                draw_folder_tree(ui, child, root_label, expanded, current, clicked);
            }
        });
    }
}

fn menu_style(ui: &mut egui::Ui) {
    ui.style_mut()
        .text_styles
        .insert(egui::TextStyle::Button, theme::regular(13.0));
    ui.set_min_width(180.0);
    ui.spacing_mut().button_padding = egui::vec2(10.0, 5.0);
    ui.spacing_mut().interact_size.y = 26.0;
}

fn normalize_name(name: &str) -> String {
    name.replace('\\', "/")
}

fn compress_defaults(paths: &[PathBuf]) -> (String, PathBuf) {
    if let [path] = paths {
        if path.is_dir() {
            if let (Some(name), Some(parent)) = (
                path.file_name().and_then(|name| name.to_str()),
                path.parent(),
            ) {
                return (name.to_string(), parent.to_path_buf());
            }
        }
    }

    let parent = common_parent_dir(paths);
    let name = parent
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .or_else(|| {
            paths
                .first()
                .and_then(|path| path.file_stem())
                .and_then(|name| name.to_str())
        })
        .unwrap_or("압축파일")
        .to_string();

    (name, parent)
}

fn common_parent_dir(paths: &[PathBuf]) -> PathBuf {
    let absolute = paths
        .iter()
        .map(|path| std::path::absolute(path).unwrap_or_else(|_| path.clone()))
        .collect::<Vec<_>>();

    let mut base = absolute
        .iter()
        .filter_map(|path| path.parent().map(Path::to_path_buf))
        .min_by_key(|path| path.components().count())
        .unwrap_or_else(|| PathBuf::from("."));

    while !absolute.iter().all(|path| path.starts_with(&base)) {
        if !base.pop() {
            break;
        }
    }

    base
}

fn compress_form(ui: &mut egui::Ui, dialog: &mut CompressDialog) -> (bool, bool) {
    let mut start = false;
    let mut cancel = false;

    let field_width = (ui.available_width() - 24.0).max(220.0);

    ui.label(theme::strong("압축 파일 이름", 13.0));
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut dialog.name)
                .desired_width((field_width - 40.0).max(180.0)),
        );
        ui.label(".zip");
    });

    ui.add_space(8.0);
    ui.label(theme::strong("위치", 13.0));
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut dialog.location)
                .desired_width((field_width - 76.0).max(160.0)),
        );
        if ui
            .add(egui::Button::new("찾기").min_size(egui::vec2(64.0, 28.0)))
            .clicked()
        {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                dialog.location = dir.to_string_lossy().to_string();
            }
        }
    });

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label("압축률");
        egui::ComboBox::from_id_salt("compression_level")
            .selected_text(level_label(dialog.level))
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut dialog.level,
                    CompressionLevel::Store,
                    "저장 (압축 안 함)",
                );
                ui.selectable_value(&mut dialog.level, CompressionLevel::Normal, "보통");
                ui.selectable_value(&mut dialog.level, CompressionLevel::Max, "최대");
            });
    });

    ui.add_space(8.0);
    ui.checkbox(&mut dialog.advanced, "고급 (암호·분할)");

    if dialog.advanced {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("암호");
            ui.add(
                egui::TextEdit::singleline(&mut dialog.password)
                    .password(true)
                    .desired_width(240.0)
                    .hint_text("암호 없음"),
            );
        });
        ui.horizontal(|ui| {
            ui.label("분할");
            egui::ComboBox::from_id_salt("split_size")
                .selected_text(split_label(dialog.split_mb))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut dialog.split_mb, None, "사용 안 함");
                    ui.selectable_value(&mut dialog.split_mb, Some(10), "10 MB");
                    ui.selectable_value(&mut dialog.split_mb, Some(50), "50 MB");
                    ui.selectable_value(&mut dialog.split_mb, Some(100), "100 MB");
                    ui.selectable_value(&mut dialog.split_mb, Some(500), "500 MB");
                    ui.selectable_value(&mut dialog.split_mb, Some(1024), "1 GB");
                    ui.selectable_value(&mut dialog.split_mb, Some(2048), "2 GB");
                });
        });
    }

    if let Some(error) = &dialog.error {
        ui.add_space(4.0);
        ui.colored_label(theme::DANGER, error);
    }

    ui.add_space(12.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if ui
            .add(egui::Button::new("압축").min_size(egui::vec2(84.0, 32.0)))
            .clicked()
        {
            start = true;
        }
        ui.add_space(6.0);
        if ui
            .add(egui::Button::new("취소").min_size(egui::vec2(84.0, 32.0)))
            .clicked()
        {
            cancel = true;
        }
    });

    (start, cancel)
}

fn estimate_total(elapsed: Duration, progress: u8) -> Duration {
    if progress == 0 {
        elapsed
    } else {
        elapsed.mul_f64(100.0 / f64::from(progress))
    }
}

fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn progress_rows(
    ui: &mut egui::Ui,
    overall: u8,
    entry: u8,
    elapsed: Duration,
    total: Duration,
) {
    let remaining = total.saturating_sub(elapsed);
    let width = ui.available_width();

    ui.horizontal(|ui| {
        ui.label(theme::strong(&format!("{overall}%"), 14.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(format!(
                    "{} / {}",
                    format_duration(elapsed),
                    format_duration(total)
                ))
                .font(theme::regular(12.0))
                .color(theme::text_muted()),
            );
        });
    });
    ui.add(
        egui::ProgressBar::new(f32::from(overall) / 100.0)
            .desired_width(width)
            .desired_height(18.0)
            .fill(theme::SUCCESS),
    );

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(theme::strong(&format!("{entry}%"), 14.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(format!("남은 시간 {}", format_duration(remaining)))
                    .font(theme::regular(12.0))
                    .color(theme::text_muted()),
            );
        });
    });
    ui.add(
        egui::ProgressBar::new(f32::from(entry) / 100.0)
            .desired_width(width)
            .desired_height(18.0)
            .fill(theme::SUCCESS),
    );
}

fn first_archive_part(dest: &Path) -> PathBuf {
    let part = PathBuf::from(format!("{}.001", dest.display()));
    if part.is_file() {
        part
    } else {
        dest.to_path_buf()
    }
}

fn cleanup_task(kind: &TaskKind) {
    match kind {
        TaskKind::Extract { dest, .. } => {
            let _ = std::fs::remove_dir_all(dest);
        }
        TaskKind::Compress { dest } => remove_archive_parts(dest),
    }
}

fn remove_archive_parts(dest: &Path) {
    let _ = std::fs::remove_file(dest);

    let Some(parent) = dest.parent() else {
        return;
    };
    let Some(name) = dest.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    let prefix = format!("{name}.");

    if let Ok(entries) = std::fs::read_dir(parent) {
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let file_name = file_name.to_string_lossy();
            if file_name.starts_with(&prefix) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

fn level_label(level: CompressionLevel) -> String {
    match level {
        CompressionLevel::Store => "저장 (압축 안 함)".to_string(),
        CompressionLevel::Normal => "보통".to_string(),
        CompressionLevel::Max => "최대".to_string(),
    }
}

fn split_label(value: Option<u64>) -> String {
    match value {
        None => "사용 안 함".to_string(),
        Some(mb) if mb >= 1024 => format!("{} GB", mb / 1024),
        Some(mb) => format!("{mb} MB"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn defaults_to_containing_folder_name() {
        let root = std::env::temp_dir().join(format!(
            "doleunzip-defaults-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let photos = root.join("Photos");
        fs::create_dir_all(&photos).unwrap();
        let first = photos.join("a.txt");
        let second = photos.join("b.txt");
        fs::write(&first, b"a").unwrap();
        fs::write(&second, b"b").unwrap();

        let (name, location) = compress_defaults(&[first.clone(), second]);
        assert_eq!(name, "Photos");
        assert_eq!(location, photos);

        let (name, location) = compress_defaults(&[photos.clone()]);
        assert_eq!(name, "Photos");
        assert_eq!(location, root);

        let (name, location) = compress_defaults(&[first]);
        assert_eq!(name, "Photos");
        assert_eq!(location, photos);

        let _ = fs::remove_dir_all(&root);
    }
}
