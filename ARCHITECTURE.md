# Avacadooh Architecture

This document describes the code as it exists today (version `2.0.0`, updated through Phase 7).
It records what is implemented, not a design for future work.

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
| `src/agent.rs` | Tool-calling agent loop, `Tool` trait/registry, structured NDJSON events |
| `src/context.rs` | `AGENTS.md` loading, system-prompt merge helpers, token budgeting and history trimming |
| `src/workspace.rs` | Workspace path resolution and path-jail rules |
| `src/file_tools.rs` | Jailed file tools (`read_file`, `list_dir`, `glob`, `grep`, `write_file`, `edit_file`) |
| `src/terminal.rs` | `run_command` terminal tool (workspace cwd, timeout, closed stdin, output caps) |
| `src/permissions.rs` | Permission modes, pending approval requests, oneshot replies |
| `src/computer.rs` | Experimental screenshot/mouse/keyboard/scroll tools and OS adapters |
| `src/ollama.rs` | First-run Ollama install/start/stop manager |
| `src/hardware.rs` | Rust wrapper over the C++ hardware probe + compute settings |
| `native/hardware.cpp` | Reads RAM/VRAM (Linux `/proc`, Windows `GlobalMemoryStatusEx`/DXGI) |
| `native/avacadooh.iss` | Windows Inno Setup installer |
| `native/check_model_flow.py` | End-to-end release smoke test of the packaged binary |
| `static/index.html` | Chat page markup |
| `static/app.js` | Chat UI logic (state, streaming, attachments, themes, agent mode, workspace/permission controls) |
| `static/model-client.js` | Pull/load helpers used by both pages |
| `static/browser-ai.js` | WebGPU/WebLLM fallback that runs models in the browser |
| `static/models.html`, `static/models.js` | Model browser/download page |
| `static/styles.css` | Both themes and all layout |
| `build.rs` | Compiles the C++ layer; embeds Windows icon/manifest |
| `.github/workflows/release.yml` | Linux + Windows release builds and CI smoke tests |
| `docs/` | Static marketing site deployed to Firebase Hosting |
| `mobile/` | Capacitor Android shell that loads `../static` |

## Backend (Rust)

### Startup (`src/main.rs:1055`)

- Reads `HOST`/`PORT`/`OLLAMA_HOST`/`AVACADOOH_WORKSPACE`/`AVACADOOH_PERMISSIONS`/
  `AVACADOOH_COMPUTER_USE` and
  `--host`/`--port`/`--no-open`/`--workspace`/`--permissions`/`--computer-use`.
- Builds a Tokio multi-thread runtime manually (needed because the desktop event
  loop is not async).
- Binds `host:port`. If the port is busy it first checks whether an Avacadooh with
  the same version already answers `/api/health`; if so it just opens a window and
  exits. Otherwise it tries `port+1 .. port+10`.
- Canonicalizes `--workspace`/`AVACADOOH_WORKSPACE` if given (exits with an error
  when the folder is invalid), and parses the permission mode (default `ask`,
  invalid values exit with an error).
- Creates `AppState { client, ollama_base, setup, compute, workspace, permissions,
  computer, computer_allowed }`, where `workspace` is
  `Arc<RwLock<Option<PathBuf>>>`, `permissions` is an `Arc<PermissionBroker>`, and
  `computer` is an `Arc<ComputerUse>`. `computer_allowed` records whether the
  process started with `--computer-use`; the web API may turn the feature off but
  cannot turn it on when that flag is absent.

### Routes (`build_router`, `src/main.rs:867`)

