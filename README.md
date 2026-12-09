# Avacadooh

A local AI workbench that pairs a **Rust** server with a **C++** hardware detection layer on Windows and Linux. An embedded web interface lets you download and chat with local Ollama models.

- [Project site, desktop downloads, and origin story](https://avacadooh.web.app/about)
- [Open the web workspace](https://avacadooh.web.app)
- **Portfolio Case Study:** https://sparshsharma.lol/case-avacadooh

---

## Key Features

- **Universal Local Model Discovery:** Automatically queries Ollama (`/api/tags` and `/api/ps`) to list every installed model with size, parameter count, quantization, and vision capability.
- **RAM-Safe Auto-Unload:** Automatically unloads inactive models (`keep_alive: 0`) when switching so 8 GB and 16 GB laptops don't hit SSD swap.
- **Vision & File Attachments:** Paste, attach, or drag-and-drop images when using multimodal models (`gemma3:4b+`, `llava`, `moondream`, `qwen2.5vl`, `llama3.2-vision`).
- **Minimal Dual-Theme UI:** Pure Black (`#000000`) and Warm Beige (`#eae2d0`) themes, `⌘K` / `Ctrl+K` command palette, conversation search, pinning, renaming, JSON/Markdown export, and live `tok/s` telemetry.
- **Single Binary + LAN/Mobile Ready:** Frontend assets are embedded directly into the Rust binary (`include_bytes!`) with permissive CORS and a configurable **Server URL** for Android/LAN clients.

---

## Download and Run

The desktop app embeds the same HTML, CSS, and JavaScript as the web interface in a dedicated window. Get the desktop app for your platform from [GitHub Releases](https://github.com/sparshsharmadev/avacadooh/releases). Open **Models** and choose **Download** on the model you want. Avacadooh reuses a running Ollama server or installs and starts Ollama in your user account. It downloads your selected model, loads it, and opens chat. The first setup needs internet access and disk space for both Ollama and the model.

### Linux

Install the Fedora RPM or extract the Linux archive and launch the binary:

```bash
chmod +x avacadooh-linux-x86_64
./avacadooh-linux-x86_64
```

### Windows

Run `Avacadooh-Setup-x64.exe`. Setup adds a Start menu shortcut and installs Microsoft WebView2 if it is missing. The portable executable also works when WebView2 is already installed.

### Android
1. Download the `.apk` from **[Releases](https://github.com/sparshsharmadev/avacadooh/releases)** and install it on your phone.
2. On your laptop/desktop (same Wi-Fi network), start Avacadooh bound to all network interfaces:
   ```bash
   HOST=0.0.0.0 PORT=7860 ./avacadooh
   ```
3. Find your computer's local IP (`hostname -I` on Linux, `ipconfig` on Windows).
4. In the Android app, open **Controls → Server URL** and enter `http://<YOUR-PC-IP>:7860`.

---

## Build & Run from Source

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
| `AVACADOOH_NO_AUTO_OLLAMA` | Unset | Set to disable automatic Ollama setup and startup |
| `AVACADOOH_COMPUTE` | Automatic | Set to `cpu` to run Avacadooh model requests on the CPU |
| `AVACADOOH_NUM_THREADS` | Automatic | Limit the model's CPU threads, up to the threads available to the app |

Avacadooh reads system memory and graphics information through native C++ code. Ollama uses the installed OS drivers for acceleration. Hardware diagnostics and the chosen compute mode are available from `/api/health`.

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
