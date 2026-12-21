#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Preparing Rust + WASM toolchain (if needed)"
if [ -f "$HOME/.cargo/env" ]; then
  # shellcheck disable=SC1090
  source "$HOME/.cargo/env"
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "==> Installing rustup"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable
  # shellcheck disable=SC1090
  source "$HOME/.cargo/env"
fi

if ! rustup target list --installed | grep -q "^wasm32-unknown-unknown$"; then
  echo "==> Adding wasm32-unknown-unknown target"
  rustup target add wasm32-unknown-unknown
fi

if ! command -v wasm-pack >/dev/null 2>&1; then
  echo "==> Installing wasm-pack"
  curl https://rustwasm.github.io/wasm-pack/installer/init.sh -sSf | sh -s -- -f
fi

echo "==> Building crates/ofdrw-wasm"
wasm-pack build crates/ofdrw-wasm --release --target web --out-dir ../../web/pkg

echo "==> Assembling dist/"
rm -rf dist
mkdir -p dist/samples
cp -r web/* dist/
rm -f dist/pkg/.gitignore
cp -r samples/*.ofd dist/samples/

echo "==> Build complete: dist/"
ls -lh dist/ dist/pkg/
