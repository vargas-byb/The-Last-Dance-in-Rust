use std::{
    collections::HashSet,
    fmt::Display,
    path::{Path, PathBuf},
};

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha1::{Digest, Sha1};
use tauri::{AppHandle, Manager};

use crate::config;

const API: &str = "https://api.modrinth.com/v2";
const CDN: &str = "https://cdn.modrinth.com/";

/// Mod que o jogador instalou pelo Modrinth (lista em modrinth.json na pasta de dados do app).
#[derive(Clone, Serialize, Deserialize)]
pub struct Installed {
    pub project_id: String,
    pub title: String,
    pub filename: String,
    pub version: String,
    /// true quando entrou só porque outro mod depende dele.
    #[serde(default)]
    pub dep: bool,
}

/// Resultado da busca, já no formato que a interface usa.
#[derive(Serialize, Deserialize)]
pub struct Hit {
    pub project_id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub downloads: u64,
}

#[derive(Deserialize)]
struct SearchResp {
    hits: Vec<Hit>,
}

#[derive(Deserialize)]
struct Project {
    slug: String,
    title: String,
}

#[derive(Deserialize)]
struct Version {
    id: String,
    project_id: String,
    version_number: String,
    #[serde(default)]
    version_type: String,
    #[serde(default)]
    dependencies: Vec<Dep>,
    files: Vec<VFile>,
}

#[derive(Deserialize)]
struct Dep {
    version_id: Option<String>,
    project_id: Option<String>,
    dependency_type: String,
}

#[derive(Deserialize)]
struct VFile {
    url: String,
    filename: String,
    #[serde(default)]
    primary: bool,
    hashes: Hashes,
}

#[derive(Deserialize)]
struct Hashes {
    #[serde(default)]
    sha1: String,
}

fn err<E: Display>(e: E) -> String {
    e.to_string()
}

async fn get_json<T: DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
    query: &[(&str, String)],
) -> Result<T, String> {
    client
        .get(url)
        .query(query)
        .send()
        .await
        .map_err(err)?
        .error_for_status()
        .map_err(err)?
        .json()
        .await
        .map_err(err)
}

/// Busca mods Fabric da versão do Minecraft do servidor. Sem texto, lista os mais baixados.
pub async fn search(client: &reqwest::Client, text: &str) -> Result<Vec<Hit>, String> {
    let text = text.trim();
    let facets = format!(
        r#"[["project_type:mod"],["categories:fabric"],["versions:{}"]]"#,
        config::MC_VERSION
    );
    let index = if text.is_empty() { "downloads" } else { "relevance" };
    let resp: SearchResp = get_json(
        client,
        &format!("{API}/search"),
        &[
            ("query", text.to_string()),
            ("facets", facets),
            ("index", index.to_string()),
            ("limit", "20".to_string()),
        ],
    )
    .await?;
    Ok(resp.hits)
}

