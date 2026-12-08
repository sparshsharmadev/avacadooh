#![cfg_attr(all(feature = "desktop", not(debug_assertions)), windows_subsystem = "windows")]

use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::HashSet,
    env,
    net::SocketAddr,
    path::PathBuf,
    process::{Command, Stdio},
    sync::Arc,
    time::Duration,
};
use tokio::{net::TcpListener, sync::RwLock};

const APP_NAME: &str = "Avacadooh";
const FALLBACK_DEFAULT_MODEL: &str = "gemma3:1b-it-qat";
const MAX_CHAT_BODY_BYTES: usize = 25 * 1024 * 1024;
const DEFAULT_NUM_CTX: u64 = 2048;

const INDEX_HTML: &[u8] = include_bytes!("../static/index.html");
const MODELS_HTML: &[u8] = include_bytes!("../static/models.html");
const MODELS_JS: &[u8] = include_bytes!("../static/models.js");
const BROWSER_AI_JS: &[u8] = include_bytes!("../static/browser-ai.js");
const STYLES_CSS: &[u8] = include_bytes!("../static/styles.css");
const APP_JS: &[u8] = include_bytes!("../static/app.js");
const BRAND_MARK: &[u8] = include_bytes!("../static/avacadooh-neuron.png");
const FAVICON_PNG: &[u8] = include_bytes!("../static/favicon.png");
const FAVICON_ICO: &[u8] = include_bytes!("../static/favicon.ico");

#[derive(Clone, Debug, Serialize)]
struct DiscoveredModel {
    id: String,
    label: String,
    size: String,
    size_bytes: u64,
    family: String,
    parameter_size: String,
    quantization: String,
    supports_vision: bool,
    installed: bool,
    loaded: bool,
}

#[derive(Clone)]
struct AppState {
    client: reqwest::Client,
    ollama_base: String,
    setup_status: Arc<RwLock<String>>,
}

#[derive(Debug, Deserialize)]
struct ChatRequest {
    model: Option<String>,
    messages: Vec<ChatMessage>,
    options: Option<Value>,
}

#[derive(Debug, Deserialize, Serialize)]
struct ChatMessage {
    role: String,
    content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    images: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct UnloadRequest {
    model: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PullRequest {
    name: Option<String>,
    model: Option<String>,
}

#[derive(Debug, Serialize)]
struct OllamaChatRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    stream: bool,
    keep_alive: &'a str,
    options: Value,
}

#[derive(Debug, Deserialize)]
struct OllamaTagsResponse {
    #[serde(default)]
    models: Vec<OllamaTagItem>,
}

#[derive(Debug, Deserialize)]
struct OllamaTagItem {
    name: Option<String>,
    size: Option<u64>,
    #[serde(default)]
    details: OllamaTagDetails,
}

#[derive(Debug, Default, Deserialize)]
struct OllamaTagDetails {
    family: Option<String>,
    #[serde(default)]
    families: Vec<String>,
    parameter_size: Option<String>,
    quantization_level: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OllamaPsResponse {
    #[serde(default)]
    models: Vec<OllamaPsItem>,
}

#[derive(Debug, Deserialize, Serialize)]
struct OllamaPsItem {
    name: Option<String>,
    size: Option<u64>,
}

fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "—".to_string();
    }
    const GB: f64 = 1_000_000_000.0;
    const MB: f64 = 1_000_000.0;
    if (bytes as f64) >= GB {
        format!("{:.1} GB", (bytes as f64) / GB)
    } else {
        format!("{:.0} MB", (bytes as f64) / MB)
    }
}

fn infer_vision_support(name: &str, details: &OllamaTagDetails) -> bool {
    let lower = name.to_ascii_lowercase();
    let has_vision_family = details.families.iter().any(|f| {
        let fl = f.to_ascii_lowercase();
        fl.contains("clip") || fl.contains("vision") || fl.contains("mllama")
    });
    if has_vision_family {
        return true;
    }
    // Check common multimodal model names; Gemma 3 1B is text-only while 4B/12B/27B support vision.
    if lower.starts_with("gemma3:") && !lower.contains(":1b") && !lower.contains(":270m") {
        return true;
    }
    if lower.starts_with("gemma4")
        || lower.starts_with("medgemma")
        || lower.contains("vision")
        || lower.contains("llava")
        || lower.contains("moondream")
        || lower.contains("minicpm-v")
        || lower.contains("bakllava")
        || lower.contains("-vl")
        || lower.starts_with("qwen3.5")
    {
        return true;
    }
    false
}

fn pretty_model_label(name: &str) -> String {
    let clean = name.strip_suffix(":latest").unwrap_or(name);
    clean.to_string()
}

