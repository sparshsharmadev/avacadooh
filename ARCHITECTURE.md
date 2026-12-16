# Avacadooh Architecture

This document describes the code as it exists today (commit `29e1bb5`, version `2.0.0`).
It is a baseline for the planned coding-agent harness, not a design for future work.

## What the app is

Avacadooh is a local Ollama client. One Rust binary does two jobs:

1. Serves an embedded chat UI plus a small HTTP API that proxies Ollama.
2. Optionally opens a native desktop window (tao + wry) that loads that UI.

A C++ helper reads hardware information. A separate Android app (Capacitor) loads
the same `static/` UI and talks to the Rust server over the LAN.

```
browser / desktop webview / Android app
        │  HTTP (fetch, NDJSON stream)
        ▼
Rust binary  ── axum router ──►  embedded static/ assets
        │                        (include_bytes!)
        │  HTTP
        ▼
Ollama daemon (127.0.0.1:11434 by default)
        │
        ▼
local models (GGUF)
```

## Repository map

| Path | Purpose |
|---|---|
| `src/main.rs` | HTTP server, routes, Ollama proxy, hardware JSON, desktop window, tests |
| `src/ollama.rs` | First-run Ollama install/start/stop manager |
| `src/hardware.rs` | Rust wrapper over the C++ hardware probe + compute settings |
| `native/hardware.cpp` | Reads RAM/VRAM (Linux `/proc`, Windows `GlobalMemoryStatusEx`/DXGI) |
| `native/avacadooh.iss` | Windows Inno Setup installer |
| `native/check_model_flow.py` | End-to-end release smoke test of the packaged binary |
| `static/index.html` | Chat page markup |
| `static/app.js` | Chat UI logic (state, streaming, attachments, themes) |
| `static/model-client.js` | Pull/load helpers used by both pages |
| `static/browser-ai.js` | WebGPU/WebLLM fallback that runs models in the browser |
| `static/models.html`, `static/models.js` | Model browser/download page |
| `static/styles.css` | Both themes and all layout |
| `build.rs` | Compiles the C++ layer; embeds Windows icon/manifest |
| `.github/workflows/release.yml` | Linux + Windows release builds and CI smoke tests |
| `docs/` | Static marketing site deployed to Firebase Hosting |
| `mobile/` | Capacitor Android shell that loads `../static` |

## Backend (Rust)

### Startup (`src/main.rs:768`)

- Reads `HOST`/`PORT`/`OLLAMA_HOST` and `--host`/`--port`/`--no-open`.
- Builds a Tokio multi-thread runtime manually (needed because the desktop event
  loop is not async).
- Binds `host:port`. If the port is busy it first checks whether an Avacadooh with
  the same version already answers `/api/health`; if so it just opens a window and
  exits. Otherwise it tries `port+1 .. port+10`.
- Creates `AppState { client, ollama_base, setup, compute }`.

### Routes (`build_router`, `src/main.rs:629`)

| Method | Path | Behavior |
|---|---|---|
| GET | `/`, `/models`, `/models.html` | Embedded HTML |
| GET | `/app.js`, `/models.js`, `/model-client.js`, `/browser-ai.js`, `/styles.css` | Embedded assets, `no-cache` |
| GET | `/avacadooh-neuron.png`, `/favicon.png`, `/favicon.ico` | Embedded images |
| GET | `/api/health` | Reachability, model list, loaded models, hardware, setup status |
| POST | `/api/unload` | Unload one model, or all when body is empty |
| POST | `/api/load` | Preload a model (`keep_alive: 5m`) after unloading others |
| POST | `/api/pull` | Proxy Ollama model download, streamed |
| POST | `/api/chat` | Proxy chat, streamed (body limit 25 MB for images) |

CORS is wide open (`*`) with `Access-Control-Allow-Private-Network: true` so the
hosted page and Android app can reach a LAN server.

### Ollama proxy behavior

- `GET /api/tags` + `GET /api/ps` are joined into one model list: size, family,
  parameter size, quantization, vision support (name/family heuristics), loaded flag.
- Before `/api/load` and `/api/chat`, every *other* loaded model is unloaded with
  `POST /api/generate {"keep_alive":0}` so 8 GB machines do not swap.
- Chat is always `stream: true` and the upstream NDJSON body is piped straight
  through (`stream_ollama_ndjson`), with no parsing or transformation in Rust.
- Tuned options (`build_tuned_options`): `num_ctx` defaults to 2048, `num_thread`
  defaults to half the logical CPUs clamped to 1..8. `AVACADOOH_COMPUTE=cpu` forces
  `num_gpu: 0`; `AVACADOOH_NUM_THREADS` overrides thread count. User options win
  except for those two overrides.

### Automatic Ollama setup (`src/ollama.rs`)

- Only active for loopback `OLLAMA_HOST` and unless `AVACADOOH_NO_AUTO_OLLAMA` is set.
- If Ollama does not answer, it reuses a managed copy or downloads a pinned build
  (`OLLAMA_VERSION = v0.40.21`), verifies SHA-256, extracts (tar.zst on Linux, zip
  on Windows), and runs `ollama serve` as a child process.