/// Versão pedida (quando uma dependência fixa uma) ou a mais nova compatível, preferindo release.
async fn pick_version(
    client: &reqwest::Client,
    project_id: &str,
    version_id: Option<&str>,
) -> Result<Version, String> {
    if let Some(v) = version_id {
        return get_json(client, &format!("{API}/version/{v}"), &[]).await;
    }
    let mut all: Vec<Version> = get_json(
        client,
        &format!("{API}/project/{project_id}/version"),
        &[
            ("loaders", r#"["fabric"]"#.to_string()),
            ("game_versions", format!(r#"["{}"]"#, config::MC_VERSION)),
        ],
    )
    .await?;
    let idx = all
        .iter()
        .position(|v| v.version_type == "release")
        .or(if all.is_empty() { None } else { Some(0) });
    idx.map(|i| all.swap_remove(i))
        .ok_or_else(|| format!("Nenhuma versão para Minecraft {} com Fabric.", config::MC_VERSION))
}

fn sha1_hex(bytes: &[u8]) -> String {
    hex::encode(Sha1::digest(bytes))
}

fn store(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("modrinth.json"))
}

pub fn installed(app: &AppHandle) -> Vec<Installed> {
    store(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save(app: &AppHandle, list: &[Installed]) -> Result<(), String> {
    let path = store(app).ok_or("Sem pasta de dados do app")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(err)?;
    }
    std::fs::write(path, serde_json::to_string(list).map_err(err)?).map_err(err)
}

/// Arquivos de mods/ que são do jogador: o `modpack::sync` não pode apagá-los.
pub fn keep_paths(app: &AppHandle, game_dir: &Path) -> HashSet<PathBuf> {
    installed(app)
        .into_iter()
        .map(|i| game_dir.join("mods").join(i.filename))
        .collect()
}

/// Já existe em mods/ um .jar que parece ser este mod (vindo do modpack do servidor)?
/// Dois jars do mesmo mod fazem o Fabric recusar a abrir, então é melhor não duplicar.
/// É uma checagem pelo começo do nome do arquivo (ex.: slug "sodium" e "sodium-fabric-0.6.jar").
fn in_modpack(mods_dir: &Path, slug: &str, tracked: &HashSet<String>) -> bool {
    let slug = slug.to_lowercase();
    std::fs::read_dir(mods_dir)
        .map(|rd| {
            rd.flatten().any(|e| {
                let name = e.file_name().to_string_lossy().to_lowercase();
                name.ends_with(".jar") && !tracked.contains(&name) && name.starts_with(&slug)
            })
        })
        .unwrap_or(false)
}

/// Instala o mod e suas dependências obrigatórias em mods/. Devolve a lista atualizada.
pub async fn install(
    app: &AppHandle,
    client: &reqwest::Client,
    project_id: &str,
    game_dir: &Path,
) -> Result<Vec<Installed>, String> {
    let mods_dir = game_dir.join("mods");
    tokio::fs::create_dir_all(&mods_dir).await.map_err(err)?;

    let mut list = installed(app);
    let mut queue: Vec<(String, Option<String>, bool)> = vec![(project_id.to_string(), None, false)];
    let mut seen: HashSet<String> = HashSet::new();

    while let Some((pid, vid, is_dep)) = queue.pop() {
        if !seen.insert(pid.clone()) {
            continue;
        }
        if let Some(existing) = list.iter_mut().find(|i| i.project_id == pid) {
            if !is_dep {
                existing.dep = false; // o jogador pediu este mod de propósito
            }
            continue;
        }

        let project: Project = get_json(client, &format!("{API}/project/{pid}"), &[]).await?;
        let tracked: HashSet<String> = list.iter().map(|i| i.filename.to_lowercase()).collect();
        if in_modpack(&mods_dir, &project.slug, &tracked) {
            if is_dep {
                continue; // dependência que o modpack já traz
            }
            return Err(format!("{} já parece fazer parte do modpack do servidor.", project.title));
        }

        let ver = pick_version(client, &pid, vid.as_deref()).await?;
        let file = ver
            .files
            .iter()
            .find(|f| f.primary)
            .or(ver.files.first())
            .ok_or("A versão não tem arquivo para baixar.")?;
        let filename = Path::new(&file.filename)
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| n.ends_with(".jar"))
            .ok_or_else(|| format!("Arquivo inválido no Modrinth: {}", file.filename))?
            .to_string();
        if !file.url.starts_with(CDN) {
            return Err(format!("Endereço de download inesperado: {}", file.url));
        }

        let bytes = client
            .get(&file.url)
            .send()
            .await
            .map_err(err)?
            .error_for_status()
            .map_err(err)?
            .bytes()
            .await
            .map_err(err)?;
        if !sha1_hex(&bytes).eq_ignore_ascii_case(&file.hashes.sha1) {
            return Err(format!("Download corrompido: {filename}"));
        }
        tokio::fs::write(mods_dir.join(&filename), &bytes).await.map_err(err)?;

        list.push(Installed {
            project_id: ver.project_id.clone(),
            title: project.title,
            filename,
            version: ver.version_number.clone(),
            dep: is_dep,
        });
        save(app, &list)?;

        for d in ver.dependencies.iter().filter(|d| d.dependency_type == "required") {
            match (&d.project_id, &d.version_id) {
                (Some(p), v) => queue.push((p.clone(), v.clone(), true)),
                (None, Some(v)) => {
                    let dv: Version = get_json(client, &format!("{API}/version/{v}"), &[]).await?;
                    queue.push((dv.project_id.clone(), Some(dv.id.clone()), true));
                }
                (None, None) => {}
            }
        }
    }

    save(app, &list)?;
    Ok(list)
}

/// Remove o mod (e só ele; dependências continuam na lista até serem removidas também).
pub fn remove(app: &AppHandle, project_id: &str, game_dir: &Path) -> Result<Vec<Installed>, String> {
    let mut list = installed(app);
    if let Some(pos) = list.iter().position(|i| i.project_id == project_id) {
        let item = list.remove(pos);
        if let Some(name) = Path::new(&item.filename).file_name() {
            let _ = std::fs::remove_file(game_dir.join("mods").join(name));
        }
    }
    save(app, &list)?;
    Ok(list)
}