fn validate_chat_request(req: &mut ChatRequest) -> Result<String, String> {
    let selected_id = match req.model.as_deref() {
        Some(id) if !id.trim().is_empty() => id.trim().to_string(),
        _ => FALLBACK_DEFAULT_MODEL.to_string(),
    };

    if selected_id.len() > 160 || selected_id.chars().any(char::is_whitespace) {
        return Err(format!("Invalid model identifier '{selected_id}'."));
    }
    req.model = Some(selected_id.clone());

    if req.messages.is_empty() {
        return Err("'messages' must be a non-empty list.".to_string());
    }

    for (idx, msg) in req.messages.iter().enumerate() {
        if !matches!(msg.role.as_str(), "system" | "user" | "assistant") {
            return Err(format!("Invalid role '{}' at message index {idx}.", msg.role));
        }
    }

    Ok(selected_id)
}

fn physical_thread_hint() -> u64 {
    let logical = std::thread::available_parallelism()
        .map(|n| n.get() as u64)
        .unwrap_or(4);
    (logical / 2).clamp(2, 8)
}

fn build_tuned_options(user_options: Option<&Value>) -> Value {
    let mut map = Map::new();
    map.insert("num_ctx".to_string(), json!(DEFAULT_NUM_CTX));
    map.insert("num_thread".to_string(), json!(physical_thread_hint()));

    if let Some(Value::Object(custom)) = user_options {
        for (k, v) in custom {
            map.insert(k.clone(), v.clone());
        }
    }
    Value::Object(map)
}

fn asset_response(bytes: &'static [u8], content_type: &'static str) -> Response {
    let mut resp = Response::new(Body::from(bytes));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache"),
    );
    resp
}

async fn serve_index() -> Response {
    asset_response(INDEX_HTML, "text/html; charset=utf-8")
}

async fn serve_models_html() -> Response {
    asset_response(MODELS_HTML, "text/html; charset=utf-8")
}

async fn serve_models_js() -> Response {
    asset_response(MODELS_JS, "application/javascript; charset=utf-8")
}

async fn serve_browser_ai_js() -> Response {
    asset_response(BROWSER_AI_JS, "application/javascript; charset=utf-8")
}

async fn serve_styles() -> Response {
    asset_response(STYLES_CSS, "text/css; charset=utf-8")
}

async fn serve_app_js() -> Response {
    asset_response(APP_JS, "application/javascript; charset=utf-8")
}

async fn serve_brand_mark() -> Response {
    asset_response(BRAND_MARK, "image/png")
}

async fn redirect_old_brand_mark() -> Redirect {
    Redirect::temporary("/avacadooh-neuron.png")
}

async fn redirect_old_favicon() -> Redirect {
    Redirect::temporary("/favicon.png")
}

async fn serve_favicon_png() -> Response {
    asset_response(FAVICON_PNG, "image/png")
}

async fn serve_favicon_ico() -> Response {
    asset_response(FAVICON_ICO, "image/vnd.microsoft.icon")
}

async fn fetch_installed_models(
    client: &reqwest::Client,
    ollama_base: &str,
) -> (bool, Vec<OllamaTagItem>, Option<String>) {
    let url = format!("{ollama_base}/api/tags");
    match client
        .get(url)
        .timeout(Duration::from_secs(3))
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => match resp.json::<OllamaTagsResponse>().await {
            Ok(parsed) => (true, parsed.models, None),
            Err(err) => (false, Vec::new(), Some(err.to_string())),
        },
        Ok(resp) => (
            false,
            Vec::new(),
            Some(format!("Ollama returned HTTP {}", resp.status())),
        ),
        Err(err) => (false, Vec::new(), Some(err.to_string())),
    }
}

async fn fetch_loaded_models(client: &reqwest::Client, ollama_base: &str) -> Vec<String> {
    let url = format!("{ollama_base}/api/ps");
    let Ok(resp) = client
        .get(url)
        .timeout(Duration::from_secs(2))
        .send()
        .await
    else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    match resp.json::<OllamaPsResponse>().await {
        Ok(parsed) => parsed.models.into_iter().filter_map(|m| m.name).collect(),
        Err(_) => Vec::new(),
    }
}

async fn unload_model(client: &reqwest::Client, ollama_base: &str, model_id: &str) {
    let url = format!("{ollama_base}/api/generate");
    let _ = client
        .post(url)
        .timeout(Duration::from_secs(5))
        .json(&json!({
            "model": model_id,
            "keep_alive": 0,
        }))
        .send()
        .await;
}

async fn unload_other_loaded_models(
    client: &reqwest::Client,
    ollama_base: &str,
    keep_model_id: &str,
) {
    let loaded = fetch_loaded_models(client, ollama_base).await;
    for model_name in loaded {
        if model_name != keep_model_id {
            unload_model(client, ollama_base, &model_name).await;
        }
    }
}

