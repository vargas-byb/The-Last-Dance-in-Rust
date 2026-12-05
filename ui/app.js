const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

let busy = false;
let logged = false;

const msg = (t) => ($("msg").textContent = t || "");
const bar = (pct) => {
  $("barwrap").hidden = pct == null;
  if (pct != null) $("bar").style.width = pct + "%";
};
const playLabel = (t) => ($("playBtn").textContent = t);

function renderAccount(acc) {
  logged = !!acc;
  $("nick").textContent = acc ? acc.username + (acc.offline ? " (offline)" : "") : "";
  $("accts").hidden = logged;
  if (logged) $("offlineForm").hidden = true;
  $("logout").hidden = !logged;
  $("playBtn").disabled = !logged || busy;
}

async function refreshStatus() {
  const s = await invoke("server_status");
  $("dot").className = s.online ? "on" : "off";
  $("status").textContent = s.online ? `ONLINE  ${s.players}/${s.max}` : "OFFLINE";
}

$("login").onclick = async () => {
  msg("Abrindo o login da Microsoft...");
  try {
    renderAccount(await invoke("login"));
    msg("");
  } catch (e) {
    msg(String(e));
  }
};

$("offlineBtn").onclick = () => {
  $("offlineForm").hidden = false;
  $("offlineNick").focus();
};

$("offlineForm").onsubmit = async (ev) => {
  ev.preventDefault();
  try {
    renderAccount(await invoke("offline_login", { name: $("offlineNick").value }));
    msg("");
  } catch (e) {
    msg(String(e));
  }
};

$("logout").onclick = async () => {
  if (busy) return;
  try {
    await invoke("logout");
    renderAccount(null);
    msg("");
  } catch (e) {
    msg(String(e));
  }
};

$("playBtn").onclick = async () => {
  if (busy) return;
  busy = true;
  $("playBtn").disabled = true;
  playLabel("INSTALANDO");
  bar(0);
  try {
    await invoke("play");
    msg("Jogo encerrado.");
  } catch (e) {
    msg(String(e));
  }
  busy = false;
  playLabel("JOGAR");
  bar(null);
  $("playBtn").disabled = !logged;
};

listen("stage", (e) => {
  msg(e.payload.text);
  if (e.payload.id === "running") {
    playLabel("EM JOGO");
    bar(null);
  }
});
listen("sync-progress", (e) => bar(Math.round((e.payload.done / e.payload.total) * 100)));

// ---- abas ----
const loaded = {};
function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text; // textContent: conteúdo remoto nunca vira HTML
  return e;
}
function fill(listId, items, build, emptyText) {
  const box = $(listId);
  box.replaceChildren();
  if (!items.length) box.append(el("p", "empty", emptyText));
  items.forEach((it) => box.append(build(it)));
}

// ---- Modrinth ----
const mrMsg = (t) => ($("mrMsg").textContent = t || "");
const compact = new Intl.NumberFormat("pt-BR", { notation: "compact" });
let mrInstalled = [];
let mrHits = [];

function renderMrHits() {
  fill("mrList", mrHits, (h) => {
    const d = el("div", "item mr");
    // Só mostra ícone vindo do CDN do Modrinth.
    if (h.icon_url && h.icon_url.startsWith("https://cdn.modrinth.com/")) {
      const img = el("img", "ico");
      img.src = h.icon_url;
      img.alt = "";
      img.loading = "lazy";
      img.referrerPolicy = "no-referrer";
      d.append(img);
    }
    const info = el("div", "info");
    info.append(
      el("h3", "", h.title),
      el("p", "", h.description),
      el("small", "", `${h.author} · ${compact.format(h.downloads)} downloads`)
    );
    const has = mrInstalled.some((i) => i.project_id === h.project_id);
    const b = el("button", "ghost sm", has ? "INSTALADO" : "INSTALAR");
    b.disabled = has;
    b.onclick = () => installMr(h, b);
    d.append(info, b);
    return d;
  }, "Nenhum mod encontrado para esta versão do jogo.");
}

