use crate::{engine::EngineStatus, models::ModelManifest, runner::{BatchEvt, GenResult}};

#[derive(Clone)]
pub struct BatchFilePreview {
    pub path: String,
    pub name: String,
    pub data_url: String,
}

pub enum UiEvent {
    EngineProgress { file: String, percent: u8, detail: String },
    EngineFinished(Result<EngineStatus, String>),
    ModelProgress { model_name: String, file_idx: usize, file_total: usize, percent: u8, detail: String },
    ModelFinished(Result<ModelManifest, String>),
    GenerationProgress { completed: u64, total: u64, status: String },
    GenerationFinished { result: Result<GenResult, String>, finished: bool, prompt: String, negative: String, width: u32, height: u32, steps: u32, cfg: f32 },
    BatchProgress(BatchEvt),
    BatchFinished(Result<usize, String>),
    BatchFilesReady { items: Vec<BatchFilePreview>, rejected: Vec<String>, attempted: Vec<String>, generation: usize, initial_prompt: String, individual_prompts: bool },
    ServerStatus(crate::runner::ServerStatus),
    ServerStartFinished { model_name: String, result: Result<(), String> },
    ServerStopped,
    SearchFinished { generation: usize, result: crate::search::SearchResult },
    SearchPreviewReady { generation: usize, index: usize, url: String, preview: Result<String, String> },
    SearchOriginalReady { generation: usize, index: usize, url: String, result: Result<String, String> },
    SearchPreviewsFinished { generation: usize, total: usize },
    ReferenceReady(Result<String, String>),
    IndexFinished(Result<crate::local_db::IndexStats, String>),
    Message(String),
}

pub type EventSender = std::sync::mpsc::Sender<UiEvent>;
