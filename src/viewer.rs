use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use image::imageops::FilterType;

use crate::archive::{self, Entry};
use crate::theme;

const CACHE_RADIUS: usize = 3;
const RESIZE_DELAY: Duration = Duration::from_millis(220);
const VIEWPORT_NAME: &str = "doleunzip-image-viewer";

pub fn viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of(VIEWPORT_NAME)
}

#[derive(Clone, Debug)]
pub struct ImageEntry {
    pub entry_index: usize,
    pub name: String,
}

pub fn is_image_name(name: &str) -> bool {
    matches!(
        extension(name).as_str(),
        "jpg" | "jpeg" | "jfif" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff"
    )
}

pub fn image_entries(entries: &[Entry]) -> Vec<ImageEntry> {
    let mut images: Vec<ImageEntry> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| !entry.is_dir && is_image_name(&entry.name))
        .map(|(index, entry)| ImageEntry {
            entry_index: index,
            name: entry.name.clone(),
        })
        .collect();

    images.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    images
}

fn extension(name: &str) -> String {
    name.rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SourceKind {
    Zip,
    SevenZ,
}

pub struct Viewer {
    archive: PathBuf,
    password: Option<String>,
    images: Vec<ImageEntry>,
    current: usize,
    kind: SourceKind,
    textures: HashMap<usize, egui::TextureHandle>,
    errors: HashMap<usize, String>,
    fatal: Option<String>,
    zip_loader: Option<ZipLoader>,
    stream: Option<StreamLoader>,
    generation: u64,
    serial: u64,
    last_size: [usize; 2],
    pending_size: [usize; 2],
    pending_since: Instant,
    scroll_accum: f32,
}

impl Viewer {
    pub fn new(
        archive: PathBuf,
        password: Option<String>,
        images: Vec<ImageEntry>,
        current: usize,
    ) -> Self {
        let kind = if archive
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("7z"))
        {
            SourceKind::SevenZ
        } else {
            SourceKind::Zip
        };

        Self {
            archive,
            password,
            images,
            current,
            kind,
            textures: HashMap::new(),
            errors: HashMap::new(),
            fatal: None,
            zip_loader: None,
            stream: None,
            generation: 0,
            serial: 0,
            last_size: [0, 0],
            pending_size: [0, 0],
            pending_since: Instant::now(),
            scroll_accum: 0.0,
        }
    }

    pub fn title(&self) -> String {
        self.images
            .get(self.current)
            .map(|image| {
                image
                    .name
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(&image.name)
                    .to_string()
            })
            .unwrap_or_else(|| "이미지 뷰어".to_string())
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) -> bool {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);

        if ui.input(|input| input.viewport().close_requested()) {
            return true;
        }

        let (left, right, escape, scroll) = ui.input(|input| {
            (
                input.key_pressed(egui::Key::ArrowLeft),
                input.key_pressed(egui::Key::ArrowRight),
                input.key_pressed(egui::Key::Escape),
                input.smooth_scroll_delta.y,
            )
        });

        if escape {
            return true;
        }
        if left {
            self.step(-1);
        }
        if right {
            self.step(1);
        }

        self.scroll_accum += scroll;
        if self.scroll_accum.abs() >= 30.0 {
            let direction = if self.scroll_accum > 0.0 { -1 } else { 1 };
            self.scroll_accum = 0.0;
            self.step(direction);
        }

        egui::Panel::bottom("viewer_status")
            .exact_size(44.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::bg())
                    .inner_margin(egui::Margin::symmetric(12, 2)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} / {}",
                            self.current + 1,
                            self.images.len().max(1)
                        ))
                        .font(theme::semibold(13.0)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new("← → · 휠로 넘기기")
                                .font(theme::regular(13.0))
                                .color(theme::text_muted()),
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::surface_2()))
            .show(ui, |ui| {
                self.ensure_loaded(&ctx, ui.available_size());
                self.draw(ui);
            });

        false
    }

    fn step(&mut self, direction: i32) {
        if self.images.is_empty() {
            return;
        }
        let next = self.current as i64 + direction as i64;
        self.current = next.clamp(0, self.images.len() as i64 - 1) as usize;
    }

    fn draw(&self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, theme::surface_2());

        if let Some(error) = &self.fatal {
            self.centered_message(ui, "이미지를 열 수 없습니다", error);
            return;
        }

        if let Some(error) = self.errors.get(&self.current) {
            self.centered_message(ui, "이미지를 표시할 수 없습니다", error);
            return;
        }

        if let Some(texture) = self.textures.get(&self.current) {
            let natural = texture.resolution_vec2() / ui.ctx().pixels_per_point();
            if natural.x > 0.0 && natural.y > 0.0 {
                let scale = (rect.width() / natural.x)
                    .min(rect.height() / natural.y)
                    .min(1.0);
                let size = natural * scale;
                let image_rect = egui::Rect::from_center_size(rect.center(), size);
                ui.painter().image(
                    texture.id(),
                    image_rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }
            return;
        }

        ui.vertical_centered(|ui| {
            ui.add_space(rect.height() * 0.35);
            ui.spinner();
            ui.label(
                egui::RichText::new("불러오는 중...")
                    .font(theme::regular(13.0))
                    .color(theme::text_muted()),
            );
        });
    }

    fn centered_message(&self, ui: &mut egui::Ui, title: &str, body: &str) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.max_rect().height() * 0.3);
            ui.label(theme::strong(title, 18.0));
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(body)
                    .font(theme::regular(13.0))
                    .color(theme::text_muted()),
            );
        });
    }

    fn ensure_loaded(&mut self, ctx: &egui::Context, available: egui::Vec2) {
        if self.images.is_empty() {
            return;
        }

        let pixels_per_point = ctx.pixels_per_point();
        let size = [
            (available.x.max(0.0) * pixels_per_point).round() as usize,
            (available.y.max(0.0) * pixels_per_point).round() as usize,
        ];
        if size[0] < 32 || size[1] < 32 {
            return;
        }

        if self.last_size == [0, 0] {
            self.last_size = size;
            self.pending_size = size;
        } else if size != self.last_size {
            if size != self.pending_size {
                self.pending_size = size;
                self.pending_since = Instant::now();
                return;
            }
            if self.pending_since.elapsed() < RESIZE_DELAY {
                return;
            }

            self.last_size = size;
            self.textures.clear();
            self.errors.clear();
            self.fatal = None;
            self.zip_loader = None;
            self.stream = None;
            self.generation += 1;
        } else {
            self.pending_size = size;
        }

        self.trim_cache();
        match self.kind {
            SourceKind::Zip => self.ensure_zip(ctx),
            SourceKind::SevenZ => self.ensure_sevenz(ctx),
        }
    }

    fn trim_cache(&mut self) {
        let start = self.current.saturating_sub(CACHE_RADIUS);
        let end = (self.current + CACHE_RADIUS).min(self.images.len() - 1);
        self.textures
            .retain(|position, _| *position >= start && *position <= end);
        self.errors
            .retain(|position, _| *position >= start && *position <= end);
    }

    fn ensure_zip(&mut self, ctx: &egui::Context) {
        if self.zip_loader.is_some() {
            return;
        }

        let start = self.current.saturating_sub(CACHE_RADIUS);
        let end = (self.current + CACHE_RADIUS).min(self.images.len() - 1);
        let mut targets = Vec::new();
        for position in start..=end {
            if self.textures.contains_key(&position) || self.errors.contains_key(&position) {
                continue;
            }
            targets.push((position, self.images[position].entry_index));
        }
        if targets.is_empty() {
            return;
        }
        targets.sort_by_key(|(position, _)| position.abs_diff(self.current));

        self.zip_loader = Some(ZipLoader::spawn(
            ctx.clone(),
            viewport_id(),
            self.generation,
            self.archive.clone(),
            self.password.clone(),
            targets,
            self.last_size,
        ));
    }

    fn ensure_sevenz(&mut self, ctx: &egui::Context) {
        let restart = match &self.stream {
            None => true,
            Some(stream) => {
                self.current < stream.start_position
                    || (stream.finished
                        && !self.textures.contains_key(&self.current)
                        && !self.errors.contains_key(&self.current))
            }
        };

        if restart {
            self.stream = None;
            self.generation += 1;
            let start_position = self.current.saturating_sub(CACHE_RADIUS);
            let window_end = (self.current + CACHE_RADIUS).min(self.images.len() - 1);
            self.stream = Some(StreamLoader::spawn(
                ctx.clone(),
                viewport_id(),
                self.generation,
                self.archive.clone(),
                self.password.clone(),
                self.images.clone(),
                start_position,
                window_end,
                self.last_size,
            ));
        } else if let Some(stream) = &self.stream {
            let window_end = (self.current + CACHE_RADIUS).min(self.images.len() - 1);
            stream.set_window_end(window_end);
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let mut messages = Vec::new();

        if let Some(loader) = &self.zip_loader {
            while let Ok(message) = loader.rx.try_recv() {
                messages.push((true, message));
            }
        }
        if let Some(loader) = &self.stream {
            while let Ok(message) = loader.rx.try_recv() {
                messages.push((false, message));
            }
        }

        for (from_zip, message) in messages {
            match message {
                WorkerMessage::Image {
                    generation,
                    position,
                    result,
                } => {
                    if generation != self.generation {
                        continue;
                    }
                    match result {
                        Ok(image) => {
                            self.serial += 1;
                            let name = format!(
                                "doleunzip-view-{}-{}-{position}",
                                self.generation, self.serial
                            );
                            let texture =
                                ctx.load_texture(name, image, egui::TextureOptions::LINEAR);
                            self.textures.insert(position, texture);
                            self.errors.remove(&position);
                        }
                        Err(error) => {
                            self.errors.insert(position, error);
                        }
                    }
                }
                WorkerMessage::Fatal { generation, error } => {
                    if generation == self.generation {
                        self.fatal = Some(error);
                        self.zip_loader = None;
                        if let Some(stream) = &mut self.stream {
                            stream.finished = true;
                        }
                    }
                }
                WorkerMessage::Done { generation } => {
                    if generation != self.generation {
                        continue;
                    }
                    if from_zip {
                        self.zip_loader = None;
                    } else if let Some(stream) = &mut self.stream {
                        stream.finished = true;
                    }
                }
            }
        }
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.zip_loader = None;
        self.stream = None;
    }
}

