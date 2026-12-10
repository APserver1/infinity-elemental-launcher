#!/usr/bin/env bash
# Publica una versión nueva del launcher:
#   1. cambia la versión en tauri.conf.json y Cargo.toml
#   2. hace commit y crea la etiqueta vX.Y.Z
#   3. sube todo a GitHub, y el workflow compila, firma y crea un borrador de Release
# Uso: scripts/publicar_launcher.sh 0.2.0
set -euo pipefail
VERSION="${1:?Uso: $0 X.Y.Z}"
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Versión inválida: $VERSION"; exit 1; }
cd "$(dirname "$0")/.."
git diff --quiet && git diff --cached --quiet || { echo "Hay cambios sin commit. Haz commit primero."; exit 1; }
python3 -I - "$VERSION" <<'PY'
import json, re, sys
v = sys.argv[1]
p = "src-tauri/tauri.conf.json"
c = json.load(open(p)); c["version"] = v
open(p, "w").write(json.dumps(c, indent=2, ensure_ascii=False) + "\n")
p = "src-tauri/Cargo.toml"
s = open(p).read()
s = re.sub(r'(?m)^version = "[^"]+"', f'version = "{v}"', s, count=1)
open(p, "w").write(s)
PY
(cd src-tauri && cargo update -p infinity-elemental-launcher --offline >/dev/null 2>&1 || true)
git add src-tauri/tauri.conf.json src-tauri/Cargo.toml src-tauri/Cargo.lock
git commit -m "Launcher v$VERSION"
git tag "v$VERSION"
git push origin HEAD "v$VERSION"
echo "Listo. Revisa la pestaña Actions; al terminar, publica el borrador de la Release v$VERSION."
