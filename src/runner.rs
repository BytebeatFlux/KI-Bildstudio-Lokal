use crate::{
    config::{self, AppConfig},
    engine,
    events::{EventSender, UiEvent},
    hardware,
    image_utils,
    models::ModelManifest,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Cursor,
    net::{SocketAddr, TcpStream},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const SERVER_ADDR: &str = "127.0.0.1:1235";
const SERVER_BASE: &str = "http://127.0.0.1:1235";

pub struct RunnerState {
    pub proc: Mutex<Option<Child>>,
    pub cur_model: Mutex<Option<ModelManifest>>,
    pub loading: AtomicBool,
    pub stopping: AtomicBool,
    pub batch_cancel: AtomicBool,
    pub last_job: Mutex<Option<String>>,
    pub last_err: Mutex<String>,
    control: Mutex<()>,
    started_at: Mutex<Option<Instant>>,
}

impl Default for RunnerState {
    fn default() -> Self {
        Self {
            proc: Mutex::new(None),
            cur_model: Mutex::new(None),
            loading: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            batch_cancel: AtomicBool::new(false),
            last_job: Mutex::new(None),
            last_err: Mutex::new(String::new()),
            control: Mutex::new(()),
            started_at: Mutex::new(None),
        }
    }
}

fn log_path() -> PathBuf {
    config::app_data_dir().join("sd_server.log")
}

fn nonempty_file(path: &Path) -> bool {
    path.is_file() && fs::metadata(path).map(|metadata| metadata.len() > 0).unwrap_or(false)
}

fn required_component_files(model_dir: &Path, model: &ModelManifest) -> Vec<String> {
    let mut missing = Vec::new();
    let mut required = vec![
        ("Diffusionsmodell", model.diffusion_file.as_str()),
        ("Textencoder", model.llm_file.as_str()),
        ("VAE", model.vae_file.as_str()),
    ];
    if !model.uncond_file.is_empty() {
        required.push(("Unconditional-Modell", model.uncond_file.as_str()));
    }
    if !model.llm_vision_file.is_empty() {
        required.push(("Vision-Encoder", model.llm_vision_file.as_str()));
    }

    for (label, file_name) in required {
        if file_name.is_empty() || !nonempty_file(&model_dir.join(file_name)) {
            missing.push(format!("{label}: {file_name}"));
        }
    }
    if !model.lora_file.is_empty() && !nonempty_file(&model_dir.join(&model.lora_file)) {
        missing.push(format!("LoRA: {}", model.lora_file));
    }
    missing
}

fn resolve_dir(models_dir: &str, model: &ModelManifest) -> Result<PathBuf, String> {
    if models_dir.trim().is_empty() {
        return Err("Der Modellordner ist nicht festgelegt. Bitte unter Einstellungen einen Modellordner wählen.".into());
    }
    let root = Path::new(models_dir);
    if !root.is_dir() {
        return Err(format!("Der Modellordner existiert nicht: {}", root.display()));
    }

    // Users may choose either the central model-library root or the model's
    // own folder in Settings. Accept both layouts before probing child folders.
    let mut candidates = vec![root.to_path_buf(), root.join(&model.id)];
    if let Ok(entries) = fs::read_dir(root) {
        let mut children = entries.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect::<Vec<_>>();
        children.sort();
        candidates.extend(children);
    }
    // Rekursiv alle Unterordner auf jeder Ebene hinzufügen, damit Modelle
    // auch in tief verschachtelten Modellordnern gefunden werden.
    let mut all_dirs = Vec::new();
    collect_dirs_recursive(root, &mut all_dirs);
    for d in all_dirs {
        if !candidates.iter().any(|c| c == &d) {
            candidates.push(d);
        }
    }
    candidates.dedup();

    for candidate in &candidates {
        if candidate.is_dir() && required_component_files(candidate, model).is_empty() {
            return Ok(candidate.clone());
        }
    }

    let preferred = root.join(&model.id);
    let missing = required_component_files(&preferred, model);
    let list = if missing.is_empty() {
        "Modellkomponenten konnten keinem gültigen Modellordner zugeordnet werden.".to_string()
    } else {
        missing.join("; ")
    };
    Err(format!(
        "Das Modell '{}' ist unvollständig. Fehlende oder leere Dateien: {}. Modellordner: {}",
        model.name,
        list,
        preferred.display()
    ))
}

/// Sammelt alle Unterordner rekursiv auf jeder Tiefe.
fn collect_dirs_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.push(path.clone());
                collect_dirs_recursive(&path, out);
            }
        }
    }
}

fn backend_assignment(cfg: &AppConfig) -> Option<&'static str> {
    match cfg.backend_choice.trim().to_ascii_lowercase().as_str() {
        "auto" | "" => None,
        "vulkan" | "vulkan0" => Some("vulkan0"),
        "cuda" | "cuda12" | "cuda0" => Some("cuda0"),
        "cpu" => Some("cpu"),
        _ => None,
    }
}