fn detect_system_ram_gb() -> Option<u64> {
    #[cfg(target_os = "linux")]
    if let Ok(meminfo) = std::fs::read_to_string("/proc/meminfo") {
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
                return Some((kb + 524_287) / 1_048_576);
            }
        }
    }
    #[cfg(target_os = "macos")]
    if let Ok(out) = std::process::Command::new("sysctl").args(["-n", "hw.memsize"]).output() {
        if let Ok(bytes) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
            return Some((bytes + 536_870_911) / 1_073_741_824);
        }
    }
    #[cfg(target_os = "windows")]
    if let Ok(out) = std::process::Command::new("wmic")
        .args(["ComputerSystem", "get", "TotalPhysicalMemory", "/value"])
        .output()
    {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if let Some(val) = line.strip_prefix("TotalPhysicalMemory=") {
                if let Ok(bytes) = val.trim().parse::<u64>() {
                    return Some((bytes + 536_870_911) / 1_073_741_824);
                }
            }
        }
    }
    None
}

async fn health_handler(State(state): State<AppState>) -> Json<Value> {
    let (reachable, raw_models, error) =
        fetch_installed_models(&state.client, &state.ollama_base).await;
    let loaded = if reachable {
        fetch_loaded_models(&state.client, &state.ollama_base).await
    } else {
        Vec::new()
    };
    let loaded_set: HashSet<&str> = loaded.iter().map(String::as_str).collect();

    let mut discovered: Vec<DiscoveredModel> = raw_models
        .into_iter()
        .filter_map(|item| {
            let id = item.name?;
            let size_bytes = item.size.unwrap_or(0);
            let supports_vision = infer_vision_support(&id, &item.details);
            let loaded_flag = loaded_set.contains(id.as_str());
            Some(DiscoveredModel {
                label: pretty_model_label(&id),
                size: format_bytes(size_bytes),
                size_bytes,
                family: item.details.family.unwrap_or_default(),
                parameter_size: item.details.parameter_size.unwrap_or_default(),
                quantization: item.details.quantization_level.unwrap_or_default(),
                supports_vision,
                installed: true,
                loaded: loaded_flag,
                id,
            })
        })
        .collect();

    discovered.sort_by(|a, b| a.size_bytes.cmp(&b.size_bytes).then_with(|| a.id.cmp(&b.id)));

    let default_model = discovered
        .iter()
        .find(|m| m.id == FALLBACK_DEFAULT_MODEL)
        .or_else(|| discovered.first())
        .map(|m| m.id.clone())
        .unwrap_or_else(|| FALLBACK_DEFAULT_MODEL.to_string());

    let system_ram_gb = detect_system_ram_gb();
    let cpu_threads = std::thread::available_parallelism()
        .map(|n| n.get() as u64)
        .unwrap_or(4);

    let setup_status = state.setup_status.read().await.clone();

    Json(json!({
        "app": APP_NAME,
        "ollama_reachable": reachable,
        "ollama_url": state.ollama_base,
        "ollama_error": error,
        "default_model": default_model,
        "loaded_models": loaded,
        "models": discovered,
        "system_ram_gb": system_ram_gb,
        "cpu_threads": cpu_threads,
        "setup_status": setup_status,
    }))
}

async fn unload_handler(
    State(state): State<AppState>,
    body: Option<Json<UnloadRequest>>,
) -> Json<Value> {
    let mut unloaded = Vec::new();
    match body.and_then(|b| b.0.model) {
        Some(model_id) if !model_id.trim().is_empty() => {
            let trimmed = model_id.trim().to_string();
            unload_model(&state.client, &state.ollama_base, &trimmed).await;
            unloaded.push(trimmed);
        }
        _ => {
            let loaded = fetch_loaded_models(&state.client, &state.ollama_base).await;
            for model_name in loaded {
                unload_model(&state.client, &state.ollama_base, &model_name).await;
                unloaded.push(model_name);
            }
        }
    }
    Json(json!({ "unloaded": unloaded }))
}

fn json_error(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

fn stream_ollama_ndjson(upstream: reqwest::Response) -> Response {
    let stream = upstream.bytes_stream();
    let mut response = Response::new(Body::from_stream(stream));
    *response.status_mut() = StatusCode::OK;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/x-ndjson; charset=utf-8"),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    response.headers_mut().insert(
        header::HeaderName::from_static("x-accel-buffering"),
        HeaderValue::from_static("no"),
    );
    response
}