enum WorkerMessage {
    Image {
        generation: u64,
        position: usize,
        result: Result<egui::ColorImage, String>,
    },
    Fatal {
        generation: u64,
        error: String,
    },
    Done {
        generation: u64,
    },
}

struct Repaint {
    ctx: egui::Context,
    viewport: egui::ViewportId,
}

impl Repaint {
    fn now(&self) {
        self.ctx.request_repaint_of(self.viewport);
    }
}

struct ZipLoader {
    rx: Receiver<WorkerMessage>,
}

impl ZipLoader {
    fn spawn(
        ctx: egui::Context,
        viewport: egui::ViewportId,
        generation: u64,
        archive_path: PathBuf,
        password: Option<String>,
        targets: Vec<(usize, usize)>,
        size: [usize; 2],
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let repaint = Repaint { ctx, viewport };
            let results = archive::read_entries(&archive_path, &targets, password.as_deref());
            for (position, result) in results {
                let result = result.and_then(|bytes| decode_image(&bytes, size));
                let _ = tx.send(WorkerMessage::Image {
                    generation,
                    position,
                    result,
                });
                repaint.now();
            }
            let _ = tx.send(WorkerMessage::Done { generation });
            repaint.now();
        });
        Self { rx }
    }
}

struct StreamControl {
    window_end: usize,
    stop: bool,
}

