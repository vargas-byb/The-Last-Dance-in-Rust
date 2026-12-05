#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod config;
mod modpack;
mod modrinth;
mod settings;
mod status;

use std::{
    future::Future,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

struct AppState {
    client: reqwest::Client,
    busy: AtomicBool,
}

#[derive(Clone, Serialize)]
struct Stage {
    id: &'static str,
    text: String,
}

/// Avisa a interface em que etapa estamos ("sync", "install", "running").
pub fn stage(app: &AppHandle, id: &'static str, text: &str) {
    let _ = app.emit("stage", Stage { id, text: text.to_string() });
}

/// Pasta do jogo (mods, saves, etc.), dentro da pasta de dados do app.
pub fn game_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map(|d| d.join("game")).map_err(|e| e.to_string())
}

/// Só uma operação pesada por vez: jogar, sincronizar mods ou instalar/remover mod do Modrinth.
async fn with_busy<T>(
    state: &AppState,
    job: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    if state.busy.swap(true, Ordering::SeqCst) {
        return Err("Espere a instalação ou o jogo em andamento terminar.".into());
    }
    let result = job.await;
    state.busy.store(false, Ordering::SeqCst);
    result
}

#[tauri::command]
async fn server_status() -> status::ServerStatus {
    status::ping(config::SERVER_HOST, config::SERVER_PORT).await
}

#[tauri::command]
async fn news(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    state
        .client
        .get(config::NEWS_URL)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn mods(state: State<'_, AppState>) -> Result<Vec<modpack::ModInfo>, String> {
    modpack::list(&state.client).await
}

#[tauri::command]
async fn modrinth_search(
    state: State<'_, AppState>,
    query: String,
) -> Result<Vec<modrinth::Hit>, String> {
    modrinth::search(&state.client, &query).await
}

#[tauri::command]
fn modrinth_installed(app: AppHandle) -> Vec<modrinth::Installed> {
    modrinth::installed(&app)
}

#[tauri::command]
async fn modrinth_install(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
) -> Result<Vec<modrinth::Installed>, String> {
    let dir = game_dir(&app)?;
    with_busy(&state, modrinth::install(&app, &state.client, &project_id, &dir)).await
}

#[tauri::command]
async fn modrinth_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
) -> Result<Vec<modrinth::Installed>, String> {
    let dir = game_dir(&app)?;
    with_busy(&state, async { modrinth::remove(&app, &project_id, &dir) }).await
}

#[tauri::command]
fn get_settings(app: AppHandle) -> settings::Settings {
    settings::load(&app)
}

#[tauri::command]
fn set_settings(app: AppHandle, value: settings::Settings) -> Result<settings::Settings, String> {
    settings::save(&app, value)
}

#[tauri::command]
async fn account(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<account::PublicAccount>, String> {
    Ok(account::current(&app, &state.client).await)
}

#[tauri::command]
async fn login(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<account::PublicAccount, String> {
    account::login(&app, &state.client).await
}

#[tauri::command]
fn offline_login(app: AppHandle, name: String) -> Result<account::PublicAccount, String> {
    account::offline_login(&app, &name)
}

#[tauri::command]
fn logout(app: AppHandle) -> Result<(), String> {
    account::logout(&app)
}

#[tauri::command]
async fn play(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    with_busy(&state, run(&app, &state.client)).await
}

async fn run(app: &AppHandle, client: &reqwest::Client) -> Result<(), String> {
    let acct = account::current_saved(app, client)
        .await
        .ok_or("Entre com a conta Microsoft ou escolha um nick offline primeiro.")?;
    let game_dir = game_dir(app)?;

    let cfg = settings::load(app);
    if cfg.auto_update || !game_dir.join("mods").exists() {
        if modpack::available(client).await {
            stage(app, "sync", "Verificando mods e recursos");
            modpack::sync(app, client, &game_dir).await?;
        } else {
            // Manifesto fora do ar ou ainda não configurado: abre o jogo com o que já existe.
            stage(app, "sync", "Modpack indisponível, abrindo o jogo sem sincronizar");
        }
    }

    stage(app, "install", "Instalando Minecraft e Fabric (pode demorar na primeira vez)");
    account::launch_game(app, &acct, game_dir, &cfg).await
}

fn main() {
    // O Modrinth pede um User-Agent que identifique o app.
    let client = reqwest::Client::builder()
        .user_agent(concat!(
            "vargas-byb/The-Last-Dance-in-Rust/",
            env!("CARGO_PKG_VERSION"),
            " (byb.dev.br)"
        ))
        .build()
        .expect("erro ao criar o cliente HTTP");

    tauri::Builder::default()
        .manage(AppState { client, busy: AtomicBool::new(false) })
        .invoke_handler(tauri::generate_handler![
            server_status,
            news,
            mods,
            modrinth_search,
            modrinth_installed,
            modrinth_install,
            modrinth_remove,
            get_settings,
            set_settings,
            account,
            login,
            offline_login,
            logout,
            play
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o launcher");
}
