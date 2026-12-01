//! Lightweight local image catalog.
//!
//! The index stores paths, filenames, folder names, embedded/sidecar text metadata,
//! a perceptual hash and a small thumbnail path. It never keeps full-resolution
//! image data in SQLite and decodes one file at a time to keep memory bounded.

use crate::{config, image_utils};
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Cursor, Read},
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};
use walkdir::WalkDir;

const MAX_INDEX_DEPTH: usize = 32;
const MAX_INDEX_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_IMAGE_DIMENSION: u32 = 7_000;
const MAX_DECODE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_METADATA_BYTES: usize = 2 * 1024 * 1024;
const MAX_STORED_METADATA_BYTES: usize = 64 * 1024;
const MAX_SIDECAR_BYTES: u64 = 64 * 1024;
const THUMBNAIL_SIZE: u32 = 320;

#[derive(Serialize, Clone)]
pub struct LocalHit {
    pub path: String,
    pub title: String,
    pub tags: String,
    pub metadata: String,
    pub preview_path: String,
    pub distance: u32,
}

#[derive(Serialize, Clone)]
pub struct IndexStats {
    pub indexed: usize,
    pub total: usize,
    pub complete: bool,
}

fn open_db() -> Result<Connection, String> {
    let db_dir = config::app_data_dir();
    fs::create_dir_all(&db_dir).map_err(|error| error.to_string())?;

    let conn = Connection::open(db_dir.join("local_images.db"))
        .map_err(|error| format!("Lokaler Bildindex kann nicht geöffnet werden: {error}"))?;
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(|error| error.to_string())?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         CREATE TABLE IF NOT EXISTS imgs (
             path TEXT PRIMARY KEY,
             mtime INTEGER NOT NULL DEFAULT 0,
             dhash INTEGER NOT NULL DEFAULT 0,
             tags TEXT NOT NULL DEFAULT '',
             thumb TEXT NOT NULL DEFAULT '',
             root TEXT NOT NULL DEFAULT '',
             size INTEGER NOT NULL DEFAULT 0,
             metadata TEXT NOT NULL DEFAULT '',
             meta_stamp TEXT NOT NULL DEFAULT ''
         );
         CREATE TABLE IF NOT EXISTS local_scan_seen (
             root TEXT NOT NULL,
             path TEXT NOT NULL,
             PRIMARY KEY (root, path)
         );",
    )
    .map_err(|error| format!("Schema des lokalen Bildindex konnte nicht erstellt werden: {error}"))?;

    // Upgrade old 0.6.x databases before creating indices that reference new columns.
    ensure_column(&conn, "root", "TEXT NOT NULL DEFAULT ''")?;
    ensure_column(&conn, "size", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(&conn, "metadata", "TEXT NOT NULL DEFAULT ''")?;
    ensure_column(&conn, "meta_stamp", "TEXT NOT NULL DEFAULT ''")?;
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_imgs_root ON imgs(root);
         CREATE INDEX IF NOT EXISTS idx_imgs_path ON imgs(path);",
    )
    .map_err(|error| format!("Indizes des lokalen Bildindex konnten nicht erstellt werden: {error}"))?;
    Ok(conn)
}

fn ensure_column(conn: &Connection, name: &str, definition: &str) -> Result<(), String> {
    let column_exists = {
        let mut statement = conn
            .prepare("PRAGMA table_info(imgs)")
            .map_err(|error| error.to_string())?;
        let columns = statement
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|error| format!("SQLite-Spalten konnten nicht gelesen werden: {error}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("SQLite-Spalten konnten nicht ausgewertet werden: {error}"))?;
        columns.iter().any(|column| column == name)
    };

    if column_exists {
        return Ok(());
    }

    conn.execute_batch(&format!("ALTER TABLE imgs ADD COLUMN {name} {definition};"))
        .map_err(|error| format!("Datenbankspalte {name} konnte nicht ergänzt werden: {error}"))
}

fn dhash(image: &DynamicImage) -> i64 {
    let gray = image.resize_exact(9, 8, image::imageops::FilterType::Triangle).to_luma8();
    let mut hash = 0_u64;

    for y in 0..8 {
        for x in 0..8 {
            if gray.get_pixel(x, y)[0] > gray.get_pixel(x + 1, y)[0] {
                hash |= 1_u64 << (y * 8 + x);
            }
        }
    }

    hash as i64
}

fn decode_index_image(path: &Path) -> Result<DynamicImage, String> {
    let mut reader = ImageReader::open(path)
        .map_err(|error| error.to_string())?
        .with_guessed_format()
        .map_err(|error| error.to_string())?;

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);

    reader.decode().map_err(|error| error.to_string())
}

fn metadata_stamp(path: &Path, image_metadata: &fs::Metadata) -> String {
    fn stamp(metadata: &fs::Metadata) -> String {
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos().to_string())
            .unwrap_or_default();
        format!("{}:{modified}", metadata.len())
    }

    let mut parts = vec![format!("image:{}", stamp(image_metadata))];
    for extension in ["txt", "md", "json", "xmp", "nfo"] {
        let sidecar = path.with_extension(extension);
        if let Ok(metadata) = fs::metadata(&sidecar) {
            parts.push(format!("{extension}:{}", stamp(&metadata)));
        }
    }
    parts.join("|")
}

fn thumbnail_cache_path(path: &Path, metadata_stamp: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.to_string_lossy().hash(&mut hasher);
    metadata_stamp.hash(&mut hasher);

    config::app_data_dir()
        .join("local-thumbnails")
        .join(format!("{:016x}.jpg", hasher.finish()))
}

fn write_thumbnail(image: &DynamicImage, path: &Path) -> Result<(), String> {
    let thumbnail = image.thumbnail(THUMBNAIL_SIZE, THUMBNAIL_SIZE).to_rgb8();
    let mut output = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(thumbnail)
        .write_to(&mut output, ImageFormat::Jpeg)
        .map_err(|error| format!("Miniatur konnte nicht gespeichert werden: {error}"))?;

    let parent = path
        .parent()
        .ok_or_else(|| "Ungültiger Miniaturpfad".to_string())?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    fs::write(path, output.into_inner()).map_err(|error| error.to_string())
}