struct StreamLoader {
    rx: Receiver<WorkerMessage>,
    control: Arc<(Mutex<StreamControl>, Condvar)>,
    start_position: usize,
    finished: bool,
}

impl StreamLoader {
    #[allow(clippy::too_many_arguments)]
    fn spawn(
        ctx: egui::Context,
        viewport: egui::ViewportId,
        generation: u64,
        archive_path: PathBuf,
        password: Option<String>,
        images: Vec<ImageEntry>,
        start_position: usize,
        window_end: usize,
        size: [usize; 2],
    ) -> Self {
        let control = Arc::new((
            Mutex::new(StreamControl {
                window_end,
                stop: false,
            }),
            Condvar::new(),
        ));
        let worker_control = control.clone();
        let (tx, rx) = mpsc::channel();

        thread::spawn(move || {
            let repaint = Repaint { ctx, viewport };
            stream_sevenz(
                &archive_path,
                password.as_deref(),
                &images,
                start_position,
                size,
                worker_control,
                &tx,
                &repaint,
                generation,
            );
            let _ = tx.send(WorkerMessage::Done { generation });
            repaint.now();
        });

        Self {
            rx,
            control,
            start_position,
            finished: false,
        }
    }

    fn set_window_end(&self, end: usize) {
        let (lock, condvar) = &*self.control;
        if let Ok(mut control) = lock.lock() {
            if control.window_end != end {
                control.window_end = end;
                condvar.notify_all();
            }
        }
    }
}

