#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod archive;
mod settings;
mod shell;
mod theme;
mod util;
mod viewer;

use std::path::PathBuf;

fn main() -> eframe::Result {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();

    let (initial, extract_paths, compress_paths) = match first {
        Some(flag) if flag == std::ffi::OsStr::new("--extract") => (
            None,
            args.map(PathBuf::from)
                .filter(|path| path.is_file())
                .collect::<Vec<_>>(),
            Vec::new(),
        ),
        Some(flag) if flag == std::ffi::OsStr::new("--compress") => (
            None,
            Vec::new(),
            args.map(PathBuf::from)
                .filter(|path| path.exists())
                .collect::<Vec<_>>(),
        ),
        Some(path) => {
            let path = PathBuf::from(path);
            (path.is_file().then_some(path), Vec::new(), Vec::new())
        }
        None => (None, Vec::new(), Vec::new()),
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("DoleunZip")
            .with_inner_size([900.0, 600.0])
            .with_min_inner_size([760.0, 480.0]),
        ..Default::default()
    };

    eframe::run_native(
        "DoleunZip",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::App::new(
                cc,
                initial,
                extract_paths,
                compress_paths,
            )))
        }),
    )
}