fn normalize_search_text(value: &str) -> String {
    let normalized = value
        .to_lowercase()
        .replace('ä', "ae")
        .replace('ö', "oe")
        .replace('ü', "ue")
        .replace('ß', "ss");

    let mut output = String::with_capacity(normalized.len());
    let mut previous_space = true;
    for character in normalized.chars() {
        if character.is_alphanumeric() {
            output.push(character);
            previous_space = false;
        } else if !previous_space {
            output.push(' ');
            previous_space = true;
        }
    }
    output.trim().to_string()
}

fn read_limited(path: &Path, limit: u64) -> String {
    let Ok(file) = File::open(path) else {
        return String::new();
    };
    let mut bytes = Vec::new();
    if file.take(limit).read_to_end(&mut bytes).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn sidecar_metadata(image_path: &Path) -> String {
    let mut values = Vec::new();
    for extension in ["txt", "md", "json", "xmp", "nfo"] {
        let sidecar = image_path.with_extension(extension);
        if sidecar.is_file() {
            let content = read_limited(&sidecar, MAX_SIDECAR_BYTES);
            if !content.trim().is_empty() {
                values.push(content);
            }
        }
    }
    values.join(" ")
}

fn xml_text(value: &str) -> String {
    let mut output = String::new();
    let mut inside_tag = false;
    for character in value.chars() {
        match character {
            '<' => inside_tag = true,
            '>' => {
                inside_tag = false;
                output.push(' ');
            }
            _ if !inside_tag => output.push(character),
            _ => {}
        }
    }

    output
        .replace("&amp;", "&")
        .replace("&quot;", " ")
        .replace("&apos;", " ")
        .replace("&lt;", " ")
        .replace("&gt;", " ")
}

fn read_u16(data: &[u8], offset: usize, little_endian: bool) -> Option<u16> {
    let bytes: [u8; 2] = data.get(offset..offset + 2)?.try_into().ok()?;
    Some(if little_endian {
        u16::from_le_bytes(bytes)
    } else {
        u16::from_be_bytes(bytes)
    })
}

fn read_u32(data: &[u8], offset: usize, little_endian: bool) -> Option<u32> {
    let bytes: [u8; 4] = data.get(offset..offset + 4)?.try_into().ok()?;
    Some(if little_endian {
        u32::from_le_bytes(bytes)
    } else {
        u32::from_be_bytes(bytes)
    })
}

fn decode_exif_value(tag: u16, field_type: u16, bytes: &[u8]) -> Option<String> {
    const ASCII_TAGS: &[u16] = &[0x010e, 0x013b, 0x8298];
    const WINDOWS_TEXT_TAGS: &[u16] = &[0x9c9b, 0x9c9c, 0x9c9d, 0x9c9e, 0x9c9f];

    if ASCII_TAGS.contains(&tag) && field_type == 2 {
        let text = String::from_utf8_lossy(bytes)
            .trim_matches(char::from(0))
            .trim()
            .to_string();
        return (!text.is_empty()).then_some(text);
    }

    if WINDOWS_TEXT_TAGS.contains(&tag) && matches!(field_type, 1 | 7) {
        let words = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|word| *word != 0)
            .collect::<Vec<_>>();
        let text = String::from_utf16_lossy(&words);
        return (!text.trim().is_empty()).then_some(text);
    }

    if tag == 0x9286 && field_type == 7 && bytes.len() > 8 {
        let payload = &bytes[8..];
        let text = if bytes.starts_with(b"ASCII\0\0\0") {
            String::from_utf8_lossy(payload).into_owned()
        } else if bytes.starts_with(b"UNICODE\0") {
            let words = payload
                .chunks_exact(2)
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                .take_while(|word| *word != 0)
                .collect::<Vec<_>>();
            String::from_utf16_lossy(&words)
        } else {
            String::from_utf8_lossy(payload).into_owned()
        };
        return (!text.trim().is_empty()).then_some(text);
    }

    None
}

fn parse_tiff_ifd(
    data: &[u8],
    offset: usize,
    little_endian: bool,
    output: &mut Vec<String>,
    visited: &mut HashSet<usize>,
    depth: usize,
) {
    if depth > 2 || !visited.insert(offset) {
        return;
    }
    let Some(count) = read_u16(data, offset, little_endian).map(usize::from) else {
        return;
    };
    let entry_start = offset.saturating_add(2);

    for index in 0..count.min(512) {
        let entry_offset = entry_start.saturating_add(index.saturating_mul(12));
        let Some(tag) = read_u16(data, entry_offset, little_endian) else {
            break;
        };
        let Some(field_type) = read_u16(data, entry_offset + 2, little_endian) else {
            continue;
        };
        let Some(value_count) = read_u32(data, entry_offset + 4, little_endian) else {
            continue;
        };

        let type_size = match field_type {
            1 | 2 | 6 | 7 => 1_usize,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => continue,
        };
        let byte_count = (value_count as usize).saturating_mul(type_size);
        if byte_count == 0 || byte_count > 8192 {
            continue;
        }
        let value_offset = if byte_count <= 4 {
            entry_offset + 8
        } else {
            match read_u32(data, entry_offset + 8, little_endian) {
                Some(value) => value as usize,
                None => continue,
            }
        };
        let Some(value) = data.get(value_offset..value_offset.saturating_add(byte_count)) else {
            continue;
        };

        if tag == 0x8769 && field_type == 4 && value_count == 1 {
            if let Some(exif_offset) = read_u32(value, 0, little_endian) {
                parse_tiff_ifd(
                    data,
                    exif_offset as usize,
                    little_endian,
                    output,
                    visited,
                    depth + 1,
                );
            }
        }

        if let Some(text) = decode_exif_value(tag, field_type, value) {
            output.push(text);
        }
    }
}

