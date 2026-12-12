#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_types;
mod config;
mod engine;
mod events;
mod hardware;
mod image_utils;
mod local_db;
mod models;
mod runner;
mod search;
mod ui_helpers;

use app_types::{BatchImageState, HistoryEntry};
use events::{UiEvent};
use runner::{BatchItemReq, BatchReq, GenReq, RunnerState};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::{collections::HashSet, path::{Path, PathBuf}, sync::{atomic::{AtomicBool, AtomicUsize, Ordering}, mpsc, Arc, Mutex}, thread, time::Duration};

use crate::ui_helpers::{
    batch_path_key, reference_data_url, slint_image_from_data_url, spawn_async, strings, queue_batch_paths,
};
use futures_util::{stream, StreamExt};

slint::include_modules!();

fn make_history_cards(history: &[HistoryEntry], placeholder: &slint::Image) -> Vec<HistoryCard> {
    history.iter().enumerate().map(|(index, item)| HistoryCard {
        index: index as i32,
        prompt: item.prompt.chars().take(85).collect::<String>().into(),
        seed: item.seed.to_string().into(),
        preview: slint_image_from_data_url(&item.data_url, &format!("history_{index}"))
            .unwrap_or_else(|_| placeholder.clone()),
    }).collect()
}

/// Erstellt Katalogkarten aus Katalog-Items mit Such- und Filterlogik.
fn make_catalog_cards(items: &[models::CatalogItem], query: &str, filter: i32) -> Vec<CatalogCard> {
    let q = query.trim().to_lowercase();
    items.iter().filter(|item| {
        let text_match = q.is_empty() || format!("{} {} {}", item.name, item.summary, item.tag).to_lowercase().contains(&q);
        let filter_match = match filter {
            1 => item.speed.contains("Sehr schnell"),
            2 => item.supports_ref,
            3 => item.installed,
            _ => true,
        };
        text_match && filter_match
    }).map(|m| CatalogCard {
        id: m.id.clone().into(), name: m.name.clone().into(), summary: m.summary.clone().into(),
        size: format!("{:.1}", m.size_gb).into(), min_ram: m.min_ram_gb.to_string().into(),
        license: m.license.clone().into(), tag: m.tag.clone().into(), speed: m.speed.clone().into(),
        installed: m.installed, supports_ref: m.supports_ref,
    }).collect()
}

/// Erstellt Referenzkarten aus Data-URLs.
fn make_reference_cards(refs: &[String], placeholder: &slint::Image) -> Vec<ReferenceCard> {
    refs.iter().enumerate().map(|(index, data)| ReferenceCard {
        index: index as i32,
        preview: slint_image_from_data_url(data, &format!("reference_{index}"))
            .unwrap_or_else(|_| placeholder.clone()),
    }).collect()
}

/// Baut das sichtbare Such-Grid NUR aus Karten mit erfolgreich geladener Vorschau.
/// Nicht verfügbare Bilder verschwinden vollständig; display_map merkt sich für jede
/// angezeigte Karte ihren Ursprungs-Index (für Klick → Originalbild / Referenz).
fn rebuild_filtered_grid(
    ui: &MainWindow,
    cards: &[SearchCard],
    status: &[u8],
    display_map: &Arc<Mutex<Vec<usize>>>,
) {
    let mut display_cards: Vec<SearchCard> = Vec::new();
    let mut map: Vec<usize> = Vec::new();
    for (src_index, (card, st)) in cards.iter().zip(status.iter()).enumerate() {
        if *st == 1 {
            map.push(src_index);
            display_cards.push(SearchCard {
                index: (map.len() - 1) as i32,
                title: card.title.clone(),
                subtitle: card.subtitle.clone(),
                preview: card.preview.clone(),
            });
        }
    }
    if let Ok(mut m) = display_map.lock() { *m = map; }
    ui.set_search_cards(ModelRc::new(VecModel::from(display_cards)));
}

/// Lädt Vorschaubilder einer Such-Charge parallel (max. 5 gleichzeitig) und sendet
/// die Base64-Daten einzeln. Die Dekodierung passiert gedrosselt im Timer
/// (siehe Tick-Ende in main), damit der UI-Thread reaktiv bleibt.
fn fetch_search_thumbs(
    events: events::EventSender,
    generation: usize,
    items: Vec<search::SearchItem>,
    base_index: usize,
) {
    let count = items.len();
    let tx = events;
    spawn_async(async move {
        let tasks = stream::iter(items.into_iter().enumerate())
            .map(|(i, item)| async move {
                let identity = item.url.clone();
                let preview = search::fetch_image_b64(&item.thumb, &item.url).await;
                (base_index + i, identity, preview)
            })
            .buffer_unordered(5);
        futures_util::pin_mut!(tasks);
        while let Some((index, url, preview)) = tasks.next().await {
            let _ = tx.send(UiEvent::SearchPreviewReady { generation, index, url, preview });
        }
        let _ = tx.send(UiEvent::SearchPreviewsFinished { generation, total: count });
    }, |_| {});
}

/// Erstellt Batch-Bildkarten aus Batch-Image-States.
fn make_batch_cards(images: &[BatchImageState], placeholder: &slint::Image) -> (Vec<BatchImageCard>, usize) {
    let mut preview_failures = 0usize;
    let cards = images.iter().enumerate().map(|(index, item)| {
        let preview = match slint_image_from_data_url(&item.preview_data_url, &format!("batch_{index}")) {
            Ok(image) => image,
            Err(_) => { preview_failures += 1; placeholder.clone() }
        };
        BatchImageCard {
            index: index as i32,
            name: item.name.clone().into(),
            prompt: item.prompt.clone().into(),
            preview,
        }
    }).collect();
    (cards, preview_failures)
}

