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
    convert::Infallible,
    env,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
#[cfg(not(feature = "desktop"))]
use std::process::Command;
#[cfg(all(not(feature = "desktop"), not(target_os = "windows")))]
use std::process::Stdio;
use tokio::net::TcpListener;
use tokio::sync::RwLock;
use tokio_stream::wrappers::ReceiverStream;

mod agent;
mod computer;
mod context;
mod file_tools;
mod hardware;
mod ollama;
mod permissions;
mod terminal;
mod workspace;
use agent::{AgentRequest, ToolRegistry};
use computer::ComputerUse;
use hardware::{Compute, HardwareInfo};
use ollama::OllamaSetup;
use permissions::{PermissionBroker, PermissionMode};

const APP_NAME: &str = "Avacadooh";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const FALLBACK_DEFAULT_MODEL: &str = "gemma3:1b-it-qat";
const MAX_CHAT_BODY_BYTES: usize = 25 * 1024 * 1024;
const DEFAULT_NUM_CTX: u64 = 2048;

const INDEX_HTML: &[u8] = include_bytes!("../static/index.html");
const MODELS_HTML: &[u8] = include_bytes!("../static/models.html");
const MODEL_CLIENT_JS: &[u8] = include_bytes!("../static/model-client.js");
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
    setup: Option<Arc<OllamaSetup>>,
    compute: Compute,
    /// Folder selected for file tools; `None` disables them.
    workspace: Arc<RwLock<Option<PathBuf>>>,
    /// Permission mode plus requests waiting for an answer.
    permissions: Arc<PermissionBroker>,
    /// Experimental desktop control. Off unless explicitly enabled.
    computer: Arc<ComputerUse>,
    /// The process was started with --computer-use / AVACADOOH_COMPUTER_USE.
    /// The web API may turn the feature off, but never on, when this is false.
    computer_allowed: bool,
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

#[derive(Debug, Deserialize)]
struct WorkspaceRequest {
    path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PermissionModeRequest {
    mode: String,
}

#[derive(Debug, Deserialize)]
struct PermissionDecisionRequest {
    id: String,
    approved: bool,
}

#[derive(Debug, Deserialize)]
struct ComputerUseRequest {
    enabled: bool,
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

fn resolve_model_id(model: Option<&str>) -> Result<String, String> {
    let selected_id = match model {
        Some(id) if !id.trim().is_empty() => id.trim().to_string(),
        _ => FALLBACK_DEFAULT_MODEL.to_string(),
    };

    if selected_id.len() > 160 || selected_id.chars().any(char::is_whitespace) {
        return Err(format!("Invalid model identifier '{selected_id}'."));
    }
    Ok(selected_id)
}

fn validate_chat_request(req: &mut ChatRequest) -> Result<String, String> {
    let selected_id = resolve_model_id(req.model.as_deref())?;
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
    (HardwareInfo::logical_threads() / 2).clamp(1, 8)
}

fn build_tuned_options(user_options: Option<&Value>, compute: Compute) -> Value {
    let mut map = Map::new();
    map.insert("num_ctx".to_string(), json!(DEFAULT_NUM_CTX));
    map.insert("num_thread".to_string(), json!(physical_thread_hint()));

    if let Some(Value::Object(custom)) = user_options {
        for (k, v) in custom {
            map.insert(k.clone(), v.clone());
        }
    }
    if compute.cpu_only {
        map.insert("num_gpu".into(), json!(0));
    }
    if let Some(threads) = compute.threads {
        map.insert("num_thread".into(), json!(threads));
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

async fn model_supports_vision(
    client: &reqwest::Client,
    ollama_base: &str,
    model_id: &str,
) -> bool {
    fetch_installed_models(client, ollama_base)
        .await
        .1
        .iter()
        .find(|item| {
            item.name
                .as_deref()
                .is_some_and(|name| same_model_id(name, model_id))
        })
        .is_some_and(|item| infer_vision_support(item.name.as_deref().unwrap_or(""), &item.details))
}

fn same_model_id(a: &str, b: &str) -> bool {
    a == b
        || a.strip_suffix(":latest") == Some(b)
        || b.strip_suffix(":latest") == Some(a)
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

async fn health_handler(State(state): State<AppState>) -> Json<Value> {
    let (setup_status, setup_in_progress) = state.setup.as_ref()
        .map_or_else(|| ("ready".into(), false), |setup| setup.status());
    let (reachable, raw_models, error) = if setup_in_progress {
        (false, Vec::new(), None)
    } else {
        fetch_installed_models(&state.client, &state.ollama_base).await
    };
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

    let hardware = HardwareInfo::sample();
    let system_ram_gb = hardware.ram_gb();
    let cpu_threads = HardwareInfo::logical_threads();
    let workspace = state
        .workspace
        .read()
        .await
        .clone()
        .map(|root| root.to_string_lossy().to_string());

    Json(json!({
        "app": APP_NAME,
        "version": APP_VERSION,
        "ollama_reachable": reachable,
        "ollama_url": state.ollama_base,
        "ollama_error": error,
        "default_model": default_model,
        "loaded_models": loaded,
        "models": discovered,
        "system_ram_gb": system_ram_gb,
        "cpu_threads": cpu_threads,
        "hardware": hardware,
        "compute": { "cpu_only": state.compute.cpu_only, "threads": state.compute.threads },
        "setup_status": setup_status,
        "setup_in_progress": setup_in_progress,
        "managed_ollama": state.setup.is_some(),
        "workspace": workspace,
        "permission_mode": state.permissions.mode().await.as_str(),
        "computer_use": state.computer.enabled(),
        "computer_use_allowed": state.computer_allowed,
    }))
}

fn workspace_json(root: Option<&Path>) -> Json<Value> {
    Json(json!({
        "workspace": root.map(|path| path.to_string_lossy().to_string()),
    }))
}

async fn get_workspace_handler(State(state): State<AppState>) -> Json<Value> {
    let root = state.workspace.read().await.clone();
    workspace_json(root.as_deref())
}

async fn set_workspace_handler(
    State(state): State<AppState>,
    Json(req): Json<WorkspaceRequest>,
) -> Response {
    let requested = req.path.unwrap_or_default();
    let requested = requested.trim();
    if requested.is_empty() {
        *state.workspace.write().await = None;
        return workspace_json(None).into_response();
    }
    match workspace::canonical_root(requested) {
        Ok(root) => {
            *state.workspace.write().await = Some(root.clone());
            workspace_json(Some(&root)).into_response()
        }
        Err(err) => json_error(StatusCode::BAD_REQUEST, err),
    }
}

async fn get_permissions_handler(State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "mode": state.permissions.mode().await.as_str() }))
}

async fn set_permissions_handler(
    State(state): State<AppState>,
    Json(req): Json<PermissionModeRequest>,
) -> Response {
    match PermissionMode::parse(&req.mode) {
        Ok(mode) => {
            state.permissions.set_mode(mode).await;
            Json(json!({ "mode": mode.as_str() })).into_response()
        }
        Err(err) => json_error(StatusCode::BAD_REQUEST, err),
    }
}

async fn get_computer_use_handler(State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "enabled": state.computer.enabled() }))
}