- State is published through a `tokio::sync::watch` channel
  (`Idle`/`Running`/`Ready`/`Failed`) and reported via `/api/health`.
- The child is killed on shutdown, on desktop window close, and on `Drop`.

### Hardware (`src/hardware.rs`, `native/hardware.cpp`)

- `#[repr(C)] HardwareInfo` is filled by `extern "C" avacadooh_hardware`:
  total/available RAM, dedicated VRAM, adapter count.
- Linux: `/proc/meminfo` and `/sys/class/drm/*/device/mem_info_vram_total`.
- Windows: `GlobalMemoryStatusEx` and DXGI adapter enumeration.
- Compiled only for Linux/Windows; other targets get zeros.

### Desktop mode (`--features desktop`)

- `tao` window + `wry` webview, 1120x760, minimum 420x520, app icon from PNG.
- The axum server runs on a background task; closing the window stops the managed
  Ollama process and exits (`run_desktop_window`, `src/main.rs:717`).
- Linux needs GTK3 + WebKitGTK; Windows uses the installed WebView2 runtime.
- Without the feature the binary just opens the system browser in `--app` mode.

## Frontend (`static/`)

Both pages are plain HTML/CSS/JS with no build step. Scripts are loaded in order:
`browser-ai.js`, `model-client.js`, then the page script.

### Chat page (`app.js`)

- **State**: one `localStorage` object under `avacadooh.state.v7` holding chats,
  active chat id, theme (`black`/`beige`), system prompt, server URL, `numCtx`.
  Conversations are renamed, pinned, searched, deleted, and exported to Markdown.
- **Backend discovery** (`resolveBackend`): custom server URL → same-origin
  Avacadooh → `127.0.0.1:7860` → `localhost:7860` → Ollama on `11434` → in-browser
  WebLLM if WebGPU is available.
- **Streaming**: `fetch POST /api/chat`, then reads `response.body` with a
  `ReadableStream` reader, splits newline-delimited JSON, and appends
  `message.content`. Rendering is throttled with `requestAnimationFrame`.
  Throughput (`tok/s`) comes from the final chunk's `eval_count`/`eval_duration`.
  The Stop button aborts via `AbortController`.
- **Attachments**: images are read as data URLs, previewed, sent as base64
  `images` on the user message, and only for vision models (auto-switches to one).
- **Model switching**: unloads other loaded models first; context toggle 2K/4K;
  "Think harder" switches to the largest installed model.
- **Markdown**: small hand-written renderer (code fences, tables, headings, lists,
  quotes, bold/italic/code), all text HTML-escaped.

### Models page (`models.js`)

Static catalog grouped by RAM tier (8/16/32 GB), plus installed models from
`/api/health`. Download calls `/api/pull` and parses the streamed progress lines;
then loads the model and navigates to `/?model=...`.

### Browser fallback (`browser-ai.js`)

Loads `@mlc-ai/web-llm` from `esm.run`, checks WebGPU/`shader-f16`, maps model ids
to q4f16/q4f32 variants, caches models, and streams tokens locally. Used only when
no HTTP backend is reachable.

## Mobile

`mobile/capacitor.config.json` uses `../static` as `webDir`, cleartext HTTP, and the
Android `MainActivity` is an empty `BridgeActivity`. The app points at a LAN
Avacadooh server (`http://10.0.2.2:7860` on the emulator) configured via the UI's
server URL field.

## Build, test, release

- `cargo run --release --features desktop` builds the desktop app; plain
  `cargo run --release` serves the browser UI.
- `cargo test` runs two tests: option/validation logic and an end-to-end mock
  Ollama server built from a raw `TcpListener` (no HTTP crate).
- CI (`release.yml`) builds Linux (needs `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`)
  and Windows bundles, runs `cargo test`, then `native/check_model_flow.py`, which
  installs Ollama into a temp dir, pulls `qwen2.5:0.5b`, and completes one chat.
- Windows packaging is Inno Setup (`avacadooh.iss`), Linux ships an RPM and a
  tar.gz; `docs/` is deployed through Firebase.

## Current limitations relevant to the harness

- No tool calling anywhere: chat request validation only accepts the roles
  `system`, `user`, and `assistant` (`src/main.rs:204`), and messages carry only
  `content` and optional `images`.
- No workspace concept, file access, command execution, or permission model.
- Streaming is a raw NDJSON passthrough; the UI parses only `message.content`,
  `error`, and final `eval_*` metrics. There is no structured event channel.
- No server-side conversation storage; everything lives in browser `localStorage`.
- No config file and no provider abstraction: Ollama is the only real backend
  (WebLLM is a browser fallback, not an HTTP provider).
- `src/main.rs` is ~1,080 lines and mixes routing, proxy logic, desktop startup,
  and tests; new features will need modules.
- No Docker/CI lint step, and no tests for the frontend.