| Method | Path | Behavior |
|---|---|---|
| GET | `/`, `/models`, `/models.html` | Embedded HTML |
| GET | `/app.js`, `/models.js`, `/model-client.js`, `/browser-ai.js`, `/styles.css` | Embedded assets, `no-cache` |
| GET | `/avacadooh-neuron.png`, `/favicon.png`, `/favicon.ico` | Embedded images |
| GET | `/api/health` | Reachability, model list, loaded models, hardware, setup status, workspace, permission mode, computer-use state |
| GET | `/api/workspace` | Current workspace path (`null` when none selected) |
| POST | `/api/workspace` | Select a folder (`{ "path": "..." }`); empty/null clears it |
| GET | `/api/permissions` | Current permission mode |
| POST | `/api/permissions` | Set mode (`{ "mode": "read-only" \| "ask" \| "allow" }`) |
| POST | `/api/permissions/respond` | Answer a pending request (`{ "id": "...", "approved": true/false }`) |
| GET | `/api/computer-use` | Current desktop-control flag |
| POST | `/api/computer-use` | Toggle desktop control (`{ "enabled": true/false }`); enabling is refused unless the server started with `--computer-use` |
| POST | `/api/unload` | Unload one model, or all when body is empty |
| POST | `/api/load` | Preload a model (`keep_alive: 5m`) after unloading others |
| POST | `/api/pull` | Proxy Ollama model download, streamed |
| POST | `/api/chat` | Proxy chat, streamed (body limit 25 MB for images) |
| POST | `/api/agent` | Run the tool-calling agent loop, stream structured NDJSON events |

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

### Agent loop (`src/agent.rs`, `/api/agent`)

- Request: `{ model?, messages, options?, max_steps? }`. Roles accepted:
  `system`, `user`, `assistant`, `tool` (tool messages need `tool_name`).
  `max_steps` defaults to 8 and is clamped to 1..16.
- Tools implement the async `Tool` trait (`name`, `description`, `parameters`
  JSON schema, `execute`, and optional `execute_with_images`). `ToolRegistry::builtin()`
  exposes `current_time`; `ToolRegistry::for_workspace(...)` adds the six file
  tools and `run_command` only when a workspace folder is selected;
  `with_computer(...)` adds the six desktop tools only when the flag is on and
  the selected model advertises vision support. Tool definitions are sent in
  Ollama's `tools` format.
- Each step calls Ollama `/api/chat` with `stream: true`, accumulates assistant
  text and `message.tool_calls`, and streams assistant text as it arrives. When
  tool calls are returned, the assistant message is appended to history, each
  tool runs, and a `{role:"tool", content, tool_name}` message is appended.
  The loop repeats until the model answers without tool calls or hits max steps.
- Tool output is `{ text, images }`. Screenshot images are sent to the UI as an
  optional `screenshot` base64 field on `tool_result` and injected into history
  as a compact `user` message after the tool results. This works around Ollama
  silently dropping images on `role: "tool"` messages. At most two screenshots
  are kept per turn.
- Tools can opt into permission checks by returning `true` from
  `Tool::requires_permission` (`write_file`, `edit_file`, `run_command`).
  Read-only tools run directly.
- The leading system prompt always contains the built-in agent rules, the
  workspace `AGENTS.md` block when present, and any system prompt supplied by
  the UI (in that order).
- Before every model turn, history is fitted to the `num_ctx` budget. The budget
  subtracts an estimate for tool schemas and an answer reserve. Old user turns
  are dropped first, oversized non-user content is shortened, then the oldest
  assistant/tool exchanges inside the latest turn are removed together so tool
  messages never become orphaned. A single huge latest prompt is trimmed last.
- Bad tool calls never crash the loop: unknown tools, invalid arguments (not a
  JSON object, unparseable string) and tool errors become `ok: false` tool
  results the model can read and retry from. Tool output is capped from the
  `num_ctx` budget (at most 16,000 characters, marked with `[output truncated]`).
  Malformed Ollama JSON or HTTP failures end the run with an `error` event.
- Event lines are JSON with `type`: `start`, `assistant`, `tool_call`,
  `permission_request`, `tool_result` (optionally with `screenshot`), `done`
  (with `reason` + `stats`), or `error`. The event stream is NDJSON like
  `/api/chat`; `static/app.js` consumes it when agent mode is enabled for a chat.

### Context and project instructions (`src/context.rs`)

- The workspace root's `AGENTS.md` is read through `workspace::resolve`, so the
  same path jail blocks symlinks that escape the workspace. Missing file means no
  extra instructions; read errors are logged and the run continues.
- Files are read up to 64 KB and the prompt block is capped dynamically from
  `num_ctx` and the tool-schema size (hard maximum 6,000 characters). Truncation
  is marked in the prompt.
- `AGENTS.md` is appended to the built-in agent rules under a
  `# Project instructions (AGENTS.md)` heading. A UI system prompt is appended
  after it under `# User system instructions`.
