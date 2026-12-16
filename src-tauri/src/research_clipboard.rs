pub(super) fn decode_image(image: &str) -> Result<Vec<u8>, String> {
    use base64::{Engine, engine::general_purpose::STANDARD};

    let encoded = image
        .strip_prefix("data:image/jpeg;base64,")
        .filter(|data| data.len() <= 4_000_000)
        .ok_or("The clip image is invalid.")?;
    STANDARD.decode(encoded).map_err(|error| error.to_string())
}

#[cfg(target_os = "linux")]
fn copy(text: String, image: Option<&str>) -> Result<(), String> {
    use gtk::{TargetEntry, TargetFlags, gdk, gdk_pixbuf::PixbufLoader, prelude::*};

    let clipboard = gdk::Display::default()
        .and_then(|display| gtk::Clipboard::default(&display))
        .ok_or("Could not access the desktop clipboard.")?;
    let Some(image) = image else {
        clipboard.set_text(&text);
        return Ok(());
    };
    let bytes = decode_image(image)?;
    let loader = PixbufLoader::new();
    loader.write(&bytes).map_err(|error| error.to_string())?;
    loader.close().map_err(|error| error.to_string())?;
    let pixbuf = loader.pixbuf().ok_or("Could not decode the clip image.")?;
    let targets = [
        TargetEntry::new("UTF8_STRING", TargetFlags::empty(), 0),
        TargetEntry::new("text/plain;charset=utf-8", TargetFlags::empty(), 0),
        TargetEntry::new("text/plain", TargetFlags::empty(), 0),
        TargetEntry::new("image/png", TargetFlags::empty(), 1),
    ];
    if clipboard.set_with_data(&targets, move |_, selection, format| {
        if format == 1 {
            selection.set_pixbuf(&pixbuf);
        } else {
            selection.set_text(&text);
        }
    }) {
        Ok(())
    } else {
        Err("Could not copy the clip to the desktop clipboard.".into())
    }
}

#[cfg(target_os = "macos")]
fn copy(text: String, image: Option<&str>) -> Result<(), String> {
    use clipboard_rs::{
        Clipboard, ClipboardContent, ClipboardContext, RustImageData, common::RustImage,
    };

    let mut contents = vec![ClipboardContent::Text(text)];
    if let Some(image) = image {
        let bytes = decode_image(image)?;
        let image = RustImageData::from_bytes(&bytes).map_err(|error| error.to_string())?;
        contents.push(ClipboardContent::Image(image));
    }
    ClipboardContext::new()
        .and_then(|clipboard| clipboard.set(contents))
        .map_err(|error| error.to_string())
}

#[cfg(target_os = "windows")]
fn copy(text: String, image: Option<&str>) -> Result<(), String> {
    use clipboard_win::{Clipboard, options::NoClear, raw};
    use image::ImageFormat;
    use std::io::Cursor;

    let image = if let Some(image) = image {
        let bytes = decode_image(image)?;
        let image = image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg)
            .map_err(|error| error.to_string())?;
        let mut bmp = Cursor::new(Vec::new());
        image
            .write_to(&mut bmp, ImageFormat::Bmp)
            .map_err(|error| error.to_string())?;
        Some(bmp.into_inner())
    } else {
        None
    };

    let _clipboard = Clipboard::new_attempts(10).map_err(|error| error.to_string())?;
    raw::empty().map_err(|error| error.to_string())?;
    raw::set_string_with(&text, NoClear).map_err(|error| error.to_string())?;
    if let Some(bmp) = image {
        raw::set_bitmap_with(&bmp, NoClear).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub async fn copy_research_content(
    app: tauri::AppHandle,
    text: String,
    image: Option<String>,
) -> Result<(), String> {
    let (send, receive) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = send.send(copy(text, image.as_deref()));
    })
    .map_err(|error| error.to_string())?;
    receive.await.map_err(|error| error.to_string())?
}