fn refresh_model_data(ui: &MainWindow, cfg: &config::AppConfig, ready: &Arc<Mutex<Vec<models::ModelManifest>>>, catalog: &Arc<Mutex<Vec<models::CatalogItem>>>) {
    let previous_id = ready.lock().ok().and_then(|current| current.get(ui.get_selected_model().max(0) as usize).map(|model| model.id.clone()));
    let scan = models::scan_models(&cfg.models_dir);
    let diagnostics = scan.loose_hints.clone();
    let names = scan.ready.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    let selected = previous_id.as_ref().and_then(|id| scan.ready.iter().position(|model| &model.id == id))
        .unwrap_or(0) as i32;
    if let Ok(mut current) = ready.lock() { *current = scan.ready; }
    let model_count = names.len() as i32;
    ui.set_has_ready_models(model_count > 0);
    ui.set_selected_model(if model_count == 0 { 0 } else { selected.clamp(0, model_count - 1) });
    ui.set_model_names(strings(names));
    let selected_supports_reference = ready.lock().ok()
        .and_then(|items| items.get(ui.get_selected_model().max(0) as usize).map(|model| model.supports_ref))
        .unwrap_or(false);
    ui.set_model_supports_reference(selected_supports_reference);

    let view = models::get_catalog(&cfg.models_dir);
    let visible_count = view.items.len();
    let hidden_count = view.hidden_count;
    let hardware_summary = view.hw_summary.clone();
    let cards = make_catalog_cards(&view.items, ui.get_catalog_search().as_str(), ui.get_catalog_filter_index());
    if let Ok(mut current) = catalog.lock() { *current = view.items; }
    ui.set_catalog_cards(ModelRc::new(VecModel::from(cards)));
    ui.set_catalog_hw_text(SharedString::from(format!("{} · {} passende Modelle · {} ausgeblendet", hardware_summary, visible_count, hidden_count)));
    if model_count == 0 && !diagnostics.is_empty() {
        ui.set_status_text(format!("Keine vollständigen Modelle gefunden. Prüfung: {}", diagnostics.iter().take(3).cloned().collect::<Vec<_>>().join(" | ")).into());
    } else if model_count == 0 {
        ui.set_status_text("Keine einsatzbereiten Modelle gefunden. Prüfe Modellordner und installiere ein Modell aus dem Katalog.".into());
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ui = MainWindow::new()?;
    let (events_tx, events_rx) = mpsc::channel::<UiEvent>();
    let runner_state = Arc::new(RunnerState::default());
    let cfg_state = Arc::new(Mutex::new(config::load()));
    let ready_models = Arc::new(Mutex::new(Vec::<models::ModelManifest>::new()));
    let catalog_items = Arc::new(Mutex::new(Vec::<models::CatalogItem>::new()));
    let current_image = Arc::new(Mutex::new(None::<String>));
    let current_refs = Arc::new(Mutex::new(Vec::<String>::new()));
    let search_items = Arc::new(Mutex::new(Vec::<search::SearchItem>::new()));
    let history_items = Arc::new(Mutex::new(Vec::<HistoryEntry>::new()));
    let batch_images = Arc::new(Mutex::new(Vec::<BatchImageState>::new()));
    let batch_pending = Arc::new(Mutex::new(HashSet::<String>::new()));
    let batch_import_generation = Arc::new(AtomicUsize::new(0));
    let search_generation = Arc::new(AtomicUsize::new(0));
    // Mapping Anzeige-Index → Ursprungs-Index für das gefilterte Such-Grid.
    let search_display_map = Arc::new(Mutex::new(Vec::<usize>::new()));
    // Letzte Suchanfrage (Query + Optionen) für den automatischen Nachschub.
    let search_last_opts = Arc::new(Mutex::new(Option::<search::SearchOpts>::None));
    let search_last_query = Arc::new(Mutex::new(String::new()));
    let stopping = Arc::new(AtomicBool::new(false));

    if let Ok(cfg) = cfg_state.lock() {
        ui.set_output_dir(SharedString::from(cfg.output_dir.clone()));
        ui.set_models_dir(SharedString::from(cfg.models_dir.clone()));
        ui.set_local_db_dir(SharedString::from(cfg.sources.local_db_dir.clone()));
        ui.set_source_wikimedia(cfg.sources.wikimedia);
        ui.set_source_openverse(cfg.sources.openverse);
        ui.set_source_web(cfg.sources.web_search);
        ui.set_source_license_free(cfg.sources.license_free);
        ui.set_search_license_free(cfg.sources.license_free);
        ui.set_source_default_limit_index(match cfg.sources.default_limit { 1..=8 => 0, 9..=12 => 1, _ => 2 });
        ui.set_search_limit_index(match cfg.sources.default_limit { 1..=8 => 0, 9..=12 => 1, _ => 2 });
        ui.set_source_default_type_index(match cfg.sources.default_img_type.as_str() { "photo" => 1, "art" => 2, "clipart" => 3, "bw" => 4, _ => 0 });
        ui.set_search_type_index(match cfg.sources.default_img_type.as_str() { "photo" => 1, "art" => 2, "clipart" => 3, "bw" => 5, _ => 0 });
        ui.set_source_default_aspect_index(match cfg.sources.default_aspect.as_str() { "wide" => 1, "tall" => 2, "square" => 3, _ => 0 });
        ui.set_search_aspect_index(match cfg.sources.default_aspect.as_str() { "wide" => 1, "tall" => 2, "square" => 3, _ => 0 });
        ui.set_custom_urls(cfg.sources.custom_urls.join("\n").into());
        ui.set_brave_api_key(cfg.sources.brave_api_key.clone().into());
        ui.set_pexels_api_key(cfg.sources.pexels_api_key.clone().into());
        ui.set_backend_index(match cfg.backend_choice.as_str() { "vulkan" => 1, "cuda12" => 2, "cpu" => 3, _ => 0 });
        if !cfg.setup_done { ui.set_page(3); }
        refresh_model_data(&ui, &cfg, &ready_models, &catalog_items);
        let eng = engine::status(&cfg.backend_choice);
        ui.set_engine_text(SharedString::from(if eng.installed { format!("Engine bereit · {}", eng.backend) } else { format!("Engine fehlt · {}", eng.backend) }));
    }

    // The model server is supervised off the UI thread; only its compact status is sent to Slint.
    {
        let state = runner_state.clone(); let tx = events_tx.clone(); let quit = stopping.clone();
        thread::spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = tx.send(UiEvent::Message(format!("Serverüberwachung konnte nicht gestartet werden: {error}")));
                    return;
                }
            };
            while !quit.load(Ordering::SeqCst) {
                let status = runtime.block_on(runner::server_status(&state));
                let _ = tx.send(UiEvent::ServerStatus(status));
                thread::sleep(Duration::from_secs(2));
            }
        });
    }

    let tx = events_tx.clone();
    ui.on_navigate({ let weak = ui.as_weak(); move |page| {
        if let Some(ui) = weak.upgrade() {
            ui.set_page(page);
            if page == 1 { ui.invoke_refresh_models(); }
            // Reuse a prompt already written in the Studio when the user opens the batch workspace.
            if page == 2 && ui.get_batch_prompt().trim().is_empty() {
                let studio_prompt = ui.get_prompt_text().to_string();
                if !studio_prompt.trim().is_empty() { ui.set_batch_prompt(studio_prompt.into()); }
            }
        }
    }});
    ui.on_install_engine({ let tx = tx.clone(); let weak = ui.as_weak(); move |backend| {
        let backend = if backend.is_empty() || backend == "auto" { hardware::detect().recommended_backend } else { backend.to_string() };
        if let Some(ui) = weak.upgrade() { ui.set_busy(true); ui.set_status_text("Engine wird geladen …".into()); }
        let events = tx.clone(); let progress = tx.clone();
        spawn_async(engine::install(progress, backend), move |result| { let _ = events.send(UiEvent::EngineFinished(result)); });
    }});
    ui.on_choose_output({ let weak = ui.as_weak(); move || { if let Some(path) = rfd::FileDialog::new().set_title("Ausgabeordner wählen").pick_folder() { if let Some(ui) = weak.upgrade() { ui.set_output_dir(path.to_string_lossy().into_owned().into()); } } }});
    ui.on_choose_models({ let weak = ui.as_weak(); move || { if let Some(path) = rfd::FileDialog::new().set_title("Modellordner wählen").pick_folder() { if let Some(ui) = weak.upgrade() { ui.set_models_dir(path.to_string_lossy().into_owned().into()); } } }});
    ui.on_choose_input({ let weak = ui.as_weak(); move || { if let Some(path) = rfd::FileDialog::new().set_title("Eingabeordner wählen").pick_folder() { if let Some(ui) = weak.upgrade() { ui.set_input_dir(path.to_string_lossy().into_owned().into()); } } }});
    ui.on_choose_batch_files({
        let weak = ui.as_weak(); let images = batch_images.clone(); let pending = batch_pending.clone();
        let generation = batch_import_generation.clone(); let events = events_tx.clone();
        move || {
            if let Some(paths) = rfd::FileDialog::new().set_title("Bis zu 50 Bilder zum Stapel hinzufügen")
                .add_filter("Bilddateien", &["png", "jpg", "jpeg", "webp", "bmp"]).pick_files() {
                let prompt = weak.upgrade().map(|ui| ui.get_batch_prompt().to_string()).unwrap_or_default();
                let individual = weak.upgrade().map(|ui| ui.get_batch_individual_prompts()).unwrap_or(false);
                queue_batch_paths(paths, images.clone(), pending.clone(), generation.clone(), events.clone(), prompt, individual);
            }
        }
    });
    ui.on_can_accept_batch_drop(|data| data.has_file_paths());
    ui.on_batch_files_dropped({
        let weak = ui.as_weak(); let images = batch_images.clone(); let pending = batch_pending.clone();
        let generation = batch_import_generation.clone(); let events = events_tx.clone();
        move |data| {
            let paths = match data.file_paths() {
                Ok(items) => items.map(|path| path.to_path_buf()).collect::<Vec<_>>(),
                Err(error) => { if let Some(ui) = weak.upgrade() { ui.set_status_text(format!("Dateien konnten nicht übernommen werden: {error}").into()); } return; }
            };
            let prompt = weak.upgrade().map(|ui| ui.get_batch_prompt().to_string()).unwrap_or_default();
            let individual = weak.upgrade().map(|ui| ui.get_batch_individual_prompts()).unwrap_or(false);
            queue_batch_paths(paths, images.clone(), pending.clone(), generation.clone(), events.clone(), prompt, individual);
        }
    });
    ui.on_remove_batch_image({ let weak = ui.as_weak(); let images = batch_images.clone(); move |index| {
        if let Ok(mut values) = images.lock() { if (index as usize) < values.len() { values.remove(index as usize); }
            if let Some(ui) = weak.upgrade() { let (cards, failed) = make_batch_cards(&values, &ui.get_output_image()); ui.set_batch_image_cards(ModelRc::new(VecModel::from(cards))); ui.set_batch_image_count(values.len() as i32); ui.set_batch_image_count_text(format!("{} / 50 Bilder", values.len()).into()); ui.set_status_text(if failed == 0 { "Bild aus dem Stapel entfernt".into() } else { format!("Bild entfernt; {failed} Vorschau(en) konnten nicht geladen werden").into() }); }
        }
    }});
    ui.on_clear_batch_images({
        let weak = ui.as_weak(); let images = batch_images.clone(); let pending = batch_pending.clone(); let generation = batch_import_generation.clone();
        move || {
            generation.fetch_add(1, Ordering::SeqCst);
            if let Ok(mut values) = images.lock() { values.clear(); }
            if let Ok(mut values) = pending.lock() { values.clear(); }
            if let Some(ui) = weak.upgrade() { ui.set_batch_image_cards(ModelRc::new(VecModel::from(Vec::<BatchImageCard>::new()))); ui.set_batch_image_count(0); ui.set_batch_image_count_text("Noch keine Bilder hinzugefügt".into()); ui.set_status_text("Bildstapel geleert".into()); }
        }
    });
    ui.on_update_batch_image_prompt({ let images = batch_images.clone(); move |index, prompt| {
        if let Ok(mut values) = images.lock() { if let Some(item) = values.get_mut(index as usize) { item.prompt = prompt.to_string(); } }
    }});
    ui.on_batch_individual_mode_changed({ let weak = ui.as_weak(); let images = batch_images.clone(); move |enabled| {
        if let (Some(ui), Ok(mut values)) = (weak.upgrade(), images.lock()) {
            if enabled {
                let common = ui.get_batch_prompt().to_string();
                for item in values.iter_mut() { if item.prompt.trim().is_empty() { item.prompt = common.clone(); } }
            }
            let (cards, failed) = make_batch_cards(&values, &ui.get_output_image());
            ui.set_batch_image_cards(ModelRc::new(VecModel::from(cards)));
            if failed > 0 { ui.set_status_text(format!("{failed} Bildvorschau(en) konnten nicht geladen werden").into()); }
        }
    }});
    ui.on_choose_local_db({
        let weak = ui.as_weak();
        let cfg = cfg_state.clone();
        move || {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Lokalen Bilderordner wählen")
                .pick_folder()
            {
                if let Some(ui) = weak.upgrade() {
                    let selected_path = path.to_string_lossy().into_owned();
                    ui.set_local_db_dir(selected_path.clone().into());
                    if let Ok(mut app_config) = cfg.lock() {
                        app_config.sources.local_db_dir = selected_path;
                        if let Err(error) = config::save(&app_config) {
                            ui.set_status_text(format!("Ordner gewählt, Einstellung konnte aber nicht gespeichert werden: {error}").into());
                        } else {
                            ui.set_status_text("Lokaler Bilderordner gespeichert. Jetzt lokal suchen oder den Katalog aktualisieren.".into());
                        }
                    }
                }
            }
        }
    });
    ui.on_open_folder(move |path| { let p = path.to_string(); if !p.trim().is_empty() && Path::new(&p).exists() { let _ = std::process::Command::new("explorer").arg(p).spawn(); } });
    ui.on_index_local_db({ let weak = ui.as_weak(); let tx = events_tx.clone(); move || {
        let dir = weak.upgrade().map(|u| u.get_local_db_dir().to_string()).unwrap_or_default();
        if dir.is_empty() { if let Some(ui) = weak.upgrade() { ui.set_status_text("Bitte zuerst einen lokalen Bilderordner wählen".into()); } return; }
        if let Some(ui) = weak.upgrade() { ui.set_busy(true); ui.set_status_text("Lokaler Bilderkatalog wird aktualisiert …".into()); }
        let events = tx.clone(); thread::spawn(move || { let _ = events.send(UiEvent::IndexFinished(local_db::index_folder(&dir))); });
    }});

    ui.on_search_local_folder({
        let weak = ui.as_weak();
        let cfg = cfg_state.clone();
        let tx = events_tx.clone();
        let generation = search_generation.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return; };
            let query = ui.get_search_text().to_string();
            if query.trim().is_empty() {
                ui.set_status_text("Gib zuerst einen Suchbegriff ein, der in Dateinamen oder Bildmetadaten vorkommen kann.".into());
                return;
            }

            let mut directory = ui.get_local_db_dir().to_string();
            if directory.trim().is_empty() || !Path::new(&directory).is_dir() {
                let Some(path) = rfd::FileDialog::new()
                    .set_title("Lokalen Bilderordner mit Unterordnern auswählen")
                    .pick_folder()
                else {
                    return;
                };
                directory = path.to_string_lossy().into_owned();
                ui.set_local_db_dir(directory.clone().into());
            }

            if let Ok(mut app_config) = cfg.lock() {
                app_config.sources.local_db_dir = directory.clone();
                if let Err(error) = config::save(&app_config) {
                    ui.set_status_text(format!("Lokaler Bilderordner konnte nicht gespeichert werden: {error}").into());
                    return;
                }
            }

            let request_generation = generation.fetch_add(1, Ordering::SeqCst) + 1;
            let events = tx.clone();
            ui.set_busy(true);
            ui.set_status_text("Lokaler Bilderkatalog wird aktualisiert und anschließend durchsucht …".into());

            thread::spawn(move || {
                match local_db::index_folder(&directory) {
                    Ok(stats) => {
                        let hits = local_db::search_in_folder(&query, 20, &directory);
                        let items: Vec<search::SearchItem> = hits.into_iter().map(|hit| {
                            let tags = [hit.tags, hit.metadata]
                                .into_iter()
                                .filter(|value| !value.trim().is_empty())
                                .collect::<Vec<_>>();
                            search::SearchItem {
                                url: hit.path,
                                thumb: hit.preview_path,
                                title: hit.title,
                                source: "Lokal-Archiv".into(),
                                width: 0,
                                height: 0,
                                tags,
                            }
                        }).collect();
                        let message = match (items.len(), stats.complete) {
                            (0, true) => "Im ausgewählten Ordner wurden keine passenden Dateien anhand von Namen oder Textmetadaten gefunden.".to_string(),
                            (0, false) => "Keine lokalen Treffer gefunden. Der Ordnerscan war unvollständig; bitte Zugriffsrechte und Unterordner prüfen.".to_string(),
                            (count, true) => format!("{count} passende lokale Treffer gefunden"),
                            (count, false) => format!("{count} lokale Treffer gefunden · Ordnerscan unvollständig; unlesbare Dateien wurden vorsichtshalber nicht aus dem Index entfernt"),
                        };
                        let _ = events.send(UiEvent::IndexFinished(Ok(stats)));
                        let _ = events.send(UiEvent::SearchFinished {
                            generation: request_generation,
                            result: search::SearchResult { query, items, message },
                        });
                    }
                    Err(error) => {
                        let _ = events.send(UiEvent::IndexFinished(Err(error)));
                    }
                }
            });
        }
    });

    ui.on_save_settings({ let cfg = cfg_state.clone(); let weak = ui.as_weak(); let ready = ready_models.clone(); let cat = catalog_items.clone(); move || {
        if let Some(ui) = weak.upgrade() {
            if let Ok(mut cfg) = cfg.lock() {
                cfg.output_dir = ui.get_output_dir().to_string();
                cfg.models_dir = ui.get_models_dir().to_string();
                cfg.sources.local_db_dir = ui.get_local_db_dir().to_string();
                cfg.backend_choice = match ui.get_backend_index() { 1 => "vulkan", 2 => "cuda12", 3 => "cpu", _ => "auto" }.into();
                cfg.sources.wikimedia = ui.get_source_wikimedia();
                cfg.sources.openverse = ui.get_source_openverse();
                cfg.sources.web_search = ui.get_source_web();
                cfg.sources.license_free = ui.get_source_license_free();
                cfg.sources.default_limit = match ui.get_source_default_limit_index() { 0 => 8, 2 => 20, _ => 12 };
                cfg.sources.default_img_type = match ui.get_source_default_type_index() { 1 => "photo", 2 => "art", 3 => "clipart", 4 => "bw", _ => "all" }.into();
                cfg.sources.default_aspect = match ui.get_source_default_aspect_index() { 1 => "wide", 2 => "tall", 3 => "square", _ => "all" }.into();
                cfg.sources.custom_urls = ui.get_custom_urls().to_string().lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_string).collect();
                cfg.sources.brave_api_key = ui.get_brave_api_key().to_string();
                cfg.sources.pexels_api_key = ui.get_pexels_api_key().to_string();
                cfg.setup_done = true;
                match config::save(&cfg) { Ok(()) => { ui.set_status_text("Einstellungen gespeichert".into()); refresh_model_data(&ui, &cfg, &ready, &cat); }, Err(e) => ui.set_status_text(format!("Speichern fehlgeschlagen: {e}").into()) }
            }
        }
    }});
    ui.on_refresh_models({ let cfg = cfg_state.clone(); let weak = ui.as_weak(); let ready = ready_models.clone(); let cat = catalog_items.clone(); move || { if let (Some(ui), Ok(cfg)) = (weak.upgrade(), cfg.lock()) { refresh_model_data(&ui, &cfg, &ready, &cat); if ui.get_has_ready_models() { let count = ready.lock().map(|models| models.len()).unwrap_or(0);
                    ui.set_status_text(format!("Modellordner gescannt · {count} vollständige Modelle verfügbar").into()); } } }});
    ui.on_selected_model_changed({ let ready = ready_models.clone(); let weak = ui.as_weak(); move |index| {
        let supports = if index < 0 { false } else { ready.lock().ok().and_then(|items| items.get(index as usize).map(|model| model.supports_ref)).unwrap_or(false) };
        if let Some(ui) = weak.upgrade() {
            ui.set_model_supports_reference(supports);
            if !supports { ui.set_reference_support_text("Das ausgewählte Modell unterstützt keine Referenzbilder.".into()); }
            else { ui.set_reference_support_text("Dieses Modell unterstützt Referenzbilder.".into()); }
        }
    }});
    ui.on_filter_catalog({ let catalog = catalog_items.clone(); let weak = ui.as_weak(); move |query, filter| {
        if let (Some(ui), Ok(items)) = (weak.upgrade(), catalog.lock()) {
            let cards = make_catalog_cards(&items, query.as_str(), filter);
            ui.set_catalog_cards(ModelRc::new(VecModel::from(cards)));
        }
    }});
    ui.on_download_model({ let tx = events_tx.clone(); let cfg = cfg_state.clone(); let weak = ui.as_weak(); move |model_id| {
        let id = model_id.to_string();
        let models_dir = cfg.lock().map(|c| c.models_dir.clone()).unwrap_or_default();
        if let Some(ui) = weak.upgrade() { ui.set_busy(true); ui.set_progress(0.0); ui.set_status_text("Modell wird heruntergeladen …".into()); }
        let events = tx.clone(); let progress = tx.clone();
        spawn_async(models::download_model(progress, models_dir, id), move |result| { let _ = events.send(UiEvent::ModelFinished(result)); });
    }});
    ui.on_load_model({
        let cfg = cfg_state.clone();
        let ready = ready_models.clone();
        let state = runner_state.clone();
        let weak = ui.as_weak();
        let tx = events_tx.clone();
        move |index| {
            let model = if index < 0 { None } else { ready.lock().ok().and_then(|items| items.get(index as usize).cloned()) };
            let Some(model) = model else {
                if let Some(ui) = weak.upgrade() {
                    ui.set_server_loading(false);
                    ui.set_server_ready(false);
                    ui.set_server_text("Kein gültiges Modell ausgewählt".into());
                    ui.set_status_text("Kein einsatzbereites Modell ausgewählt. Bitte Modellordner scannen oder ein Modell installieren.".into());
                }
                return;
            };
            let app_cfg = cfg.lock().map(|value| value.clone()).unwrap_or_default();
            let model_name = model.name.clone();
            let steps = model.steps as i32;
            let cfg_scale = model.cfg;
            let supports_ref = model.supports_ref;
            if let Some(ui) = weak.upgrade() {
                ui.set_model_supports_reference(supports_ref);
                ui.set_server_ready(false);
                ui.set_server_loading(true);
                ui.set_server_text(format!("{} – Start wird vorbereitet …", model_name).into());
                ui.set_status_text(format!("{}: Dateien und Engine werden geprüft; der Server startet im Hintergrund …", model_name).into());
                ui.set_steps(steps);
                ui.set_cfg(cfg_scale);
                ui.set_reference_support_text(if supports_ref {
                    "Dieses Modell unterstützt Referenzbilder.".into()
                } else {
                    "Dieses Modell unterstützt keine Bildvorlagen. Für Bildbearbeitung ein Edit-/Image-to-Image-Modell wählen.".into()
                });
            }
            state.stopping.store(false, Ordering::SeqCst);
            if let Some(ui) = weak.upgrade() { ui.set_server_stopping(false); }
            state.loading.store(true, Ordering::SeqCst);
            let events = tx.clone();
            let state_for_thread = state.clone();
            thread::spawn(move || {
                let result = runner::start_server(&state_for_thread, app_cfg, model);
                let _ = events.send(UiEvent::ServerStartFinished { model_name, result });
            });
        }
    });
    ui.on_unload_model({
        let state = runner_state.clone();
        let weak = ui.as_weak();
        let tx = events_tx.clone();
        move || {
            state.stopping.store(true, Ordering::SeqCst);
            state.loading.store(true, Ordering::SeqCst);
            if let Some(ui) = weak.upgrade() {
                ui.set_server_stopping(true);
                ui.set_server_ready(false);
                ui.set_server_loading(true);
                ui.set_server_text("Modell wird entladen …".into());
                ui.set_status_text("Der lokale Modellserver wird beendet …".into());
            }
            let state = state.clone();
            let events = tx.clone();
            thread::spawn(move || {
                runner::stop_server(&state);
                let _ = events.send(UiEvent::ServerStopped);
            });
        }
    });

    ui.on_choose_reference({ let tx = events_tx.clone(); let weak = ui.as_weak(); move || {
        if let Some(paths) = rfd::FileDialog::new().set_title("Referenzbilder wählen").add_filter("Bilder", &["png", "jpg", "jpeg", "webp", "bmp"]).pick_files() {
            for path in paths { let result = reference_data_url(&path); let _ = tx.send(UiEvent::ReferenceReady(result)); }
        }
        if let Some(ui) = weak.upgrade() { ui.set_status_text("Referenzbilder aktualisiert".into()); }
    }});
    ui.on_clear_references({ let refs = current_refs.clone(); let weak = ui.as_weak(); move || {
        if let Ok(mut refs) = refs.lock() { refs.clear(); }
        if let Some(ui) = weak.upgrade() { ui.set_reference_text("Keine Referenzbilder".into()); ui.set_reference_cards(ModelRc::new(VecModel::from(Vec::<ReferenceCard>::new()))); }
    }});
    ui.on_remove_reference({ let refs = current_refs.clone(); let weak = ui.as_weak(); move |index| {
        if let Ok(mut refs) = refs.lock() { if (index as usize) < refs.len() { refs.remove(index as usize); } }
        if let (Some(ui), Ok(refs)) = (weak.upgrade(), refs.lock()) {
            let values = refs.clone();
            let placeholder = ui.get_output_image();
            let cards = make_reference_cards(&values, &placeholder);
            ui.set_reference_text(if values.is_empty() { "Keine Referenzbilder".into() } else { format!("{} Referenzbild(er) aktiv", values.len()).into() });
            ui.set_reference_cards(ModelRc::new(VecModel::from(cards)));
        }
    }});
    ui.on_add_search_reference({ let tx = events_tx.clone(); let items = search_items.clone(); let display_map = search_display_map.clone(); let weak = ui.as_weak(); move |index| {
        let Some(ui) = weak.upgrade() else { return; };
        if !ui.get_model_supports_reference() {
            ui.set_status_text("Das aktuell ausgewählte Modell unterstützt keine Referenzbilder. Wähle zuerst ein Edit-/Image-to-Image-Modell.".into());
            return;
        }
        // Anzeige-Index → Ursprungs-Index auflösen (Grid zeigt nur verfügbare Bilder).
        let source_index = display_map.lock().ok()
            .and_then(|map| map.get(index as usize).copied())
            .unwrap_or(index as usize);
        let selected = items.lock().ok().and_then(|items| items.get(source_index).map(|item| (item.url.clone(), item.thumb.clone(), item.title.clone())));
        if let Some((url, thumb, title)) = selected {
            ui.set_status_text(format!("Lade das Originalbild für die Referenz: {title} …").into());
            let events = tx.clone();
            spawn_async(async move { search::fetch_image_full_b64(&url, &thumb).await }, move |result| {
                let _ = events.send(UiEvent::ReferenceReady(result));
            });
        }
    }});
    ui.on_search_similar({ let refs = current_refs.clone(); let tx = events_tx.clone(); let generation = search_generation.clone(); let weak = ui.as_weak(); move || {
        let Some(data) = refs.lock().ok().and_then(|items| items.first().cloned()) else { let _ = tx.send(UiEvent::Message("Füge zuerst ein Referenzbild hinzu".into())); return; };
        let request_generation = generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(ui) = weak.upgrade() {
            ui.set_busy(true);
            ui.set_status_text("Lokaler Bildähnlichkeitsindex wird durchsucht …".into());
        }
        let events = tx.clone(); thread::spawn(move || {
            let result = match local_db::search_similar(&data, 20) {
                Ok(hits) => {
                    let count = hits.len();
                    let items = hits.into_iter().map(|hit| search::SearchItem {
                        url: hit.path,
                        thumb: hit.preview_path,
                        title: hit.title,
                        source: format!("dHash {}", hit.distance),
                        width: 0,
                        height: 0,
                        tags: vec![hit.tags, hit.metadata],
                    }).collect();
                    let message = if count == 0 {
                        "Keine ähnlichen Bilder im lokalen Katalog gefunden. Aktualisiere zuerst den ausgewählten Bilderordner.".to_string()
                    } else {
                        format!("{count} lokal ähnliche Bilder gefunden (dHash-Bildmustervergleich).")
                    };
                    search::SearchResult { query: "Ähnliche Bilder".into(), items, message }
                }
                Err(error) => search::SearchResult {
                    query: "Ähnliche Bilder".into(),
                    items: Vec::new(),
                    message: format!("Ähnlichkeitssuche fehlgeschlagen: {error}"),
                },
            };
            let _ = events.send(UiEvent::SearchFinished { generation: request_generation, result });
        });
    }});

    ui.on_generate({ let state = runner_state.clone(); let cfg = cfg_state.clone(); let refs = current_refs.clone(); let ready = ready_models.clone(); let tx = events_tx.clone(); let weak = ui.as_weak(); move |prompt, negative, width, height, steps, cfg_scale, seed, variants| {
        let app_cfg = cfg.lock().map(|c| c.clone()).unwrap_or_default();
        let ref_images = refs.lock().map(|items| items.clone()).unwrap_or_default();
        if !ref_images.is_empty() {
            let selected_index = weak.upgrade().map(|ui| ui.get_selected_model().max(0) as usize);
            let supports_reference = selected_index.and_then(|index| ready.lock().ok().and_then(|items| items.get(index).map(|model| model.supports_ref))).unwrap_or(false);
            if !supports_reference {
                if let Some(ui) = weak.upgrade() {
                    ui.set_status_text("Es sind Referenzbilder aktiv, aber das ausgewählte Modell unterstützt sie nicht. Entferne die Referenzen oder wähle ein Edit-/Image-to-Image-Modell.".into());
                }
                return;
            }
        }
        let base_req = GenReq { prompt: prompt.to_string(), negative_prompt: negative.to_string(), width: width.max(256) as u32, height: height.max(256) as u32, steps: steps.max(1) as u32, cfg: cfg_scale, seed: seed as i64, ref_images, init_image: None };
        if let Some(ui) = weak.upgrade() { ui.set_busy(true); ui.set_progress(0.0); ui.set_status_text("Bild wird berechnet …".into()); }
        let events = tx.clone(); let progress = tx.clone(); let state = state.clone();
        let count = match variants { 1 => 2, 2 => 4, _ => 1 };
        spawn_async(async move {
            let prompt = base_req.prompt.clone();
            let negative = base_req.negative_prompt.clone();
            let width = base_req.width; let height = base_req.height; let steps = base_req.steps; let cfg_scale = base_req.cfg;
            for index in 0..count {
                let mut req = GenReq { prompt: prompt.clone(), negative_prompt: negative.clone(), width, height, steps, cfg: cfg_scale, seed: base_req.seed, ref_images: base_req.ref_images.clone(), init_image: None };
                if req.seed >= 0 { req.seed += index as i64; }
                let result = runner::generate_image(progress.clone(), &state, app_cfg.clone(), req).await;
                let failed = result.is_err();
                let _ = events.send(UiEvent::GenerationFinished { result, finished: failed || index + 1 == count, prompt: prompt.clone(), negative: negative.clone(), width, height, steps, cfg: cfg_scale });
                if failed { break; }
            }
        }, |_| {});
    }});
    ui.on_cancel_generate({ let state = runner_state.clone(); move || { let state = state.clone(); spawn_async(async move { runner::cancel_generate(&state).await }, |_| {}); }});
    ui.on_export_jpg({ let cfg = cfg_state.clone(); let image = current_image.clone(); let weak = ui.as_weak(); move || {
        let data = image.lock().ok().and_then(|v| v.clone()); let Some(data) = data else { if let Some(ui) = weak.upgrade() { ui.set_status_text("Erstelle zuerst ein Bild".into()); } return; };
        let cfg = cfg.lock().map(|c| c.clone()).unwrap_or_default(); match runner::export_jpg(&cfg, &data) { Ok(path) => if let Some(ui) = weak.upgrade() { ui.set_status_text(format!("JPG gespeichert: {path}").into()); }, Err(e) => if let Some(ui) = weak.upgrade() { ui.set_status_text(format!("Exportfehler: {e}").into()); } }
    }});
    ui.on_export_svg({ let cfg = cfg_state.clone(); let image = current_image.clone(); let weak = ui.as_weak(); move || {
        let data = image.lock().ok().and_then(|v| v.clone()); let Some(data) = data else { if let Some(ui) = weak.upgrade() { ui.set_status_text("Erstelle zuerst ein Bild".into()); } return; };
        let cfg = cfg.lock().map(|c| c.clone()).unwrap_or_default(); match runner::export_svg(&cfg, &data) { Ok(svg) => if let Some(ui) = weak.upgrade() { ui.set_status_text(format!("SVG gespeichert: {}", svg.saved_path).into()); }, Err(e) => if let Some(ui) = weak.upgrade() { ui.set_status_text(format!("SVG-Exportfehler: {e}").into()); } }
    }});
    ui.on_use_output_as_reference({ let image = current_image.clone(); let refs = current_refs.clone(); let weak = ui.as_weak(); move || {
        let Some(data) = image.lock().ok().and_then(|v| v.clone()) else { if let Some(ui) = weak.upgrade() { ui.set_status_text("Erstelle zuerst ein Bild".into()); } return; };
        if let Ok(mut refs) = refs.lock() { refs.push(data); let values = refs.clone(); drop(refs);
            if let Some(ui) = weak.upgrade() { let cards = make_reference_cards(&values, &ui.get_output_image()); ui.set_reference_text(format!("{} Referenzbild(er) aktiv", values.len()).into()); ui.set_reference_cards(ModelRc::new(VecModel::from(cards))); ui.set_status_text("Ausgabebild als Referenz übernommen".into()); }
        }
    }});
    ui.on_restore_history({ let history = history_items.clone(); let image = current_image.clone(); let weak = ui.as_weak(); move |index| {
        let entry = history.lock().ok().and_then(|items| items.get(index as usize).cloned());
        if let (Some(entry), Some(ui)) = (entry, weak.upgrade()) {
            if let Ok(mut current) = image.lock() { *current = Some(entry.data_url.clone()); }
            ui.set_prompt_text(entry.prompt.clone().into()); ui.set_negative_text(entry.negative.clone().into());
            let restored_format = match (entry.width, entry.height) {
                (1024, 1024) => 0, (1344, 768) => 1, (768, 1344) => 2,
                (1152, 896) => 3, (896, 1152) => 4, (1280, 640) => 5,
                (1024, 512) => 6, (768, 768) => 7, _ => 0,
            };
            ui.set_format_index(restored_format);
            ui.set_seed(entry.seed.clamp(-1, i32::MAX as i64) as i32);
            // Keep the exact dimensions even if an older/nonstandard history entry is restored.
            ui.set_image_width(entry.width as i32); ui.set_image_height(entry.height as i32);
            ui.set_steps(entry.steps as i32); ui.set_cfg(entry.cfg);
            if let Ok(preview) = slint_image_from_data_url(&entry.data_url, "output-preview") { ui.set_output_image(preview); }
            ui.set_output_path(entry.saved_path.into()); ui.set_status_text("Prompt, Seed und Bild aus dem Verlauf wiederhergestellt".into());
        }
    }});
    ui.on_start_batch({
        let cfg = cfg_state.clone(); let ready = ready_models.clone(); let state = runner_state.clone();
        let tx = events_tx.clone(); let weak = ui.as_weak(); let images = batch_images.clone();
        move |index, prompt, negative, width, height, steps, cfg_scale, skip, max_ref_px, individual_prompts| {
            let model = ready.lock().ok().and_then(|values| values.get(index as usize).cloned());
            let Some(model) = model else { if let Some(ui) = weak.upgrade() { ui.set_status_text("Bitte ein installiertes Modell auswählen".into()); } return; };
            if !model.supports_ref { if let Some(ui) = weak.upgrade() { ui.set_status_text(format!("{} kann keine Eingabebilder als Vorlage verwenden. Bitte ein Edit-/Image-to-Image-Modell auswählen.", model.name).into()); } return; }
            let selected = images.lock().map(|values| values.clone()).unwrap_or_default();
            if selected.is_empty() { if let Some(ui) = weak.upgrade() { ui.set_status_text("Bitte zuerst Bilder in den Stapel ziehen oder über 'Bilder hinzufügen' auswählen".into()); } return; }
            if selected.len() > 50 { if let Some(ui) = weak.upgrade() { ui.set_status_text("Maximal 50 Bilder pro Stapel".into()); } return; }
            if !individual_prompts && prompt.trim().is_empty() { if let Some(ui) = weak.upgrade() { ui.set_status_text("Bitte einen gemeinsamen Prompt eingeben".into()); } return; }
            if individual_prompts {
                if let Some((number, _)) = selected.iter().enumerate().find(|(_, item)| item.prompt.trim().is_empty()) {
                    if let Some(ui) = weak.upgrade() { ui.set_status_text(format!("Für Bild {} fehlt noch der individuelle Prompt", number + 1).into()); }
                    return;
                }
            }
            let batch_items = selected.iter().map(|item| BatchItemReq {
                path: item.path.to_string_lossy().to_string(),
                prompt: if individual_prompts { Some(item.prompt.clone()) } else { None },
            }).collect::<Vec<_>>();
            let total = batch_items.len();
            let app_cfg = cfg.lock().map(|value| value.clone()).unwrap_or_default();
            let req = BatchReq {
                images: batch_items,
                prompt: prompt.to_string(),
                negative_prompt: negative.to_string(),
                width: width.max(256) as u32,
                height: height.max(256) as u32,
                steps: steps.max(1) as u32,
                cfg: cfg_scale,
                skip_existing: skip,
                max_ref_px: max_ref_px.max(512) as u32,
            };
            state.batch_cancel.store(false, Ordering::SeqCst);
            if let Some(ui) = weak.upgrade() { ui.set_busy(true); ui.set_progress(0.0); ui.set_progress_text(format!("0/{total} · Stapel wird vorbereitet").into()); ui.set_status_text(format!("{} Bilder werden lokal nacheinander verarbeitet …", total).into()); }
            let events = tx.clone(); let progress = tx.clone(); let state = state.clone();
            spawn_async(async move { runner::run_batch(progress, state, app_cfg, model, req).await }, move |result| { let _ = events.send(UiEvent::BatchFinished(result)); });
        }
    });
    ui.on_cancel_batch({ let state = runner_state.clone(); move || { state.batch_cancel.store(true, Ordering::SeqCst); }});
    ui.on_choose_preset({ let weak = ui.as_weak(); move |prompt| if let Some(ui) = weak.upgrade() { ui.set_prompt_text(prompt); }});
    ui.on_choose_batch_preset({ let weak = ui.as_weak(); move |prompt| if let Some(ui) = weak.upgrade() { ui.set_batch_prompt(prompt); }});
    ui.on_toggle_presets({ let weak = ui.as_weak(); move || { if let Some(ui) = weak.upgrade() { let current = ui.get_presets_expanded(); ui.set_presets_expanded(!current); } } });
    ui.on_clear_prompt({ let weak = ui.as_weak(); move || if let Some(ui) = weak.upgrade() { ui.set_prompt_text("".into()); }});
    ui.on_open_output({ let cfg = cfg_state.clone(); move || { let path = cfg.lock().map(|c| c.output_dir.clone()).unwrap_or_default(); if !path.is_empty() { let _ = std::process::Command::new("explorer").arg(path).spawn(); } }});
    ui.on_search_images({ let tx = events_tx.clone(); let cfg = cfg_state.clone(); let weak = ui.as_weak(); let generation = search_generation.clone(); let last_opts = search_last_opts.clone(); let last_query = search_last_query.clone(); move |query, source, img_type, aspect, limit, license_free| {
        let q = if query.trim().is_empty() { weak.upgrade().map(|u| u.get_prompt_text().to_string()).unwrap_or_default() } else { query.to_string() };
        if q.trim().is_empty() { if let Some(ui) = weak.upgrade() { ui.set_status_text("Bitte einen Suchbegriff oder Prompt eingeben".into()); } return; }
        let request_generation = generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(ui) = weak.upgrade() {
            ui.set_busy(true);
            ui.set_status_text("Bildquellen werden durchsucht …".into());
        }
        let cfg = cfg.lock().map(|c| c.clone()).unwrap_or_default(); let events = tx.clone();
        let opts = search::SearchOpts { source: source.to_string(), img_type: img_type.to_string(), aspect: aspect.to_string(), license_free, limit: limit.max(1) as usize, offset: 0 };
        // Für den automatischen Nachschub merken wir uns Query und Optionen.
        if let Ok(mut slot) = last_opts.lock() { *slot = Some(opts.clone()); }
        if let Ok(mut slot) = last_query.lock() { *slot = q.clone(); }
        spawn_async(async move { search::run_search(&cfg, &q, opts).await }, move |result| { let _ = events.send(UiEvent::SearchFinished { generation: request_generation, result }); });
    }});
    ui.on_clear_search_results({
        let items = search_items.clone();
        let generation = search_generation.clone();
        let display_map = search_display_map.clone();
        let weak = ui.as_weak();
        move || {
            // Invalidate in-flight preview and original-image jobs before clearing.
            generation.fetch_add(1, Ordering::SeqCst);
            if let Ok(mut values) = items.lock() { values.clear(); }
            if let Ok(mut map) = display_map.lock() { map.clear(); }
            if let Some(ui) = weak.upgrade() {
                ui.set_search_cards(ModelRc::new(VecModel::from(Vec::<SearchCard>::new())));
                ui.set_search_result_names(strings(Vec::new()));
                ui.set_selected_search_result(0);
                ui.set_zoom_open(false);
                ui.set_zoom_original_ready(false);
                ui.set_status_text("Suchtreffer und laufende Vorschauen wurden geleert".into());
            }
        }
    });
    ui.on_open_search_image({
        let items = search_items.clone();
        let events = events_tx.clone();
        let generation = search_generation.clone();
        let display_map = search_display_map.clone();
        let weak = ui.as_weak();
        move |index| {
            // Anzeige-Index → Ursprungs-Index auflösen (Grid zeigt nur verfügbare Bilder).
            let source_index = display_map.lock().ok()
                .and_then(|map| map.get(index as usize).copied())
                .unwrap_or(index as usize);
            let selected = items.lock().ok().and_then(|values| values.get(source_index).cloned());
            let Some(item) = selected else { return; };
            let request_generation = generation.load(Ordering::SeqCst);
            let image_url = item.url.clone();
            if let Some(ui) = weak.upgrade() {
                ui.set_status_text(format!("Lade Originalbild in hoher Auflösung: {} …", item.title).into());
            }
            let tx = events.clone();
            spawn_async(async move {
                // Nur Fetch — die Dekodierung passiert im Timer-Handler (slint::Image ist
                // nicht Send und kann nicht über Thread-Grenzen transportiert werden).
                search::fetch_image_full_b64(&item.url, &item.thumb).await
            }, move |result| {
                let _ = tx.send(UiEvent::SearchOriginalReady { generation: request_generation, index: index as usize, url: image_url, result });
            });
        }
    });

    let timer = Timer::default();
    {
        let weak = ui.as_weak(); let ready = ready_models.clone(); let catalog = catalog_items.clone(); let cfg = cfg_state.clone();
        let image = current_image.clone(); let refs = current_refs.clone(); let results = search_items.clone(); let history = history_items.clone();
        let server_state = runner_state.clone();
        let thumb_events = events_tx.clone();
        let live_search_generation = search_generation.clone();
        let display_map = search_display_map.clone();
        let last_opts = search_last_opts.clone();
        let last_query = search_last_query.clone();
        let mut active_search_generation = 0usize;
        let mut active_search_cards: Vec<SearchCard> = Vec::new();
        // Thumbnail-Status je Treffer: 0 = lädt, 1 = verfügbar, 2 = fehlgeschlagen.
        // Das sichtbare Grid enthält ausschließlich Karten mit Status 1.
        let mut search_thumb_status: Vec<u8> = Vec::new();
        // Base64-Daten je Treffer; wird im Tick-Ende gedrosselt dekodiert (max. 3/Tick),
        // damit der UI-Thread auch bei 100+ Treffern reaktiv bleibt.
        let mut search_thumb_data: Vec<String> = Vec::new();
        let mut search_total_received = 0usize;
        let mut search_refill_rounds = 0usize;
        let mut _search_preview_loaded = 0usize;
        let mut _search_preview_failed = 0usize;
        let mut search_preview_total = 0usize;
        let mut search_preview_error = String::new();
        // Dirty-Flag: das sichtbare Grid wird max. einmal pro Timer-Tick neu gebaut,
        // nicht bei jedem einzelnen Thumbnail-Event (schützt die UI-Schleife).
        let mut search_grid_dirty = false;
        let mut last_server_ui_state = "Kein Modell geladen".to_string();
        timer.start(TimerMode::Repeated, Duration::from_millis(100), move || {
            let Some(ui) = weak.upgrade() else { return; };
            while let Ok(event) = events_rx.try_recv() {
                match event {
                    UiEvent::EngineProgress { file, percent, detail } => { ui.set_progress(percent as f32 / 100.0); ui.set_progress_text(format!("{file} · {detail}").into()); }
                    UiEvent::EngineFinished(result) => { ui.set_busy(false); match result { Ok(s) => { ui.set_engine_text(format!("Engine bereit · {}", s.backend).into()); ui.set_status_text(format!("Engine installiert in {}", s.engine_dir).into()); }, Err(e) => ui.set_status_text(format!("Engine-Fehler: {e}").into()) } }
                    UiEvent::ModelProgress { model_name, file_idx, file_total, percent, detail } => { ui.set_progress(percent as f32 / 100.0); ui.set_progress_text(format!("{model_name} · Datei {file_idx}/{file_total} · {detail}").into()); }
                    UiEvent::ModelFinished(result) => { ui.set_busy(false); match result { Ok(m) => { ui.set_status_text(format!("{} ist einsatzbereit", m.name).into()); if let Ok(cfg) = cfg.lock() { refresh_model_data(&ui, &cfg, &ready, &catalog); } }, Err(e) => ui.set_status_text(format!("Downloadfehler: {e}").into()) } }
                    UiEvent::GenerationProgress { completed, total, status } => { ui.set_progress(if total == 0 { 0.0 } else { completed as f32 / total as f32 }); ui.set_progress_text(format!("Schritt {completed}/{total} · {status}").into()); }
                    UiEvent::GenerationFinished { result, finished, prompt, negative, width, height, steps, cfg } => {
                        ui.set_busy(!finished);
                        match result {
                            Ok(g) => {
                                if let Ok(mut value) = image.lock() { *value = Some(g.data_url.clone()); }
                                let preview_result = match slint_image_from_data_url(&g.data_url, "output-preview") {
                                    Ok(preview) => { ui.set_output_image(preview); Ok(()) },
                                    Err(data_error) => match slint::Image::load_from_path(Path::new(&g.saved_path)) {
                                        Ok(preview) => { ui.set_output_image(preview); Ok(()) },
                                        Err(_) => Err(data_error),
                                    }
                                };
                                ui.set_output_path(g.saved_path.clone().into());
                                match preview_result {
                                    Ok(()) => ui.set_status_text("Bild fertig und Vorschau geladen".into()),
                                    Err(e) => ui.set_status_text(format!("Bild gespeichert, Vorschau konnte aber nicht angezeigt werden: {e}").into()),
                                }
                                ui.set_progress(1.0);
                                let entry = HistoryEntry { data_url: g.data_url, saved_path: g.saved_path, seed: g.seed, prompt, negative, width, height, steps, cfg };
                                if let Ok(mut items) = history.lock() { items.insert(0, entry); items.truncate(16); let cards = make_history_cards(&items, &ui.get_output_image()); ui.set_history_cards(ModelRc::new(VecModel::from(cards))); }
                            }
                            Err(e) => ui.set_status_text(format!("Generierung fehlgeschlagen: {e}").into())
                        }
                    }
                    UiEvent::BatchFilesReady { items, rejected, attempted, generation: event_generation, initial_prompt, individual_prompts } => {
                        // Discard stale imports before touching the current pending set. A clear-and-readd
                        // operation may have queued the same path again in a newer generation.
                        if event_generation != batch_import_generation.load(Ordering::SeqCst) { continue; }
                        if let Ok(mut values) = batch_pending.lock() { for key in attempted { values.remove(&key); } }
                        if let Ok(mut values) = batch_images.lock() {
                            for item in items {
                                if values.len() >= 50 { break; }
                                let key = batch_path_key(Path::new(&item.path));
                                if values.iter().any(|existing| batch_path_key(&existing.path) == key) { continue; }
                                values.push(BatchImageState { path: PathBuf::from(&item.path), name: item.name, preview_data_url: item.data_url, prompt: if individual_prompts { initial_prompt.clone() } else { String::new() } });
                            }
                            let (cards, preview_failures) = make_batch_cards(&values, &ui.get_output_image());
                            let count = values.len();
                            ui.set_batch_image_cards(ModelRc::new(VecModel::from(cards)));
                            ui.set_batch_image_count(count as i32);
                            ui.set_batch_image_count_text(format!("{} / 50 Bilder", count).into());
                            let preview_note = if preview_failures == 0 { String::new() } else { format!(" · {preview_failures} Vorschau(en) nicht darstellbar") };
                            if rejected.is_empty() { ui.set_status_text(format!("{} Bild(er) im Stapel – Miniaturvorschauen bereit{}", count, preview_note).into()); }
                            else { ui.set_status_text(format!("{} Bild(er) im Stapel{}. Nicht übernommen: {}", count, preview_note, rejected.iter().take(4).cloned().collect::<Vec<_>>().join("; ")).into()); }
                        }
                    }
                    UiEvent::BatchProgress(p) => { ui.set_progress(if p.total == 0 { 0.0 } else { p.done as f32 / p.total as f32 }); ui.set_progress_text(format!("{}/{} · {} ({})", p.done, p.total, p.current, p.status).into()); }
                    UiEvent::BatchFinished(result) => { ui.set_busy(false); match result { Ok(n) => ui.set_status_text(format!("Stapelverarbeitung beendet · {n} Bild(er) erfolgreich erstellt. Details stehen in der Fortschrittsanzeige.").into()), Err(e) => ui.set_status_text(format!("Stapel-Fehler: {e}").into()) } }
                    UiEvent::ServerStartFinished { model_name, result } => {
                        match result {
                            Ok(()) => {
                                ui.set_server_running(true);
                                ui.set_server_text(format!("{} · Server startet …", model_name).into());
                                ui.set_status_text(format!("{}: Serverprozess gestartet. Die Engine wird jetzt geprüft; Modellgewichte können beim ersten Bildauftrag weiter initialisiert werden.", model_name).into());
                            }
                            Err(error) => {
                                server_state.loading.store(false, Ordering::SeqCst);
                                ui.set_server_loading(false);
                                ui.set_server_ready(false);
                                ui.set_server_text("Modellstart fehlgeschlagen".into());
                                ui.set_status_text(format!("Modellstart fehlgeschlagen: {error}").into());
                            }
                        }
                    }
                    UiEvent::ServerStopped => {
                        ui.set_server_ready(false);
                        ui.set_server_loading(false);
                        ui.set_server_running(false);
                        ui.set_server_stopping(false);
                        ui.set_server_text("Kein Modell geladen".into());
                        ui.set_status_text("Modellserver wurde vollständig beendet".into());
                    }
                    UiEvent::ServerStatus(s) => {
                        ui.set_server_ready(s.ready);
                        ui.set_server_loading(s.loading);
                        ui.set_server_running(s.running);
                        ui.set_server_stopping(s.stopping);
                        let (badge, state, message) = if s.stopping {
                            ("Modell wird entladen …".to_string(), "entladen".to_string(), "Der lokale Modellserver wird beendet …".to_string())
                        } else if s.ready {
                            (format!("Aktiv · {}", s.model_name), format!("bereit:{}", s.model_id), format!("{} ist einsatzbereit", s.model_name))
                        } else if s.loading {
                            ("Modell wird geladen …".to_string(), "Modell wird geladen".to_string(), "Das ausgewählte Modell wird gestartet …".to_string())
                        } else if !s.error.is_empty() {
                            (format!("Ladefehler · {}", s.error), format!("Fehler:{}", s.error), format!("Modellstart fehlgeschlagen: {}", s.error))
                        } else {
                            ("Kein Modell geladen".to_string(), "Kein Modell geladen".to_string(), "Modell wurde entladen".to_string())
                        };
                        ui.set_server_text(badge.into());
                        if state != last_server_ui_state {
                            if s.ready || s.loading || !s.error.is_empty() {
                                ui.set_status_text(message.into());
                            }
                            last_server_ui_state = state;
                        }
                    }
                    UiEvent::SearchFinished { generation, result } => {
                        if generation != live_search_generation.load(Ordering::SeqCst) { continue; }
                        // Nachschub-Erkennung: gleiche Generation und schon Treffer vorhanden
                        // bedeutet, dass ein automatischer Refill zurückgekommen ist. Dann
                        // werden neue Treffer ANGEHÄNGT statt das Grid zu ersetzen.
                        let is_refill = generation == active_search_generation && !active_search_cards.is_empty();
                        if is_refill {
                            let existing_urls: HashSet<String> = results.lock().ok()
                                .map(|items| items.iter().map(|i| i.url.clone()).collect())
                                .unwrap_or_default();
                            let fresh: Vec<search::SearchItem> = result.items.into_iter()
                                .filter(|i| !existing_urls.contains(&i.url))
                                .collect();
                            if fresh.is_empty() {
                                let available = search_thumb_status.iter().filter(|&&st| st == 1).count();
                                ui.set_status_text(format!("Nachschub ohne neue Treffer · {available} verwertbare Bilder angezeigt").into());
                                continue;
                            }
                            let base_index = active_search_cards.len();
                            if let Ok(mut current) = results.lock() { current.extend(fresh.iter().cloned()); }
                            for item in &fresh {
                                active_search_cards.push(SearchCard {
                                    index: 0,
                                    title: item.title.chars().take(58).collect::<String>().into(),
                                    subtitle: format!("{} · lädt …", item.source).into(),
                                    preview: slint::Image::default(),
                                });
                                search_thumb_status.push(0);
                                search_thumb_data.push(String::new());
                            }
                            search_total_received += fresh.len();
                            search_preview_total += fresh.len();
                            ui.set_status_text(format!("Nachschub: {} neue Treffer · Vorschauen werden geladen …", fresh.len()).into());
                            fetch_search_thumbs(thumb_events.clone(), generation, fresh, base_index);
                            continue;
                        }
                        ui.set_busy(false);
                        active_search_generation = generation;
                        ui.set_zoom_open(false);
                        ui.set_zoom_original_ready(false);
                        _search_preview_loaded = 0;
                        _search_preview_failed = 0;
                        search_preview_error.clear();
                        let count = result.items.len();
                        search_preview_total = count;
                        search_total_received = count;
                        search_refill_rounds = 0;
                        search_thumb_status = vec![0u8; count];
                        search_thumb_data = vec![String::new(); count];
                        let result_message = result.message;
                        let items = result.items;
                        let labels = items.iter().map(|i| format!("{} · {}", i.source, i.title)).collect::<Vec<_>>();
                        if let Ok(mut current) = results.lock() { *current = items.clone(); }
                        ui.set_search_result_names(strings(labels)); ui.set_selected_search_result(0);
                        if items.is_empty() {
                            active_search_cards.clear();
                            search_thumb_status.clear();
                            search_thumb_data.clear();
                            rebuild_filtered_grid(&ui, &active_search_cards, &search_thumb_status, &display_map);
                            ui.set_status_text(result_message.into());
                            continue;
                        }
                        // A failed search thumbnail must stay visibly empty. Reusing the
                        // output placeholder here made the Bytebeat logo look like a real hit.
                        active_search_cards = items.iter().enumerate().map(|(index, item)| SearchCard {
                            index: index as i32,
                            title: item.title.chars().take(58).collect::<String>().into(),
                            subtitle: format!("{} · lädt …", item.source).into(),
                            preview: slint::Image::default(),
                        }).collect();
                        rebuild_filtered_grid(&ui, &active_search_cards, &search_thumb_status, &display_map);
                        ui.set_status_text(format!("{count} Treffer · Vorschaubilder werden geladen; nicht verfügbare werden automatisch ausgeblendet …").into());
                        fetch_search_thumbs(thumb_events.clone(), generation, items, 0);
                    }
                    UiEvent::SearchPreviewReady { generation, index, url, preview } => {
                        if generation != active_search_generation || generation != live_search_generation.load(Ordering::SeqCst) { continue; }
                        let same_item = results.lock().ok().and_then(|items| items.get(index).map(|item| item.url == url)).unwrap_or(false);
                        if !same_item { continue; }
                        if index >= search_thumb_status.len() || index >= active_search_cards.len() { continue; }
                        // Base64 nur puffern — die Dekodierung passiert gedrosselt im Tick-Ende
                        // (max. 3 pro Tick), damit der UI-Thread reaktiv bleibt.
                        match preview {
                            Ok(data) => {
                                if index < search_thumb_data.len() { search_thumb_data[index] = data; }
                                search_thumb_status[index] = 1;
                                if let Some(card) = active_search_cards.get_mut(index) {
                                    if let Ok(items) = results.lock() {
                                        if let Some(item) = items.get(index) {
                                            card.subtitle = if item.width > 0 && item.height > 0 { format!("{} · {}×{}", item.source, item.width, item.height).into() } else { item.source.clone().into() };
                                        }
                                    }
                                }
                                _search_preview_loaded += 1;
                            }
                            Err(error) => {
                                search_thumb_status[index] = 2;
                                _search_preview_failed += 1;
                                if search_preview_error.is_empty() { search_preview_error = error.chars().take(100).collect(); }
                            }
                        }
                        search_grid_dirty = true;
                    }
                    UiEvent::SearchOriginalReady { generation, index, url, result } => {
                        if generation != active_search_generation || generation != live_search_generation.load(Ordering::SeqCst) { continue; }
                        // Identität über die URL prüfen — der Grid-Index ist nach dem Filtern
                        // (nur verfügbare Bilder) nicht mehr identisch mit dem Quell-Index.
                        let same_item = results.lock().ok().map(|items| items.iter().any(|item| item.url == url)).unwrap_or(false);
                        if !same_item || !ui.get_zoom_open() || ui.get_zoom_kind() != 1 { continue; }
                        // Decode nur einmal pro Zoom-Öffnung — unkritisch für die Reaktivität.
                        match result.and_then(|data| slint_image_from_data_url(&data, &format!("search_full_{generation}_{index}"))) {
                            Ok(image) => {
                                ui.set_zoom_image(image);
                                ui.set_zoom_original_ready(true);
                                ui.set_zoom_status("Originalbild in hoher Auflösung geladen".into());
                                ui.set_status_text("Originalbild in hoher Auflösung geöffnet".into());
                            }
                            Err(error) => {
                                ui.set_zoom_status(format!("Originalbild nicht verfügbar · Miniatur bleibt sichtbar: {error}").into());
                                ui.set_status_text(format!("Originalbild nicht verfügbar; die geladene Miniatur bleibt geöffnet: {error}").into());
                            }
                        }
                    }
                    UiEvent::SearchPreviewsFinished { generation, .. } => {
                        if generation != active_search_generation || generation != live_search_generation.load(Ordering::SeqCst) { continue; }
                        rebuild_filtered_grid(&ui, &active_search_cards, &search_thumb_status, &display_map);
                        let available = search_thumb_status.iter().filter(|&&st| st == 1).count();
                        let broken = search_thumb_status.iter().filter(|&&st| st == 2).count();
                        let wanted = last_opts.lock().ok().and_then(|opts| opts.as_ref().map(|o| o.limit)).unwrap_or(available);
                        // Automatischer Nachschub: sind zu wenige Bilder verwertbar, wird die
                        // gleiche Suche mit einem Versatz erneut gestartet (max. 2 Runden),
                        // bis die gewünschte Bildanzahl verfügbar ist.
                        if available < wanted && search_refill_rounds < 2 && search_total_received < 60 {
                            search_refill_rounds += 1;
                            let (query, opts) = {
                                let q = last_query.lock().ok().map(|s| s.clone()).unwrap_or_default();
                                let o = last_opts.lock().ok().and_then(|slot| slot.as_ref().map(|o| o.clone()));
                                match o {
                                    Some(mut o) => { o.offset = search_total_received; (q, o) }
                                    None => { continue; }
                                }
                            };
                            if query.trim().is_empty() { continue; }
                            let cfg_snapshot = cfg.lock().map(|c| c.clone()).unwrap_or_default();
                            let events = thumb_events.clone();
                            ui.set_busy(true);
                            ui.set_status_text(format!("{available} von {wanted} Bildern verfügbar · Nachschub-Runde {search_refill_rounds} wird geladen …").into());
                            spawn_async(async move { search::run_search(&cfg_snapshot, &query, opts).await }, move |result| {
                                let _ = events.send(UiEvent::SearchFinished { generation, result });
                            });
                            continue;
                        }
                        ui.set_busy(false);
                        let detail = if search_preview_error.is_empty() { String::new() } else { format!(" · Beispiel: {}", search_preview_error) };
                        ui.set_status_text(if available == 0 {
                            format!("Keine verwertbaren Bildvorschauen ({broken} fehlgeschlagen){detail} — bitte Suchbegriff anpassen.").into()
                        } else {
                            format!("{available} Bilder verfügbar · {broken} nicht erreichbare automatisch ausgeblendet{detail}").into()
                        });
                    }
                    UiEvent::ReferenceReady(result) => match result {
                        Ok(data) => match slint_image_from_data_url(&data, "reference-check") {
                            Ok(_) => {
                                if let Ok(mut items) = refs.lock() {
                                    items.push(data);
                                    let values = items.clone();
                                    let cards = make_reference_cards(&values, &ui.get_output_image());
                                    ui.set_reference_text(format!("{} Referenzbild(er) aktiv", values.len()).into());
                                    ui.set_reference_cards(ModelRc::new(VecModel::from(cards)));
                                    ui.set_status_text("Referenzbild wurde erfolgreich übernommen".into());
                                }
                            }
                            Err(e) => ui.set_status_text(format!("Referenzbild wurde geladen, kann aber nicht angezeigt werden: {e}").into()),
                        },
                        Err(e) => ui.set_status_text(format!("Referenzbild konnte nicht geladen werden: {e}").into()),
                    },
                    UiEvent::IndexFinished(result) => {
                        ui.set_busy(false);
                        match result {
                            Ok(stats) => {
                                let completeness = if stats.complete {
                                    String::new()
                                } else {
                                    " · Scan unvollständig; alte Einträge wurden vorsichtshalber behalten".to_string()
                                };
                                ui.set_status_text(format!(
                                    "Bilderkatalog aktualisiert: {} Bilder neu verarbeitet · {} Bilder in diesem Ordner{}",
                                    stats.indexed, stats.total, completeness
                                ).into());
                            },
                            Err(error) => ui.set_status_text(format!("Katalogaktualisierung fehlgeschlagen: {error}").into()),
                        }
                    }
                    UiEvent::Message(m) => ui.set_status_text(m.into()),
                }
            }
            // Grid-Rebuild max. einmal pro Tick; Thumbnail-Dekodierung auf max. 3 pro Tick
            // gedrosselt. Damit bleiben auch bei 100+ Treffern UI-Eingaben bedienbar — der
            // Grund für das frühere Einfrieren waren 60+ Dekodes pro Tick im UI-Thread.
            if search_grid_dirty {
                search_grid_dirty = false;
                let mut decoded_this_tick = 0usize;
                for index in 0..search_thumb_status.len() {
                    if decoded_this_tick >= 3 { break; }
                    if search_thumb_status[index] != 1 { continue; }
                    if index >= search_thumb_data.len() || search_thumb_data[index].is_empty() { continue; }
                    let data = std::mem::take(&mut search_thumb_data[index]);
                    match slint_image_from_data_url(&data, &format!("search_decode_{index}")) {
                        Ok(image) => { if let Some(card) = active_search_cards.get_mut(index) { card.preview = image; } }
                        Err(error) => {
                            search_thumb_status[index] = 2;
                            _search_preview_failed += 1;
                            if search_preview_error.is_empty() { search_preview_error = error.chars().take(100).collect(); }
                        }
                    }
                    decoded_this_tick += 1;
                }
                // Offenen Zoom mit der zuletzt dekodierten Miniatur versorgen.
                if ui.get_zoom_open() && ui.get_zoom_kind() == 1 && !ui.get_zoom_original_ready() {
                    let zoom_display_index = ui.get_zoom_index().max(0) as usize;
                    if let Ok(map) = display_map.lock() {
                        if let Some(&src) = map.get(zoom_display_index) {
                            if src < search_thumb_status.len() {
                                if search_thumb_status[src] == 2 {
                                    ui.set_zoom_status("Miniatur nicht verfügbar · Original wird geladen".into());
                                } else if let Some(card) = active_search_cards.get(src) {
                                    ui.set_zoom_image(card.preview.clone());
                                    ui.set_zoom_status("Miniatur geladen · Original wird bei Bedarf nachgeladen".into());
                                }
                            }
                        }
                    }
                }
                rebuild_filtered_grid(&ui, &active_search_cards, &search_thumb_status, &display_map);
                let available = search_thumb_status.iter().filter(|&&st| st == 1).count();
                let broken = search_thumb_status.iter().filter(|&&st| st == 2).count();
                ui.set_status_text(format!("{available} von {search_preview_total} Bildern verfügbar · {broken} nicht erreichbare ausgeblendet").into());
            }
        });
    }

    ui.run()?;
    stopping.store(true, Ordering::SeqCst);
    timer.stop();
    runner::stop_server(&runner_state);
    Ok(())
}