fn parse_tiff_metadata(data: &[u8]) -> Vec<String> {
    if data.len() < 8 {
        return Vec::new();
    }
    let little_endian = match data.get(0..2) {
        Some(value) if value == b"II" => true,
        Some(value) if value == b"MM" => false,
        _ => return Vec::new(),
    };
    if read_u16(data, 2, little_endian) != Some(42) {
        return Vec::new();
    }
    let Some(first_ifd) = read_u32(data, 4, little_endian) else {
        return Vec::new();
    };

    let mut output = Vec::new();
    let mut visited = HashSet::new();
    parse_tiff_ifd(
        data,
        first_ifd as usize,
        little_endian,
        &mut output,
        &mut visited,
        0,
    );
    output
}

fn searchable_metadata_field(name: &str) -> bool {
    let normalized = name.trim().to_ascii_lowercase();
    [
        "title", "description", "subject", "keyword", "keywords", "comment", "author",
        "creator", "caption", "headline", "tags", "name", "artist", "copyright",
        "objectname", "category", "supplementalcategories",
    ]
    .iter()
    .any(|field| normalized.contains(field))
}

fn parse_iptc_iim(data: &[u8]) -> Vec<String> {
    let mut values = Vec::new();
    let mut offset = 0_usize;
    let mut records = 0_usize;

    while offset + 5 <= data.len() && records < 512 {
        if data[offset] != 0x1c {
            offset += 1;
            continue;
        }

        let record = data[offset + 1];
        let dataset = data[offset + 2];
        let mut length = u16::from_be_bytes([data[offset + 3], data[offset + 4]]) as usize;
        let mut value_offset = offset + 5;
        if length & 0x8000 != 0 {
            let length_bytes = length & 0x7fff;
            if length_bytes == 0 || length_bytes > 4 || value_offset + length_bytes > data.len() {
                break;
            }
            length = 0;
            for byte in &data[value_offset..value_offset + length_bytes] {
                length = length.saturating_mul(256).saturating_add(*byte as usize);
            }
            value_offset += length_bytes;
        }

        let Some(value) = data.get(value_offset..value_offset.saturating_add(length)) else {
            break;
        };
        records += 1;

        // IPTC-IIM record 2 contains the human-readable image fields.
        if record == 2
            && matches!(dataset, 5 | 25 | 40 | 55 | 80 | 85 | 90 | 92 | 95 | 101 | 105 | 116 | 120 | 122 | 125)
        {
            let text = String::from_utf8_lossy(value).trim().to_string();
            if !text.is_empty() {
                values.push(text);
            }
        }
        offset = value_offset + length;
    }

    values
}

fn parse_photoshop_iptc(data: &[u8]) -> Vec<String> {
    const HEADER: &[u8] = b"Photoshop 3.0\0";
    if !data.starts_with(HEADER) {
        return Vec::new();
    }

    let mut values = Vec::new();
    let mut offset = HEADER.len();
    let mut resources = 0_usize;
    while offset + 12 <= data.len() && resources < 128 {
        if !data.get(offset..offset + 4).is_some_and(|signature| signature == b"8BIM") {
            break;
        }
        let resource_id = u16::from_be_bytes([data[offset + 4], data[offset + 5]]);
        let name_length = data[offset + 6] as usize;
        let name_end = offset + 7 + name_length;
        if name_end > data.len() {
            break;
        }
        let mut size_offset = name_end;
        if (1 + name_length) % 2 != 0 {
            size_offset += 1;
        }
        if size_offset + 4 > data.len() {
            break;
        }
        let Some(resource_size) = read_u32(data, size_offset, false).map(|size| size as usize) else {
            break;
        };
        let resource_start = size_offset + 4;
        let Some(resource_data) = data.get(resource_start..resource_start.saturating_add(resource_size)) else {
            break;
        };

        if resource_id == 0x0404 {
            values.extend(parse_iptc_iim(resource_data));
        }
        resources += 1;
        offset = resource_start + resource_size + (resource_size % 2);
    }
    values
}

fn parse_png_text_metadata(data: &[u8]) -> Vec<String> {
    const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    if !data.starts_with(PNG_SIGNATURE) {
        return Vec::new();
    }

    let mut values = Vec::new();
    let mut offset = PNG_SIGNATURE.len();
    let mut chunks = 0_usize;
    while offset + 12 <= data.len() && chunks < 512 {
        let Some(length) = read_u32(data, offset, false).map(|value| value as usize) else {
            break;
        };
        if length > MAX_METADATA_BYTES || offset + 12 + length > data.len() {
            break;
        }
        let kind = &data[offset + 4..offset + 8];
        let payload = &data[offset + 8..offset + 8 + length];

        if kind == b"tEXt" {
            if let Some(separator) = payload.iter().position(|byte| *byte == 0) {
                let key = String::from_utf8_lossy(&payload[..separator]);
                if searchable_metadata_field(&key) {
                    let text = String::from_utf8_lossy(&payload[separator + 1..]).trim().to_string();
                    if !text.is_empty() {
                        values.push(text);
                    }
                }
            }
        } else if kind == b"iTXt" {
            if let Some(key_end) = payload.iter().position(|byte| *byte == 0) {
                let key = String::from_utf8_lossy(&payload[..key_end]);
                let fields = &payload[key_end + 1..];
                if searchable_metadata_field(&key) && fields.len() >= 3 && fields[0] == 0 {
                    let mut cursor = 2_usize; // compression flag/method, then language tag
                    let Some(language_end) = fields[cursor..].iter().position(|byte| *byte == 0) else {
                        offset += 12 + length;
                        chunks += 1;
                        continue;
                    };
                    cursor += language_end + 1;
                    let Some(translated_end) = fields[cursor..].iter().position(|byte| *byte == 0) else {
                        offset += 12 + length;
                        chunks += 1;
                        continue;
                    };
                    cursor += translated_end + 1;
                    let text = String::from_utf8_lossy(&fields[cursor..]).trim().to_string();
                    if !text.is_empty() {
                        values.push(text);
                    }
                }
            }
        } else if kind == b"eXIf" {
            values.extend(parse_tiff_metadata(payload));
        }

        chunks += 1;
        offset += 12 + length;
        if kind == b"IEND" {
            break;
        }
    }

    values
}