fn build_args(cfg: &AppConfig, model: &ModelManifest, model_dir: &Path) -> Vec<String> {
    let hw = hardware::detect();
    let mut args = vec![
        "--diffusion-model".into(),
        model_dir.join(&model.diffusion_file).to_string_lossy().into_owned(),
        "--llm".into(),
        model_dir.join(&model.llm_file).to_string_lossy().into_owned(),
        "--vae".into(),
        model_dir.join(&model.vae_file).to_string_lossy().into_owned(),
    ];

    if !model.uncond_file.is_empty() {
        args.extend(["--uncond-diffusion-model".into(), model_dir.join(&model.uncond_file).to_string_lossy().into_owned()]);
    }
    if !model.llm_vision_file.is_empty() {
        args.extend(["--llm_vision".into(), model_dir.join(&model.llm_vision_file).to_string_lossy().into_owned()]);
    }
    if !model.lora_file.is_empty() {
        args.extend(["--lora-model-dir".into(), model_dir.to_string_lossy().into_owned()]);
    }

    args.extend(model.extra_args.clone());
    if let Some(backend) = backend_assignment(cfg) {
        // stable-diffusion.cpp expects actual device identifiers (e.g. vulkan0/cuda0),
        // not the UI labels "Vulkan" or "CUDA 12".
        args.extend(["--backend".into(), backend.into()]);
    }
    args.extend([
        "--auto-fit".into(), "on".into(),
        "--vae-tiling".into(),
        "--flash-attn".into(), "auto".into(),
        "-s".into(), "-1".into(),
        "--steps".into(), model.steps.to_string(),
        "--cfg-scale".into(), model.cfg.to_string(),
    ]);
    if backend_assignment(cfg) == Some("vulkan0") && hw.vram_mb <= 4096 {
        // iGPU mit geteiltem Speicher: großzügiges Budget (der Nutzer hat 31 GB RAM und
        // erreicht während der Generierung nur ~14 GB). Der 0x119-Bluescreen war kein
        // Speicher-Problem, sondern das Windows-TDR-Timeout bei langen Vulkan-Kernels —
        // Gegenmittel: TdrDelay in der Registry (siehe Hilfe, Kapitel Hardware).
        let max_gb = ((hw.ram_gb * 0.35).round() as u64).clamp(4, 14);
        args.extend(["--max-vram".into(), format!("vulkan0={max_gb}")]);
    }
    args
}

fn stop_server_inner(state: &RunnerState) {
    if let Ok(mut guard) = state.proc.lock() {
        if let Some(mut child) = guard.take() {
            let pid = child.id().to_string();
            let _ = Command::new("taskkill")
                .args(["/PID", &pid, "/T", "/F"])
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    if let Ok(mut model) = state.cur_model.lock() { *model = None; }
    if let Ok(mut error) = state.last_err.lock() { error.clear(); }
    if let Ok(mut job) = state.last_job.lock() { *job = None; }
    if let Ok(mut started) = state.started_at.lock() { *started = None; }
    state.loading.store(false, Ordering::SeqCst);
    state.stopping.store(false, Ordering::SeqCst);
}

pub fn stop_server(state: &RunnerState) {
    state.stopping.store(true, Ordering::SeqCst);
    state.loading.store(true, Ordering::SeqCst);
    let _operation = state.control.lock().ok();
    stop_server_inner(state);
}

fn record_start_error(state: &RunnerState, error: &str) {
    state.loading.store(false, Ordering::SeqCst);
    if let Ok(mut last) = state.last_err.lock() { *last = error.to_string(); }
}

pub fn start_server(state: &Arc<RunnerState>, cfg: AppConfig, model: ModelManifest) -> Result<(), String> {
    let _operation = match state.control.lock() {
        Ok(guard) => guard,
        Err(_) => {
            let error = "Modellsteuerung ist blockiert (Steuerungs-Lock beschädigt)".to_string();
            record_start_error(state, &error);
            return Err(error);
        }
    };

    let result = start_server_locked(state, cfg, model);
    if let Err(error) = &result {
        // Every early-return path must release the UI's loading state. Otherwise
        // the button remains stuck on "Startet …" although no process exists.
        record_start_error(state, error);
    }
    result
}

fn start_server_locked(state: &RunnerState, cfg: AppConfig, model: ModelManifest) -> Result<(), String> {
    // Clicking Load for the same live model is a no-op, not a second server process.
    let previous_start_failed = state.last_err.lock().map(|error| !error.is_empty()).unwrap_or(true);
    let same_model_running = !previous_start_failed
        && state.cur_model.lock().ok().and_then(|current| current.as_ref().map(|item| item.id == model.id)).unwrap_or(false)
        && state.proc.lock().ok().and_then(|mut child| child.as_mut().map(|process| process.try_wait().map(|status| status.is_none()).unwrap_or(false))).unwrap_or(false);
    if same_model_running {
        state.loading.store(false, Ordering::SeqCst);
        return Ok(());
    }

    // Validate the new model completely before stopping a currently working server.
    // A bad selection must never take down the model that is already available.
    let model_dir = resolve_dir(&cfg.models_dir, &model)?;
    let missing = required_component_files(&model_dir, &model);
    if !missing.is_empty() {
        return Err(format!("Modell '{}' kann nicht geladen werden: {}", model.name, missing.join("; ")));
    }
    let executable = engine::find_server_exe().ok_or_else(|| format!("sd-server.exe wurde nicht gefunden. Erwartet unter: {}", engine::engine_dir().join("sd-server.exe").display()))?;
    if !nonempty_file(&executable) {
        return Err(format!("Die Engine-Datei ist leer oder unvollständig: {}", executable.display()));
    }

    stop_server_inner(state);
    // Keep the UI in its loading state while the new process is prepared and spawned.
    state.loading.store(true, Ordering::SeqCst);
    let address: SocketAddr = SERVER_ADDR.parse().map_err(|error| format!("Ungültige Serveradresse: {error}"))?;
    if TcpStream::connect_timeout(&address, Duration::from_millis(180)).is_ok() {
        return Err(format!("Port 1235 ist bereits belegt. Bitte ein anderes KI-Bildstudio-Fenster schließen oder den fremden sd-server.exe-Prozess beenden."));
    }

    let arguments = build_args(&cfg, &model, &model_dir);
    if let Some(parent) = log_path().parent() { fs::create_dir_all(parent).map_err(|error| error.to_string())?; }
    let mut command = Command::new(&executable);
    command
        .args(["--listen-ip", "127.0.0.1", "--listen-port", "1235"])
        .args(arguments)
        .current_dir(engine::engine_dir())
        .env("GGML_VK_ALLOW_SYSMEM_FALLBACK", "1")
        .env("GGML_VK_MAX_NODES_PER_SUBMIT", "32")
        .creation_flags(CREATE_NO_WINDOW);

    let log_file = fs::File::create(log_path()).map_err(|error| format!("Serverprotokoll kann nicht angelegt werden: {error}"))?;
    let log_stderr = log_file.try_clone().map_err(|error| error.to_string())?;
    command.stdout(Stdio::from(log_file)).stderr(Stdio::from(log_stderr));

    state.loading.store(true, Ordering::SeqCst);
    if let Ok(mut error) = state.last_err.lock() { error.clear(); }
    if let Ok(mut started) = state.started_at.lock() { *started = Some(Instant::now()); }
    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            state.loading.store(false, Ordering::SeqCst);
            if let Ok(mut last) = state.last_err.lock() { *last = error.to_string(); }
            return Err(format!("sd-server.exe konnte nicht gestartet werden: {error}"));
        }
    };
    if let Ok(mut process) = state.proc.lock() { *process = Some(child); }
    if let Ok(mut current) = state.cur_model.lock() { *current = Some(model); }
    // The process exists now; readiness is determined by the status API. Keep
    // `loading` reserved for an active start/stop transition so the supervisor
    // cannot mistake the old model as ready while a replacement is underway.
    state.loading.store(false, Ordering::SeqCst);
    state.stopping.store(false, Ordering::SeqCst);
    Ok(())
}

