//! UI-Helfer-Funktionen: reine Rust-Helfer ohne Slint-Card-Typen.
//! Karten-Erstellung bleibt in main.rs, da Slint-Export-Structs dort durch
//! slint::include_modules!() generiert werden und nicht aus ui_helpers importiert
//! werden können.

use crate::app_types::BatchImageState;
use crate::image_utils;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use slint::{ModelRc, SharedString, VecModel};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashSet;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::atomic::AtomicUsize;
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;

use crate::events::{BatchFilePreview, UiEvent};

/// Baut ein ModelRc<SharedString> aus einem String-Iterator.
pub fn strings(values: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        values.into_iter().map(SharedString::from).collect::<Vec<_>>(),
    ))
}

/// Dekodiert eine Data-URL, erstellt eine PNG-Vorschau und cached sie im Temp-Ordner.
pub fn slint_image_from_data_url(data_url: &str, cache_name: &str) -> Result<slint::Image, String> {
    let encoded = data_url.split_once(',').map(|(_, payload)| payload).unwrap_or(data_url);
    let raw = image_utils::decode_base64_bounded(encoded)?;
    let decoded = image_utils::decode_bytes(&raw)?;
    let preview = decoded.thumbnail(1600, 1600);
    let cache_dir = std::env::temp_dir().join("KI-Bildstudio-Lokal").join("image-cache");
    fs::create_dir_all(&cache_dir).map_err(|e| format!("Bildcache kann nicht angelegt werden: {e}"))?;
    let safe_name = cache_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();
    let mut hasher = DefaultHasher::new();
    data_url.hash(&mut hasher);
    let path = cache_dir.join(format!("{safe_name}_{:016x}.png", hasher.finish()));
    let cached_is_valid = path.exists() && image_utils::open_path(&path).is_ok();
    if !cached_is_valid {
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        preview
            .save(&path)
            .map_err(|e| format!("Bildvorschau kann nicht gespeichert werden: {e}"))?;
    }
    slint::Image::load_from_path(&path).map_err(|e| format!("Bildvorschau kann nicht angezeigt werden: {e}"))
}

/// Baut einen kanonischen Schlüssel für einen Batch-Pfad (canonicalize + lowercase).
pub fn batch_path_key(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_lowercase()
}

/// Bereitet eine Batch-Vorschau aus einer lokalen Datei vor.
pub fn prepare_batch_preview(path: &Path) -> Result<BatchFilePreview, String> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") {
        return Err(
            "Dateiformat nicht unterstützt (PNG, JPG, WEBP oder BMP verwenden)".into(),
        );
    }
    let decoded = image_utils::open_path(path)?;
    let thumbnail = decoded.thumbnail(420, 300);
    let mut buffer = std::io::Cursor::new(Vec::new());
    thumbnail
        .write_to(&mut buffer, image::ImageFormat::Png)
        .map_err(|error| format!("Miniatur konnte nicht erstellt werden: {error}"))?;
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    Ok(BatchFilePreview {
        path: path.to_string_lossy().to_string(),
        name,
        data_url: format!("data:image/png;base64,{}", B64.encode(buffer.into_inner())),
    })
}

/// Erzeugt eine Data-URL für ein Referenzbild aus einer lokalen Datei.
pub fn reference_data_url(path: &Path) -> Result<String, String> {
    let image = image_utils::open_path(path)?.thumbnail(768, 768);
    let mut cursor = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut cursor, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(format!("data:image/png;base64,{}", B64.encode(cursor.into_inner())))
}

/// Führt eine asynchrone Zukunft in einem eigenen Thread mit Tokio-Runtime aus.
pub fn spawn_async<F, T>(future: F, done: impl FnOnce(T) + Send + 'static) -> std::thread::JoinHandle<()>
where
    F: std::future::Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                eprintln!("Tokio-Runtime für Hintergrundaufgabe konnte nicht gestartet werden: {error}");
                return;
            }
        };
        let result = runtime.block_on(future);
        done(result);
    })
}

/// Queue-Batch-Pfade in einen Hintergrund-Thread für Vorschau-Vorbereitung.
/// Sendet UiEvent::BatchFilesReady und UiEvent::Message über den Event-Kanal zurück.
pub fn queue_batch_paths(
    paths: Vec<PathBuf>,
    batch_images: Arc<Mutex<Vec<BatchImageState>>>,
    pending: Arc<Mutex<HashSet<String>>>,
    generation: Arc<AtomicUsize>,
    events: mpsc::Sender<UiEvent>,
    initial_prompt: String,
    individual_prompts: bool,
) {
    if paths.is_empty() {
        return;
    }
    let existing = batch_images
        .lock()
        .map(|items| {
            items
                .iter()
                .map(|item| batch_path_key(&item.path))
                .collect::<HashSet<_>>()
        })
        .unwrap_or_default();
    let mut accepted_paths = Vec::new();
    let mut rejected = Vec::new();
    let mut seen = existing;
    let mut pending_guard = match pending.lock() {
        Ok(value) => value,
        Err(_) => return,
    };
    let mut available = 50usize.saturating_sub(seen.len().saturating_add(pending_guard.len()));
    for path in paths {
        if !path.is_file() {
            rejected.push(format!("{} – keine Datei", path.display()));
            continue;
        }
        let key = batch_path_key(&path);
        if seen.contains(&key) || pending_guard.contains(&key) {
            continue;
        }
        if available == 0 {
            rejected.push("Maximal 50 Bilder pro Stapel; weitere Dateien wurden ausgelassen".into());
            continue;
        }
        let ext = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") {
            rejected.push(format!(
                "{} – nicht unterstütztes Format",
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            ));
            continue;
        }
        pending_guard.insert(key.clone());
        seen.insert(key);
        accepted_paths.push(path);
        available -= 1;
    }
    drop(pending_guard);

    if accepted_paths.is_empty() {
        let message = if rejected.is_empty() {
            "Keine neuen Bilddateien hinzugefügt".to_string()
        } else {
            format!(
                "Keine Bilder hinzugefügt: {}",
                rejected.iter().take(3).cloned().collect::<Vec<_>>().join("; ")
            )
        };
        let _ = events.send(UiEvent::Message(message));
        return;
    }
    let attempted = accepted_paths
        .iter()
        .map(|path| batch_path_key(path))
        .collect::<Vec<_>>();
    let generation_id = generation.load(std::sync::atomic::Ordering::SeqCst);
    let _ = events.send(UiEvent::Message(
        format!("{} Bilddatei(en) werden geprüft und als Miniaturen vorbereitet …", accepted_paths.len()).into(),
    ));
    let events_clone = events.clone();
    thread::spawn(move || {
        let mut prepared = Vec::new();
        for path in accepted_paths {
            match prepare_batch_preview(&path) {
                Ok(item) => prepared.push(item),
                Err(error) => rejected.push(format!(
                    "{} – {error}",
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                )),
            }
        }
        let _ = events_clone.send(UiEvent::BatchFilesReady {
            items: prepared,
            rejected,
            attempted,
            generation: generation_id,
            initial_prompt,
            individual_prompts,
        });
    });
}
