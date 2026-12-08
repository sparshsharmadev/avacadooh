# Avacadooh

A fast, lightweight, local-first AI workbench built in **Rust** (`axum` + `tokio` + `reqwest`) with an embedded zero-framework web UI for running **any** local Ollama model on your laptop, desktop, or phone.

- **Live Website & Downloads:** https://sparshsharmadev.github.io/avacadooh/
- **Portfolio Case Study:** https://sparshsharma.lol/case-avacadooh

---

## Key Features

- **Universal Local Model Discovery:** Automatically queries Ollama (`/api/tags` and `/api/ps`) to list every installed model with size, parameter count, quantization, and vision capability.
- **RAM-Safe Auto-Unload:** Automatically unloads inactive models (`keep_alive: 0`) when switching so 8 GB and 16 GB laptops don't hit SSD swap.
- **Vision & File Attachments:** Paste, attach, or drag-and-drop images when using multimodal models (`gemma3:4b+`, `llava`, `moondream`, `qwen2.5vl`, `llama3.2-vision`).
- **Minimal Dual-Theme UI:** Pure Black (`#000000`) and Warm Beige (`#eae2d0`) themes, `⌘K` / `Ctrl+K` command palette, conversation search, pinning, renaming, JSON/Markdown export, and live `tok/s` telemetry.
- **Single Binary + LAN/Mobile Ready:** Frontend assets are embedded directly into the Rust binary (`include_bytes!`) with permissive CORS and a configurable **Server URL** for Android/LAN clients.

---

## Prerequisites

1. Install **[Ollama](https://ollama.com)** and start it:
   ```bash
   ollama serve
   ```
2. Pull at least one local model (for example, a fast 1B model for 8 GB laptops or an 8B model for 16 GB laptops):
   ```bash
   ollama pull gemma3:1b-it-qat
   ```

---

## Option 1: Download Prebuilt App (No Rust Required)

Grab the latest build for your platform from **[GitHub Releases](https://github.com/sparshsharmadev/avacadooh/releases)**:

### Linux
```bash
chmod +x avacadooh
./avacadooh
```
Then open **http://127.0.0.1:7860**.

### Windows
Run the downloaded `avacadooh.exe` in PowerShell or Command Prompt:
```powershell
.\avacadooh.exe
```
Then open **http://127.0.0.1:7860**.

### Android
1. Download the `.apk` from **[Releases](https://github.com/sparshsharmadev/avacadooh/releases)** and install it on your phone.
2. On your laptop/desktop (same Wi-Fi network), start Avacadooh bound to all network interfaces:
   ```bash
   HOST=0.0.0.0 PORT=7860 ./avacadooh
   ```
3. Find your computer's local IP (`hostname -I` on Linux, `ipconfig` on Windows).
4. In the Android app, open **Controls → Server URL** and enter `http://<YOUR-PC-IP>:7860`.

---

## Option 2: Build & Run from Source

Requires [Rust / Cargo](https://rustup.rs/).

```bash
git clone https://github.com/sparshsharmadev/avacadooh.git
cd avacadooh
cargo run --release
```

Open **http://127.0.0.1:7860**.

### Convenience Launchers
- **Quick start script (Linux):** `./start.sh`
- **Desktop app launcher (Linux):** `./linux/avacadooh-desktop.sh`
- **Android Capacitor project:** see [mobile/](mobile/) (shares the exact same `static/` frontend).

---

## Configuration (Environment Variables)

| Variable | Default | Description |
|---|---|---|
| `HOST` | `127.0.0.1` | Bind address (set to `0.0.0.0` for LAN/phone access) |
| `PORT` | `7860` | HTTP server port |
| `OLLAMA_HOST` | `http://127.0.0.1:11434` | Upstream Ollama API URL |

Example:
```bash
HOST=0.0.0.0 PORT=7860 OLLAMA_HOST=http://127.0.0.1:11434 ./target/release/avacadooh
```

---

## Supported Local Models (Examples by RAM)

Avacadooh works with **any** model installed in Ollama. Recommended tiers:

| System RAM | Recommended Models |
|---|---|
| **8 GB** | `gemma3:1b-it-qat`, `qwen3:1.7b`, `deepseek-r1:1.5b`, `llama3.2:3b`, `qwen2.5-coder:3b`, `gemma3:4b-it-qat` (close heavy apps) |
| **16 GB** | `qwen3:8b`, `llama3.1:8b`, `deepseek-r1:8b`, `qwen2.5-coder:7b`, `mistral:7b`, `gemma2:9b` |
| **32 GB+** | `gemma3:12b`, `gemma3:27b`, `qwen3:14b`, `qwen3:32b`, `medgemma:27b` |

---

## Testing

```bash
cargo test
```
