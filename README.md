# Avacadooh

Avacadooh is a local AI chat app for Windows and Linux. The desktop app is written in C++ with Qt Widgets and runs in its own window. It uses Ollama for model downloads and local inference.

## Native Desktop

Open Avacadooh, select a model, and choose **Download and use**. If Ollama is already running, the app connects to it. On a fresh system it downloads and verifies Ollama, starts it, downloads the model you selected, and loads it for chat. The first setup needs internet access and disk space for both Ollama and the model. The app shows detected RAM, CPU threads, free storage, and model memory recommendations.

- **Windows x64** uses a per-user installer with a Start menu shortcut and an optional desktop shortcut. Windows 10 22H2 or newer is required.
- **Linux x64** uses an RPM or DEB package with a normal desktop launcher.
- **First model** Qwen 2.5 0.5B is the smallest model in the catalog. Larger models may need more memory.

### Build from source

Install CMake 3.21+, a C++17 compiler, and Qt 6.4+ with Widgets and Network.

```sh
cmake -S desktop -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build --config Release
```

The native release workflow packages Windows and Linux builds and verifies model download, loading, and local chat.

## Rust Web and Mobile

The earlier Rust server and embedded web interface remain available for the browser and LAN. The Android Capacitor client shares that interface.

## Key Features

- **Universal Local Model Discovery:** Automatically queries Ollama (`/api/tags` and `/api/ps`) to list every installed model with size, parameter count, quantization, and vision capability.
- **RAM-Safe Auto-Unload:** Automatically unloads inactive models (`keep_alive: 0`) when switching so 8 GB and 16 GB laptops don't hit SSD swap.
- **Vision & File Attachments:** Paste, attach, or drag-and-drop images when using multimodal models (`gemma3:4b+`, `llava`, `moondream`, `qwen2.5vl`, `llama3.2-vision`).
- **Minimal Dual-Theme UI:** Pure Black (`#000000`) and Warm Beige (`#eae2d0`) themes, `⌘K` / `Ctrl+K` command palette, conversation search, pinning, renaming, JSON/Markdown export, and live `tok/s` telemetry.
- **Single Binary + LAN/Mobile Ready:** Frontend assets are embedded directly into the Rust binary (`include_bytes!`) with permissive CORS and a configurable **Server URL** for Android/LAN clients.

---

## Android and LAN

### Android
1. Download the `.apk` from **[Releases](https://github.com/sparshsharmadev/avacadooh/releases)** and install it on your phone.
2. On your laptop/desktop (same Wi-Fi network), start Avacadooh bound to all network interfaces:
   ```bash
   HOST=0.0.0.0 PORT=7860 ./avacadooh
   ```
3. Find your computer's local IP (`hostname -I` on Linux, `ipconfig` on Windows).
4. In the Android app, open **Controls → Server URL** and enter `http://<YOUR-PC-IP>:7860`.

---

## Build and Run the Rust Web Server

Requires [Rust / Cargo](https://rustup.rs/).

```bash
git clone https://github.com/sparshsharmadev/avacadooh.git
cd avacadooh
cargo run --release -- --no-open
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
| `AVACADOOH_NO_AUTO_OLLAMA` | Unset | Set to disable automatic Ollama setup and startup |

Example:
```bash
HOST=0.0.0.0 PORT=7860 OLLAMA_HOST=http://127.0.0.1:11434 ./target/release/avacadooh
```

---

## Supported Local Models (Examples by RAM)

Avacadooh can download the models listed in the app and discover other models installed in Ollama. A model's ability to run depends on available memory, and larger models need more disk space and can generate more slowly. The RAM tiers are estimates.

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