impl Drop for StreamLoader {
    fn drop(&mut self) {
        let (lock, condvar) = &*self.control;
        if let Ok(mut control) = lock.lock() {
            control.stop = true;
            condvar.notify_all();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn stream_sevenz(
    archive_path: &std::path::Path,
    password: Option<&str>,
    images: &[ImageEntry],
    start_position: usize,
    size: [usize; 2],
    control: Arc<(Mutex<StreamControl>, Condvar)>,
    tx: &Sender<WorkerMessage>,
    repaint: &Repaint,
    generation: u64,
) {
    let positions: HashMap<String, usize> = images
        .iter()
        .enumerate()
        .map(|(position, image)| (image.name.clone(), position))
        .collect();

    let mut reader = match sevenz_rust2::ArchiveReader::open(
        archive_path,
        sevenz_rust2::Password::new(password.unwrap_or("")),
    ) {
        Ok(reader) => reader,
        Err(error) => {
            let _ = tx.send(WorkerMessage::Fatal {
                generation,
                error: format!("7z을 읽지 못했습니다: {error}"),
            });
            repaint.now();
            return;
        }
    };

    let result = reader.for_each_entries(|entry, data| {
        {
            let (lock, condvar) = &*control;
            let mut state = lock.lock().map_err(|_| poisoned())?;
            if state.stop {
                return Err(stopped());
            }
            let Some(position) = positions.get(&entry.name).copied() else {
                return Ok(true);
            };
            while !state.stop && position > state.window_end {
                state = condvar.wait(state).map_err(|_| poisoned())?;
            }
            if state.stop {
                return Err(stopped());
            }
        }

        let Some(position) = positions.get(&entry.name).copied() else {
            return Ok(true);
        };
        if position < start_position {
            return Ok(true);
        }

        let mut bytes = Vec::with_capacity(entry.size.min(32 * 1024 * 1024) as usize);
        data.read_to_end(&mut bytes)?;
        let result = decode_image(&bytes, size);
        let _ = tx.send(WorkerMessage::Image {
            generation,
            position,
            result,
        });
        repaint.now();
        Ok(true)
    });

    if let Err(error) = result {
        let stopped = control.0.lock().is_ok_and(|state| state.stop);
        if !stopped {
            let _ = tx.send(WorkerMessage::Fatal {
                generation,
                error: format!("7z 이미지를 읽지 못했습니다: {error}"),
            });
            repaint.now();
        }
    }
}

fn stopped() -> sevenz_rust2::Error {
    sevenz_rust2::Error::from(io::Error::new(io::ErrorKind::Interrupted, "stopped"))
}

fn poisoned() -> sevenz_rust2::Error {
    sevenz_rust2::Error::from(io::Error::other("viewer state poisoned"))
}

fn decode_image(bytes: &[u8], max_size: [usize; 2]) -> Result<egui::ColorImage, String> {
    let image = image::load_from_memory(bytes)
        .map_err(|_| "지원하지 않거나 손상된 이미지입니다.".to_string())?;

    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 {
        return Err("크기가 0인 이미지입니다.".to_string());
    }

    let max_width = max_size[0].max(1) as f64;
    let max_height = max_size[1].max(1) as f64;
    let scale = (max_width / width as f64)
        .min(max_height / height as f64)
        .min(1.0);
    let target_width = ((width as f64 * scale).round() as u32).max(1);
    let target_height = ((height as f64 * scale).round() as u32).max(1);

    let resized = if target_width < width || target_height < height {
        image.resize_exact(target_width, target_height, FilterType::Triangle)
    } else {
        image
    };
    let rgba = resized.to_rgba8();

    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, is_dir: bool) -> Entry {
        Entry {
            name: name.to_string(),
            is_dir,
            size: 0,
            compressed_size: 0,
            modified: String::new(),
            encrypted: false,
        }
    }

    #[test]
    fn detects_image_extensions() {
        assert!(is_image_name("만화/01.JPG"));
        assert!(is_image_name("사진.png"));
        assert!(is_image_name("scan.tiff"));
        assert!(is_image_name("animation.webp"));
        assert!(!is_image_name("문서.pdf"));
        assert!(!is_image_name("폴더/"));
        assert!(!is_image_name("확장자없음"));
    }

    #[test]
    fn filters_and_sorts_images() {
        let entries = vec![
            entry("b.PNG", false),
            entry("사진", true),
            entry("a.jpg", false),
            entry("문서.txt", false),
        ];
        let images = image_entries(&entries);
        let names: Vec<&str> = images.iter().map(|image| image.name.as_str()).collect();
        assert_eq!(names, vec!["a.jpg", "b.PNG"]);
        assert_eq!(images[0].entry_index, 2);
        assert_eq!(images[1].entry_index, 0);
    }

    #[test]
    fn scales_down_to_screen() {
        let image = image::RgbaImage::from_pixel(8, 4, image::Rgba([10, 20, 30, 255]));
        let mut bytes = Vec::new();
        image
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();

        let decoded = decode_image(&bytes, [4, 4]).unwrap();
        assert_eq!(decoded.size(), [4, 2]);
    }

    #[test]
    fn rejects_broken_image() {
        assert!(decode_image(b"not an image", [100, 100]).is_err());
    }
}