fn embedded_metadata(path: &Path) -> String {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(_) => return String::new(),
    };
    let mut bytes = Vec::new();
    if file
        .by_ref()
        .take(MAX_METADATA_BYTES as u64)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return String::new();
    }

    let mut values = Vec::new();
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    if matches!(extension.as_str(), "tif" | "tiff") {
        values.extend(parse_tiff_metadata(&bytes));
    }
    if extension == "png" {
        values.extend(parse_png_text_metadata(&bytes));
    }

    if bytes.starts_with(&[0xff, 0xd8]) {
        let mut offset = 2_usize;
        while offset + 4 <= bytes.len() {
            if bytes[offset] != 0xff {
                offset += 1;
                continue;
            }
            let marker = bytes[offset + 1];
            offset += 2;
            if matches!(marker, 0xd9 | 0xda) {
                break;
            }
            if marker == 0x00 || marker == 0xff {
                continue;
            }
            let Some(segment_length) = read_u16(&bytes, offset, false).map(usize::from) else {
                break;
            };
            if segment_length < 2 || offset + segment_length > bytes.len() {
                break;
            }
            let payload = &bytes[offset + 2..offset + segment_length];
            if marker == 0xe1 {
                if let Some(tiff) = payload.strip_prefix(b"Exif\0\0") {
                    values.extend(parse_tiff_metadata(tiff));
                } else if payload.starts_with(b"http://ns.adobe.com/xap/1.0/\0") {
                    values.push(xml_text(&String::from_utf8_lossy(payload)));
                }
            } else if marker == 0xed {
                values.extend(parse_photoshop_iptc(payload));
            }
            offset += segment_length;
        }
    }

    // XMP can also be embedded in PNG/WebP and other formats. Read only the
    // bounded metadata prefix, not the complete image file.
    let raw_text = String::from_utf8_lossy(&bytes);
    if raw_text.contains("xmpmeta") || raw_text.contains("rdf:RDF") {
        values.push(xml_text(&raw_text));
    }

    values.join(" ")
}

fn image_metadata(path: &Path) -> String {
    let embedded = embedded_metadata(path);
    let sidecar = sidecar_metadata(path);
    let mut searchable = normalize_search_text(&format!("{embedded} {sidecar}"));
    if searchable.len() > MAX_STORED_METADATA_BYTES {
        let mut end = MAX_STORED_METADATA_BYTES;
        while !searchable.is_char_boundary(end) {
            end -= 1;
        }
        searchable.truncate(end);
    }
    searchable
}

fn path_tags(path: &Path) -> String {
    normalize_search_text(&path.to_string_lossy())
}

fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp" | "bmp" | "tif" | "tiff" | "gif"
            )
        })
        .unwrap_or(false)
}

