//! Shared, memory-bounded image decoding for user files and generated image data.
//!
//! Keep these limits consistent across thumbnails, references, batches and exports so
//! a malformed or unusually large image cannot trigger an uncontrolled allocation.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use image::{DynamicImage, ImageReader, Limits};
use std::{
    fs,
    io::Cursor,
    path::Path,
};

const MAX_IMAGE_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_IMAGE_DIMENSION: u32 = 12_000;
const MAX_DECODE_ALLOCATION: u64 = 128 * 1024 * 1024;

fn bounded_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOCATION);
    limits
}

/// Decode Base64 image data only after rejecting oversized encoded payloads.
/// The bound is checked before Base64 allocates the decoded byte buffer.
pub fn decode_base64_bounded(encoded: &str) -> Result<Vec<u8>, String> {
    let max_encoded = (MAX_IMAGE_FILE_BYTES.saturating_add(2) / 3).saturating_mul(4);
    if encoded.len() as u64 > max_encoded {
        return Err("Die kodierten Bilddaten überschreiten die erlaubte Größe von 128 MB.".into());
    }

    let bytes = BASE64
        .decode(encoded)
        .map_err(|error| format!("Bilddaten sind keine gültigen Base64-Daten: {error}"))?;
    if bytes.len() as u64 > MAX_IMAGE_FILE_BYTES {
        return Err("Die Bilddatei überschreitet die erlaubte Größe von 128 MB.".into());
    }
    Ok(bytes)
}

/// Decode bytes only when their compressed size and decoded image limits are acceptable.
pub fn decode_bytes(bytes: &[u8]) -> Result<DynamicImage, String> {
    if bytes.is_empty() {
        return Err("Die Bilddatei ist leer.".into());
    }
    if bytes.len() as u64 > MAX_IMAGE_FILE_BYTES {
        return Err("Die Bilddatei überschreitet die erlaubte Größe von 128 MB.".into());
    }

    let format = image::guess_format(bytes)
        .map_err(|error| format!("Bildformat konnte nicht erkannt werden: {error}"))?;
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(bounded_limits());
    reader
        .decode()
        .map_err(|error| format!("Bilddaten konnten nicht sicher dekodiert werden: {error}"))
}

/// Open and decode a local image after checking its file size and decoded dimensions.
pub fn open_path(path: &Path) -> Result<DynamicImage, String> {
    let metadata = fs::metadata(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.len() == 0 {
        return Err(format!("{} ist leer.", path.display()));
    }
    if metadata.len() > MAX_IMAGE_FILE_BYTES {
        return Err(format!(
            "{} überschreitet die erlaubte Bildgröße von 128 MB.",
            path.display()
        ));
    }

    let mut reader = ImageReader::open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .with_guessed_format()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    reader.limits(bounded_limits());
    reader
        .decode()
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_image_data() {
        assert!(decode_bytes(&[]).is_err());
    }

    #[test]
    fn rejects_unknown_image_data() {
        assert!(decode_bytes(b"not an image").is_err());
    }

    #[test]
    fn bounded_base64_decoder_accepts_small_payload_and_rejects_bad_data() {
        let encoded = BASE64.encode(b"not an image");
        assert_eq!(decode_base64_bounded(&encoded).unwrap(), b"not an image");
        assert!(decode_base64_bounded("not-valid-base64").is_err());
    }
}
