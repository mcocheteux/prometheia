#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(any(target_os = "linux", target_os = "windows"))]
mod activation;
mod bibliography;
mod hayro_backend;
mod icons;
mod input;
mod linked_bibliography;
mod logic;
mod pdfium_backend;
mod reader;
mod theme;
mod workspace;

#[path = "../../src-tauri/src/arxiv.rs"]
mod arxiv;
#[path = "../../src-tauri/src/clip_image.rs"]
mod clip_image;
#[path = "../../src-tauri/src/doi.rs"]
mod doi;
#[path = "../../src-tauri/src/mcp.rs"]
mod mcp;
#[path = "../../src-tauri/src/openalex.rs"]
mod openalex;
#[path = "../../src-tauri/src/pdf_text.rs"]
mod pdf_text;
#[path = "../../src-tauri/src/research.rs"]
mod research;

use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use prometheia_library::Library;
use std::{borrow::Cow, path::PathBuf};
use workspace::Workspace;

const PREVIEW_ID: &str = "com.mattiko.prometheia.gpui-preview";
const APP_ID: &str = if cfg!(feature = "release-app") {
    "com.mattiko.prometheia"
} else {
    PREVIEW_ID
};
const APP_NAME: &str = if cfg!(feature = "release-app") {
    "Prometheia"
} else {
    "Prometheia · GPUI Preview"
};

fn default_library() -> Result<PathBuf, Box<dyn std::error::Error>> {
    Ok(dirs::data_local_dir()
        .ok_or("No default data directory. Pass --library PATH.")?
        .join(APP_ID))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::init();
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref().is_some_and(|arg| arg == "--help" || arg == "-h") {
        println!("Prometheia [--library PATH] [prometheia://…]\n  mcp [--library PATH]\n  verify-backup DIRECTORY\n  --version");
        return Ok(());
    }
    if first.as_deref().is_some_and(|arg| arg == "--version") {
        println!("Prometheia {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if first.as_deref().is_some_and(|arg| arg == "verify-backup") {
        let path = PathBuf::from(args.next().ok_or("Usage: prometheia verify-backup DIRECTORY")?);
        if args.next().is_some() {
            return Err("Usage: prometheia verify-backup DIRECTORY".into());
        }
        let report = prometheia_library::verify_backup(&path)?;
        println!("Verified {} references and {} PDFs.", report.references, report.pdfs);
        if report.missing_pdfs > 0 {
            println!("PDFs missing when saved: {}.", report.missing_pdfs);
        }
        return Ok(());
    }
    if first.as_deref().is_some_and(|arg| arg == "mcp") {
        let directory = match (args.next(), args.next(), args.next()) {
            (None, None, None) => default_library()?,
            (Some(flag), Some(path), None) if flag == "--library" => PathBuf::from(path),
            _ => return Err("Usage: prometheia mcp [--library PATH]".into()),
        };
        return mcp::serve(directory);
    }
    let (directory, argument) = match first {
        None => (default_library()?, None),
        Some(flag) if flag == "--library" || flag == "--open-library" => {
            let path = PathBuf::from(args.next().ok_or("Missing library path")?);
            (path, args.next().and_then(|argument| argument.into_string().ok()))
        }
        Some(value) if value.to_str().is_some_and(|value| value.starts_with("prometheia://")) => {
            (default_library()?, value.into_string().ok())
        }
        Some(flag) if flag.to_str().is_some_and(|value| value.starts_with("-")) => {
            return Err("Unknown option. See --help.".into());
        }
        Some(path) => (PathBuf::from(path), args.next().and_then(|argument| argument.into_string().ok())),
    };
    if args.next().is_some() {
        return Err("Usage: prometheia [--library PATH] [prometheia://…]".into());
    }
    let intent = argument.as_deref().and_then(research::startup_intent);
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let activation = match activation::Activation::register(&directory, argument.as_deref())? {
        activation::Registration::Primary(activation) => Some(activation),
        activation::Registration::Forwarded => return Ok(()),
        activation::Registration::Disabled => None,
    };
    let library = Library::open(&directory)?;
    let catalog = library.snapshot()?;
    let research = library.research()?;
    gpui_platform::application().run(move |cx: &mut App| {
        cx.set_app_identity(APP_ID, APP_NAME);
        cx.text_system()
            .add_fonts(vec![
                Cow::Borrowed(include_bytes!("../assets/dm-sans-400.ttf")),
                Cow::Borrowed(include_bytes!("../assets/dm-sans-500.ttf")),
                Cow::Borrowed(include_bytes!("../assets/dm-sans-600.ttf")),
                Cow::Borrowed(include_bytes!("../assets/dm-sans-700.ttf")),
                Cow::Borrowed(include_bytes!("../assets/dm-serif.ttf")),
            ])
            .expect("Load Prometheia typefaces");
        input::bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(APP_NAME.into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| {
                window.set_app_id(APP_ID);
                cx.new(|cx| {
                    let mut workspace =
                        Workspace::new(library, directory, catalog, research, window, cx);
                    #[cfg(any(target_os = "linux", target_os = "windows"))]
                    if let Some(activation) = activation {
                        workspace.watch_activation(activation, window, cx);
                    }
                    if let Some(intent) = intent {
                        workspace.apply_intent(intent, window, cx);
                    }
                    workspace
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
    Ok(())
}