pub fn index_folder(directory: &str) -> Result<IndexStats, String> {
    let selected_root = Path::new(directory);
    if !selected_root.is_dir() {
        return Err("Der ausgewählte lokale Bilderordner ist nicht erreichbar.".into());
    }
    let root = selected_root
        .canonicalize()
        .map_err(|error| format!("Bilderordner konnte nicht geöffnet werden: {error}"))?;
    let root_text = root.to_string_lossy().to_string();
    let root_prefix = format!(
        "{}{}",
        root_text.trim_end_matches(|character| character == '\\' || character == '/'),
        std::path::MAIN_SEPARATOR
    );

    let mut connection = open_db()?;
    let transaction = connection
        .transaction()
        .map_err(|error| format!("Bildindex konnte nicht vorbereitet werden: {error}"))?;
    // Preserve rows from older catalog versions whose `root` column was added
    // later and therefore defaults to an empty string. The selected-root filter
    // below prevents them from leaking into another folder's search; they are
    // updated naturally when their files are encountered during this scan.
    transaction
        .execute(
            "DELETE FROM local_scan_seen WHERE root = ?1",
            params![root_text],
        )
        .map_err(|error| error.to_string())?;

    let mut indexed = 0_usize;
    let mut scan_complete = true;
    let mut obsolete_thumbnails = Vec::<String>::new();

    for walk_entry in WalkDir::new(&root)
        .follow_links(false)
        .max_depth(MAX_INDEX_DEPTH)
        .into_iter()
    {
        let entry = match walk_entry {
            Ok(entry) => entry,
            Err(_) => {
                // Do not purge old index rows after an incomplete scan; an
                // inaccessible subfolder must never look like deleted content.
                scan_complete = false;
                continue;
            }
        };
        if entry.file_type().is_dir() && entry.depth() >= MAX_INDEX_DEPTH {
            scan_complete = false;
            continue;
        }
        if !entry.file_type().is_file() || !is_supported_image(entry.path()) {
            continue;
        }

        let path = entry.path();
        let path_text = path.to_string_lossy().to_string();
        transaction
            .execute(
                "INSERT OR IGNORE INTO local_scan_seen(root, path) VALUES(?1, ?2)",
                params![root_text, path_text],
            )
            .map_err(|error| error.to_string())?;
        let Ok(file_metadata) = fs::metadata(path) else {
            scan_complete = false;
            continue;
        };
        let file_size = file_metadata.len();
        if file_size == 0 {
            // A temporarily truncated or locked file is not proof that its previous
            // index entry is obsolete. Keep the prior result and mark this scan partial.
            scan_complete = false;
            continue;
        }
        if file_size > MAX_INDEX_FILE_BYTES {
            // Oversized files are deliberately excluded from the index. Remove their
            // stale searchable row, but retain the partial-scan flag for all other rows.
            scan_complete = false;
            let old_thumbnail: Option<String> = transaction
                .query_row("SELECT thumb FROM imgs WHERE path = ?1", params![path_text], |row| row.get(0))
                .ok();
            transaction
                .execute("DELETE FROM imgs WHERE path = ?1", params![path_text])
                .map_err(|error| error.to_string())?;
            if let Some(thumbnail) = old_thumbnail {
                obsolete_thumbnails.push(thumbnail);
            }
            continue;
        }

        let modified = file_metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0);

        let metadata_stamp = metadata_stamp(path, &file_metadata);
        let previous: Option<(i64, i64, String, String)> = transaction
            .query_row(
                "SELECT mtime, size, thumb, meta_stamp FROM imgs WHERE path = ?1",
                params![path_text],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .ok();
        if let Some((old_modified, old_size, old_thumbnail, old_stamp)) = &previous {
            if *old_modified == modified
                && *old_size == file_size as i64
                && *old_stamp == metadata_stamp
                && Path::new(old_thumbnail).is_file()
            {
                // Repair the root marker on entries created by older catalog versions
                // without decoding or regenerating their thumbnails.
                transaction
                    .execute(
                        "UPDATE imgs SET root = ?2 WHERE path = ?1 AND root <> ?2",
                        params![path_text, root_text],
                    )
                    .map_err(|error| format!("Lokaler Bildindex konnte nicht aktualisiert werden: {error}"))?;
                continue;
            }
        }

        let decoded = match decode_index_image(path) {
            Ok(image) => image,
            Err(_) => {
                // A locked, damaged or temporarily unreadable file does not prove
                // that an older index entry is obsolete. Keep it and mark the scan
                // incomplete so stale rows elsewhere are not purged either.
                scan_complete = false;
                continue;
            }
        };

        let image_hash = dhash(&decoded);
        let metadata = image_metadata(path);
        let thumbnail_path = thumbnail_cache_path(path, &metadata_stamp);
        if !thumbnail_path.is_file() {
            write_thumbnail(&decoded, &thumbnail_path)?;
        }

        let tags = path_tags(path);
        transaction
            .execute(
                "INSERT INTO imgs(path, mtime, size, dhash, tags, metadata, meta_stamp, thumb, root)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(path) DO UPDATE SET
                    mtime = excluded.mtime,
                    size = excluded.size,
                    dhash = excluded.dhash,
                    tags = excluded.tags,
                    metadata = excluded.metadata,
                    meta_stamp = excluded.meta_stamp,
                    thumb = excluded.thumb,
                    root = excluded.root",
                params![
                    path_text,
                    modified,
                    file_size as i64,
                    image_hash,
                    tags,
                    metadata,
                    metadata_stamp,
                    thumbnail_path.to_string_lossy().to_string(),
                    root_text
                ],
            )
            .map_err(|error| format!("Bild konnte nicht in den Index übernommen werden: {error}"))?;
        if let Some((_, _, old_thumbnail, _)) = previous {
            if old_thumbnail != thumbnail_path.to_string_lossy().to_string() {
                obsolete_thumbnails.push(old_thumbnail);
            }
        }
        indexed += 1;
    }

    // Remove stale entries when files have been deleted or moved out of this root.
    if scan_complete {
        let stale_thumbnails = {
            let mut statement = transaction
                .prepare("SELECT thumb FROM imgs WHERE substr(path, 1, length(?1)) = ?1 AND path NOT IN (SELECT path FROM local_scan_seen WHERE root = ?2)")
                .map_err(|error| error.to_string())?;
            let rows = statement
                .query_map(params![root_prefix, root_text], |row| row.get::<_, String>(0))
                .map_err(|error| format!("Veraltete Miniaturen konnten nicht abgefragt werden: {error}"))?;
            let collected = rows
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| format!("Veraltete Miniaturpfade konnten nicht gelesen werden: {error}"))?;
            collected
        };
        obsolete_thumbnails.extend(stale_thumbnails);
        transaction
            .execute(
                "DELETE FROM imgs
                 WHERE substr(path, 1, length(?1)) = ?1
                   AND path NOT IN (
                       SELECT path FROM local_scan_seen WHERE root = ?2
                   )",
                params![root_prefix, root_text],
            )
            .map_err(|error| error.to_string())?;
    }
    transaction
        .execute(
            "DELETE FROM local_scan_seen WHERE root = ?1",
            params![root_text],
        )
        .map_err(|error| error.to_string())?;

    let total: i64 = transaction
        .query_row(
            "SELECT COUNT(*) FROM imgs WHERE substr(path, 1, length(?1)) = ?1",
            params![root_prefix],
            |row| row.get(0),
        )
        .map_err(|error| format!("Gesamtzahl der lokalen Bilder konnte nicht gelesen werden: {error}"))?;
    transaction
        .commit()
        .map_err(|error| format!("Bildindex konnte nicht abgeschlossen werden: {error}"))?;
    for thumbnail in obsolete_thumbnails {
        let _ = fs::remove_file(thumbnail);
    }

    Ok(IndexStats {
        indexed,
        total: total.max(0) as usize,
        complete: scan_complete,
    })
}

fn tokenize(value: &str) -> Vec<String> {
    normalize_search_text(value)
        .split_whitespace()
        .filter(|word| word.len() > 1 || word.chars().all(|character| character.is_ascii_digit()))
        .map(str::to_string)
        .collect()
}

