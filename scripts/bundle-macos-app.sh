#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_NAME="GCloudAuthWatch"
APP_BUNDLE="${ROOT_DIR}/dist/${APP_NAME}.app"
CONTENTS_DIR="${APP_BUNDLE}/Contents"
MACOS_DIR="${CONTENTS_DIR}/MacOS"
RESOURCES_DIR="${CONTENTS_DIR}/Resources"

if [[ "${UNIVERSAL:-0}" == "1" ]]; then
  echo "==> Building Universal (arm64 + x86_64) Rust core CLI (gcloud-auth-watch)..."
  rustup target add aarch64-apple-darwin x86_64-apple-darwin
  cargo build --release --manifest-path "${ROOT_DIR}/Cargo.toml" --target aarch64-apple-darwin -p gcloud-auth-watch
  cargo build --release --manifest-path "${ROOT_DIR}/Cargo.toml" --target x86_64-apple-darwin -p gcloud-auth-watch
  mkdir -p "${ROOT_DIR}/target/universal-macos/release"
  lipo -create \
    -output "${ROOT_DIR}/target/universal-macos/release/gcloud-auth-watch" \
    "${ROOT_DIR}/target/aarch64-apple-darwin/release/gcloud-auth-watch" \
    "${ROOT_DIR}/target/x86_64-apple-darwin/release/gcloud-auth-watch"
  RUST_BIN="${ROOT_DIR}/target/universal-macos/release/gcloud-auth-watch"

  echo "==> Building Universal (arm64 + x86_64) Swift MenuBar app (${APP_NAME})..."
  (cd "${ROOT_DIR}/apps/macos" && swift build -c release --arch arm64 --arch x86_64)
  SWIFT_BIN_DIR="$(cd "${ROOT_DIR}/apps/macos" && swift build -c release --arch arm64 --arch x86_64 --show-bin-path)"
else
  echo "==> Building native Rust core CLI (gcloud-auth-watch)..."
  cargo build --release --manifest-path "${ROOT_DIR}/Cargo.toml" -p gcloud-auth-watch
  RUST_BIN="${ROOT_DIR}/target/release/gcloud-auth-watch"

  echo "==> Building native Swift MenuBar app (${APP_NAME})..."
  (cd "${ROOT_DIR}/apps/macos" && swift build -c release)
  SWIFT_BIN_DIR="$(cd "${ROOT_DIR}/apps/macos" && swift build -c release --show-bin-path)"
fi

echo "==> Assembling ${APP_BUNDLE}..."
rm -rf "${APP_BUNDLE}"
mkdir -p "${MACOS_DIR}" "${RESOURCES_DIR}"

cp "${ROOT_DIR}/apps/macos/Info.plist" "${CONTENTS_DIR}/Info.plist"
cp "${SWIFT_BIN_DIR}/${APP_NAME}" "${MACOS_DIR}/${APP_NAME}"
cp "${RUST_BIN}" "${RESOURCES_DIR}/gcloud-auth-watch"
chmod +x "${MACOS_DIR}/${APP_NAME}" "${RESOURCES_DIR}/gcloud-auth-watch"

echo "==> Ad-hoc codesigning ${APP_BUNDLE}..."
codesign --force --deep --sign - "${APP_BUNDLE}"

echo "==> Done! App bundle created at: ${APP_BUNDLE}"
