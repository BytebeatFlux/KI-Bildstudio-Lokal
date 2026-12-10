//! Gemeinsame Anwendungs-Typen, die von mehreren Modulen genutzt werden.

use std::path::PathBuf;

/// Ein Eintrag im Bildverlauf.
#[derive(Clone)]
pub struct HistoryEntry {
    pub data_url: String,
    pub saved_path: String,
    pub seed: i64,
    pub prompt: String,
    pub negative: String,
    pub width: u32,
    pub height: u32,
    pub steps: u32,
    pub cfg: f32,
}

/// Zustand eines Bildes im Stapel.
#[derive(Clone)]
pub struct BatchImageState {
    pub path: PathBuf,
    pub name: String,
    pub preview_data_url: String,
    pub prompt: String,
}

impl Default for BatchImageState {
    fn default() -> Self {
        Self {
            path: PathBuf::new(),
            name: String::new(),
            preview_data_url: String::new(),
            prompt: String::new(),
        }
    }
}