async fn pull_handler(
    State(state): State<AppState>,
    Json(req): Json<PullRequest>,
) -> Response {
    let raw = req.name.or(req.model).unwrap_or_default();
    let model_id = raw.trim().to_string();
    if model_id.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "Model name is required");
    }

    let url = format!("{}/api/pull", state.ollama_base);
    let upstream = match state
        .client
        .post(&url)
        .json(&json!({ "name": model_id, "stream": true }))
        .send()
        .await
    {
        Ok(resp) => resp,
        Err(err) => {
            return json_error(
                StatusCode::BAD_GATEWAY,
                format!("Could not reach Ollama at {}: {err}", state.ollama_base),
            );
        }
    };

    if !upstream.status().is_success() {
        let status = StatusCode::from_u16(upstream.status().as_u16())
            .unwrap_or(StatusCode::BAD_GATEWAY);
        let err_text = upstream.text().await.unwrap_or_default();
        return json_error(status, format!("Ollama error ({status}): {err_text}"));
    }

    stream_ollama_ndjson(upstream)
}

async fn load_handler(
    State(state): State<AppState>,
    Json(req): Json<UnloadRequest>,
) -> Response {
    let model_id = req.model.unwrap_or_default().trim().to_string();
    if model_id.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "Model name is required");
    }
    unload_other_loaded_models(&state.client, &state.ollama_base, &model_id).await;
    let url = format!("{}/api/generate", state.ollama_base);
    match state
        .client
        .post(&url)
        .json(&json!({
            "model": model_id,
            "prompt": "",
            "stream": false,
            "keep_alive": "5m",
            "options": { "num_ctx": DEFAULT_NUM_CTX }
        }))
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => Json(json!({ "loaded": model_id })).into_response(),
        Ok(resp) => {
            let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let err_text = resp.text().await.unwrap_or_default();
            json_error(status, format!("Ollama error ({status}): {err_text}"))
        }
        Err(err) => json_error(
            StatusCode::BAD_GATEWAY,
            format!("Could not reach Ollama at {}: {err}", state.ollama_base),
        ),
    }
}

async fn chat_handler(
    State(state): State<AppState>,
    Json(mut req): Json<ChatRequest>,
) -> Response {
    let model_id = match validate_chat_request(&mut req) {
        Ok(id) => id,
        Err(err) => return json_error(StatusCode::BAD_REQUEST, err),
    };

    // Unload any other loaded model before loading the selected one so RAM stays free.
    unload_other_loaded_models(&state.client, &state.ollama_base, &model_id).await;

    let options = build_tuned_options(req.options.as_ref());
    let upstream_payload = OllamaChatRequest {
        model: &model_id,
        messages: &req.messages,
        stream: true,
        keep_alive: "5m",
        options,
    };

    let url = format!("{}/api/chat", state.ollama_base);
    let upstream = match state.client.post(url).json(&upstream_payload).send().await {
        Ok(resp) => resp,
        Err(err) => {
            return json_error(
                StatusCode::BAD_GATEWAY,
                format!("Could not reach Ollama at {}: {err}", state.ollama_base),
            );
        }
    };

    if !upstream.status().is_success() {
        let status = StatusCode::from_u16(upstream.status().as_u16())
            .unwrap_or(StatusCode::BAD_GATEWAY);
        let err_text = upstream.text().await.unwrap_or_default();
        return json_error(status, format!("Ollama error ({status}): {err_text}"));
    }

    stream_ollama_ndjson(upstream)
}

async fn cors_middleware(req: Request, next: Next) -> Response {
    if req.method() == Method::OPTIONS {
        let mut resp = Response::new(Body::empty());
        *resp.status_mut() = StatusCode::NO_CONTENT;
        add_cors_headers(&mut resp);
        return resp;
    }
    let mut resp = next.run(req).await;
    add_cors_headers(&mut resp);
    resp
}

fn add_cors_headers(resp: &mut Response) {
    let headers = resp.headers_mut();
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("Content-Type"),
    );
    headers.insert(
        header::HeaderName::from_static("access-control-allow-private-network"),
        HeaderValue::from_static("true"),
    );
}

fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/", get(serve_index))
        .route("/models", get(serve_models_html))
        .route("/models.html", get(serve_models_html))
        .route("/models.js", get(serve_models_js))
        .route("/browser-ai.js", get(serve_browser_ai_js))
        .route("/styles.css", get(serve_styles))
        .route("/app.js", get(serve_app_js))
        .route("/avacadooh-neuron.png", get(serve_brand_mark))
        .route("/avacadooh-neuron.webp", get(redirect_old_brand_mark))
        .route("/favicon.svg", get(redirect_old_favicon))
        .route("/favicon.png", get(serve_favicon_png))
        .route("/favicon.ico", get(serve_favicon_ico))
        .route("/api/health", get(health_handler))
        .route("/api/unload", post(unload_handler))
        .route("/api/pull", post(pull_handler))
        .route("/api/load", post(load_handler))
        .route(
            "/api/chat",
            post(chat_handler).layer(DefaultBodyLimit::max(MAX_CHAT_BODY_BYTES)),
        )
        .layer(middleware::from_fn(cors_middleware))
        .with_state(state)
}

