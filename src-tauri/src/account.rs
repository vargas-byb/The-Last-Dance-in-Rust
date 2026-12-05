use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use lyceris::auth::{microsoft, AuthMethod};
use lyceris::minecraft::{
    config::{ConfigBuilder, Memory}, install::install, launch::launch, loader::fabric::Fabric,
};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};

use crate::config;

/// Conta salva em disco (account.json na pasta de dados do app).
/// Os tokens ficam em texto puro: para distribuir, troque por o chaveiro do sistema (crate `keyring`).
/// `offline = true` é a conta só com nick (sem Microsoft); nela os campos de token ficam vazios.
#[derive(Clone, Serialize, Deserialize)]
pub struct Saved {
    pub username: String,
    pub uuid: String,
    pub xuid: String,
    pub access_token: String,
    pub refresh_token: String,
    pub exp: u64,
    #[serde(default)]
    pub offline: bool,
}

#[derive(Serialize)]
pub struct PublicAccount {
    pub username: String,
    pub uuid: String,
    pub offline: bool,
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
            offline: false,
        }
    }
}

impl From<&Saved> for PublicAccount {
    fn from(a: &Saved) -> Self {
        PublicAccount { username: a.username.clone(), uuid: a.uuid.clone(), offline: a.offline }
    }
}

/// UUID "offline" padrão do Minecraft: MD5 de "OfflinePlayer:<nick>" com os bits de versão 3.
/// É o mesmo que um servidor com online-mode=false atribui ao nick.
fn offline_uuid(name: &str) -> String {
    let mut b: [u8; 16] = Md5::digest(format!("OfflinePlayer:{name}").as_bytes()).into();
    b[6] = (b[6] & 0x0f) | 0x30;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex::encode(b);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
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
    if acc.offline || microsoft::validate(acc.exp) {
        return Some(acc);
    }
    let fresh: Saved = microsoft::refresh(acc.refresh_token, client).await.ok()?.into();
    let _ = save(app, &fresh);
    Some(fresh)
}

pub async fn current(app: &AppHandle, client: &reqwest::Client) -> Option<PublicAccount> {
    current_saved(app, client).await.map(|a| PublicAccount::from(&a))
}

/// Conta offline: só o nick, sem Microsoft. O servidor precisa aceitar (online-mode=false).
pub fn offline_login(app: &AppHandle, name: &str) -> Result<PublicAccount, String> {
    let name = name.trim();
    let valid = (3..=16).contains(&name.len())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !valid {
        return Err("O nick precisa ter de 3 a 16 caracteres: letras, números ou _.".into());
    }
    let acc = Saved {
        username: name.to_string(),
        uuid: offline_uuid(name),
        xuid: String::new(),
        access_token: String::new(),
        refresh_token: String::new(),
        exp: 0,
        offline: true,
    };
    save(app, &acc)?;
    Ok(PublicAccount::from(&acc))
}

/// Esquece a conta salva neste computador (serve para trocar entre Microsoft e offline).
pub fn logout(app: &AppHandle) -> Result<(), String> {
    if let Some(p) = file(app) {
        if p.exists() {
            std::fs::remove_file(p).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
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
    let auth = if a.offline {
        AuthMethod::Offline { username: a.username.clone(), uuid: Some(a.uuid.clone()) }
    } else {
        AuthMethod::Microsoft {
            username: a.username.clone(),
            xuid: a.xuid.clone(),
            uuid: a.uuid.clone(),
            access_token: a.access_token.clone(),
            refresh_token: a.refresh_token.clone(),
        }
    };

    let cfg = ConfigBuilder::new(game_dir, config::MC_VERSION.into(), auth)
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
