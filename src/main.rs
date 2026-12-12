#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod archive;
mod browse;
mod headless;
mod instance;
mod settings;
mod shell;
mod theme;
mod titlebar;
mod update;
mod util;
mod viewer;

use std::path::PathBuf;

use app::LaunchMode;

fn main() -> eframe::Result {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();

    if first.as_deref() == Some(std::ffi::OsStr::new("--unregister")) {
        let _ = shell::unregister_all();
        let _ = shell::unregister_zip_association();
        return Ok(());
    }

    if first.as_deref() == Some(std::ffi::OsStr::new("--compress-now")) {
        let mut quiet = false;
        let mut paths = Vec::new();
        for arg in args {
            if arg == std::ffi::OsStr::new("--quiet") {
                quiet = true;
            } else {
                paths.push(PathBuf::from(arg));
            }
        }
        let paths = paths
            .into_iter()
            .filter(|path| path.exists())
            .collect::<Vec<_>>();

        if quiet {
            if let Err(error) = headless::compress_now(paths) {
                show_error(error);
            }
            return Ok(());
        }

        return match headless::collect_paths(paths) {
            Ok(Some(paths)) => run_app(
                LaunchMode::CompressNow,
                None,
                Vec::new(),
                Vec::new(),
                paths,
                None,
            ),
            Ok(None) => Ok(()),
            Err(error) => {
                show_error(error);
                Ok(())
            }
        };
    }

    let (initial, extract_paths, compress_paths, mode) = match first {
        Some(flag) if flag == std::ffi::OsStr::new("--extract") => (
            None,
            args.map(PathBuf::from)
                .filter(|path| path.is_file())
                .collect::<Vec<_>>(),
            Vec::new(),
            LaunchMode::Extract,
        ),
        Some(flag) if flag == std::ffi::OsStr::new("--compress") => (
            None,
            Vec::new(),
            args.map(PathBuf::from)
                .filter(|path| path.exists())
                .collect::<Vec<_>>(),
            LaunchMode::Compress,
        ),
        Some(path) => {
            let path = PathBuf::from(path);
            (
                path.is_file().then_some(path),
                Vec::new(),
                Vec::new(),
                LaunchMode::Normal,
            )
        }
        None => (None, Vec::new(), Vec::new(), LaunchMode::Normal),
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

    run_app(
        mode,
        initial,
        extract_paths,
        compress_paths,
        Vec::new(),
        instance,
    )
}

fn run_app(
    mode: LaunchMode,
    initial: Option<PathBuf>,
    extract_paths: Vec<PathBuf>,
    compress_paths: Vec<PathBuf>,
    compress_now_paths: Vec<PathBuf>,
    instance: Option<instance::Instance>,
) -> eframe::Result {
    let compact = mode != LaunchMode::Normal;
    let (title, inner_size, min_size) = match mode {
        LaunchMode::Compress => ("DoleunZip - 압축", [640.0, 330.0], [560.0, 300.0]),
        LaunchMode::Extract => ("DoleunZip - 풀기", [620.0, 320.0], [520.0, 280.0]),
        LaunchMode::CompressNow => ("DoleunZip - 압축", [620.0, 320.0], [520.0, 280.0]),
        LaunchMode::Normal => ("DoleunZip", [900.0, 600.0], [760.0, 480.0]),
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size(inner_size)
        .with_min_inner_size(min_size)
        .with_visible(false);
    if compact {
        viewport = viewport.with_resizable(false);
    }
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
                compress_now_paths,
                instance,
                mode,
            )))
        }),
    )
}

fn show_error(error: String) {
    rfd::MessageDialog::new()
        .set_title("DoleunZip - 압축")
        .set_description(error)
        .set_level(rfd::MessageLevel::Error)
        .show();
}
