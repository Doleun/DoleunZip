use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use eframe::egui;
use egui_extras::{Column, TableBuilder};

use crate::archive::{self, CompressOptions, CompressionLevel, Entry, Event, ZipTask};
use crate::settings::{Settings, ThemeMode};
use crate::{shell, theme, update, util, viewer};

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

struct RenameDialog {
    open: bool,
    index: Option<usize>,
    value: String,
    error: Option<String>,
}

impl Default for RenameDialog {
    fn default() -> Self {
        Self {
            open: false,
            index: None,
            value: String::new(),
            error: None,
        }
    }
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
    task: Option<TaskState>,
    queue: VecDeque<PathBuf>,
    auto_mode: bool,
    status: String,
    error: Option<String>,
    settings: Settings,
    settings_open: bool,
    compress: CompressDialog,
    rename: RenameDialog,
    password: PasswordDialog,
    archive_password: Option<String>,
    viewer: Option<viewer::Viewer>,
    viewer_focus: bool,
    update: update::UpdateController,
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
    ) -> Self {
        let settings = Settings::load();
        theme::apply(&cc.egui_ctx, settings.theme);

        let mut error = None;
        if settings.shell_menu {
            if let Ok(exe) = std::env::current_exe() {
                if let Err(register_error) = shell::register_all(&exe) {
                    error = Some(register_error);
                }
            }
        } else if let Err(register_error) = shell::unregister_all() {
            error = Some(register_error);
        }
        if settings.zip_association {
            if let Ok(exe) = std::env::current_exe() {
                if let Err(register_error) = shell::register_zip_association(&exe) {
                    if error.is_none() {
                        error = Some(register_error);
                    }
                }
            }
        } else if let Err(register_error) = shell::unregister_zip_association() {
            if error.is_none() {
                error = Some(register_error);
            }
        }

        let mut app = Self {
            archive: None,
            entries: Vec::new(),
            selected: None,
            task: None,
            queue: VecDeque::new(),
            auto_mode: false,
            status: String::new(),
            error,
            settings,
            settings_open: false,
            compress: CompressDialog::default(),
            rename: RenameDialog::default(),
            password: PasswordDialog::default(),
            archive_password: None,
            viewer: None,
            viewer_focus: false,
            update: update::UpdateController::default(),
            #[cfg(debug_assertions)]
            update_auto_triggered: false,
            delete_confirm: false,
        };

        if let Some(path) = initial {
            app.open_archive(&path);
        }

        if !extract_paths.is_empty() {
            app.queue = extract_paths.into();
            app.auto_mode = true;
            app.start_next_auto();
        } else if !compress_paths.is_empty() {
            app.open_compress_dialog(compress_paths);
        }

        if app.settings.update_check
            && update::update_due(app.settings.last_update_check)
            && update::auto_check_available()
        {
            app.settings.last_update_check = update::now_secs();
            app.settings.save();
            app.update
                .start_check(&cc.egui_ctx, egui::ViewportId::ROOT, false);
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
                self.archive_password = password.map(str::to_string);
                self.status.clear();
                self.error = None;
                self.password = PasswordDialog::default();
            }
            Err(error) => {
                self.archive = None;
                self.entries.clear();
                self.selected = None;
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
                self.error = None;
            }
            Err(error) => {
                self.entries.clear();
                self.selected = None;
                self.error = Some(error);
            }
        }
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

        let mut builder = egui::ViewportBuilder::default()
            .with_title(viewer.title())
            .with_inner_size([960.0, 720.0])
            .with_min_inner_size([420.0, 320.0]);
        if active {
            builder = builder.with_active(true);
        }
        let mut close = false;
        ui.ctx()
            .show_viewport_immediate(viewer::viewport_id(), builder, |ui, _class| {
                close = viewer.ui(ui);
            });

        if close {
            self.viewer = None;
        }
    }

    fn selected_indices(&self) -> Option<Vec<usize>> {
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
        let first = paths.first().cloned().unwrap_or_default();
        let name = first
            .file_stem()
            .or_else(|| first.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("압축파일")
            .to_string();
        let location = first
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));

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

        let destination = unique_zip_destination(&location, &name);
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
        });
        self.compress.open = false;
        self.compress.error = None;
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

    fn poll_task(&mut self, ctx: &egui::Context) {
        let mut done = None;

        if let Some(task) = &mut self.task {
            loop {
                match task.task.rx.try_recv() {
                    Ok(Event::Progress(progress)) => task.progress = progress,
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
                        }
                        TaskKind::Compress { dest } => {
                            let open_path = first_archive_part(dest);
                            self.status = format!("압축 완료: {}", open_path.display());
                            self.error = None;
                            self.open_archive(&open_path);
                        }
                    },
                    Err(error) if error == "취소됨" => {
                        cleanup_task(&task.kind);
                        self.status = "취소했습니다.".to_string();
                        self.error = None;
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
                            if self.auto_mode {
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
        self.rename = RenameDialog {
            open: true,
            index: Some(index),
            value: name,
            error: None,
        };
    }

    fn apply_rename(&mut self) -> bool {
        let Some(index) = self.rename.index else {
            return false;
        };
        let Some(entry) = self.entries.get(index) else {
            return false;
        };
        let new_leaf = self.rename.value.trim();
        if new_leaf.is_empty()
            || new_leaf.contains('/')
            || new_leaf.contains('\\')
            || new_leaf == ".."
        {
            self.rename.error = Some("파일 이름에는 경로를 넣을 수 없습니다.".to_string());
            return false;
        }

        let parent = entry
            .name
            .rsplit_once(['/', '\\'])
            .map(|(parent, _)| parent.to_string());
        let new_name = match parent {
            Some(parent) => format!("{parent}/{new_leaf}"),
            None => new_leaf.to_string(),
        };

        let Some(archive_path) = self.archive.clone() else {
            return false;
        };
        match archive::rename_entry(&archive_path, index, &new_name) {
            Ok(()) => {
                self.refresh_archive();
                self.status = "이름을 바꿨습니다.".to_string();
                self.rename = RenameDialog::default();
                true
            }
            Err(error) => {
                self.rename.error = Some(error);
                false
            }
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
        let mut delete_clicked = false;
        let mut rename_clicked = false;

        egui::Panel::top("toolbar")
            .exact_size(44.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::bg())
                    .inner_margin(egui::Margin::symmetric(12, 2)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    open_clicked = ui
                        .add_enabled(
                            self.task.is_none(),
                            egui::Button::new("열기").min_size(egui::vec2(64.0, 40.0)),
                        )
                        .clicked();

                    extract_clicked = ui
                        .add_enabled(
                            self.task.is_none() && self.archive.is_some(),
                            egui::Button::new("풀기").min_size(egui::vec2(64.0, 40.0)),
                        )
                        .clicked();

                    let edit_enabled =
                        self.task.is_none() && self.archive.is_some() && self.selected.is_some();
                    delete_clicked = ui
                        .add_enabled(
                            edit_enabled,
                            egui::Button::new("삭제").min_size(egui::vec2(64.0, 40.0)),
                        )
                        .clicked();
                    rename_clicked = ui
                        .add_enabled(
                            edit_enabled,
                            egui::Button::new("이름변경").min_size(egui::vec2(88.0, 40.0)),
                        )
                        .clicked();

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new("설정").min_size(egui::vec2(64.0, 40.0)))
                            .clicked()
                        {
                            self.settings_open = true;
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
        if delete_clicked {
            self.delete_confirm = true;
        }
        if rename_clicked {
            self.open_rename_dialog();
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let mut cancel_clicked = false;

        egui::Panel::bottom("status")
            .exact_size(44.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::bg())
                    .inner_margin(egui::Margin::symmetric(12, 2)),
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
                                .add(egui::Button::new("취소").min_size(egui::vec2(64.0, 40.0)))
                                .clicked()
                            {
                                cancel_clicked = true;
                            }
                            ui.add(
                                egui::ProgressBar::new(task.progress as f32 / 100.0)
                                    .desired_width(180.0)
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
        let dirs = self.entries.len() - files;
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

                if self.archive.is_none() {
                    self.empty_state(ui);
                    return;
                }

                let mut clicked = None;
                let mut double_clicked = None;
                TableBuilder::new(ui)
                    .striped(false)
                    .resizable(false)
                    .sense(egui::Sense::click())
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::remainder().at_least(220.0))
                    .column(Column::exact(90.0))
                    .column(Column::exact(90.0))
                    .column(Column::exact(110.0))
                    .header(30.0, |mut header| {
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
                        body.rows(30.0, self.entries.len(), |mut row| {
                            let index = row.index();
                            let entry = &self.entries[index];
                            row.set_selected(self.selected == Some(index));

                            row.col(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(entry.display_name())
                                            .font(theme::regular(13.0)),
                                    )
                                    .wrap_mode(egui::TextWrapMode::Truncate),
                                );
                            });
                            row.col(|ui| {
                                if !entry.is_dir {
                                    ui.label(
                                        egui::RichText::new(util::format_size(entry.size))
                                            .font(theme::regular(13.0)),
                                    );
                                }
                            });
                            row.col(|ui| {
                                if !entry.is_dir {
                                    let compressed = if entry.compressed_size == 0 && entry.size > 0
                                    {
                                        "-".to_string()
                                    } else {
                                        util::format_size(entry.compressed_size)
                                    };
                                    ui.label(
                                        egui::RichText::new(compressed).font(theme::regular(13.0)),
                                    );
                                }
                            });
                            row.col(|ui| {
                                ui.label(
                                    egui::RichText::new(&entry.modified)
                                        .font(theme::regular(12.0))
                                        .color(theme::text_muted()),
                                );
                            });

                            let response = row.response();
                            if response.clicked() {
                                clicked = Some(index);
                            }
                            if response.double_clicked() {
                                double_clicked = Some(index);
                            }
                        });
                    });

                if let Some(index) = clicked {
                    self.selected = Some(index);
                }
                if let Some(index) = double_clicked {
                    self.selected = Some(index);
                    let ctx = ui.ctx().clone();
                    self.open_viewer(index, &ctx);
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
            ui.label(theme::strong("ZIP 또는 7z 파일을 열어 주세요", 22.0));
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new("풀기는 이 창에서, 압축은 탐색기 우클릭으로")
                    .font(theme::regular(13.0))
                    .color(theme::text_muted()),
            );
            ui.add_space(18.0);
            open_clicked = ui
                .add(egui::Button::new("압축 파일 열기").min_size(egui::vec2(150.0, 40.0)))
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
            .collapsible(false)
            .resizable(false)
            .default_width(440.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(theme::strong("압축 파일 이름", 18.0));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.compress.name).desired_width(300.0),
                    );
                    ui.label(".zip");
                });

                ui.add_space(8.0);
                ui.label(theme::strong("위치", 18.0));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.compress.location)
                            .desired_width(300.0),
                    );
                    if ui.button("찾기").clicked() {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            self.compress.location = dir.to_string_lossy().to_string();
                        }
                    }
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("압축률");
                    egui::ComboBox::from_id_salt("compression_level")
                        .selected_text(level_label(self.compress.level))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.compress.level,
                                CompressionLevel::Store,
                                "저장 (압축 안 함)",
                            );
                            ui.selectable_value(
                                &mut self.compress.level,
                                CompressionLevel::Normal,
                                "보통",
                            );
                            ui.selectable_value(
                                &mut self.compress.level,
                                CompressionLevel::Max,
                                "최대",
                            );
                        });
                });

                ui.add_space(8.0);
                ui.checkbox(&mut self.compress.advanced, "고급 (암호·분할)");

                if self.compress.advanced {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("암호");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.compress.password)
                                .password(true)
                                .desired_width(240.0)
                                .hint_text("암호 없음"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("분할");
                        egui::ComboBox::from_id_salt("split_size")
                            .selected_text(split_label(self.compress.split_mb))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.compress.split_mb,
                                    None,
                                    "사용 안 함",
                                );
                                ui.selectable_value(&mut self.compress.split_mb, Some(10), "10 MB");
                                ui.selectable_value(&mut self.compress.split_mb, Some(50), "50 MB");
                                ui.selectable_value(
                                    &mut self.compress.split_mb,
                                    Some(100),
                                    "100 MB",
                                );
                                ui.selectable_value(
                                    &mut self.compress.split_mb,
                                    Some(500),
                                    "500 MB",
                                );
                                ui.selectable_value(
                                    &mut self.compress.split_mb,
                                    Some(1024),
                                    "1 GB",
                                );
                                ui.selectable_value(
                                    &mut self.compress.split_mb,
                                    Some(2048),
                                    "2 GB",
                                );
                            });
                    });
                }

                if let Some(error) = &self.compress.error {
                    ui.add_space(4.0);
                    ui.colored_label(theme::DANGER, error);
                }

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("취소").clicked() {
                        cancel = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new("압축").min_size(egui::vec2(72.0, 40.0)))
                            .clicked()
                        {
                            start = true;
                        }
                    });
                });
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
                                    .min_size(egui::vec2(72.0, 40.0)),
                            )
                            .clicked()
                        {
                            apply = true;
                        }
                    });
                });
            });

        self.password.open = open;
        if cancel {
            self.password = PasswordDialog::default();
            self.auto_mode = false;
            self.queue.clear();
            self.status = "취소했습니다.".to_string();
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

    fn rename_window(&mut self, ctx: &egui::Context) {
        if !self.rename.open {
            return;
        }

        let mut open = self.rename.open;
        let mut apply = false;
        let mut cancel = false;

        egui::Window::new("이름 변경")
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("새 파일 이름");
                ui.add(egui::TextEdit::singleline(&mut self.rename.value).desired_width(300.0));
                if let Some(error) = &self.rename.error {
                    ui.colored_label(theme::DANGER, error);
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("취소").clicked() {
                        cancel = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new("변경").min_size(egui::vec2(72.0, 40.0)))
                            .clicked()
                        {
                            apply = true;
                        }
                    });
                });
            });

        self.rename.open = open;
        if cancel {
            self.rename = RenameDialog::default();
        }
        if apply {
            self.apply_rename();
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
                            .add(egui::Button::new("삭제").min_size(egui::vec2(72.0, 40.0)))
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

        egui::Window::new("설정")
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(theme::strong("테마", 18.0));
                ui.add_space(6.0);
                let mut mode = self.settings.theme;
                egui::ComboBox::from_id_salt("theme_mode")
                    .selected_text(theme_label(mode))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut mode, ThemeMode::Light, "라이트");
                        ui.selectable_value(&mut mode, ThemeMode::Dark, "다크");
                    });
                if mode != self.settings.theme {
                    self.settings.theme = mode;
                    theme::set_mode(ctx, mode);
                    self.settings.save();
                }

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(theme::strong("탐색기", 18.0));
                ui.add_space(6.0);

                let mut shell_menu = self.settings.shell_menu;
                if ui
                    .checkbox(
                        &mut shell_menu,
                        "우클릭 메뉴 (여기에 풀기 · DoleunZip으로 압축)",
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
                if ui.checkbox(&mut association, ".zip 파일 연결").changed() {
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
                ui.label(theme::strong("업데이트", 18.0));
                ui.add_space(6.0);

                let mut update_check = self.settings.update_check;
                if ui
                    .checkbox(&mut update_check, "시작할 때 업데이트 확인")
                    .changed()
                {
                    self.settings.update_check = update_check;
                    self.settings.save();
                }

                ui.horizontal(|ui| {
                    let busy = self.update.is_checking() || self.update.is_downloading();
                    if ui
                        .add_enabled(!busy, egui::Button::new("지금 확인"))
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

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(theme::strong("정보", 18.0));
                ui.add_space(4.0);
                ui.label(theme::strong("DoleunZip", 18.0));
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
            });

        self.settings_open = open;
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_task(&ctx);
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
        self.rename_window(&ctx);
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

fn unique_zip_destination(location: &Path, name: &str) -> PathBuf {
    let base = location.join(format!("{name}.zip"));
    let first_part = PathBuf::from(format!("{}.001", base.display()));
    if !base.exists() && !first_part.exists() {
        return base;
    }

    for index in 2..10_000 {
        let candidate = location.join(format!("{name} ({index}).zip"));
        let part = PathBuf::from(format!("{}.001", candidate.display()));
        if !candidate.exists() && !part.exists() {
            return candidate;
        }
    }

    location.join(format!("{name} (새 파일).zip"))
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
