#!/usr/bin/env bash
set -euo pipefail

APP_DIR="/home/sparsh-dev/models/avacadooh"
BIN="$APP_DIR/target/release/avacadooh"
URL="http://127.0.0.1:7860"

if ! curl -sf "$URL/api/health" >/dev/null 2>&1; then
  nohup "$BIN" >/tmp/avacadooh.log 2>&1 &
  for _ in $(seq 1 25); do
    if curl -sf "$URL/api/health" >/dev/null 2>&1; then
      break
    fi
    sleep 0.2
  done
fi

if command -v brave-browser >/dev/null 2>&1; then
  exec brave-browser --app="$URL"
elif command -v google-chrome >/dev/null 2>&1; then
  exec google-chrome --app="$URL"
elif command -v chromium >/dev/null 2>&1; then
  exec chromium --app="$URL"
else
  exec xdg-open "$URL"
fi
