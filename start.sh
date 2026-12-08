#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN="$DIR/target/release/avacadooh"

if [ ! -x "$BIN" ]; then
  echo "Building Avacadooh release binary..."
  cargo build --release --manifest-path "$DIR/Cargo.toml"
fi

exec "$BIN" "$@"