fn query_groups(query: &str) -> Vec<Vec<String>> {
    const STOP_WORDS: &[&str] = &[
        "ein", "eine", "einer", "eines", "der", "die", "das", "den", "dem", "des",
        "und", "oder", "mit", "ohne", "im", "in", "am", "an", "auf", "bei", "fuer",
        "von", "vom", "zu", "zum", "zur", "the", "a", "an", "and", "or", "with",
        "without", "of", "on", "at", "for", "from", "to", "image", "images", "picture",
        "pictures", "photo", "photos", "bild", "bilder", "foto", "fotos",
    ];

    let words = tokenize(query);
    let has_age_context = words.iter().any(|word| {
        matches!(word.as_str(), "frau" | "frauen" | "woman" | "women")
    }) && words.iter().any(|word| word.parse::<u32>().is_ok_and(|age| (18..=99).contains(&age)));

    let mut groups = Vec::new();
    for word in words {
        if STOP_WORDS.contains(&word.as_str())
            || matches!(word.as_str(), "jahr" | "jahre" | "jahren" | "year" | "years" | "old" | "j" | "jaehrig" | "jaehrige" | "jaehrigen" | "jaehriger")
        {
            continue;
        }
        if has_age_context && word.parse::<u32>().is_ok_and(|age| (18..=99).contains(&age)) {
            continue;
        }

        let aliases: &[&str] = match word.as_str() {
            "frau" | "frauen" | "dame" | "damen" | "woman" | "women" => &["frau", "frauen", "dame", "damen", "woman", "women", "female"],
            "mann" | "maenner" | "man" | "men" => &["mann", "maenner", "man", "men", "male"],
            "blond" | "blonde" | "blondine" | "blondinen" | "blondhaarig" | "blondhaarige" => &["blond", "blonde", "blondine", "blondinen", "blondhaarig", "blondhaarige", "fairhaired"],
            "jung" | "junge" | "jungen" | "jungefrau" | "young" | "youthful" => &["jung", "junge", "jungen", "jungefrau", "young", "youthful"],
            "portraet" | "portrait" | "headshot" => &["portraet", "portrait", "headshot"],
            "haar" | "haare" | "hair" => &["haar", "haare", "hair"],
            "auto" | "autos" | "automobil" | "pkw" => &["auto", "autos", "automobil", "pkw", "car", "cars", "automobile", "vehicle"],
            "hund" | "hunde" => &["hund", "hunde", "dog", "dogs"],
            "katze" | "katzen" => &["katze", "katzen", "cat", "cats"],
            "wald" | "waelder" => &["wald", "waelder", "forest", "woodland"],
            "blume" | "blumen" => &["blume", "blumen", "flower", "flowers"],
            "meer" | "ozean" => &["meer", "ozean", "sea", "ocean"],
            "berg" | "berge" | "gebirge" => &["berg", "berge", "gebirge", "mountain", "mountains"],
            "zug" => &["zug", "train", "railway"],
            "flugzeug" => &["flugzeug", "airplane", "aircraft"],
            "wartburg" => &["wartburg"],
            "trabant" => &["trabant"],
            "polonez" => &["polonez"],
            "skoda" => &["skoda", "škoda"],
            "lada" => &["lada"],
            "fiat" => &["fiat"],
            "uaz" => &["uaz"],
            _ => &[],
        };
        let mut group = vec![word.clone()];
        for alias in aliases {
            if !group.iter().any(|item| item == alias) {
                group.push((*alias).to_string());
            }
        }
        if !groups.iter().any(|existing: &Vec<String>| existing == &group) {
            groups.push(group);
        }
    }
    groups
}

fn keep_best_hit(hits: &mut Vec<(i32, LocalHit)>, candidate: (i32, LocalHit), limit: usize) {
    hits.push(candidate);
    if hits.len() > limit.saturating_mul(4).max(40) {
        hits.sort_by(|left, right| right.0.cmp(&left.0));
        hits.truncate(limit.saturating_mul(2).max(20));
    }
}

fn is_core_local_subject(word: &str) -> bool {
    matches!(word,
        "frau" | "frauen" | "dame" | "damen" | "woman" | "women" | "female" |
        "mann" | "maenner" | "man" | "men" | "male" |
        "hund" | "hunde" | "dog" | "dogs" | "katze" | "katzen" | "cat" | "cats" |
        "pferd" | "pferde" | "horse" | "horses" | "vogel" | "voegel" | "bird" | "birds" |
        "auto" | "autos" | "automobil" | "pkw" | "car" | "cars" | "automobile" | "vehicle" |
        "wartburg" | "trabant" | "polonez" | "skoda" | "lada" | "fiat" | "uaz" |
        "haus" | "haeuser" | "house" | "building" | "gebaeude" | "architecture" |
        "baum" | "baeume" | "tree" | "trees" | "blume" | "blumen" | "flower" | "flowers" |
        "wald" | "forest" | "meer" | "sea" | "ocean" | "berg" | "berge" | "mountain" | "mountains" |
        "bruecke" | "bridge" | "zug" | "train" | "flugzeug" | "airplane" | "aircraft" |
        "schiff" | "ship" | "boot" | "boat" | "motorrad" | "motorcycle" | "fahrrad" | "bicycle"
    )
}

fn local_match_score(groups: &[Vec<String>], searchable: &HashSet<String>) -> Option<i32> {
    let numeric_groups = groups
        .iter()
        .filter(|group| group[0].chars().all(|character| character.is_ascii_digit()))
        .collect::<Vec<_>>();
    let semantic_groups = groups
        .iter()
        .filter(|group| !group[0].chars().all(|character| character.is_ascii_digit()))
        .collect::<Vec<_>>();

    let numeric_matches = numeric_groups
        .iter()
        .filter(|group| group.iter().any(|term| searchable.contains(term)))
        .count();
    if numeric_matches != numeric_groups.len() {
        return None;
    }

    let semantic_matches = semantic_groups
        .iter()
        .filter(|group| group.iter().any(|term| searchable.contains(term)))
        .count();
    let core_groups = semantic_groups
        .iter()
        .filter(|group| is_core_local_subject(&group[0]))
        .collect::<Vec<_>>();
    let core_matches = core_groups
        .iter()
        .filter(|group| group.iter().any(|term| searchable.contains(term)))
        .count();
    // Require the principal subject, while allowing descriptive attributes such
    // as colour, age, season or lighting to remain optional ranking signals.
    let enough_matches = if core_groups.is_empty() {
        semantic_matches >= if semantic_groups.len() >= 2 { 2 } else { 1 }
    } else {
        core_matches >= if core_groups.len() > 1 { 2 } else { 1 }
    };
    if !enough_matches {
        return None;
    }

    Some((semantic_matches as i32 * 10) + (numeric_matches as i32 * 14) + (core_matches as i32 * 12))
}