fn parse_args() -> (String, u16, bool) {
    let mut host = env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let mut port: u16 = env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7860);
    let mut no_open = env::var("AVACADOOH_NO_OPEN").is_ok();

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--host" => {
                if let Some(val) = args.next() {
                    host = val;
                }
            }
            "--port" => {
                if let Some(val) = args.next()
                    && let Ok(p) = val.parse()
                {
                    port = p;
                }
            }
            "--no-open" => {
                no_open = true;
            }
            _ => {}
        }
    }
    (host, port, no_open)
}

async fn ollama_ping(client: &reqwest::Client, ollama_base: &str) -> bool {
    client
        .get(format!("{ollama_base}/api/tags"))
        .timeout(Duration::from_secs(2))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

fn find_ollama_binary() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Ok(local_app) = env::var("LOCALAPPDATA") {
            let p = PathBuf::from(local_app).join("Programs").join("Ollama").join("ollama.exe");
            if p.exists() {
                return Some(p);
            }
        }
        if let Ok(pf) = env::var("ProgramFiles") {
            let p = PathBuf::from(pf).join("Ollama").join("ollama.exe");
            if p.exists() {
                return Some(p);
            }
        }
        return Command::new("where")
            .arg("ollama.exe")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(|s| PathBuf::from(s.trim())));
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(home) = env::var("HOME") {
            let local = PathBuf::from(home).join(".local/share/avacadooh/bin/ollama");
            if local.exists() {
                return Some(local);
            }
        }
        for candidate in ["/usr/local/bin/ollama", "/usr/bin/ollama"] {
            let p = PathBuf::from(candidate);
            if p.exists() {
                return Some(p);
            }
        }
        Command::new("which")
            .arg("ollama")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(|s| PathBuf::from(s.trim())))
    }
}

fn spawn_ollama_serve(bin: &PathBuf) -> Option<std::process::Child> {
    let mut cmd = Command::new(bin);
    cmd.arg("serve")
        .env("OLLAMA_ORIGINS", "*")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().ok()
}

async fn install_ollama_portable(
    client: &reqwest::Client,
    setup_status: &Arc<RwLock<String>>,
) -> Result<PathBuf, String> {
    #[cfg(target_os = "windows")]
    {
        use std::io::Write;
        let installer_path = env::temp_dir().join("OllamaSetup.exe");
        let mut resp = client
            .get("https://ollama.com/download/OllamaSetup.exe")
            .send()
            .await
            .map_err(|e| format!("Failed to download OllamaSetup.exe: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Ollama download HTTP {}", resp.status()));
        }
        let total = resp.content_length().unwrap_or(0);
        let mut downloaded: u64 = 0;
        let mut file = std::fs::File::create(&installer_path)
            .map_err(|e| format!("Failed to create installer file: {e}"))?;
        while let Some(chunk) = resp.chunk().await.map_err(|e| format!("Download error: {e}"))? {
            file.write_all(&chunk)
                .map_err(|e| format!("Failed to write installer: {e}"))?;
            downloaded += chunk.len() as u64;
            if total > 0 {
                let pct = (downloaded.saturating_mul(100) / total).min(100);
                *setup_status.write().await = format!("Downloading Ollama ({pct}%)…");
            } else {
                let mb = downloaded / 1_048_576;
                *setup_status.write().await = format!("Downloading Ollama ({mb} MB)…");
            }
        }
        drop(file);

        *setup_status.write().await = "Installing Ollama…".to_string();
        let installer_clone = installer_path.clone();
        let status = tokio::task::spawn_blocking(move || {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            Command::new(&installer_clone)
                .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CURRENTUSER"])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
        })
        .await
        .map_err(|e| format!("Installer join error: {e}"))?
        .map_err(|e| format!("Installer failed: {e}"))?;
        if !status.success() {
            return Err(format!("Ollama installer exited with {status}"));
        }
        return find_ollama_binary().ok_or_else(|| "Ollama installed but binary not found".to_string());
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (client, setup_status);
        let home = env::var("HOME").map_err(|_| "HOME not set".to_string())?;
        let base_dir = PathBuf::from(home).join(".local/share/avacadooh");
        tokio::fs::create_dir_all(&base_dir)
            .await
            .map_err(|e| format!("Failed to create dir: {e}"))?;
        let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "amd64" };
        let url = format!("https://ollama.com/download/ollama-linux-{arch}.tgz");
        let script = format!("curl -fsSL '{url}' | tar -xz -C '{}'", base_dir.display());
        let status = tokio::task::spawn_blocking(move || {
            Command::new("sh").args(["-c", &script]).status()
        })
        .await
        .map_err(|e| format!("Install join error: {e}"))?
        .map_err(|e| format!("Failed to install Ollama: {e}"))?;
        if !status.success() {
            return Err(format!("Ollama download/extract failed ({status})"));
        }
        find_ollama_binary().ok_or_else(|| "Ollama extracted but binary not found".to_string())
    }
}

