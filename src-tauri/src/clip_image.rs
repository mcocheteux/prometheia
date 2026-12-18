pub(crate) fn decode_image(image: &str) -> Result<Vec<u8>, String> {
    use base64::{Engine, engine::general_purpose::STANDARD};

    let encoded = image
        .strip_prefix("data:image/jpeg;base64,")
        .filter(|data| data.len() <= 4_000_000)
        .ok_or("The clip image is invalid.")?;
    STANDARD.decode(encoded).map_err(|error| error.to_string())
}