async fn set_computer_use_handler(
    State(state): State<AppState>,
    Json(req): Json<ComputerUseRequest>,
) -> Response {
    if req.enabled && !state.computer_allowed {
        return json_error(
            StatusCode::FORBIDDEN,
            "Computer use is off for this server. Start Avacadooh with --computer-use or AVACADOOH_COMPUTER_USE=1 to allow it.",
        );
    }
    state.computer.set_enabled(req.enabled);
    Json(json!({ "enabled": state.computer.enabled() })).into_response()
}

async fn permission_decision_handler(
    State(state): State<AppState>,
    Json(req): Json<PermissionDecisionRequest>,
) -> Response {
    let id = req.id.trim();
    if id.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "The permission request 'id' is empty.");
    }
    if state.permissions.resolve(id, req.approved) {
        Json(json!({ "resolved": id, "approved": req.approved })).into_response()
    } else {
        json_error(
            StatusCode::NOT_FOUND,
            format!("No pending permission request with id '{id}'."),
        )
    }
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

    if let Some(setup) = &state.setup
        && let Err(error) = setup.wait_until_ready().await
    {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, error);
    }

    let url = format!("{}/api/pull", state.ollama_base);
    let upstream = match state
        .client
        .post(&url)
        .json(&json!({ "model": model_id, "stream": true }))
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
            "options": build_tuned_options(None, state.compute)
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

    let options = build_tuned_options(req.options.as_ref(), state.compute);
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

