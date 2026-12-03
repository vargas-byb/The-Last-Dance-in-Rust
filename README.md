# The Last Dance Launcher

Launcher do servidor em Tauri 2 (Rust + interface web). Ele faz login Microsoft, baixa o modpack, instala Minecraft + Fabric e abre o jogo já logado.

## Como rodar

1. Instale o [Rust](https://rustup.rs) e os [pré-requisitos do Tauri](https://tauri.app/start/prerequisites/) do seu sistema.
2. `cargo install tauri-cli --version "^2" --locked`
3. Gere os ícones a partir de uma imagem quadrada: `cargo tauri icon caminho/da/imagem.png`
4. Edite `src-tauri/src/config.rs` (servidor, versão do Minecraft/Fabric, URL do manifesto).
5. `cargo tauri dev` para testar, `cargo tauri build` para gerar o instalador.

## Modpack

Monte uma pasta que espelha a pasta do jogo (`mods/...`), rode `python tools/gen_manifest.py PASTA https://seu-site/last-dance` e suba tudo para o seu site. A URL do `manifest.json` vai em `MANIFEST_URL`. O launcher confere o SHA-1 de cada arquivo, baixa só o que mudou e apaga `.jar` de `mods/` que não estejam no manifesto (mods avulsos dos jogadores são removidos).

## Estrutura

- `src-tauri/src/status.rs`: online e jogadores do servidor (Server List Ping).
- `src-tauri/src/modpack.rs`: sincronização do modpack.
- `src-tauri/src/account.rs`: login Microsoft, renovação do token e abertura do jogo (crate [lyceris](https://docs.rs/lyceris)).
- `ui/`: tela do launcher (HTML/CSS/JS puro).

## Antes de distribuir

- O login usa o `CLIENT_ID` embutido no lyceris, que é o do launcher oficial. Para publicar o launcher, registre seu próprio app no Azure e peça aprovação da Mojang.
- Os tokens ficam em `account.json` em texto puro. Troque pelo chaveiro do sistema (crate `keyring`).
- Defina um CSP em `tauri.conf.json` (hoje está `null`).

## Telas

- **Novidades**: lê `NEWS_URL` (veja `modpack/news.example.json`).
- **Mods**: lista os arquivos `mods/` do manifesto. `name`, `desc` e `required` são opcionais em cada item.
- **Configurações**: memória RAM (2 a 16 GB), esconder o launcher enquanto joga e atualizar mods antes de cada partida. Salvas em `settings.json` na pasta de dados do app.

## Ainda não existe

Barra de progresso da instalação do Minecraft em si (só a do modpack é detalhada), console do jogo e atualização automática do launcher.

## Se não compilar

A linha `.memory(Memory::Gigabyte(...))` em `account.rs` foi escrita sem poder compilar. Se o erro for nela, ajuste a unidade ou o nome do tipo conforme a documentação do lyceris na sua versão.
