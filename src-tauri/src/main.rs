#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod config;
mod modpack;
mod settings;
mod status;

use std::sync::atomic::{AtomicBool, Ordering};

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
async fn play(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if state.busy.swap(true, Ordering::SeqCst) {
        return Err("O jogo já está em andamento.".into());
    }
    let result = run(&app, &state.client).await;
    state.busy.store(false, Ordering::SeqCst);
    result
}

async fn run(app: &AppHandle, client: &reqwest::Client) -> Result<(), String> {
    let acct = account::current_saved(app, client)
        .await
        .ok_or("Entre com sua conta Microsoft primeiro.")?;
    let game_dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("game");

    let cfg = settings::load(app);
    if cfg.auto_update || !game_dir.join("mods").exists() {
        stage(app, "sync", "Verificando mods e recursos");
        modpack::sync(app, client, &game_dir).await?;
    }

    stage(app, "install", "Instalando Minecraft e Fabric (pode demorar na primeira vez)");
    account::launch_game(app, &acct, game_dir, &cfg).await
}

fn main() {
    tauri::Builder::default()
        .manage(AppState { client: reqwest::Client::new(), busy: AtomicBool::new(false) })
        .invoke_handler(tauri::generate_handler![server_status, news, mods, get_settings, set_settings, account, login, play])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o launcher");
}
