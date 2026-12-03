use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub ram_gb: u16,
    pub close_on_launch: bool,
    pub auto_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { ram_gb: 4, close_on_launch: true, auto_update: true }
    }
}

fn file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("settings.json"))
}

pub fn load(app: &AppHandle) -> Settings {
    file(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(app: &AppHandle, mut s: Settings) -> Result<Settings, String> {
    s.ram_gb = s.ram_gb.clamp(2, 16);
    let path = file(app).ok_or("Sem pasta de dados do app")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, serde_json::to_string(&s).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(s)
}
