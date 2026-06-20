use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FileState {
    pub checksum: String,
    pub mtime: i64,
    pub chunks: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WaaghState {
    pub last_build: Option<String>,
    pub active_collection: Option<String>,
    pub embedding_model: Option<String>,
    pub embedding_dimensions: Option<usize>,
    pub files: HashMap<String, FileState>,
}

pub fn state_path(root: &Path) -> PathBuf {
    root.join(".waagh").join("state.json")
}

pub fn load_state(root: &Path) -> Result<WaaghState> {
    let path = state_path(root);
    if !path.exists() {
        return Ok(WaaghState::default());
    }
    let content = fs::read_to_string(&path)
        .with_context(|| format!("Failed to read state {}", path.display()))?;
    let state: WaaghState = serde_json::from_str(&content)
        .with_context(|| format!("Failed to parse state {}", path.display()))?;
    Ok(state)
}

pub fn save_state(root: &Path, state: &WaaghState) -> Result<()> {
    let dir = root.join(".waagh");
    fs::create_dir_all(&dir)
        .with_context(|| format!("Failed to create state directory {}", dir.display()))?;
    let path = dir.join("state.json");
    let tmp_path = dir.join("state.json.tmp");
    let content = serde_json::to_string_pretty(state).context("Failed to serialize state")?;
    fs::write(&tmp_path, content)
        .with_context(|| format!("Failed to write temporary state {}", tmp_path.display()))?;
    fs::rename(&tmp_path, &path)
        .with_context(|| format!("Failed to atomically update state {}", path.display()))?;
    Ok(())
}