async fn agent_handler(
    State(state): State<AppState>,
    Json(req): Json<AgentRequest>,
) -> Response {
    let model_id = match resolve_model_id(req.model.as_deref()) {
        Ok(id) => id,
        Err(err) => return json_error(StatusCode::BAD_REQUEST, err),
    };
    if let Err(err) = agent::validate_messages(&req.messages) {
        return json_error(StatusCode::BAD_REQUEST, err);
    }
    let max_steps = req
        .max_steps
        .unwrap_or(agent::DEFAULT_MAX_STEPS)
        .clamp(1, agent::MAX_ALLOWED_STEPS);

    // Free RAM before the agent starts generating, same as normal chat.
    unload_other_loaded_models(&state.client, &state.ollama_base, &model_id).await;

    let options = build_tuned_options(req.options.as_ref(), state.compute);
    let workspace = state.workspace.read().await.clone();
    let mut tools = ToolRegistry::for_workspace(workspace.clone());
    if state.computer.enabled() {
        if model_supports_vision(&state.client, &state.ollama_base, &model_id).await {
            tools = tools.with_computer(state.computer.clone());
        } else {
            eprintln!(
                "Computer use is on, but {model_id} does not support vision; desktop tools are disabled for this run."
            );
        }
    }
    let context_tokens = context::context_tokens_from_options(&options);
    let agents_limit = context::agents_md_char_limit(context_tokens, tools.definition_tokens());
    let project_instructions =
        match context::load_workspace_instructions(workspace.as_deref(), agents_limit) {
            Ok(instructions) => instructions,
            Err(err) => {
                eprintln!("AGENTS.md ignored: {err}");
                None
            }
        };

    // The loop runs in its own task and writes events into this channel. If the
    // browser disconnects, the receiver is dropped and sends start failing, so
    // the loop stops after the current step.
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Vec<u8>, Infallible>>(64);
    tokio::spawn(agent::run_agent(
        state.client.clone(),
        state.ollama_base.clone(),
        model_id,
        req.messages,
        options,
        tools,
        state.permissions.clone(),
        max_steps,
        project_instructions,
        tx,
    ));

    let mut response = Response::new(Body::from_stream(ReceiverStream::new(rx)));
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
        .route("/model-client.js", get(|| async {
            asset_response(MODEL_CLIENT_JS, "text/javascript; charset=utf-8")
        }))
        .route("/browser-ai.js", get(serve_browser_ai_js))
        .route("/styles.css", get(serve_styles))
        .route("/app.js", get(serve_app_js))
        .route("/avacadooh-neuron.png", get(serve_brand_mark))
        .route("/avacadooh-neuron.webp", get(redirect_old_brand_mark))
        .route("/favicon.svg", get(redirect_old_favicon))
        .route("/favicon.png", get(serve_favicon_png))
        .route("/favicon.ico", get(serve_favicon_ico))
        .route("/api/health", get(health_handler))
        .route(
            "/api/workspace",
            get(get_workspace_handler).post(set_workspace_handler),
        )
        .route(
            "/api/permissions",
            get(get_permissions_handler).post(set_permissions_handler),
        )
        .route(
            "/api/permissions/respond",
            post(permission_decision_handler),
        )
        .route(
            "/api/computer-use",
            get(get_computer_use_handler).post(set_computer_use_handler),
        )
        .route("/api/unload", post(unload_handler))
        .route("/api/pull", post(pull_handler))
        .route("/api/load", post(load_handler))
        .route(
            "/api/chat",
            post(chat_handler).layer(DefaultBodyLimit::max(MAX_CHAT_BODY_BYTES)),
        )
        .route(
            "/api/agent",
            post(agent_handler).layer(DefaultBodyLimit::max(MAX_CHAT_BODY_BYTES)),
        )
        .layer(middleware::from_fn(cors_middleware))
        .with_state(state)
}

