use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use lyceris::auth::{microsoft, AuthMethod};
use lyceris::minecraft::{
    config::{ConfigBuilder, Memory}, install::install, launch::launch, loader::fabric::Fabric,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};

use crate::config;

/// Conta salva em disco (account.json na pasta de dados do app).
/// Os tokens ficam em texto puro: para distribuir, troque por o chaveiro do sistema (crate `keyring`).
#[derive(Clone, Serialize, Deserialize)]
pub struct Saved {
    pub username: String,
    pub uuid: String,
    pub xuid: String,
    pub access_token: String,
    pub refresh_token: String,
    pub exp: u64,
}

#[derive(Serialize)]
pub struct PublicAccount {
    pub username: String,
    pub uuid: String,
}

impl From<microsoft::MinecraftAccount> for Saved {
    fn from(a: microsoft::MinecraftAccount) -> Self {
        Saved {
            username: a.username,
            uuid: a.uuid,
            xuid: a.xuid,
            access_token: a.access_token,
            refresh_token: a.refresh_token,
            exp: a.exp,
        }
    }
}

impl From<&Saved> for PublicAccount {
    fn from(a: &Saved) -> Self {
        PublicAccount { username: a.username.clone(), uuid: a.uuid.clone() }
    }
}

fn file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("account.json"))
}

fn load(app: &AppHandle) -> Option<Saved> {
    let raw = std::fs::read_to_string(file(app)?).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save(app: &AppHandle, a: &Saved) -> Result<(), String> {
    let path = file(app).ok_or("Sem pasta de dados do app")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string(a).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

/// Conta salva, renovando o token se já expirou.
pub async fn current_saved(app: &AppHandle, client: &reqwest::Client) -> Option<Saved> {
    let acc = load(app)?;
    if microsoft::validate(acc.exp) {
        return Some(acc);
    }
    let fresh: Saved = microsoft::refresh(acc.refresh_token, client).await.ok()?.into();
    let _ = save(app, &fresh);
    Some(fresh)
}

pub async fn current(app: &AppHandle, client: &reqwest::Client) -> Option<PublicAccount> {
    current_saved(app, client).await.map(|a| PublicAccount::from(&a))
}

/// Abre a página de login da Microsoft numa janela e captura o código no redirecionamento.
pub async fn login(app: &AppHandle, client: &reqwest::Client) -> Result<PublicAccount, String> {
    let link: Url = microsoft::create_link()
        .map_err(|e| e.to_string())?
        .parse()
        .map_err(|e: url::ParseError| e.to_string())?;

    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    let tx = Arc::new(Mutex::new(Some(tx)));

    let win = WebviewWindowBuilder::new(app, "ms-login", WebviewUrl::External(link))
        .title("Entrar com a conta Microsoft")
        .inner_size(480.0, 660.0)
        .on_navigation(move |url| {
            if url.as_str().starts_with(microsoft::REDIRECT_URI) {
                if let Some((_, code)) = url.query_pairs().find(|(k, _)| k == "code") {
                    if let Some(tx) = tx.lock().unwrap().take() {
                        let _ = tx.send(code.into_owned());
                    }
                }
                return false;
            }
            true
        })
        .build()
        .map_err(|e| e.to_string())?;

    let code = rx.await.map_err(|_| "Login cancelado.".to_string())?;
    let _ = win.close();

    let acc: Saved = microsoft::authenticate(code, client)
        .await
        .map_err(|e| e.to_string())?
        .into();
    save(app, &acc)?;
    Ok(PublicAccount::from(&acc))
}

/// Instala/verifica Minecraft + Fabric e abre o jogo. Só retorna quando o jogo fecha.
pub async fn launch_game(
    app: &AppHandle,
    a: &Saved,
    game_dir: PathBuf,
    s: &crate::settings::Settings,
) -> Result<(), String> {
    let cfg = ConfigBuilder::new(
        game_dir,
        config::MC_VERSION.into(),
        AuthMethod::Microsoft {
            username: a.username.clone(),
            xuid: a.xuid.clone(),
            uuid: a.uuid.clone(),
            access_token: a.access_token.clone(),
            refresh_token: a.refresh_token.clone(),
        },
    )
    // Se o compilador reclamar desta linha, ajuste a unidade para a assinatura do lyceris da sua versão.
    .memory(Memory::Gigabyte(s.ram_gb))
    .loader(Fabric(config::FABRIC_VERSION.to_string()).into())
    .build();

    install(&cfg, None).await.map_err(|e| e.to_string())?;
    let mut child = launch(&cfg, None).await.map_err(|e| e.to_string())?;
    crate::stage(app, "running", "Minecraft aberto. Boa dança.");

    // Esconde o launcher enquanto o jogo roda e mostra de novo quando fechar.
    let win = app.get_webview_window("main");
    if s.close_on_launch {
        if let Some(w) = &win {
            let _ = w.hide();
        }
    }
    let waited = child.wait().await;
    if let Some(w) = &win {
        let _ = w.show();
    }
    waited.map_err(|e| e.to_string())?;
    Ok(())
}
