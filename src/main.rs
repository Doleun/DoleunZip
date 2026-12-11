#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod archive;
mod browse;
mod headless;
mod instance;
mod settings;
mod shell;
mod theme;
mod update;
mod util;
mod viewer;

use std::path::PathBuf;

fn main() -> eframe::Result {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();

    if first.as_deref() == Some(std::ffi::OsStr::new("--unregister")) {
        let _ = shell::unregister_all();
        let _ = shell::unregister_zip_association();
        return Ok(());
    }

    if first.as_deref() == Some(std::ffi::OsStr::new("--compress-now")) {
        let paths = args
            .map(PathBuf::from)
            .filter(|path| path.exists())
            .collect::<Vec<_>>();
        if let Err(error) = headless::compress_now(paths) {
            rfd::MessageDialog::new()
                .set_title("DoleunZip - 압축")
                .set_description(error)
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
        return Ok(());
    }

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

    let command = if !compress_paths.is_empty() {
        instance::Command::Compress(compress_paths.clone())
    } else if !extract_paths.is_empty() {
        instance::Command::Extract(extract_paths.clone())
    } else {
        instance::Command::Open(initial.iter().cloned().collect())
    };
    let instance = match instance::start(command) {
        Ok(instance::Start::Primary(instance)) => Some(instance),
        Ok(instance::Start::Forwarded) => return Ok(()),
        Err(_) => None,
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("DoleunZip")
        .with_inner_size([900.0, 600.0])
        .with_min_inner_size([760.0, 480.0]);
    if let Ok(icon) =
        eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/app-icon-1024.png"))
    {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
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
                instance,
            )))
        }),
    )
}