async fn pull_starter_model_if_empty(
    client: &reqwest::Client,
    ollama_base: &str,
    setup_status: &Arc<RwLock<String>>,
) {
    let (reachable, models, _) = fetch_installed_models(client, ollama_base).await;
    if !reachable || !models.is_empty() {
        return;
    }

    *setup_status.write().await = format!("Downloading starter model ({FALLBACK_DEFAULT_MODEL})…");
    let pull_url = format!("{ollama_base}/api/pull");
    let Ok(resp) = client
        .post(&pull_url)
        .json(&json!({ "name": FALLBACK_DEFAULT_MODEL, "stream": true }))
        .send()
        .await
    else {
        return;
    };
    if !resp.status().is_success() {
        return;
    }

    let mut resp = resp;
    let mut buf = String::new();
    while let Ok(Some(chunk)) = resp.chunk().await {
        buf.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(pos) = buf.find('\n') {
            let line = buf[..pos].trim().to_string();
            buf = buf[pos + 1..].to_string();
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                let total = v.get("total").and_then(|x| x.as_u64()).unwrap_or(0);
                let completed = v.get("completed").and_then(|x| x.as_u64()).unwrap_or(0);
                if total > 0 {
                    let pct = (completed.saturating_mul(100) / total).min(100);
                    *setup_status.write().await =
                        format!("Downloading starter model ({FALLBACK_DEFAULT_MODEL}: {pct}%)…");
                }
            }
        }
    }

    let _ = client
        .post(format!("{ollama_base}/api/generate"))
        .json(&json!({
            "model": FALLBACK_DEFAULT_MODEL,
            "prompt": "",
            "stream": false,
            "keep_alive": "5m"
        }))
        .send()
        .await;
}

async fn ensure_ollama_ready(
    client: reqwest::Client,
    ollama_base: String,
    setup_status: Arc<RwLock<String>>,
    spawned_child: Arc<std::sync::Mutex<Option<std::process::Child>>>,
) {
    if ollama_ping(&client, &ollama_base).await {
        pull_starter_model_if_empty(&client, &ollama_base, &setup_status).await;
        *setup_status.write().await = "ready".to_string();
        return;
    }

    if let Some(bin) = find_ollama_binary() {
        *setup_status.write().await = "Starting Ollama…".to_string();
        if let Some(child) = spawn_ollama_serve(&bin) {
            *spawned_child.lock().unwrap() = Some(child);
        }
    } else {
        *setup_status.write().await = "Installing Ollama (first-time setup)…".to_string();
        match install_ollama_portable(&client, &setup_status).await {
            Ok(bin) => {
                *setup_status.write().await = "Starting Ollama…".to_string();
                if let Some(child) = spawn_ollama_serve(&bin) {
                    *spawned_child.lock().unwrap() = Some(child);
                }
            }
            Err(err) => {
                *setup_status.write().await = format!("Setup failed: {err}");
                return;
            }
        }
    }

    for _ in 0..40 {
        if ollama_ping(&client, &ollama_base).await {
            pull_starter_model_if_empty(&client, &ollama_base, &setup_status).await;
            *setup_status.write().await = "ready".to_string();
            return;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    *setup_status.write().await = "Ollama took too long to start".to_string();
}

#[cfg(not(feature = "desktop"))]
fn open_app_window(url: &str) {
    let app_arg = format!("--app={url}");
    #[cfg(target_os = "windows")]
    {
        for browser in [
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
        ] {
            if PathBuf::from(browser).exists() && Command::new(browser).arg(&app_arg).spawn().is_ok() {
                return;
            }
        }
        let _ = Command::new("cmd").args(["/c", "start", "", url]).spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        for browser in ["google-chrome", "chromium", "chromium-browser", "brave-browser", "microsoft-edge"] {
            if Command::new(browser).arg(&app_arg).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok() {
                return;
            }
        }
        let _ = Command::new("xdg-open").arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    }
}

#[cfg(feature = "desktop")]
fn run_desktop_window(url: &str) {
    use tao::{
        dpi::LogicalSize,
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoop},
        window::WindowBuilder,
    };
    use wry::WebViewBuilder;

    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title(APP_NAME)
        .with_inner_size(LogicalSize::new(1120.0, 760.0))
        .with_min_inner_size(LogicalSize::new(420.0, 520.0))
        .build(&event_loop)
        .expect("failed to build desktop window");

    let builder = WebViewBuilder::new().with_url(url);
    #[cfg(not(target_os = "linux"))]
    let _webview = builder.build(&window).expect("failed to build webview");
    #[cfg(target_os = "linux")]
    let _webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let vbox = window.default_vbox().expect("missing gtk vbox");
        builder.build_gtk(vbox).expect("failed to build gtk webview")
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
    });
}

