#!/usr/bin/env bash
# Prepara um Ubuntu (máquina, contêiner ou CI) para testar a Arcádia e checar o código para Windows.
set -euo pipefail
cd "$(dirname "$0")/.."

sudo=""
[ "$(id -u)" -eq 0 ] || sudo="sudo"
$sudo apt-get update -qq
$sudo env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq \
  libwebkit2gtk-4.1-dev librsvg2-dev libxdo-dev libssl-dev libayatana-appindicator3-dev mingw-w64 >/dev/null
rustup target add x86_64-pc-windows-gnu
rustup component add rustfmt clippy
npm ci
echo "Pronto. Rode: npm run verificar"
