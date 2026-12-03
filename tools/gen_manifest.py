#!/usr/bin/env python3
"""Gera o manifest.json do modpack a partir de uma pasta.

Uso: python gen_manifest.py PASTA https://seu-site.com/last-dance

A PASTA espelha a pasta do jogo (ex.: PASTA/mods/sodium.jar). Suba a pasta inteira
para o seu site/CDN e o launcher baixa só o que mudou.
"""
import hashlib
import json
import pathlib
import sys
from urllib.parse import quote

root = pathlib.Path(sys.argv[1])
base = sys.argv[2].rstrip("/")
files = []
for p in sorted(root.rglob("*")):
    if p.is_file() and p.name != "manifest.json":
        rel = p.relative_to(root).as_posix()
        files.append({"path": rel, "url": f"{base}/{quote(rel)}", "sha1": hashlib.sha1(p.read_bytes()).hexdigest()})

(root / "manifest.json").write_text(json.dumps({"version": "1.0.0", "files": files}, indent=2), encoding="utf-8")
print(len(files), "arquivos no manifest.json")