#[derive(Serialize, Clone)]
pub struct ServerStatus {
    pub ready: bool,
    pub loading: bool,
    pub running: bool,
    pub stopping: bool,
    pub model_id: String,
    pub model_name: String,
    pub error: String,
}

fn read_log_tail() -> String {
    fs::read_to_string(log_path()).unwrap_or_default()
        .lines()
        .rev()
        .filter(|line| !line.trim().is_empty())
        .take(9)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join(" | ")
}

fn configured_from_status_payload(value: &serde_json::Value) -> Option<bool> {
    let status = value.get("status").and_then(|item| item.as_str()).unwrap_or("").to_ascii_lowercase();
    let configured = value.get("configured").and_then(|item| item.as_bool());
    // Explicit negative state must win over an always-present but empty `model: {}`.
    if status == "empty" || configured == Some(false) { return Some(false); }
    if status == "configured" || configured == Some(true) { return Some(true); }
    if value.get("model").and_then(|item| item.as_object()).is_some_and(|model| !model.is_empty()) {
        return Some(true);
    }
    None
}

async fn server_reports_configured(client: &reqwest::Client) -> bool {
    if let Ok(response) = client.get(format!("{SERVER_BASE}/sdcpp/v1/models/status")).send().await {
        if response.status().is_success() {
            if let Ok(value) = response.json::<serde_json::Value>().await {
                if let Some(configured) = configured_from_status_payload(&value) {
                    return configured;
                }
            }
        }
    }

    // Compatibility fallback for server builds that do not expose the native status route.
    match client.get(format!("{SERVER_BASE}/v1/models")).send().await {
        Ok(response) if response.status().is_success() => {
            response.json::<serde_json::Value>().await.ok()
                .and_then(|value| value.get("data").and_then(|data| data.as_array()).cloned())
                .is_some_and(|models| !models.is_empty())
        }
        _ => false,
    }
}

