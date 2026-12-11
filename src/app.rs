use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use eframe::egui;
use egui_extras::{Column, TableBuilder};

use crate::archive::{self, Entry, Event, ZipTask};
use crate::settings::Settings;
use crate::{shell, theme, util};

struct TaskState {
    task: ZipTask,
    dest: PathBuf,
    progress: u8,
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
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        initial: Option<PathBuf>,
        extract_paths: Vec<PathBuf>,
    ) -> Self {
        theme::apply(&cc.egui_ctx);

        let settings = Settings::load();
        let mut error = None;
        if settings.shell_menu {
            if let Ok(exe) = std::env::current_exe() {
                if let Err(register_error) = shell::register_zip_extract(&exe) {
                    error = Some(register_error);
                }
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
        };

        if let Some(path) = initial {
            app.open_archive(&path);
        }

        if !extract_paths.is_empty() {
            app.queue = extract_paths.into();
            app.auto_mode = true;
            app.start_next_auto();
        }

        app
    }

    fn open_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("ZIP 파일 열기")
            .add_filter("ZIP", &["zip"])
            .pick_file()
        else {
            return;
        };
        self.open_archive(&path);
    }

    fn open_archive(&mut self, path: &Path) {
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        if extension != "zip" {
            self.archive = None;
            self.entries.clear();
            self.selected = None;
            self.error = Some(match extension.as_str() {
                "7z" => "7z은 다음 단계(M4)에서 지원합니다.".to_string(),
                "rar" => "RAR은 1차에서 지원하지 않습니다.".to_string(),
                "" => "확장자가 없는 파일은 열 수 없습니다.".to_string(),
                other => format!(".{other} 형식은 지원하지 않습니다."),
            });
            return;
        }

        match archive::list(path) {
            Ok(entries) => {
                self.archive = Some(path.to_path_buf());
                self.entries = entries;
                self.selected = None;
                self.status.clear();
                self.error = None;
            }
            Err(error) => {
                self.archive = None;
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
        let Some(archive) = &self.archive else {
            return;
        };

        let destination = util::unique_extract_dir(archive);
        let selected = if selected_only {
            self.selected_indices()
        } else {
            None
        };

        let task = archive::start_extract(archive.clone(), destination.clone(), selected);
        self.task = Some(TaskState {
            task,
            dest: destination,
            progress: 0,
        });
        self.status.clear();
        self.error = None;
    }

    fn selected_indices(&self) -> Option<Vec<usize>> {
        let selected = self.selected?;
        let entry = self.entries.get(selected)?;
        if entry.is_dir {
            let prefix = format!("{}/", entry.name.trim_end_matches('/'));
            Some(
                self.entries
                    .iter()
                    .enumerate()
                    .filter(|(_, candidate)| {
                        candidate.name == entry.name || candidate.name.starts_with(&prefix)
                    })
                    .map(|(index, _)| index)
                    .collect(),
            )
        } else {
            Some(vec![selected])
        }
    }

    fn start_next_auto(&mut self) {
        let Some(path) = self.queue.pop_front() else {
            self.auto_mode = false;
            return;
        };

        self.open_archive(&path);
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
                        done = Some(Err("ZIP 작업과의 연결이 끊겼습니다.".to_string()));
                        break;
                    }
                }
            }
        }

        let had_done = done.is_some();
        if let Some(result) = done {
            if let Some(task) = self.task.take() {
                match result {
                    Ok(()) => {
                        self.status = format!("풀기 완료: {}", task.dest.display());
                        self.error = None;
                        if self.auto_mode {
                            self.start_next_auto();
                        }
                    }
                    Err(error) if error == "취소됨" => {
                        let _ = std::fs::remove_dir_all(&task.dest);
                        self.status = "취소했습니다.".to_string();
                        self.error = None;
                    }
                    Err(error) => {
                        let _ = std::fs::remove_dir_all(&task.dest);
                        self.status.clear();
                        self.error = Some(error);
                        if self.auto_mode {
                            self.start_next_auto();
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

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let mut open_clicked = false;
        let mut extract_clicked = false;

        egui::Panel::top("toolbar")
            .exact_size(44.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(12, 2)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    open_clicked = ui
                        .add_enabled(
                            self.task.is_none(),
                            egui::Button::new("열기").min_size(egui::vec2(72.0, 40.0)),
                        )
                        .clicked();

                    extract_clicked = ui
                        .add_enabled(
                            self.task.is_none() && self.archive.is_some(),
                            egui::Button::new("풀기").min_size(egui::vec2(72.0, 40.0)),
                        )
                        .clicked();

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new("설정").min_size(egui::vec2(72.0, 40.0)))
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
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let mut cancel_clicked = false;

        egui::Panel::bottom("status")
            .exact_size(44.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(12, 2)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let summary = self.summary();
                    if !summary.is_empty() {
                        ui.label(
                            egui::RichText::new(&summary)
                                .font(theme::regular(12.0))
                                .color(theme::TEXT_MUTED),
                        );
                    }

                    if !self.status.is_empty() {
                        if !summary.is_empty() {
                            ui.separator();
                        }
                        ui.label(
                            egui::RichText::new(&self.status)
                                .font(theme::regular(12.0))
                                .color(if self.status.starts_with("풀기 완료") {
                                    theme::SUCCESS
                                } else {
                                    theme::TEXT
                                }),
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
            .frame(egui::Frame::new().fill(theme::SURFACE))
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
                TableBuilder::new(ui)
                    .striped(false)
                    .resizable(false)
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
                                    ui.label(
                                        egui::RichText::new(util::format_size(
                                            entry.compressed_size,
                                        ))
                                        .font(theme::regular(13.0)),
                                    );
                                }
                            });
                            row.col(|ui| {
                                ui.label(
                                    egui::RichText::new(&entry.modified)
                                        .font(theme::regular(12.0))
                                        .color(theme::TEXT_MUTED),
                                );
                            });

                            if row.response().clicked() {
                                clicked = Some(index);
                            }
                        });
                    });

                if let Some(index) = clicked {
                    self.selected = Some(index);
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
            ui.label(theme::strong("ZIP 파일을 열어 주세요", 22.0));
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new("7z은 다음 단계에서 지원합니다")
                    .font(theme::regular(13.0))
                    .color(theme::TEXT_MUTED),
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
                ui.label(theme::strong("탐색기", 18.0));
                ui.add_space(6.0);

                let mut shell_menu = self.settings.shell_menu;
                if ui
                    .checkbox(&mut shell_menu, "우클릭 메뉴에 \"여기에 풀기\" 추가")
                    .changed()
                {
                    let result = if shell_menu {
                        std::env::current_exe()
                            .map_err(|error| format!("실행 파일 경로를 찾지 못했습니다: {error}"))
                            .and_then(|exe| shell::register_zip_extract(&exe))
                    } else {
                        shell::unregister_zip_extract()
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
                    .color(theme::TEXT_MUTED),
                );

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
                        .color(theme::TEXT_MUTED),
                );
            });

        self.settings_open = open;
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_task(&ctx);
        self.top_bar(ui);
        self.status_bar(ui);
        self.central(ui);
        self.settings_window(&ctx);
    }
}