- Token counts are deliberately rough (`~4 chars/token`, plus 1,024 tokens per
  image) because tokenizers differ between local models. Tool output is also
  capped relative to `num_ctx` (about 2 characters per context token, clamped to
  2,000–16,000 characters).

### Workspace and file tools (`src/workspace.rs`, `src/file_tools.rs`)

- A workspace is one folder selected through `POST /api/workspace` (or at startup
  with `--workspace` / `AVACADOOH_WORKSPACE`). It is stored in `AppState` and
  reported by `GET /api/workspace` and `/api/health`. With no workspace, only
  `current_time` is offered to the model.
- `workspace::canonical_root` canonicalizes the selected folder. Every model path
  goes through `workspace::resolve`, which rejects NUL bytes, absolute paths, and
  `..` segments, then canonicalizes the target (or its deepest existing ancestor
  for new files) and requires it to stay inside the root. This also rejects
  symlinks that point outside the workspace.
- File tools: `read_file` (numbered lines, `start_line`/`end_line`, default 400
  lines, continuation note), `list_dir` (`/` folders, `@` symlinks), `glob`
  (workspace-relative glob patterns, skips `.git` and symlinks), `grep` (regex,
  `path` file or folder, optional `glob` filter, skips binary/large files),
  `write_file` (creates parent folders, overwrites), `edit_file` (exact unique
  replacement; errors on 0 or >1 matches).
- Limits: files up to 2 MB, tool output around 12,000 characters, 500 directory
  entries, 200 glob/grep results, directory walks capped at 20,000 entries and
  depth 32.

### Permissions (`src/permissions.rs`)

- Modes: `read-only` blocks dangerous tools, `ask` (default) waits for approval per
  call, `allow` runs them without asking. Set at startup with
  `--permissions`/`AVACADOOH_PERMISSIONS` or at runtime through `/api/permissions`.
- In `ask` mode the agent emits
  `{type:"permission_request", step, id, tool, arguments}` and waits up to 120
  seconds on a oneshot channel. `POST /api/permissions/respond` with the id and
  `approved` resolves it. Denial and timeout become an `ok: false` tool result; a
  client disconnect stops the run and cancels the pending id. Pending ids are
  removed and cannot be reused.
- This is an accidental-action guard, not authentication: any client that can
  reach the server (CORS is `*`) can change the mode or answer requests. There is
  no per-tool "remember" yet.

### Computer use (`src/computer.rs`)

- Off by default. Start with `--computer-use` or
  `AVACADOOH_COMPUTER_USE=1` (`1`/`true`/`yes`/`on`) to allow it. The API can
  then toggle it at runtime, and the UI exposes a red **Kill PC control** button
  that disables the flag and aborts the active agent run.
- Registered only when the flag is enabled and `/api/tags` marks the selected
  model as vision-capable. Without vision the agent cannot see screenshots, so
  the tools are withheld rather than returning blind actions.
- Tools: `screenshot`, `mouse_move`, `mouse_click`, `type_text`, `key_press`,
  `scroll`. All are permission-gated. Coordinates are absolute screen pixels and
  are validated before use; typing is capped at 2,000 characters, key names at
  64 characters, and scrolling at ±20 steps.
- Linux shells out to `grim` / `gnome-screenshot` / `spectacle` / ImageMagick
  `import` for capture, and `ydotool` / `xdotool` / `wtype` for input. Windows
  uses PowerShell with `System.Drawing` and `SendKeys`. Commands time out after
  15 seconds.
- Wayland is the main limitation: `grim` may need a portal prompt, GNOME may
  block virtual keyboards, and `ydotool` needs its daemon and `/dev/uinput`
  access. The tools return actionable errors instead of claiming success.

### Terminal tool (`src/terminal.rs`)

- `run_command({ command, cwd?, timeout_secs? })` runs one shell command through
  `sh -c` on Unix and `cmd /C` on Windows. `cwd` is resolved through the same
  workspace path jail (default is the workspace root).
- Stdin is `/dev/null`, so interactive programs fail instead of hanging. Output
  is forced plain (`NO_COLOR`, `CLICOLOR=0`, `PAGER=cat`, `GIT_PAGER=cat`,
  `GIT_TERMINAL_PROMPT=0`), and the Windows desktop build spawns with
  `CREATE_NO_WINDOW`.