pub async fn server_status(state: &RunnerState) -> ServerStatus {
    let (model_id, model_name) = state.cur_model.lock().ok().and_then(|guard| guard.clone())
        .map(|model| (model.id, model.name)).unwrap_or_default();
    let mut exit_code = None;
    let running = state.proc.lock().ok().and_then(|mut guard| guard.as_mut().map(|child| match child.try_wait() {
        Ok(None) => true,
        Ok(Some(status)) => { exit_code = Some(status.to_string()); false },
        Err(_) => false,
    })).unwrap_or(false);

    // Do not let a delayed status request race with a model start or unload.
    // The start flag is cleared only after Child::spawn; stop clears it only
    // after the process tree has been terminated.
    if state.loading.load(Ordering::SeqCst) {
        return ServerStatus {
            ready: false,
            loading: true,
            running,
            stopping: state.stopping.load(Ordering::SeqCst),
            model_id,
            model_name,
            error: String::new(),
        };
    }

    if !running {
        state.loading.store(false, Ordering::SeqCst);
        if let Some(code) = exit_code {
            if let Ok(mut process) = state.proc.lock() { *process = None; }
            if let Ok(mut model) = state.cur_model.lock() { *model = None; }
            let tail = read_log_tail();
            if let Ok(mut error) = state.last_err.lock() {
                *error = if tail.is_empty() { format!("Serverprozess beendet ({code})") } else { tail };
            }
        }
        let error = state.last_err.lock().map(|value| value.clone()).unwrap_or_default();
        return ServerStatus { ready: false, loading: false, running: false, stopping: false, model_id: String::new(), model_name: String::new(), error };
    }

    let client = reqwest::Client::builder().connect_timeout(Duration::from_millis(450)).timeout(Duration::from_millis(900)).build()
        .unwrap_or_else(|_| reqwest::Client::new());
    let configured = server_reports_configured(&client).await;

    // The request may have started before the user pressed Unload. Check the
    // transition flags again before applying a possibly stale HTTP result.
    if state.loading.load(Ordering::SeqCst) || state.stopping.load(Ordering::SeqCst) {
        let running_during_transition = state.proc.lock().ok().and_then(|mut guard| guard.as_mut().map(|child| {
            child.try_wait().map(|status| status.is_none()).unwrap_or(false)
        })).unwrap_or(false);
        return ServerStatus {
            ready: false,
            loading: true,
            running: running_during_transition,
            stopping: state.stopping.load(Ordering::SeqCst),
            model_id,
            model_name,
            error: String::new(),
        };
    }

    // Re-check the process/model after the HTTP call so a delayed poll cannot undo Unload.
    let still_attached = state.proc.lock().ok().and_then(|mut guard| guard.as_mut().map(|child| child.try_wait().map(|status| status.is_none()).unwrap_or(false))).unwrap_or(false)
        && state.cur_model.lock().ok().and_then(|guard| guard.as_ref().map(|model| model.id == model_id)).unwrap_or(false);
    if !still_attached {
        return ServerStatus { ready: false, loading: false, running: false, stopping: false, model_id: String::new(), model_name: String::new(), error: String::new() };
    }

    if configured {
        state.loading.store(false, Ordering::SeqCst);
        if let Ok(mut error) = state.last_err.lock() { error.clear(); }
        return ServerStatus { ready: true, loading: false, running: true, stopping: false, model_id, model_name, error: String::new() };
    }

    let elapsed = state.started_at.lock().ok().and_then(|value| *value).map(|start| start.elapsed()).unwrap_or_default();
    if elapsed > Duration::from_secs(180) {
        state.loading.store(false, Ordering::SeqCst);
        let detail = read_log_tail();
        let error = if detail.is_empty() {
            "Server läuft, meldet aber kein konfiguriertes Modell. Prüfe Modellpfade und Engine-Protokoll.".to_string()
        } else {
            format!("Server hat das Modell nicht konfiguriert: {detail}")
        };
        if let Ok(mut last) = state.last_err.lock() { *last = error.clone(); }
        ServerStatus { ready: false, loading: false, running: true, stopping: false, model_id, model_name, error }
    } else {
        ServerStatus { ready: false, loading: true, running: true, stopping: false, model_id, model_name, error: String::new() }
    }
}