pub fn search_text(query: &str, limit: usize) -> Vec<LocalHit> {
    search_text_filtered(query, limit, None)
}

/// Search only the selected directory tree. The path is canonicalized exactly
/// like it is during indexing, so previously indexed sibling folders are excluded.
pub fn search_in_folder(query: &str, limit: usize, directory: &str) -> Vec<LocalHit> {
    let Ok(root) = Path::new(directory).canonicalize() else {
        return Vec::new();
    };
    let root_text = root.to_string_lossy().to_string();
    let root_prefix = format!(
        "{}{}",
        root_text.trim_end_matches(|character| character == '\\' || character == '/'),
        std::path::MAIN_SEPARATOR
    );
    search_text_filtered(query, limit, Some(root_prefix))
}

fn searchable_local_fields(path: &str, tags: &str, metadata: &str, root_filter: Option<&str>) -> HashSet<String> {
    let path_for_search = if let Some(root) = root_filter {
        let root_path = Path::new(root.trim_end_matches(|character| character == '\\' || character == '/'));
        Path::new(path)
            .strip_prefix(root_path)
            .map(|relative| relative.to_string_lossy().into_owned())
            .unwrap_or_else(|_| path.to_string())
    } else {
        path.to_string()
    };

    // `tags` in legacy catalogs contain the complete absolute path. In a scoped
    // folder search, ignore that duplicate field so the selected root's own name
    // cannot make every image below it look like a match. The relative path still
    // contains filenames and meaningful subfolder names.
    let searchable = if root_filter.is_some() {
        format!("{path_for_search} {metadata}")
    } else {
        format!("{path_for_search} {tags} {metadata}")
    };
    tokenize(&searchable).into_iter().collect()
}