fn env_flag(name: &str) -> bool {
    env::var(name).is_ok_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

fn parse_args() -> (String, u16, bool, Option<String>, Option<String>, bool) {
    let mut host = env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let mut port: u16 = env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7860);
    let mut no_open = env::var("AVACADOOH_NO_OPEN").is_ok();
    let mut workspace = env::var("AVACADOOH_WORKSPACE")
        .ok()
        .filter(|path| !path.trim().is_empty());
    let mut permission_mode = env::var("AVACADOOH_PERMISSIONS")
        .ok()
        .filter(|mode| !mode.trim().is_empty());
    let mut computer_use = env_flag("AVACADOOH_COMPUTER_USE");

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
            "--workspace" => {
                if let Some(val) = args.next() {
                    workspace = Some(val);
                }
            }
            "--permissions" => {
                if let Some(val) = args.next() {
                    permission_mode = Some(val);
                }
            }
            "--computer-use" => {
                computer_use = true;
            }
            _ => {}
        }
    }
    (host, port, no_open, workspace, permission_mode, computer_use)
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
        platform::run_return::EventLoopExtRunReturn,
        window::WindowBuilder,
    };
    use wry::WebViewBuilder;

    let mut event_loop = EventLoop::new();
    let mut decoder = png::Decoder::new(std::io::Cursor::new(FAVICON_PNG));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let icon = decoder.read_info().ok().and_then(|mut reader| {
        let mut bytes = vec![0; reader.output_buffer_size()?];
        let output = reader.next_frame(&mut bytes).ok()?;
        bytes.truncate(output.buffer_size());
        tao::window::Icon::from_rgba(bytes, output.width, output.height).ok()
    });
    let window = WindowBuilder::new()
        .with_title(APP_NAME)
        .with_window_icon(icon)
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

    event_loop.run_return(|event, _, control_flow| {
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
    let (host, port, no_open, workspace_arg, permission_mode_arg, computer_use) = parse_args();
    let permission_mode = match permission_mode_arg {
        Some(raw) => match PermissionMode::parse(&raw) {
            Ok(mode) => mode,
            Err(err) => {
                eprintln!("Permission error: {err}");
                std::process::exit(1);
            }
        },
        None => PermissionMode::Ask,
    };
    let workspace = match workspace_arg {
        Some(path) => match workspace::canonical_root(&path) {
            Ok(root) => Some(root),
            Err(err) => {
                eprintln!("Workspace error: {err}");
                std::process::exit(1);
            }
        },
        None => None,
    };
    let ollama_base = env::var("OLLAMA_HOST")
        .unwrap_or_else(|_| "http://127.0.0.1:11434".to_string());
    let ollama_base = ollama_base.trim();
    let ollama_base = if ollama_base.contains("://") {
        ollama_base.trim_end_matches('/').to_string()
    } else {
        format!("http://{}", ollama_base.trim_end_matches('/'))
    };

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to build Tokio runtime");

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .build()
        .expect("failed to build HTTP client");

    let open_host = if host == "0.0.0.0" { "127.0.0.1" } else { host.as_str() };
    let primary_addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .expect("invalid bind address");

    let listener = rt.block_on(async {
        match TcpListener::bind(primary_addr).await {
            Ok(l) => Ok(l),
            Err(_) => {
                let existing_url = format!("http://{open_host}:{port}");
                let already_running = match client
                    .get(format!("{existing_url}/api/health"))
                    .timeout(Duration::from_secs(1))
                    .send()
                    .await
                {
                    Ok(response) if response.status().is_success() => response
                        .json::<Value>()
                        .await
                        .is_ok_and(|health| health["app"] == APP_NAME && health["version"] == APP_VERSION),
                    _ => false,
                };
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

    let setup = if env::var_os("AVACADOOH_NO_AUTO_OLLAMA").is_none() {
        OllamaSetup::new(client.clone(), &ollama_base)
    } else {
        None
    };
    if let Some(setup) = &setup {
        let _runtime = rt.enter();
        setup.start();
    }

    let state = AppState {
        client,
        ollama_base: ollama_base.clone(),
        setup: setup.clone(),
        compute: Compute::from_environment(),
        workspace: Arc::new(RwLock::new(workspace)),
        permissions: Arc::new(PermissionBroker::new(permission_mode)),
        computer: Arc::new(ComputerUse::new(computer_use)),
        computer_allowed: computer_use,
    };
    let app = build_router(state);

    let bound_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    let local_url = format!("http://{open_host}:{bound_port}");
    println!("🥑 {APP_NAME} running at {local_url} (Ollama: {ollama_base})");

    #[cfg(feature = "desktop")]
    if !no_open {
        rt.spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        run_desktop_window(&local_url);
        if let Some(setup) = &setup {
            setup.stop();
        }
        return;
    }

    #[cfg(not(feature = "desktop"))]
    if !no_open {
        open_app_window(&local_url);
    }

    rt.block_on(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = tokio::signal::ctrl_c().await;
                println!("\nShutting down {APP_NAME}...");
                if let Some(setup) = setup {
                    setup.stop();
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

    /// Fake Ollama turn: ask for a tool call first, then answer once the
    /// conversation already contains a `tool` message.
    fn mock_agent_reply(
        model: &str,
        has_tool_result: bool,
        tool_name: &str,
        arguments: Value,
        final_text: &str,
    ) -> String {
        let done = json!({
            "model": model,
            "message": { "role": "assistant", "content": "" },
            "done": true,
            "eval_count": 5,
            "eval_duration": 100000000,
        });
        let mut out = String::new();
        if has_tool_result && !final_text.is_empty() {
            let content = json!({
                "model": model,
                "message": { "role": "assistant", "content": final_text },
                "done": false,
            });
            out.push_str(&content.to_string());
            out.push('\n');
        } else {
            let call = json!({
                "model": model,
                "message": {
                    "role": "assistant",
                    "content": "",
                    "tool_calls": [{ "function": { "name": tool_name, "arguments": arguments } }],
                },
                "done": false,
            });
            out.push_str(&call.to_string());
            out.push('\n');
        }
        out.push_str(&done.to_string());
        out.push('\n');
        out
    }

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
                    let mut buf = vec![0u8; 65536];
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
                        let body = if req_text.contains("\"model\":\"bad-tool-model\"") {
                            mock_agent_reply(
                                "bad-tool-model",
                                req_text.contains("\"role\":\"tool\""),
                                "does_not_exist",
                                json!({ "x": 1 }),
                                "Recovered from the bad tool.",
                            )
                        } else if req_text.contains("\"model\":\"tool-model\"") {
                            mock_agent_reply(
                                "tool-model",
                                req_text.contains("\"role\":\"tool\""),
                                "current_time",
                                json!({}),
                                "The tool result was received.",
                            )
                        } else if req_text.contains("\"model\":\"file-model\"") {
                            mock_agent_reply(
                                "file-model",
                                req_text.contains("\"role\":\"tool\""),
                                "read_file",
                                json!({ "path": "hello.txt" }),
                                "I read the file.",
                            )
                        } else if req_text.contains("\"model\":\"terminal-model\"") {
                            mock_agent_reply(
                                "terminal-model",
                                req_text.contains("\"role\":\"tool\""),
                                "run_command",
                                json!({ "command": "echo terminal-ok" }),
                                "Command finished.",
                            )
                        } else if req_text.contains("\"model\":\"loop-model\"") {
                            mock_agent_reply(
                                "loop-model",
                                false,
                                "current_time",
                                json!({}),
                                "",
                            )
                        } else {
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
                            format!("{chunk1}{chunk2}")
                        };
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
        spawn_app_with_computer(ollama_base, false, false).await
    }

    async fn spawn_app_with_computer(
        ollama_base: String,
        computer_use: bool,
        computer_allowed: bool,
    ) -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let state = AppState {
            client: reqwest::Client::new(),
            ollama_base,
            setup: None,
            compute: Compute::default(),
            workspace: Arc::new(RwLock::new(None)),
            permissions: Arc::new(PermissionBroker::new(PermissionMode::Ask)),
            computer: Arc::new(ComputerUse::new(computer_use)),
            computer_allowed,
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

        let opts = build_tuned_options(None, Compute::default());
        assert_eq!(opts["num_ctx"], 2048);
        assert!(opts["num_thread"].as_u64().unwrap() >= 1);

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

    fn parse_events(body: &str) -> Vec<Value> {
        body.lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str(line).expect("agent event should be JSON"))
            .collect()
    }

    /// Run the terminal model through `/api/agent`, optionally answering the
    /// first permission request. Returns every event, including the final one.
    async fn run_terminal_agent(
        client: &reqwest::Client,
        app_addr: SocketAddr,
        workspace: &std::path::Path,
        mode: &str,
        decision: Option<bool>,
    ) -> Vec<Value> {
        use tokio_stream::StreamExt;

        let selected = client
            .post(format!("http://{app_addr}/api/workspace"))
            .json(&json!({ "path": workspace }))
            .send()
            .await
            .unwrap();
        assert_eq!(selected.status(), 200);
        let mode_response = client
            .post(format!("http://{app_addr}/api/permissions"))
            .json(&json!({ "mode": mode }))
            .send()
            .await
            .unwrap();
        assert_eq!(mode_response.status(), 200);

        let response = client
            .post(format!("http://{app_addr}/api/agent"))
            .json(&json!({
                "model": "terminal-model",
                "messages": [{"role": "user", "content": "run a command"}]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);

        let mut stream = Box::pin(response.bytes_stream());
        let mut buffer = String::new();
        let mut events = Vec::new();
        let mut finished = false;
        while !finished {
            let chunk = match stream.next().await {
                Some(Ok(chunk)) => chunk,
                _ => break,
            };
            buffer.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(position) = buffer.find('\n') {
                let line: String = buffer.drain(..=position).collect();
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                let event: Value =
                    serde_json::from_str(line).expect("agent event should be JSON");
                if event["type"] == "permission_request"
                    && let Some(approved) = decision
                {
                    let id = event["id"].as_str().unwrap().to_string();
                    let answered = client
                        .post(format!("http://{app_addr}/api/permissions/respond"))
                        .json(&json!({ "id": id, "approved": approved }))
                        .send()
                        .await
                        .unwrap();
                    assert_eq!(answered.status(), 200);
                }
                if event["type"] == "done" {
                    finished = true;
                }
                events.push(event);
            }
        }
        assert!(finished, "agent stream should end with a done event");
        events
    }

    #[tokio::test]
    async fn agent_runs_a_tool_then_answers() {
        let (ollama_addr, seen_requests, ollama_task) = spawn_mock_ollama().await;
        let (app_addr, app_task) = spawn_app(format!("http://{ollama_addr}")).await;
        let client = reqwest::Client::new();

        let response = client
            .post(format!("http://{app_addr}/api/agent"))
            .json(&json!({
                "model": "tool-model",
                "messages": [{"role": "user", "content": "what time is it?"}]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);

        let events = parse_events(&response.text().await.unwrap());
        let types: Vec<&str> = events
            .iter()
            .filter_map(|event| event["type"].as_str())
            .collect();
        assert!(types.contains(&"start"));
        assert!(types.contains(&"tool_call"));
        assert!(types.contains(&"tool_result"));
        assert_eq!(types.last(), Some(&"done"));

        let tool_result = events
            .iter()
            .find(|event| event["type"] == "tool_result")
            .unwrap();
        assert_eq!(tool_result["name"], "current_time");
        assert_eq!(tool_result["ok"], true);
        assert!(tool_result["result"].as_str().unwrap().contains("unix_seconds"));

        let done = events.last().unwrap();
        assert_eq!(done["reason"], "stop");
        assert_eq!(done["steps"], 2);
        assert_eq!(done["stats"]["tokens_per_second"], 50.0);

        // The second model turn must include the tool output in Ollama's format.
        let requests = seen_requests.lock().unwrap().clone();
        assert!(requests.iter().any(|request| {
            request.starts_with("POST /api/chat ") && request.contains("\"tools\":[")
        }));
        assert!(requests.iter().any(|request| {
            request.contains("\"role\":\"tool\"")
                && request.contains("\"tool_name\":\"current_time\"")
                && request.contains("unix_seconds")
        }));

        app_task.abort();
        ollama_task.abort();
    }

    #[tokio::test]
    async fn computer_use_endpoint_toggles_the_flag() {
        let (ollama_addr, _seen_requests, ollama_task) = spawn_mock_ollama().await;
        let (app_addr, app_task) =
            spawn_app_with_computer(format!("http://{ollama_addr}"), false, true).await;
        let client = reqwest::Client::new();

        let before: Value = client
            .get(format!("http://{app_addr}/api/computer-use"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(before["enabled"], false);

        let enabled: Value = client
            .post(format!("http://{app_addr}/api/computer-use"))
            .json(&json!({ "enabled": true }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(enabled["enabled"], true);

        let health: Value = client
            .get(format!("http://{app_addr}/api/health"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(health["computer_use"], true);

        app_task.abort();
        ollama_task.abort();
    }

    #[tokio::test]
    async fn computer_use_cannot_be_enabled_from_the_web_without_the_flag() {
        let (app_addr, app_task) =
            spawn_app_with_computer("http://127.0.0.1:1".to_string(), false, false).await;
        let client = reqwest::Client::new();

        let response = client
            .post(format!("http://{app_addr}/api/computer-use"))
            .json(&json!({ "enabled": true }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let body: Value = response.json().await.unwrap();
        assert!(body["error"].as_str().unwrap().contains("--computer-use"));

        let health: Value = client
            .get(format!("http://{app_addr}/api/health"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(health["computer_use"], false);
        assert_eq!(health["computer_use_allowed"], false);

        app_task.abort();
    }

    #[tokio::test]
    async fn computer_tools_need_the_flag_and_a_vision_model() {
        let (ollama_addr, seen_requests, ollama_task) = spawn_mock_ollama().await;
        let (app_addr, app_task) =
            spawn_app_with_computer(format!("http://{ollama_addr}"), true, true).await;
        let client = reqwest::Client::new();

        let response = client
            .post(format!("http://{app_addr}/api/agent"))
            .json(&json!({
                "model": "gemma3:4b-it-qat",
                "messages": [{"role": "user", "content": "look at the screen"}]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let _ = response.text().await.unwrap();

        let with_computer = seen_requests.lock().unwrap().clone();
        assert!(with_computer.iter().any(|request| {
            request.starts_with("POST /api/chat ")
                && request.contains("\"name\":\"screenshot\"")
                && request.contains("\"name\":\"mouse_move\"")
        }));

        // The same vision model gets no desktop tools when the flag is off.
        seen_requests.lock().unwrap().clear();
        let (plain_addr, plain_task) =
            spawn_app_with_computer(format!("http://{ollama_addr}"), false, true).await;
        let response = client
            .post(format!("http://{plain_addr}/api/agent"))
            .json(&json!({
                "model": "gemma3:4b-it-qat",
                "messages": [{"role": "user", "content": "look at the screen"}]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let _ = response.text().await.unwrap();
        let without_computer = seen_requests.lock().unwrap().clone();
        assert!(without_computer.iter().any(|request| {
            request.starts_with("POST /api/chat ")
                && !request.contains("\"name\":\"screenshot\"")
        }));

        app_task.abort();
        plain_task.abort();
        ollama_task.abort();
    }

    #[tokio::test]
    async fn agent_loads_workspace_agents_md_into_the_system_prompt() {
        let workspace = tempfile::tempdir().unwrap();
        std::fs::write(
            workspace.path().join("AGENTS.md"),
            "PROJECT_RULE_123: always run the tests before answering.\n",
        )
        .unwrap();
        let (ollama_addr, seen_requests, ollama_task) = spawn_mock_ollama().await;
        let (app_addr, app_task) = spawn_app(format!("http://{ollama_addr}")).await;
        let client = reqwest::Client::new();

        let selected = client
            .post(format!("http://{app_addr}/api/workspace"))
            .json(&json!({ "path": workspace.path() }))
            .send()
            .await
            .unwrap();
        assert_eq!(selected.status(), 200);

        let response = client
            .post(format!("http://{app_addr}/api/agent"))
            .json(&json!({
                "model": "tool-model",
                "messages": [
                    {"role": "system", "content": "Keep answers short."},
                    {"role": "user", "content": "what time is it?"}
                ]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let events = parse_events(&response.text().await.unwrap());
        assert_eq!(events.last().unwrap()["type"], "done");

        let requests = seen_requests.lock().unwrap().clone();
        assert!(requests.iter().any(|request| {
            request.starts_with("POST /api/chat ")
                && request.contains("PROJECT_RULE_123")
                && request.contains("# User system instructions")
                && request.contains("Keep answers short.")
        }));

        app_task.abort();
        ollama_task.abort();
    }

    #[tokio::test]
    async fn agent_reports_unknown_tools_to_the_model() {
        let (ollama_addr, _seen_requests, ollama_task) = spawn_mock_ollama().await;
        let (app_addr, app_task) = spawn_app(format!("http://{ollama_addr}")).await;
        let client = reqwest::Client::new();

        let response = client
            .post(format!("http://{app_addr}/api/agent"))
            .json(&json!({
                "model": "bad-tool-model",
                "messages": [{"role": "user", "content": "try a tool"}]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);

        let events = parse_events(&response.text().await.unwrap());
        let tool_result = events
            .iter()
            .find(|event| event["type"] == "tool_result")
            .unwrap();
        assert_eq!(tool_result["ok"], false);
        assert_eq!(tool_result["name"], "does_not_exist");
        assert!(
            tool_result["result"]
                .as_str()
                .unwrap()
                .contains("Unknown tool 'does_not_exist'")
        );
        assert_eq!(events.last().unwrap()["reason"], "stop");

        app_task.abort();
        ollama_task.abort();
    }

    #[tokio::test]
    async fn workspace_endpoint_controls_file_tools() {
        let workspace = tempfile::tempdir().unwrap();
        std::fs::write(workspace.path().join("hello.txt"), "hello world\nsecond line\n").unwrap();
        let (ollama_addr, seen_requests, ollama_task) = spawn_mock_ollama().await;
        let (app_addr, app_task) = spawn_app(format!("http://{ollama_addr}")).await;
        let client = reqwest::Client::new();

        // No workspace yet.
        let initial: Value = client
            .get(format!("http://{app_addr}/api/workspace"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(initial["workspace"].is_null());

        // Bad folder is rejected.
        let bad = client
            .post(format!("http://{app_addr}/api/workspace"))
            .json(&json!({ "path": "/definitely/not/a/workspace" }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad.status(), 400);

        // Select the folder; GET and health both report the canonical path.
        let selected: Value = client
            .post(format!("http://{app_addr}/api/workspace"))
            .json(&json!({ "path": workspace.path() }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let canonical = workspace.path().canonicalize().unwrap();
        assert_eq!(selected["workspace"], canonical.to_string_lossy().as_ref());

        let health: Value = client
            .get(format!("http://{app_addr}/api/health"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(health["workspace"], canonical.to_string_lossy().as_ref());

        // Agent can now call read_file in that folder.
        let response = client
            .post(format!("http://{app_addr}/api/agent"))
            .json(&json!({
                "model": "file-model",
                "messages": [{"role": "user", "content": "read hello.txt"}]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let events = parse_events(&response.text().await.unwrap());
        let tool_result = events
            .iter()
            .find(|event| event["type"] == "tool_result")
            .unwrap();
        assert_eq!(tool_result["name"], "read_file");
        assert_eq!(tool_result["ok"], true);
        assert!(tool_result["result"].as_str().unwrap().contains("1: hello world"));
        assert_eq!(events.last().unwrap()["reason"], "stop");

        let requests = seen_requests.lock().unwrap().clone();
        assert!(requests.iter().any(|request| {
            request.contains("\"name\":\"read_file\"") && request.contains("hello world")
        }));

        // Clearing the workspace removes file access.
        let cleared: Value = client
            .post(format!("http://{app_addr}/api/workspace"))
            .json(&json!({ "path": "" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(cleared["workspace"].is_null());

        app_task.abort();
        ollama_task.abort();
    }

    #[tokio::test]
    async fn workspace_enables_terminal_tool() {
        let workspace = tempfile::tempdir().unwrap();
        let (ollama_addr, seen_requests, ollama_task) = spawn_mock_ollama().await;
        let (app_addr, app_task) = spawn_app(format!("http://{ollama_addr}")).await;
        let client = reqwest::Client::new();

        let select = client
            .post(format!("http://{app_addr}/api/workspace"))
            .json(&json!({ "path": workspace.path() }))
            .send()
            .await
            .unwrap();
        assert_eq!(select.status(), 200);
        let mode = client
            .post(format!("http://{app_addr}/api/permissions"))
            .json(&json!({ "mode": "allow" }))
            .send()
            .await
            .unwrap();
        assert_eq!(mode.status(), 200);

        let response = client
            .post(format!("http://{app_addr}/api/agent"))
            .json(&json!({
                "model": "terminal-model",
                "messages": [{"role": "user", "content": "run a command"}]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let events = parse_events(&response.text().await.unwrap());
        let tool_result = events
            .iter()
            .find(|event| event["type"] == "tool_result")
            .unwrap();
        assert_eq!(tool_result["name"], "run_command");
        assert_eq!(tool_result["ok"], true);
        let result = tool_result["result"].as_str().unwrap();
        assert!(result.contains("exit_code: 0"));
        assert!(result.contains("terminal-ok"));
        assert_eq!(events.last().unwrap()["reason"], "stop");

        let requests = seen_requests.lock().unwrap().clone();
        assert!(requests.iter().any(|request| {
            request.contains("\"name\":\"run_command\"") && request.contains("terminal-ok")
        }));

        app_task.abort();
        ollama_task.abort();
    }

    #[tokio::test]
    async fn permission_modes_are_reported_and_validated() {
        let (ollama_addr, _seen_requests, ollama_task) = spawn_mock_ollama().await;
        let (app_addr, app_task) = spawn_app(format!("http://{ollama_addr}")).await;
        let client = reqwest::Client::new();

        let initial: Value = client
            .get(format!("http://{app_addr}/api/permissions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(initial["mode"], "ask");

        let health: Value = client
            .get(format!("http://{app_addr}/api/health"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(health["permission_mode"], "ask");

        let changed: Value = client
            .post(format!("http://{app_addr}/api/permissions"))
            .json(&json!({ "mode": "allow" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(changed["mode"], "allow");

        let bad = client
            .post(format!("http://{app_addr}/api/permissions"))
            .json(&json!({ "mode": "everything" }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad.status(), 400);

        let unknown = client
            .post(format!("http://{app_addr}/api/permissions/respond"))
            .json(&json!({ "id": "perm_missing", "approved": true }))
            .send()
            .await
            .unwrap();
        assert_eq!(unknown.status(), 404);

        app_task.abort();
        ollama_task.abort();
    }

    #[tokio::test]
    async fn terminal_permission_approval_runs_the_command() {
        let workspace = tempfile::tempdir().unwrap();
        let (ollama_addr, _seen_requests, ollama_task) = spawn_mock_ollama().await;
        let (app_addr, app_task) = spawn_app(format!("http://{ollama_addr}")).await;
        let client = reqwest::Client::new();

        let events =
            run_terminal_agent(&client, app_addr, workspace.path(), "ask", Some(true)).await;
        let request = events
            .iter()
            .find(|event| event["type"] == "permission_request")
            .expect("ask mode should emit a permission request");
        assert_eq!(request["tool"], "run_command");
        assert!(request["arguments"]["command"]
            .as_str()
            .unwrap()
            .contains("terminal-ok"));

        let tool_result = events
            .iter()
            .find(|event| event["type"] == "tool_result")
            .unwrap();
        assert_eq!(tool_result["ok"], true);
        assert!(tool_result["result"].as_str().unwrap().contains("terminal-ok"));
        assert_eq!(events.last().unwrap()["reason"], "stop");

        app_task.abort();
        ollama_task.abort();
    }

    #[tokio::test]
    async fn terminal_permission_denial_blocks_the_command() {
        let workspace = tempfile::tempdir().unwrap();
        let (ollama_addr, _seen_requests, ollama_task) = spawn_mock_ollama().await;
        let (app_addr, app_task) = spawn_app(format!("http://{ollama_addr}")).await;
        let client = reqwest::Client::new();

        let events =
            run_terminal_agent(&client, app_addr, workspace.path(), "ask", Some(false)).await;
        assert!(
            events
                .iter()
                .any(|event| event["type"] == "permission_request")
        );
        let tool_result = events
            .iter()
            .find(|event| event["type"] == "tool_result")
            .unwrap();
        assert_eq!(tool_result["ok"], false);
        let result = tool_result["result"].as_str().unwrap();
        assert!(result.contains("Permission denied"));
        assert!(!result.contains("exit_code: 0"));
        assert_eq!(events.last().unwrap()["reason"], "stop");

        app_task.abort();
        ollama_task.abort();
    }

    #[tokio::test]
    async fn read_only_mode_blocks_terminal_without_asking() {
        let workspace = tempfile::tempdir().unwrap();
        let (ollama_addr, _seen_requests, ollama_task) = spawn_mock_ollama().await;
        let (app_addr, app_task) = spawn_app(format!("http://{ollama_addr}")).await;
        let client = reqwest::Client::new();

        let events =
            run_terminal_agent(&client, app_addr, workspace.path(), "read-only", None).await;
        assert!(
            !events
                .iter()
                .any(|event| event["type"] == "permission_request")
        );
        let tool_result = events
            .iter()
            .find(|event| event["type"] == "tool_result")
            .unwrap();
        assert_eq!(tool_result["ok"], false);
        assert!(tool_result["result"]
            .as_str()
            .unwrap()
            .contains("read-only"));
        assert_eq!(events.last().unwrap()["reason"], "stop");

        app_task.abort();
        ollama_task.abort();
    }

    #[tokio::test]
    async fn agent_stops_at_max_steps() {
        let (ollama_addr, _seen_requests, ollama_task) = spawn_mock_ollama().await;
        let (app_addr, app_task) = spawn_app(format!("http://{ollama_addr}")).await;
        let client = reqwest::Client::new();

        let response = client
            .post(format!("http://{app_addr}/api/agent"))
            .json(&json!({
                "model": "loop-model",
                "messages": [{"role": "user", "content": "loop forever"}],
                "max_steps": 2
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);

        let events = parse_events(&response.text().await.unwrap());
        let tool_results = events
            .iter()
            .filter(|event| event["type"] == "tool_result")
            .count();
        assert_eq!(tool_results, 2);

        let done = events.last().unwrap();
        assert_eq!(done["type"], "done");
        assert_eq!(done["reason"], "max_steps");
        assert_eq!(done["steps"], 2);

        app_task.abort();
        ollama_task.abort();
    }
}