#[derive(Deserialize, Clone)]
pub struct GenReq {
    pub prompt: String,
    pub negative_prompt: String,
    pub width: u32,
    pub height: u32,
    pub steps: u32,
    pub cfg: f32,
    pub seed: i64,
    pub ref_images: Vec<String>,
    pub init_image: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct GenResult { pub data_url: String, pub saved_path: String, pub seed: i64 }
#[derive(Serialize, Clone)]
pub struct SvgResult { pub saved_path: String, pub svg_text: String }
#[derive(Clone)]
pub struct BatchItemReq { pub path: String, pub prompt: Option<String> }
#[derive(Clone)]
pub struct BatchReq {
    pub images: Vec<BatchItemReq>,
    pub prompt: String,
    pub negative_prompt: String,
    pub width: u32,
    pub height: u32,
    pub steps: u32,
    pub cfg: f32,
    pub skip_existing: bool,
    pub max_ref_px: u32,
}
#[derive(Serialize, Clone)]
pub struct BatchEvt { pub done: usize, pub total: usize, pub current: String, pub status: String }

fn ts_now() -> String {
    format!("{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs())
}

fn unique_output_path(output_dir: &Path, model_id: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    loop {
        let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = output_dir.join(format!("{}_{}_{}.png", model_id, millis, sequence));
        if !candidate.exists() { return candidate; }
    }
}

fn add_model_prompt_prefix(model: &ModelManifest, prompt: &str) -> String {
    if model.prefix.is_empty() || prompt.starts_with(&model.prefix) {
        prompt.to_string()
    } else {
        format!("{}{}", model.prefix, prompt)
    }
}

fn normalized_model_prompt(model: &ModelManifest, prompt: &str) -> String {
    let prompt = add_model_prompt_prefix(model, prompt);
    if matches!(model.family.as_str(), "ideogram4" | "ideogram4_6") && !prompt.trim_start().starts_with('{') {
        serde_json::json!({
            "high_level_description": prompt,
            "style_description": {
                "aesthetics": "clean high quality design, sharp readable typography, detailed rendering",
                "lighting": "balanced natural studio lighting"
            },
            "compositional_deconstruction": { "canvas": "clean upright layout, clear composition" }
        }).to_string()
    } else { prompt }
}

pub async fn generate_image(events: EventSender, state: &RunnerState, cfg: AppConfig, req: GenReq) -> Result<GenResult, String> {
    let model = state.cur_model.lock().ok().and_then(|guard| guard.clone()).ok_or("Kein Modell geladen")?;
    let mut body = serde_json::json!({
        "prompt": normalized_model_prompt(&model, &req.prompt),
        "width": req.width,
        "height": req.height,
        "seed": req.seed,
        "sample_params": { "sample_steps": req.steps, "guidance": { "txt_cfg": req.cfg } }
    });
    if !req.negative_prompt.trim().is_empty() { body["negative_prompt"] = serde_json::json!(req.negative_prompt); }
    // Referenzbilder validieren: ungültige Data-URLs führen zu absurden Ergebnissen
    // oder Server-Fehlern. Nur gut gebildete Data-URLs werden übergeben.
    if model.supports_ref && !req.ref_images.is_empty() {
        let valid_refs: Vec<String> = req.ref_images.iter()
            .filter(|url| !url.trim().is_empty() && url.starts_with("data:image/"))
            .cloned()
            .collect();
        if valid_refs.is_empty() {
            return Err("Keine gültigen Referenzbilder vorhanden. Bitte Referenzbilder neu laden.".into());
        }
        body["ref_images"] = serde_json::json!(valid_refs);
    }
    if let Some(init_image) = req.init_image.as_ref().filter(|value| !value.trim().is_empty()) {
        if !model.supports_ref {
            return Err(format!("Das Modell '{}' ist laut Katalog nicht für Bildbearbeitung/Vorlagen freigegeben.", model.name));
        }
        if !init_image.starts_with("data:image/") {
            return Err("Die Bildvorlage ist keine gültige Bild-Data-URL.".into());
        }
        body["init_image"] = serde_json::json!(init_image);
        // Ideogram 4.6 Dev ist ein Precise-Edit-Modell: niedrigerer Strength-Wert
        // bewahrt unveränderte Bildbereiche stärker (Multi-Step-Editing).
        let strength = if model.family == "ideogram4_6" { 0.60 } else { 0.72 };
        body["strength"] = serde_json::json!(strength);
    }

    let client = reqwest::Client::builder().timeout(Duration::from_secs(1800)).build().map_err(|error| error.to_string())?;
    let response = client.post(format!("{SERVER_BASE}/sdcpp/v1/img_gen")).json(&body).send().await.map_err(|error| format!("Bildauftrag konnte nicht gesendet werden: {error}"))?;
    let http_status = response.status();
    let response_text = response.text().await.map_err(|error| format!("Antwort des Bildservers konnte nicht gelesen werden: {error}"))?;
    if !http_status.is_success() {
        let detail = serde_json::from_str::<serde_json::Value>(&response_text).ok()
            .and_then(|value| value.pointer("/error/message").and_then(|message| message.as_str()).map(str::to_string))
            .unwrap_or_else(|| response_text.chars().take(500).collect());
        return Err(format!("Bildserver HTTP {http_status}: {detail}"));
    }
    let job: serde_json::Value = serde_json::from_str(&response_text).map_err(|error| format!("Ungültige Serverantwort: {error}; Antwort: {}", response_text.chars().take(240).collect::<String>()))?;
    let job_id = job.get("id").and_then(|value| value.as_str()).ok_or_else(|| format!("Der Bildserver hat keine Job-ID zurückgegeben: {job}"))?.to_string();
    if let Ok(mut last) = state.last_job.lock() { *last = Some(job_id.clone()); }

    let deadline = Instant::now() + Duration::from_secs(2 * 60 * 60);
    loop {
        if Instant::now() > deadline { return Err("Zeitüberschreitung: Der Bildauftrag war nach 2 Stunden nicht abgeschlossen.".into()); }
        tokio::time::sleep(Duration::from_millis(900)).await;
        let status_response = client.get(format!("{SERVER_BASE}/sdcpp/v1/jobs/{job_id}")).send().await
            .map_err(|error| format!("Jobstatus konnte nicht abgefragt werden: {error}"))?;
        let status_code = status_response.status();
        let status_text = status_response.text().await.map_err(|error| error.to_string())?;
        if !status_code.is_success() { return Err(format!("Jobstatus HTTP {status_code}: {}", status_text.chars().take(400).collect::<String>())); }
        let status_json: serde_json::Value = serde_json::from_str(&status_text).map_err(|error| format!("Ungültiger Jobstatus: {error}"))?;
        let completed = status_json.pointer("/progress/completed").and_then(|value| value.as_u64()).unwrap_or(0);
        let total = status_json.pointer("/progress/total").and_then(|value| value.as_u64()).unwrap_or(req.steps as u64);
        let status = status_json.get("status").and_then(|value| value.as_str()).unwrap_or("").to_ascii_lowercase();
        let _ = events.send(UiEvent::GenerationProgress { completed, total, status: status.clone() });

        if status == "completed" {
            let b64 = status_json.pointer("/result/images/0/b64_json").and_then(|value| value.as_str())
                .ok_or_else(|| format!("Der Auftrag war abgeschlossen, enthält aber kein Bild: {status_json}"))?;
            let seed = status_json.pointer("/result/images/0/seed").and_then(|value| value.as_i64()).unwrap_or(req.seed);
            let raw = image_utils::decode_base64_bounded(b64)?;
            image_utils::decode_bytes(&raw).map_err(|error| format!("Ausgabe ist kein lesbares Bild: {error}"))?;
            let output_dir = PathBuf::from(&cfg.output_dir);
            fs::create_dir_all(&output_dir).map_err(|error| format!("Ausgabeordner kann nicht erstellt werden: {error}"))?;
            let output_path = unique_output_path(&output_dir, &model.id);
            fs::write(&output_path, &raw).map_err(|error| format!("Bild konnte nicht gespeichert werden: {error}"))?;
            return Ok(GenResult {
                data_url: format!("data:image/png;base64,{b64}"),
                saved_path: output_path.to_string_lossy().into_owned(),
                seed,
            });
        }
        if status == "failed" || status == "cancelled" {
            let detail = status_json.pointer("/error/message").and_then(|value| value.as_str()).unwrap_or("keine Detailmeldung");
            return Err(format!("Generierung {status}: {detail}"));
        }
    }
}

pub async fn cancel_generate(state: &RunnerState) {
    let job_id = state.last_job.lock().ok().and_then(|guard| guard.clone());
    if let Some(job_id) = job_id {
        let _ = reqwest::Client::new().post(format!("{SERVER_BASE}/sdcpp/v1/jobs/{job_id}/cancel")).send().await;
    }
}

pub fn export_jpg(cfg: &AppConfig, data_url: &str) -> Result<String, String> {
    let b64 = data_url.split(',').nth(1).ok_or("Ungueltiges Bild")?;
    let raw = image_utils::decode_base64_bounded(b64)?;
    let image = image_utils::decode_bytes(&raw)?;
    let output_dir = PathBuf::from(&cfg.output_dir);
    fs::create_dir_all(&output_dir).map_err(|error| error.to_string())?;
    let output_path = output_dir.join(format!("bild_{}.jpg", ts_now()));
    image.to_rgb8().save(&output_path).map_err(|error| error.to_string())?;
    Ok(output_path.to_string_lossy().into_owned())
}

pub fn export_svg(cfg: &AppConfig, data_url: &str) -> Result<SvgResult, String> {
    let b64 = data_url.split(',').nth(1).ok_or("Ungueltiges Bild")?;
    let raw = image_utils::decode_base64_bounded(b64)?;
    image_utils::decode_bytes(&raw)?;
    let tmp = config::app_data_dir().join("tmp_svg.png");
    fs::write(&tmp, &raw).map_err(|error| error.to_string())?;
    let output_dir = PathBuf::from(&cfg.output_dir);
    fs::create_dir_all(&output_dir).map_err(|error| error.to_string())?;
    let output_path = output_dir.join(format!("vektor_{}.svg", ts_now()));
    vtracer::convert_image_to_svg(&tmp, &output_path, vtracer::Config::default()).map_err(|error| error.to_string())?;
    let svg_text = fs::read_to_string(&output_path).map_err(|error| error.to_string())?;
    Ok(SvgResult { saved_path: output_path.to_string_lossy().into_owned(), svg_text })
}

fn image_data_url(path: &Path, max_px: u32) -> Result<String, String> {
    let decoded = image_utils::open_path(path)?;
    let resized = if decoded.width() > max_px || decoded.height() > max_px {
        decoded.resize(max_px, max_px, FilterType::Lanczos3)
    } else { decoded };
    let mut cursor = Cursor::new(Vec::new());
    resized.write_to(&mut cursor, image::ImageFormat::Png).map_err(|error| error.to_string())?;
    Ok(format!("data:image/png;base64,{}", B64.encode(cursor.into_inner())))
}

fn move_batch_output(generated_path: &str, target_path: &Path) -> Result<(), String> {
    if target_path.exists() { fs::remove_file(target_path).map_err(|error| error.to_string())?; }
    match fs::rename(generated_path, target_path) {
        Ok(()) => Ok(()),
        Err(rename_error) => {
            fs::copy(generated_path, target_path).map_err(|copy_error| format!("Ausgabe konnte nicht zum Stapelziel verschoben werden ({rename_error}; {copy_error})"))?;
            fs::remove_file(generated_path).map_err(|error| error.to_string())?;
            Ok(())
        }
    }
}

pub async fn run_batch(events: EventSender, state: Arc<RunnerState>, cfg: AppConfig, model: ModelManifest, request: BatchReq) -> Result<usize, String> {
    if request.images.is_empty() { return Err("Bitte zuerst Bilder in den Stapel ziehen oder hinzufügen".into()); }
    if request.images.len() > 50 { return Err("Es können maximal 50 Bilder gleichzeitig verarbeitet werden".into()); }
    if !model.supports_ref { return Err(format!("Das Modell '{}' unterstützt laut Katalog keine Bildbearbeitung mit Eingabebildern. Bitte ein Edit-/Image-to-Image-Modell wählen.", model.name)); }
    let running_model = state.cur_model.lock().ok().and_then(|guard| guard.clone());
    if !running_model.as_ref().is_some_and(|active| active.id == model.id) {
        return Err(format!("Das ausgewählte Modell '{}' ist nicht aktiv. Bitte zuerst genau dieses Modell laden.", model.name));
    }
    if state.proc.lock().ok().and_then(|mut guard| guard.as_mut().map(|child| child.try_wait().map(|status| status.is_none()).unwrap_or(false))).unwrap_or(false) == false {
        return Err("Der lokale Modellserver läuft nicht. Bitte das Modell erneut laden.".into());
    }

    state.batch_cancel.store(false, Ordering::SeqCst);
    let total = request.images.len();
    let output_dir = PathBuf::from(&cfg.output_dir);
    fs::create_dir_all(&output_dir).map_err(|error| error.to_string())?;
    let mut succeeded = 0usize;
    let mut failed = 0usize;

    for (index, item) in request.images.iter().enumerate() {
        if state.batch_cancel.load(Ordering::SeqCst) {
            let _ = events.send(UiEvent::BatchProgress(BatchEvt {
                done: index, total, current: "Stapel abgebrochen".into(), status: "cancelled".into()
            }));
            break;
        }
        let input_path = PathBuf::from(&item.path);
        let stem = input_path.file_stem().and_then(|value| value.to_str()).unwrap_or("bild");
        let output_path = output_dir.join(format!("{:02}_{}_bearbeitet.png", index + 1, stem));
        if request.skip_existing && nonempty_file(&output_path) {
            succeeded += 1;
            let _ = events.send(UiEvent::BatchProgress(BatchEvt { done: index + 1, total, current: stem.into(), status: "bereits vorhanden – übersprungen".into() }));
            continue;
        }
        if !input_path.is_file() {
            failed += 1;
            let _ = events.send(UiEvent::BatchProgress(BatchEvt { done: index + 1, total, current: stem.into(), status: "Quelldatei fehlt".into() }));
            continue;
        }
        let prompt = item.prompt.as_deref().filter(|value| !value.trim().is_empty()).unwrap_or(&request.prompt).trim().to_string();
        if prompt.is_empty() {
            failed += 1;
            let _ = events.send(UiEvent::BatchProgress(BatchEvt { done: index + 1, total, current: stem.into(), status: "Prompt fehlt".into() }));
            continue;
        }
        let init_image = match image_data_url(&input_path, request.max_ref_px.max(512)) {
            Ok(data) => data,
            Err(error) => {
                failed += 1;
                let _ = events.send(UiEvent::BatchProgress(BatchEvt { done: index + 1, total, current: stem.into(), status: format!("Vorlage konnte nicht gelesen werden: {error}") }));
                continue;
            }
        };
        // Die Data-URL vor dem Senden validieren: leer oder beschädigt führt zu Server-Fehlern.
        if init_image.trim().is_empty() || !init_image.starts_with("data:image/") {
            failed += 1;
            let _ = events.send(UiEvent::BatchProgress(BatchEvt { done: index + 1, total, current: stem.into(), status: format!("Ungültige Bildvorlage für {}", stem) }));
            continue;
        }
        let _ = events.send(UiEvent::BatchProgress(BatchEvt { done: index, total, current: stem.into(), status: "wird mit dem lokalen Modell bearbeitet …".into() }));
        let gen_request = GenReq {
            prompt,
            negative_prompt: request.negative_prompt.clone(),
            width: request.width.max(256),
            height: request.height.max(256),
            steps: request.steps.max(1),
            cfg: request.cfg,
            seed: -1,
            ref_images: Vec::new(),
            init_image: Some(init_image),
        };
        match generate_image(events.clone(), &state, cfg.clone(), gen_request).await {
            Ok(result) => match move_batch_output(&result.saved_path, &output_path) {
                Ok(()) => {
                    succeeded += 1;
                    let _ = events.send(UiEvent::BatchProgress(BatchEvt { done: index + 1, total, current: stem.into(), status: format!("fertig · {}", output_path.file_name().unwrap_or_default().to_string_lossy()) }));
                }
                Err(error) => {
                    failed += 1;
                    let _ = events.send(UiEvent::BatchProgress(BatchEvt { done: index + 1, total, current: stem.into(), status: format!("Bild erstellt, aber Speichern fehlgeschlagen: {error}") }));
                }
            },
            Err(error) => {
                failed += 1;
                let _ = events.send(UiEvent::BatchProgress(BatchEvt { done: index + 1, total, current: stem.into(), status: format!("Fehler: {error}") }));
                // Continue with the next image: one faulty input must not abort the complete batch.
            }
        }
    }
    let cancelled = state.batch_cancel.load(Ordering::SeqCst);
    let summary = if cancelled { "abgebrochen" } else { "abgeschlossen" };
    let _ = events.send(UiEvent::BatchProgress(BatchEvt {
        done: succeeded + failed, total, current: "Stapelverarbeitung".into(),
        status: format!("{summary} · {succeeded} erfolgreich/übersprungen · {failed} fehlerhaft")
    }));
    Ok(succeeded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_manifest() -> ModelManifest {
        ModelManifest {
            id: "test-model".into(), name: "Testmodell".into(), family: "test".into(), description: String::new(),
            min_ram_gb: 1, steps: 8, cfg: 1.0, prefix: String::new(), supports_ref: false,
            diffusion_file: "diffusion.gguf".into(), uncond_file: String::new(),
            llm_file: "text.gguf".into(), llm_vision_file: String::new(),
            vae_file: "vae.safetensors".into(), lora_file: String::new(), extra_args: vec![],
        }
    }

    #[test]
    fn start_error_clears_loading_and_is_retained_for_status_ui() {
        let state = RunnerState::default();
        state.loading.store(true, Ordering::SeqCst);
        record_start_error(&state, "Test: Modellkomponente fehlt");
        assert!(!state.loading.load(Ordering::SeqCst));
        assert_eq!(state.last_err.lock().unwrap().as_str(), "Test: Modellkomponente fehlt");
    }

    #[test]
    fn model_directory_can_be_the_selected_root_itself() {
        let root = std::env::temp_dir().join(format!("kibildstudio-model-root-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let model = test_manifest();
        fs::write(root.join(&model.diffusion_file), b"diffusion").unwrap();
        fs::write(root.join(&model.llm_file), b"text").unwrap();
        fs::write(root.join(&model.vae_file), b"vae").unwrap();
        let resolved = resolve_dir(root.to_str().unwrap(), &model).unwrap();
        assert_eq!(resolved, root);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_model_parts_are_reported_before_server_start() {
        let root = std::env::temp_dir().join(format!("kibildstudio-model-incomplete-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let model = test_manifest();
        fs::write(root.join(&model.diffusion_file), b"diffusion").unwrap();
        fs::write(root.join(&model.vae_file), b"vae").unwrap();
        let missing = required_component_files(&root, &model);
        assert!(missing.iter().any(|entry| entry.contains("Textencoder")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn prefix_is_not_cut_at_utf8_boundary() {
        let model = ModelManifest {
            id: "test".into(), name: "Test".into(), family: "test".into(), description: String::new(),
            min_ram_gb: 1, steps: 4, cfg: 1.0, prefix: "äö Prompt: ".into(), supports_ref: false,
            diffusion_file: "d.bin".into(), uncond_file: String::new(), llm_file: "t.bin".into(),
            llm_vision_file: String::new(), vae_file: "v.bin".into(), lora_file: String::new(), extra_args: vec![],
        };
        assert_eq!(add_model_prompt_prefix(&model, "Motiv"), "äö Prompt: Motiv");
        assert_eq!(add_model_prompt_prefix(&model, "äö Prompt: Motiv"), "äö Prompt: Motiv");
    }

    #[test]
    fn ideogram46_family_gets_structured_json_prompt() {
        let model = ModelManifest {
            id: "ideogram-4.6-dev".into(), name: "Test".into(), family: "ideogram4_6".into(), description: String::new(),
            min_ram_gb: 1, steps: 12, cfg: 1.0, prefix: String::new(), supports_ref: true,
            diffusion_file: "d.bin".into(), uncond_file: String::new(), llm_file: "t.bin".into(),
            llm_vision_file: String::new(), vae_file: "v.bin".into(), lora_file: String::new(), extra_args: vec![],
        };
        let wrapped = normalized_model_prompt(&model, "Poster mit grossem Text");
        assert!(wrapped.starts_with('{'));
        assert!(wrapped.contains("high_level_description"));
        assert!(wrapped.contains("Poster mit grossem Text"));
        // Bereits strukturiertes JSON wird nicht doppelt gewrappt.
        let raw = r#"{"high_level_description":"x"}"#;
        assert_eq!(normalized_model_prompt(&model, raw), raw);
        // Andere Familien bleiben unveraendert.
        let other = ModelManifest { family: "flux3".into(), ..model };
        assert_eq!(normalized_model_prompt(&other, "Poster"), "Poster");
    }

    #[test]
    fn explicit_empty_status_wins_over_empty_model_object() {
        let payload = serde_json::json!({"status": "empty", "model": {}});
        assert_eq!(configured_from_status_payload(&payload), Some(false));
    }

    #[test]
    fn configured_status_is_reported_as_ready() {
        let payload = serde_json::json!({"status": "configured", "model": {"name": "test"}});
        assert_eq!(configured_from_status_payload(&payload), Some(true));
    }

    #[test]
    fn configured_boolean_is_respected() {
        let payload = serde_json::json!({"configured": true, "model": {}});
        assert_eq!(configured_from_status_payload(&payload), Some(true));
    }

    #[test]
    fn backend_labels_map_to_engine_device_ids() {
        let cfg = AppConfig { backend_choice: "vulkan".into(), ..AppConfig::default() };
        assert_eq!(backend_assignment(&cfg), Some("vulkan0"));
        let cfg = AppConfig { backend_choice: "cuda12".into(), ..AppConfig::default() };
        assert_eq!(backend_assignment(&cfg), Some("cuda0"));
        let cfg = AppConfig { backend_choice: "cpu".into(), ..AppConfig::default() };
        assert_eq!(backend_assignment(&cfg), Some("cpu"));
        let cfg = AppConfig::default();
        assert_eq!(backend_assignment(&cfg), None);
    }

    #[test]
    fn output_names_are_unique_even_with_same_model_and_time() {
        let temp = std::env::temp_dir().join("kibildstudio-runner-tests");
        fs::create_dir_all(&temp).unwrap();
        let first = unique_output_path(&temp, "model");
        let second = unique_output_path(&temp, "model");
        assert_ne!(first, second);
    }
}