function renderMrInstalled() {
  fill("mrInstalled", mrInstalled, (i) => {
    const d = el("div", "item mr");
    const info = el("div", "info");
    info.append(el("h3", "", i.title), el("small", "", i.dep ? `${i.version} · dependência` : i.version));
    const b = el("button", "ghost sm", "REMOVER");
    b.onclick = () => removeMr(i, b);
    d.append(info, b);
    return d;
  }, "Nada instalado ainda.");
}

async function searchMr(text) {
  mrMsg("Buscando...");
  try {
    mrHits = await invoke("modrinth_search", { query: text });
    mrMsg("");
    renderMrHits();
  } catch (e) {
    mrMsg("Não foi possível buscar: " + e);
  }
}

async function installMr(hit, btn) {
  btn.disabled = true;
  btn.textContent = "BAIXANDO...";
  mrMsg(`Instalando ${hit.title}...`);
  try {
    mrInstalled = await invoke("modrinth_install", { projectId: hit.project_id });
    mrMsg(`${hit.title} instalado.`);
  } catch (e) {
    mrMsg(String(e));
  }
  renderMrInstalled();
  renderMrHits();
}

async function removeMr(item, btn) {
  btn.disabled = true;
  try {
    mrInstalled = await invoke("modrinth_remove", { projectId: item.project_id });
    mrMsg(`${item.title} removido.`);
  } catch (e) {
    mrMsg(String(e));
  }
  renderMrInstalled();
  renderMrHits();
}

$("mrForm").onsubmit = (ev) => {
  ev.preventDefault();
  searchMr($("mrQuery").value);
};

const loaders = {
  async news() {
    const items = await invoke("news");
    fill("newsList", Array.isArray(items) ? items : [], (n) => {
      const d = el("article", "item");
      d.append(el("small", "", n.date || ""), el("h3", "", n.title || ""), el("p", "", n.text || ""));
      return d;
    }, "Nenhuma novidade por enquanto.");
  },
  async mods() {
    fill("modsList", await invoke("mods"), (m) => {
      const d = el("div", "item");
      d.append(el("h3", "", m.name));
      if (m.desc) d.append(el("p", "", m.desc));
      d.append(el("span", m.required ? "tag" : "tag opt", m.required ? "OBRIGATÓRIO" : "OPCIONAL"));
      return d;
    }, "Nenhum mod no manifesto.");
  },
  async modrinth() {
    mrInstalled = await invoke("modrinth_installed");
    renderMrInstalled();
    await searchMr("");
    if (!mrHits.length && $("mrMsg").textContent) throw new Error($("mrMsg").textContent);
  },
};
const listOf = { news: "newsList", mods: "modsList", modrinth: "mrList" };
const views = ["play", "news", "mods", "modrinth", "config"];

document.querySelectorAll(".tab").forEach((t) => {
  t.onclick = async () => {
    const view = t.dataset.view;
    document.querySelectorAll(".tab").forEach((x) => x.classList.toggle("on", x === t));
    views.forEach((v) => ($(v).hidden = v !== view));
    if (loaders[view] && !loaded[view]) {
      try {
        await loaders[view]();
        loaded[view] = true;
      } catch (e) {
        fill(listOf[view], [], () => null, "Não foi possível carregar: " + e);
      }
    }
  };
});

// ---- configurações ----
let cfg = { ram_gb: 4, close_on_launch: true, auto_update: true };
function showCfg() {
  $("ram").value = cfg.ram_gb;
  $("ramLabel").textContent = cfg.ram_gb + " GB";
  $("closeOnLaunch").checked = cfg.close_on_launch;
  $("autoUpdate").checked = cfg.auto_update;
}
async function saveCfg() {
  try {
    cfg = await invoke("set_settings", { value: cfg });
  } catch (e) {
    msg(String(e));
  }
  showCfg();
}
$("ram").oninput = () => ($("ramLabel").textContent = $("ram").value + " GB");
$("ram").onchange = () => { cfg.ram_gb = Number($("ram").value); saveCfg(); };
$("closeOnLaunch").onchange = () => { cfg.close_on_launch = $("closeOnLaunch").checked; saveCfg(); };
$("autoUpdate").onchange = () => { cfg.auto_update = $("autoUpdate").checked; saveCfg(); };

(async () => {
  cfg = await invoke("get_settings");
  showCfg();
  renderAccount(await invoke("account"));
  refreshStatus();
  setInterval(refreshStatus, 30000);
})();
