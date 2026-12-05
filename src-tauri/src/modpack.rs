use std::{
    collections::HashSet,
    fmt::Display,
    path::{Component, Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use tauri::{AppHandle, Emitter};

use crate::config;

#[derive(Deserialize)]
struct Manifest {
    files: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    /// Caminho relativo à pasta do jogo, ex.: "mods/sodium.jar".
    path: String,
    url: String,
    sha1: String,
    /// Opcionais, só para a tela de Mods.
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    desc: Option<String>,
    #[serde(default)]
    required: Option<bool>,
}

#[derive(Serialize)]
pub struct ModInfo {
    name: String,
    desc: String,
    required: bool,
}

async fn fetch(client: &reqwest::Client) -> Result<Manifest, String> {
    client
        .get(config::MANIFEST_URL)
        .send()
        .await
        .map_err(err)?
        .error_for_status()
        .map_err(err)?
        .json()
        .await
        .map_err(err)
}

/// O manifesto do modpack está no ar? (Se não estiver, o launcher abre o jogo sem sincronizar.)
pub async fn available(client: &reqwest::Client) -> bool {
    fetch(client).await.is_ok()
}

/// Lista os mods do manifesto para a interface.
pub async fn list(client: &reqwest::Client) -> Result<Vec<ModInfo>, String> {
    Ok(fetch(client)
        .await?
        .files
        .into_iter()
        .filter(|f| f.path.starts_with("mods/"))
        .map(|f| ModInfo {
            name: f.name.unwrap_or_else(|| {
                f.path.trim_start_matches("mods/").trim_end_matches(".jar").to_string()
            }),
            desc: f.desc.unwrap_or_default(),
            required: f.required.unwrap_or(true),
        })
        .collect())
}

#[derive(Clone, Serialize)]
struct Progress {
    done: usize,
    total: usize,
    file: String,
}

fn err<E: Display>(e: E) -> String {
    e.to_string()
}

/// Recusa caminhos absolutos ou com ".." vindos do manifesto.
fn safe(base: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    if p.is_absolute() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(format!("Caminho inválido no manifesto: {rel}"));
    }
    Ok(base.join(p))
}

fn sha1_hex(bytes: &[u8]) -> String {
    hex::encode(Sha1::digest(bytes))
}

/// Baixa só o que falta ou mudou e apaga .jar de mods/ que não estão no manifesto
/// (os mods que o jogador instalou pelo Modrinth ficam).
pub async fn sync(app: &AppHandle, client: &reqwest::Client, game_dir: &Path) -> Result<(), String> {
    let manifest = fetch(client).await?;

    let total = manifest.files.len();
    let mut keep: HashSet<PathBuf> = crate::modrinth::keep_paths(app, game_dir);

    for (i, f) in manifest.files.iter().enumerate() {
        let dest = safe(game_dir, &f.path)?;
        keep.insert(dest.clone());

        let up_to_date = match tokio::fs::read(&dest).await {
            Ok(b) => sha1_hex(&b).eq_ignore_ascii_case(&f.sha1),
            Err(_) => false,
        };

        if !up_to_date {
            let bytes = client
                .get(&f.url)
                .send()
                .await
                .map_err(err)?
                .error_for_status()
                .map_err(err)?
                .bytes()
                .await
                .map_err(err)?;
            if !sha1_hex(&bytes).eq_ignore_ascii_case(&f.sha1) {
                return Err(format!("Arquivo corrompido ou desatualizado no servidor: {}", f.path));
            }
            if let Some(dir) = dest.parent() {
                tokio::fs::create_dir_all(dir).await.map_err(err)?;
            }
            tokio::fs::write(&dest, &bytes).await.map_err(err)?;
        }

        let _ = app.emit(
            "sync-progress",
            Progress { done: i + 1, total, file: f.path.clone() },
        );
    }

    if let Ok(mut dir) = tokio::fs::read_dir(game_dir.join("mods")).await {
        while let Ok(Some(entry)) = dir.next_entry().await {
            let p = entry.path();
            if p.extension().is_some_and(|x| x == "jar") && !keep.contains(&p) {
                let _ = tokio::fs::remove_file(p).await;
            }
        }
    }
    Ok(())
}