- Timeout defaults to 30 seconds and is capped at 120; on timeout the direct child
  is killed and any output already printed is still returned. Output capture is
  capped at 64 KB per stream and 12,000 characters overall; the result reports
  `exit_code`, `stdout`, and `stderr` (or `timed_out: true`).
- Commands, `write_file`, and `edit_file` are permission-gated (see above).
  Selecting a workspace enables them, but `ask` mode still requires an approval.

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
  Ollama process and exits (`run_desktop_window`, `src/main.rs:1005`).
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
- **Agent mode**: the composer Agent toggle is stored per chat (`agent: true`).
  Agent chats POST the same history to `/api/agent` instead of `/api/chat`, then
  read NDJSON events. Assistant text streams into the normal prose area; tool
  calls appear as in-turn cards with arguments, status, and collapsible output;
  permission requests become Allow/Deny cards that POST
  `/api/permissions/respond`. Events and results are persisted on the assistant
  message (`agentItems`) so cards survive reload/export. Screenshot previews are
  kept in memory but stripped from `localStorage`. User image attachments are
  still limited to the designated vision model.
- **Workspace and permissions UI**: the Settings popover exposes a server-side
  workspace path input (POST `/api/workspace`, reflected by `/api/health`), plus
  read/ask/allow permission pills (POST `/api/permissions`). The active
  workspace basename is shown next to the Agent toggle. Agent controls are
  disabled when the detected backend is plain Ollama or the browser fallback.
- **Computer-use UI**: Settings shows an experimental switch and support text;
  the top bar shows a red kill button while the feature is on. Both follow
  `/api/health`, and enabling requires a vision model plus confirmation.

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
- `cargo test` runs 55 tests: option/validation logic, agent-loop unit tests,
  workspace path-jail, file-tool, terminal, permission, and computer-use unit
  tests, plus end-to-end tests against a mock Ollama server built from a raw
  `TcpListener` (no HTTP crate).
- CI (`release.yml`) builds Linux (needs `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`)
  and Windows bundles, runs `cargo test`, then `native/check_model_flow.py`, which
  installs Ollama into a temp dir, pulls `qwen2.5:0.5b`, and completes one chat.
- Windows packaging is Inno Setup (`avacadooh.iss`), Linux ships an RPM and a
  tar.gz; `docs/` is deployed through Firebase.

## Current limitations relevant to the harness

- Tool calling exists only in `/api/agent` and is only usable through the
  Avacadooh backend, not plain Ollama or the browser fallback. Normal `/api/chat`
  validation still accepts only `system`, `user`, and `assistant`.
- File and terminal tools need a selected workspace. The UI workspace picker is a
  server-side path input, not a native folder browser. `run_command` runs with the
  user's full privileges, so permission modes are the safety layer. There is no
  per-tool "always allow", and the permission API is not authenticated. Pending
  approvals are live-only (not restored after reload). On timeout only the direct
  shell child is killed; processes it spawned may survive.
- Computer use is experimental and unauthenticated like the rest of the API, so
  only start it with `--computer-use` on a trusted machine/network. Every action
  prompts unless the permission mode is `allow`; the kill switch is live-only.
  Wayland support depends on the compositor, portal, and installed utilities.
  There is no native screen-coordinate scaling correction for every display
  setup.
- Agent mode only forwards user image attachments to the designated vision model;
  computer screenshots follow the separate injection path described above.
- `AGENTS.md` is loaded only from the workspace root; nested/subdirectory
  instruction files are not discovered. Context management is heuristic trimming,
  not model-generated summarization, and the token estimate can under- or
  over-count for a specific tokenizer. Very small contexts may truncate project
  instructions aggressively.
- File tools use blocking `std::fs` calls inside async handlers; fine for small
  local files, but large directory walks still run on a Tokio worker thread.
- Normal `/api/chat` streaming is a raw NDJSON passthrough; the UI parses only
  `message.content`, `error`, and final `eval_*` metrics.
- No server-side conversation storage; everything lives in browser `localStorage`.
- No config file and no provider abstraction: Ollama is the only real backend
  (WebLLM is a browser fallback, not an HTTP provider).
- `src/main.rs` is ~1,800 lines and mixes routing, proxy logic, desktop startup,
  and tests; new features will need modules.
- No Docker/CI lint step, and no tests for the frontend.
