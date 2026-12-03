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
const playLabel = (t) => ($("play").textContent = t);

function renderAccount(acc) {
  logged = !!acc;
  $("nick").textContent = acc ? acc.username : "";
  $("login").hidden = logged;
  $("play").disabled = !logged || busy;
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

$("play").onclick = async () => {
  if (busy) return;
  busy = true;
  $("play").disabled = true;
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
  $("play").disabled = !logged;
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
};
document.querySelectorAll(".tab").forEach((t) => {
  t.onclick = async () => {
    const view = t.dataset.view;
    document.querySelectorAll(".tab").forEach((x) => x.classList.toggle("on", x === t));
    ["play", "news", "mods", "config"].forEach((v) => ($(v).hidden = v !== view));
    if (loaders[view] && !loaded[view]) {
      try {
        await loaders[view]();
        loaded[view] = true;
      } catch (e) {
        fill(view + "List", [], () => null, "Não foi possível carregar: " + e);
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