fn search_text_filtered(query: &str, limit: usize, root_filter: Option<String>) -> Vec<LocalHit> {
    let groups = query_groups(query);
    if groups.is_empty() {
        return Vec::new();
    }
    let Ok(connection) = open_db() else {
        return Vec::new();
    };
    let Ok(mut statement) = connection.prepare(
        "SELECT path, tags, metadata, thumb FROM imgs WHERE (?1 IS NULL OR substr(path, 1, length(?1)) = ?1)",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = statement.query_map(params![root_filter], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    }) else {
        return Vec::new();
    };

    let requested = limit.clamp(1, 20);
    let mut best_hits = Vec::new();

    for row in rows.flatten() {
        let (path, tags, metadata, preview_path) = row;
        let searchable = searchable_local_fields(&path, &tags, &metadata, root_filter.as_deref());

        let Some(mut score) = local_match_score(&groups, &searchable) else {
            continue;
        };

        let filename = Path::new(&path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        if normalize_search_text(&filename).contains(&normalize_search_text(query)) {
            score += 8;
        }
        keep_best_hit(
            &mut best_hits,
            (
                score,
                LocalHit {
                    path,
                    title: filename,
                    tags,
                    metadata,
                    preview_path,
                    distance: 0,
                },
            ),
            requested,
        );
    }

    best_hits.sort_by(|left, right| right.0.cmp(&left.0));
    best_hits
        .into_iter()
        .take(requested)
        .map(|(_, hit)| hit)
        .collect()
}

pub fn search_similar(data_url: &str, limit: usize) -> Result<Vec<LocalHit>, String> {
    let payload = data_url
        .split_once(',')
        .map(|(_, value)| value)
        .ok_or("Ungültiges Referenzbild")?;
    let raw = image_utils::decode_base64_bounded(payload)?;
    let image = image_utils::decode_bytes(&raw)?;
    let target_hash = dhash(&image) as u64;
    drop(image);
    let connection = open_db()?;
    let mut statement = connection
        .prepare("SELECT path, dhash, tags, metadata, thumb FROM imgs")
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([], |row| {
            let path: String = row.get(0)?;
            let image_hash: i64 = row.get(1)?;
            let tags: String = row.get(2)?;
            let metadata: String = row.get(3)?;
            let preview_path: String = row.get(4)?;
            let filename = Path::new(&path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let distance = ((image_hash as u64) ^ target_hash).count_ones();
            Ok(LocalHit {
                path,
                title: filename,
                tags,
                metadata,
                preview_path,
                distance,
            })
        })
        .map_err(|error| error.to_string())?;

    let requested = limit.clamp(1, 20);
    let mut hits = Vec::new();
    for row in rows.flatten() {
        keep_best_hit(&mut hits, (-(row.distance as i32), row), requested);
    }
    hits.sort_by(|left, right| right.0.cmp(&left.0));
    Ok(hits
        .into_iter()
        .take(requested)
        .map(|(_, hit)| hit)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn german_age_is_removed_from_local_keyword_search() {
        let groups = query_groups("Frau 20 Jahre blond");
        assert!(groups.iter().any(|group| group.contains(&"frau".to_string())));
        assert!(groups.iter().any(|group| group.contains(&"blonde".to_string())));
        assert!(!groups.iter().any(|group| group.contains(&"20".to_string())));
    }

    #[test]
    fn age_adjective_is_ignored_when_searching_local_metadata() {
        let groups = query_groups("20-jährige Frau blond");
        assert!(groups.iter().any(|group| group.contains(&"frau".to_string())));
        assert!(groups.iter().any(|group| group.contains(&"blond".to_string())));
        assert!(!groups.iter().any(|group| group.iter().any(|word| word.contains("20"))));
    }

    #[test]
    fn numeric_model_identifier_remains_mandatory() {
        let groups = query_groups("Wartburg 353");
        assert!(groups.iter().any(|group| group.contains(&"353".to_string())));
    }

    #[test]
    fn local_search_matches_folder_names_and_embedded_metadata() {
        let groups = query_groups("Wartburg 353");
        let folder_and_metadata = tokenize("Sammlung Ost Fahrzeug Wartburg 353 Limousine").into_iter().collect();
        assert!(local_match_score(&groups, &folder_and_metadata).is_some());

        let wrong_model = tokenize("Sammlung Ost Fahrzeug Wartburg 311 Limousine").into_iter().collect();
        assert!(local_match_score(&groups, &wrong_model).is_none());
    }

    #[test]
    fn local_age_search_uses_subject_and_description_without_age_gate() {
        let groups = query_groups("Frau 20 Jahre blond");
        let metadata = tokenize("Portrait blonde woman studio").into_iter().collect();
        assert!(local_match_score(&groups, &metadata).is_some());
    }

    #[test]
    fn local_search_accepts_primary_subject_without_optional_attribute_metadata() {
        let groups = query_groups("Frau 20 Jahre blond");
        let subject_only = tokenize("Portrait woman outdoors").into_iter().collect();
        assert!(local_match_score(&groups, &subject_only).is_some());
    }

    #[test]
    fn local_search_does_not_accept_attribute_without_primary_subject() {
        let groups = query_groups("Frau 20 Jahre blond");
        let attribute_only = tokenize("Blonde hair closeup").into_iter().collect();
        assert!(local_match_score(&groups, &attribute_only).is_none());
    }

    #[test]
    fn local_search_normalizes_german_characters() {
        assert_eq!(normalize_search_text("Straße ÄÖÜ"), "strasse aeoeue");
    }

    #[test]
    fn scoped_local_search_does_not_match_only_the_selected_root_name() {
        let fields = searchable_local_fields(
            "C:\\Bilder\\Frau\\Urlaub\\auto.jpg",
            "c bilder frau urlaub auto jpg",
            "",
            Some("C:\\Bilder\\Frau\\"),
        );
        let woman_groups = query_groups("Frau");
        assert!(local_match_score(&woman_groups, &fields).is_none());
    }

    #[test]
    fn scoped_local_search_matches_relative_subfolders_and_filenames() {
        let fields = searchable_local_fields(
            "C:\\Bilder\\Sammlung\\Frau\\blonde_portraits\\bild.jpg",
            "c bilder sammlung frau blonde portraits bild jpg",
            "",
            Some("C:\\Bilder\\Sammlung\\"),
        );
        let groups = query_groups("Frau blond");
        assert!(local_match_score(&groups, &fields).is_some());
    }

    #[test]
    fn selected_folder_prefix_does_not_match_sibling_folder_names() {
        let root_prefix = "C:\\Bilder\\Familie\\";
        assert!("C:\\Bilder\\Familie\\Urlaub\\bild.jpg".starts_with(root_prefix));
        assert!("C:\\Bilder\\Familie\\bild.jpg".starts_with(root_prefix));
        assert!(!"C:\\Bilder\\Familienfest\\bild.jpg".starts_with(root_prefix));
    }

    #[test]
    fn iptc_keywords_are_read_from_iim_records() {
        let mut data = vec![0x1c, 2, 25, 0, 8];
        data.extend_from_slice(b"Wartburg");
        assert_eq!(parse_iptc_iim(&data), vec!["Wartburg"]);
    }

    #[test]
    fn photoshop_iptc_resource_is_parsed_safely() {
        let mut payload = b"Photoshop 3.0\0".to_vec();
        payload.extend_from_slice(b"8BIM");
        payload.extend_from_slice(&0x0404_u16.to_be_bytes());
        payload.extend_from_slice(&[0, 0]); // Empty Pascal name plus padding.
        let iim = [0x1c, 2, 25, 0, 8, b'W', b'a', b'r', b't', b'b', b'u', b'r', b'g'];
        payload.extend_from_slice(&(iim.len() as u32).to_be_bytes());
        payload.extend_from_slice(&iim);
        assert_eq!(parse_photoshop_iptc(&payload), vec!["Wartburg"]);
    }

    #[test]
    fn png_text_metadata_reads_searchable_fields_only() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let payload = b"Description\0Wartburg 353 in winter";
        png.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        png.extend_from_slice(b"tEXt");
        png.extend_from_slice(payload);
        png.extend_from_slice(&[0; 4]); // CRC is irrelevant to the bounded metadata reader.
        assert!(parse_png_text_metadata(&png).join(" ").contains("Wartburg 353"));
    }

    #[test]
    fn legacy_database_schema_is_upgraded_before_index_use() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE imgs (path TEXT PRIMARY KEY, mtime INTEGER NOT NULL DEFAULT 0, dhash INTEGER NOT NULL DEFAULT 0, tags TEXT NOT NULL DEFAULT '', thumb TEXT NOT NULL DEFAULT '');",
            )
            .unwrap();
        ensure_column(&connection, "root", "TEXT NOT NULL DEFAULT ''").unwrap();
        ensure_column(&connection, "size", "INTEGER NOT NULL DEFAULT 0").unwrap();
        ensure_column(&connection, "metadata", "TEXT NOT NULL DEFAULT ''").unwrap();
        ensure_column(&connection, "meta_stamp", "TEXT NOT NULL DEFAULT ''").unwrap();
        connection
            .execute_batch(
                "CREATE INDEX idx_imgs_root_test ON imgs(root); CREATE INDEX idx_imgs_path_test ON imgs(path);",
            )
            .unwrap();
        let columns = {
            let mut statement = connection.prepare("PRAGMA table_info(imgs)").unwrap();
            statement
                .query_map([], |row| row.get::<_, String>(1))
                .unwrap()
                .filter_map(Result::ok)
                .collect::<HashSet<_>>()
        };
        for required in ["root", "size", "metadata", "meta_stamp"] {
            assert!(columns.contains(required));
        }
    }

    #[test]
    fn only_supported_image_extensions_are_indexed() {
        assert!(is_supported_image(Path::new("Bild.JPEG")));
        assert!(is_supported_image(Path::new("Archiv.tiff")));
        assert!(!is_supported_image(Path::new("Dokument.pdf")));
    }
}
