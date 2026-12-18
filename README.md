# Avacadooh

A local AI workbench that pairs a **Rust** server with a **C++** hardware detection layer on Windows and Linux. An embedded web interface lets you download and chat with local Ollama models.

- [Project site, desktop downloads, and origin story](https://avacadooh.web.app/)
- **Portfolio Case Study:** https://sparshsharma.lol/case-avacadooh

---

## Key Features

- **Universal Local Model Discovery:** Automatically queries Ollama (`/api/tags` and `/api/ps`) to list every installed model with size, parameter count, quantization, and vision capability.
- **RAM-Safe Auto-Unload:** Automatically unloads inactive models (`keep_alive: 0`) when switching so 8 GB and 16 GB laptops don't hit SSD swap.
- **Vision & File Attachments:** Paste, attach, or drag-and-drop images when using multimodal models (`gemma3:4b+`, `llava`, `moondream`, `qwen2.5vl`, `llama3.2-vision`).
- **Experimental Computer Use (opt-in):** With `--computer-use`, a vision model can take screenshots and control the mouse, keyboard, and scroll wheel after you approve each action. A red **Kill PC control** button turns it off immediately.
- **Minimal Dual-Theme UI:** Pure Black (`#000000`) and Warm Beige (`#eae2d0`) themes, `⌘K` / `Ctrl+K` command palette, conversation search, pinning, renaming, JSON/Markdown export, and live `tok/s` telemetry.
- **Embedded Desktop Interface:** The chat interface is bundled with the Windows and Linux desktop builds.

---

## Download and Run

The Windows and Linux builds embed the chat interface and open it in a dedicated window. Get the desktop app for your platform from [GitHub Releases](https://github.com/sparshsharmadev/avacadooh/releases). Open **Models** and choose **Download** on the model you want. Avacadooh reuses a running Ollama server or installs and starts Ollama in your user account. It downloads your selected model, loads it, and opens chat. The first setup needs internet access and disk space for both Ollama and the model.

### Linux

Install the Fedora RPM or extract the Linux archive and launch the binary:

```bash
chmod +x avacadooh-linux-x86_64
./avacadooh-linux-x86_64
```

### Windows

Run `Avacadooh-Setup-x64.exe`. Setup adds a Start menu shortcut and installs Microsoft WebView2 if it is missing. The portable executable also works when WebView2 is already installed.

---

## Build & Run from Source

Requires [Rust / Cargo](https://rustup.rs/).

```bash
git clone https://github.com/sparshsharmadev/avacadooh.git
cd avacadooh
cargo run --release --features desktop
```

### Convenience Launchers
- **Quick start script (Linux):** `./start.sh`
- **Desktop app launcher (Linux):** `./linux/avacadooh-desktop.sh`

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
| `AVACADOOH_COMPUTER_USE` | Unset | Set to `1` to allow the experimental desktop-control tools (same as `--computer-use`) |

Avacadooh reads system memory and graphics information through native C++ code. Ollama uses the installed OS drivers for acceleration. Hardware diagnostics and the chosen compute mode are available from `/api/health`.

Example:
```bash
HOST=0.0.0.0 PORT=7860 OLLAMA_HOST=http://127.0.0.1:11434 ./target/release/avacadooh
```

### Experimental Computer Use

Computer use is off by default and requires a vision-capable model. Start the server with `--computer-use` (or `AVACADOOH_COMPUTER_USE=1`), enable it in Settings, and confirm the warning. The agent can then capture the screen, move/click the mouse, type text, press keys, and scroll.

Every action asks for approval unless the permission mode is set to **Allow**. Use the red **Kill PC control** button to disable the feature and stop the current run. The API has no authentication, so only enable this on a machine and network you trust.

Linux support depends on the session and installed tools. On Wayland, screenshots may need a portal prompt, GNOME may block synthetic input, and `ydotool` needs its daemon and `/dev/uinput` access. Windows uses PowerShell. Actions return an error when the platform refuses them.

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
