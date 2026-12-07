#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${ROOT_DIR}/dist/linux"

echo "==> Building Rust CLI (gcloud-auth-watch) and Linux SNI Tray (gcloud-auth-watch-tray)..."
cargo build --release --manifest-path "${ROOT_DIR}/Cargo.toml" -p gcloud-auth-watch -p gcloud-auth-watch-tray

rm -rf "${OUT_DIR}"
mkdir -p "${OUT_DIR}"

cp "${ROOT_DIR}/target/release/gcloud-auth-watch" "${OUT_DIR}/gcloud-auth-watch"
cp "${ROOT_DIR}/target/release/gcloud-auth-watch-tray" "${OUT_DIR}/gcloud-auth-watch-tray"
cp "${ROOT_DIR}/apps/linux/contrib/gcloud-auth-watch-tray.desktop" "${OUT_DIR}/gcloud-auth-watch-tray.desktop"
cp "${ROOT_DIR}/apps/linux/contrib/gcloud-auth-watch-tray.service" "${OUT_DIR}/gcloud-auth-watch-tray.service"
chmod +x "${OUT_DIR}/gcloud-auth-watch" "${OUT_DIR}/gcloud-auth-watch-tray"

echo "==> Done! Linux binaries and desktop/systemd units staged at: ${OUT_DIR}"
