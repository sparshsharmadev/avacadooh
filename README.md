# Avacadooh

A fast, lightweight, local-first AI workbench built in **Rust** (`axum` + `tokio` + `reqwest`) with an embedded zero-framework web UI for running **any** local Ollama model on your laptop, desktop, or phone.

Live portfolio page: **https://sparshsharmadev.github.io/avacadooh/**

---

## Key Features
* **Universal Local Model Discovery:** Automatically detects every model installed in Ollama (`/api/tags`), displays size, parameter count, and vision support, and lets you switch between them seamlessly.
* **RAM-Safe Auto-Unload:** Automatically unloads inactive models (`keep_alive: 0`) when switching so 8 GB laptops don't hit SSD swap.
* **Vision & File Support:** Attach, paste, or drag-and-drop images for multimodal models (`gemma3:4b+`, `llava`, `moondream`, `qwen2.5vl`, `llama3.2-vision`, etc.).
* **Minimal Dual-Theme UI:** Absolute Black (`#000000`) and Warm Beige (`#eae2d0`) themes, keyboard shortcuts (`⌘K` / `Ctrl+K`), conversation search, pinning, renaming, JSON/Markdown export, and live `tok/s` speed.
* **Single Binary + LAN/Mobile Ready:** Frontend assets are embedded directly into the Rust binary with CORS enabled and a configurable **Server URL** for mobile/LAN clients.

---

## Supported Local Models (Examples)

Avacadooh works with **any** model pulled in Ollama. Recommended tiers by system RAM:

| System RAM | Recommended Models |
|---|---|
| **8 GB** | `gemma3:1b-it-qat`, `qwen3:1.7b`, `deepseek-r1:1.5b`, `llama3.2:3b`, `qwen2.5-coder:3b`, `gemma3:4b-it-qat` (close heavy apps) |
| **16 GB** | `qwen3:8b`, `llama3.1:8b`, `deepseek-r1:8b`, `qwen2.5-coder:7b`, `mistral:7b`, `gemma2:9b` |
| **32 GB+** | `gemma3:12b`, `gemma3:27b`, `qwen3:14b`, `qwen3:32b`, `medgemma:27b` |

---

## Quick Start

1. Make sure [Ollama](https://ollama.com) is installed and running (`ollama serve`) with at least one model pulled (e.g. `ollama pull gemma3:1b-it-qat`).
2. Run Avacadooh from source or grab a prebuilt binary from [Releases](https://github.com/sparshsharmadev/avacadooh/releases):

```bash
cargo run --release
```

Open **http://127.0.0.1:7860**.

### Options
```bash
# Bind to all interfaces for mobile/LAN access
HOST=0.0.0.0 PORT=7860 ./target/release/avacadooh

# Custom Ollama host
OLLAMA_HOST=http://127.0.0.1:11434 ./target/release/avacadooh
```

---

## Platforms
* **Linux:** Native single binary + `.desktop` launcher ([linux/avacadooh-desktop.sh](linux/avacadooh-desktop.sh)).
* **Windows:** Native `.exe` binary (built via `cargo build --release` or downloaded from [Releases](https://github.com/sparshsharmadev/avacadooh/releases)).
* **Android:** Capacitor wrapper in [mobile/](mobile/) sharing the exact same `static/` UI, connecting to your PC's Avacadooh server over Wi-Fi via **Controls → Server URL**.

---

## Tests
```bash
cargo test
```
