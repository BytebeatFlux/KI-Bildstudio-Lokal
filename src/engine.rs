use crate::{config, events::{EventSender, UiEvent}, hardware};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::{env, fs, io::Cursor, path::{Path, PathBuf}};

#[derive(Serialize, Clone)]
pub struct EngineStatus {
    pub installed: bool,
    pub engine_dir: String,
    pub backend: String,
}

#[derive(Deserialize)]
struct GhRelease {
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

fn legacy_engine_dir() -> PathBuf {
    config::app_data_dir().join("engine")
}

fn user_backend_dir(backend: &str) -> PathBuf {
    legacy_engine_dir().join(backend_folder(backend))
}

fn portable_engine_root() -> Option<PathBuf> {
    env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

fn backend_folder(backend: &str) -> &'static str {
    match backend {
        "cpu" => "engine-cpu",
        "cuda12" => "engine-cuda12",
        _ => "engine-vulkan",
    }
}

fn canonical_backend(choice: &str) -> String {
    match choice.trim().to_ascii_lowercase().as_str() {
        "cpu" => "cpu".into(),
        "cuda" | "cuda12" | "cuda0" => "cuda12".into(),
        "vulkan" | "vulkan0" => "vulkan".into(),
        _ => hardware::detect().recommended_backend,
    }
}

fn backend_candidates(choice: &str) -> Vec<String> {
    let preferred = canonical_backend(choice);
    if choice.trim().eq_ignore_ascii_case("auto") || choice.trim().is_empty() {
        let mut candidates = vec![preferred.clone(), "vulkan".into(), "cpu".into()];
        candidates.dedup();
        candidates
    } else {
        vec![preferred]
    }
}

fn find_existing_backend(root: &Path, backends: &[String]) -> Option<PathBuf> {
    backends.iter().find_map(|backend| {
        let candidate = root.join(backend_folder(backend));
        candidate.join("sd-server.exe").is_file().then_some(candidate)
    })
}

fn is_writable_directory(path: &Path) -> bool {
    if fs::create_dir_all(path).is_err() {
        return false;
    }
    let probe = path.join(format!(".ki-bildstudio-write-test-{}", std::process::id()));
    match fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(probe);
            true
        }
        Err(_) => false,
    }
}

fn target_engine_dir(backend: &str) -> PathBuf {
    // Portable builds update their adjacent engine directory when writable.
    // Installed builds are under Program Files and therefore use user LocalAppData
    // for optional in-app downloads such as CUDA.
    if let Some(root) = portable_engine_root() {
        let portable = root.join(backend_folder(backend));
        if portable.is_dir() && is_writable_directory(&portable) {
            return portable;
        }
    }

    let user = user_backend_dir(backend);
    let _ = fs::create_dir_all(&user);
    user
}

pub fn engine_dir_for(backend_choice: &str) -> PathBuf {
    let candidates = backend_candidates(backend_choice);

    // Per-user engine updates override the bundled copies.
    if let Some(found) = find_existing_backend(&legacy_engine_dir(), &candidates) {
        return found;
    }

    // Portable ZIP and installed Program Files both carry adjacent engine folders.
    if let Some(root) = portable_engine_root() {
        if let Some(found) = find_existing_backend(&root, &candidates) {
            return found;
        }
    }

    // Backward compatibility with earlier releases using one flat engine folder.
    let old_flat = legacy_engine_dir().join("sd-server.exe");
    if old_flat.is_file() {
        return legacy_engine_dir();
    }

    user_backend_dir(&candidates[0])
}

pub fn engine_dir() -> PathBuf {
    let cfg = config::load();
    engine_dir_for(&cfg.backend_choice)
}

pub fn find_server_exe() -> Option<PathBuf> {
    let cfg = config::load();
    let path = engine_dir_for(&cfg.backend_choice).join("sd-server.exe");
    path.is_file().then_some(path)
}

pub fn status(backend_choice: &str) -> EngineStatus {
    let dir = engine_dir_for(backend_choice);
    let installed = dir.join("sd-server.exe").is_file();
    let backend = match dir.file_name().and_then(|name| name.to_str()) {
        Some("engine-cpu") => "cpu".to_string(),
        Some("engine-vulkan") => "vulkan".to_string(),
        Some("engine-cuda12") => "cuda12".to_string(),
        _ => canonical_backend(backend_choice),
    };
    EngineStatus {
        installed,
        engine_dir: dir.to_string_lossy().into_owned(),
        backend,
    }
}

async fn dl_zip(events: &EventSender, url: &str, label: &str, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|error| format!("Engine-Ordner kann nicht angelegt werden: {error}"))?;
    let client = reqwest::Client::builder()
        .user_agent("BytebeatFluxStudio/0.7.8")
        .build()
        .map_err(|error| error.to_string())?;
    let response = client.get(url).send().await.map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {} beim Engine-Download", response.status()));
    }

    let total = response.content_length().unwrap_or(0);
    let mut received = 0u64;
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| error.to_string())?;
        received += chunk.len() as u64;
        bytes.extend_from_slice(&chunk);
        let percent = if total > 0 {
            ((received * 100) / total).min(99) as u8
        } else {
            50
        };
        let _ = events.send(UiEvent::EngineProgress {
            file: label.into(),
            percent,
            detail: format!("{:.1} MB", received as f64 / 1_048_576.0),
        });
    }

    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| format!("Engine-Archiv ist ungültig: {error}"))?;
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(|error| error.to_string())?;
        if file.is_dir() {
            continue;
        }
        if let Some(name) = Path::new(file.name()).file_name() {
            let output = dest.join(name);
            let mut target = fs::File::create(&output)
                .map_err(|error| format!("{} kann nicht geschrieben werden: {error}", output.display()))?;
            std::io::copy(&mut file, &mut target).map_err(|error| error.to_string())?;
        }
    }

    if !dest.join("sd-server.exe").is_file() {
        return Err(format!("Das Engine-Archiv enthält keine sd-server.exe: {}", dest.display()));
    }
    Ok(())
}

pub async fn install(events: EventSender, backend: String) -> Result<EngineStatus, String> {
    let backend = canonical_backend(&backend);
    let client = reqwest::Client::builder()
        .user_agent("BytebeatFluxStudio/0.7.8")
        .build()
        .map_err(|error| error.to_string())?;
    let release: GhRelease = client
        .get("https://api.github.com/repos/leejet/stable-diffusion.cpp/releases/latest")
        .send()
        .await
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?
        .json()
        .await
        .map_err(|error| error.to_string())?;

    let suffix = match backend.as_str() {
        "cuda12" => "-bin-win-cuda12-x64.zip",
        "cpu" => "-bin-win-cpu-x64.zip",
        _ => "-bin-win-vulkan-x64.zip",
    };
    let package = release.assets.iter()
        .find(|asset| asset.name.ends_with(suffix))
        .ok_or_else(|| format!("Kein passendes Engine-Paket für {backend} gefunden"))?;

    let destination = target_engine_dir(&backend);
    dl_zip(&events, &package.browser_download_url, &package.name, &destination).await?;

    if backend == "cuda12" {
        if let Some(runtime) = release.assets.iter()
            .find(|asset| asset.name.contains("cudart") && asset.name.ends_with(".zip"))
        {
            dl_zip(&events, &runtime.browser_download_url, &runtime.name, &destination).await?;
        }
    }

    let _ = events.send(UiEvent::EngineProgress {
        file: "Fertig".into(),
        percent: 100,
        detail: "Bereit".into(),
    });
    Ok(status(&backend))
}