fn main() {
    let (host, port, no_open) = parse_args();
    let ollama_base = env::var("OLLAMA_HOST")
        .unwrap_or_else(|_| "http://127.0.0.1:11434".to_string())
        .trim_end_matches('/')
        .to_string();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to build Tokio runtime");

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .build()
        .expect("failed to build HTTP client");

    let setup_status = Arc::new(RwLock::new("Starting…".to_string()));
    let spawned_child = Arc::new(std::sync::Mutex::new(None));

    let open_host = if host == "0.0.0.0" { "127.0.0.1" } else { host.as_str() };
    let primary_addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .expect("invalid bind address");

    let listener = rt.block_on(async {
        match TcpListener::bind(primary_addr).await {
            Ok(l) => Ok(l),
            Err(_) => {
                let existing_url = format!("http://{open_host}:{port}");
                let already_running = client
                    .get(format!("{existing_url}/api/health"))
                    .timeout(Duration::from_secs(1))
                    .send()
                    .await
                    .map(|r| r.status().is_success())
                    .unwrap_or(false);
                if already_running {
                    return Err(Some(existing_url));
                }
                let mut bound = None;
                for p in (port + 1)..=(port + 10) {
                    if let Ok(addr) = format!("{host}:{p}").parse::<SocketAddr>()
                        && let Ok(l) = TcpListener::bind(addr).await
                    {
                        bound = Some(l);
                        break;
                    }
                }
                Ok(bound.unwrap_or_else(|| panic!("failed to bind {primary_addr} or fallback ports")))
            }
        }
    });

    let listener = match listener {
        Ok(l) => l,
        Err(Some(existing_url)) => {
            println!("🥑 {APP_NAME} is already running at {existing_url}");
            if !no_open {
                #[cfg(feature = "desktop")]
                run_desktop_window(&existing_url);
                #[cfg(not(feature = "desktop"))]
                open_app_window(&existing_url);
            }
            return;
        }
        Err(None) => unreachable!(),
    };

    if env::var("AVACADOOH_NO_AUTO_OLLAMA").is_err() {
        rt.spawn(ensure_ollama_ready(
            client.clone(),
            ollama_base.clone(),
            Arc::clone(&setup_status),
            Arc::clone(&spawned_child),
        ));
    } else {
        rt.block_on(async {
            *setup_status.write().await = "ready".to_string();
        });
    }

    let state = AppState {
        client,
        ollama_base: ollama_base.clone(),
        setup_status,
    };
    let app = build_router(state);

    let bound_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    let local_url = format!("http://{open_host}:{bound_port}");
    println!("🥑 {APP_NAME} running at {local_url} (Ollama: {ollama_base})");

    #[cfg(feature = "desktop")]
    if !no_open {
        let server_url = local_url.clone();
        std::thread::spawn(move || {
            rt.block_on(async move {
                let _ = axum::serve(listener, app).await;
            });
        });
        run_desktop_window(&server_url);
        if let Ok(mut guard) = spawned_child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
        }
        return;
    }

    #[cfg(not(feature = "desktop"))]
    if !no_open {
        open_app_window(&local_url);
    }

    let child_cleanup = Arc::clone(&spawned_child);
    rt.block_on(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = tokio::signal::ctrl_c().await;
                println!("\nShutting down {APP_NAME}...");
                if let Ok(mut guard) = child_cleanup.lock()
                    && let Some(mut child) = guard.take()
                {
                    let _ = child.kill();
                }
            })
            .await
            .expect("server error");
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn spawn_mock_ollama() -> (SocketAddr, Arc<Mutex<Vec<String>>>, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen_requests = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = Arc::clone(&seen_requests);

        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let seen = Arc::clone(&seen_clone);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req_text = String::from_utf8_lossy(&buf[..n]).to_string();
                    seen.lock().unwrap().push(req_text.clone());

                    if req_text.starts_with("GET /api/tags ") {
                        let body = r#"{"models":[{"name":"gemma3:1b-it-qat","size":1003539988,"details":{"family":"gemma3","parameter_size":"1B","quantization_level":"Q4_0"}},{"name":"llama3.2:latest","size":2019393189,"details":{"family":"llama","parameter_size":"3.2B","quantization_level":"Q4_K_M"}},{"name":"qwen3:4b","size":2500000000,"details":{"family":"qwen3","parameter_size":"4B","quantization_level":"Q4_K_M"}},{"name":"gemma3:4b-it-qat","size":4000000000,"details":{"family":"gemma3","families":["gemma3","clip"],"parameter_size":"4B","quantization_level":"Q4_0"}}]}"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes()).await;
                    } else if req_text.starts_with("GET /api/ps ") {
                        let body = r#"{"models":[{"name":"gemma3:1b-it-qat","size":1000000000}]}"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes()).await;
                    } else if req_text.starts_with("POST /api/generate ") {
                        let body = r#"{"done":true}"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes()).await;
                    } else if req_text.starts_with("POST /api/chat ") {
                        let model = if req_text.contains("llama3.2:latest") {
                            "llama3.2:latest"
                        } else if req_text.contains("gemma3:4b-it-qat") {
                            "gemma3:4b-it-qat"
                        } else {
                            "gemma3:1b-it-qat"
                        };
                        let chunk1 = format!(
                            "{{\"model\":\"{model}\",\"message\":{{\"role\":\"assistant\",\"content\":\"Hi from {model}\"}},\"done\":false}}\n"
                        );
                        let chunk2 = format!(
                            "{{\"model\":\"{model}\",\"message\":{{\"role\":\"assistant\",\"content\":\"!\"}},\"done\":true,\"eval_count\":5,\"eval_duration\":100000000}}\n"
                        );
                        let body = format!("{chunk1}{chunk2}");
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes()).await;
                    }
                });
            }
        });
        (addr, seen_requests, handle)
    }

    async fn spawn_app(ollama_base: String) -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let state = AppState {
            client: reqwest::Client::new(),
            ollama_base,
            setup_status: Arc::new(RwLock::new("ready".to_string())),
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = build_router(state);
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (addr, handle)
    }

    #[test]
    fn validates_any_local_model_and_rejects_bad_inputs() {
        let mut req = ChatRequest {
            model: None,
            messages: vec![ChatMessage {
                role: "user".to_string(),
                content: "hello".to_string(),
                images: None,
            }],
            options: None,
        };
        let model_id = validate_chat_request(&mut req).unwrap();
        assert_eq!(model_id, "gemma3:1b-it-qat");

        let mut custom_req = ChatRequest {
            model: Some("llama3.2:latest".to_string()),
            messages: vec![ChatMessage {
                role: "user".to_string(),
                content: "hello".to_string(),
                images: None,
            }],
            options: None,
        };
        assert_eq!(validate_chat_request(&mut custom_req).unwrap(), "llama3.2:latest");

        let opts = build_tuned_options(None);
        assert_eq!(opts["num_ctx"], 2048);
        assert!(opts["num_thread"].as_u64().unwrap() >= 2);

        let mut bad_req = ChatRequest {
            model: Some("invalid model with spaces".to_string()),
            messages: vec![ChatMessage {
                role: "user".to_string(),
                content: "hello".to_string(),
                images: None,
            }],
            options: None,
        };
        assert!(validate_chat_request(&mut bad_req).is_err());
    }

    #[tokio::test]
    async fn health_discovers_all_models_and_streams_any_model() {
        let (ollama_addr, seen_requests, ollama_task) = spawn_mock_ollama().await;
        let (app_addr, app_task) = spawn_app(format!("http://{ollama_addr}")).await;
        let client = reqwest::Client::new();

        // Check health endpoint discovers all 4 mock models
        let health: Value = client
            .get(format!("http://{app_addr}/api/health"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(health["default_model"], "gemma3:1b-it-qat");
        assert_eq!(health["ollama_reachable"], true);
        assert_eq!(health["models"].as_array().unwrap().len(), 4);

        // Chat with llama3.2:latest should auto-unload 1B first and stream response
        let res_llama = client
            .post(format!("http://{app_addr}/api/chat"))
            .json(&json!({
                "model": "llama3.2:latest",
                "messages": [{"role": "user", "content": "hi"}]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(res_llama.status(), 200);
        assert!(res_llama.text().await.unwrap().contains("Hi from llama3.2:latest"));

        let requests = seen_requests.lock().unwrap().clone();
        assert!(requests.iter().any(|r| {
            r.starts_with("POST /api/generate ") && r.contains("\"keep_alive\":0") && r.contains("gemma3:1b-it-qat")
        }));
        assert!(requests.iter().any(|r| {
            r.starts_with("POST /api/chat ") && r.contains("\"num_ctx\":2048")
        }));

        // Explicit unload endpoint
        let unload_res: Value = client
            .post(format!("http://{app_addr}/api/unload"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(unload_res["unloaded"][0], "gemma3:1b-it-qat");

        app_task.abort();
        ollama_task.abort();
    }
}
