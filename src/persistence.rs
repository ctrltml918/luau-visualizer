use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

fn default_auto_update() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedSession {
    pub source: String,
    pub always_on_top: bool,
    pub auto_analyze: bool,
    pub code_font_size: f32,
    #[serde(default)]
    pub auto_format: bool,
    #[serde(default = "default_auto_update")]
    pub auto_update: bool,
}

impl Default for SavedSession {
    fn default() -> Self {
        Self {
            source: String::new(),
            always_on_top: false,
            auto_analyze: true,
            code_font_size: 12.4,
            auto_format: false,
            auto_update: true,
        }
    }
}

pub fn session_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("LuauVisualAnalyzer").join("session.json"))
}

pub fn load_session() -> Option<SavedSession> {
    let path = session_path()?;
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_session(session: &SavedSession) -> Result<PathBuf, String> {
    let path = session_path().ok_or_else(|| "Could not locate local app data folder".to_owned())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create directory: {e}"))?;
    }
    let json = serde_json::to_string_pretty(session)
        .map_err(|e| format!("Failed to serialize session: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Failed to write session: {e}"))?;
    Ok(path)
}

pub fn clear_session() -> Result<(), String> {
    let Some(path) = session_path() else {
        return Ok(());
    };
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("Failed to remove session: {e}"))?;
    }
    Ok(())
}
