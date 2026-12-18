#[cfg(target_os = "linux")]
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::init();
    let mut args = std::env::args_os().skip(1);
    let first = args
        .next()
        .ok_or("Usage: prometheia-gpui --library /path/to/preview-library")?;
    if first == "mcp" {
        if args.next().as_deref() != Some(std::ffi::OsStr::new("--library")) {
            return Err("Use mcp --library PATH".into());
        }
        return mcp::serve(PathBuf::from(args.next().ok_or("Missing library path")?));
    }
    let directory = if first == "--library" {
        PathBuf::from(args.next().ok_or("Missing library path")?)
    } else {
        PathBuf::from(first)
    };
    let argument = args.next().and_then(|argument| argument.into_string().ok());
    let intent = argument.as_deref().and_then(research::startup_intent);
    #[cfg(target_os = "linux")]
    let activation = match activation::Activation::register(&directory, argument.as_deref())? {
        activation::Registration::Primary(activation) => Some(activation),
        activation::Registration::Forwarded => return Ok(()),
        activation::Registration::Disabled => None,
    };
    let library = Library::open(&directory)?;
    let catalog = library.snapshot()?;
    let research = library.research()?;
    gpui_platform::application().run(move |cx: &mut App| {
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
                    title: Some("Prometheia · GPUI Preview".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| {
                window.set_app_id("com.mattiko.prometheia.gpui-preview");
                cx.new(|cx| {
                    let mut workspace =
                        Workspace::new(library, directory, catalog, research, window, cx);
                    #[cfg(target_os = "linux")]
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
