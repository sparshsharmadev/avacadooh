(() => {
  const DEFAULT_MODEL = "gemma3:1b-it-qat";
  const MODEL_4B = "gemma3:4b-it-qat";
  const STORAGE_KEY = "avacadooh.state.v7";

  const DOWNLOADABLE_MODELS = [
    { id: "gemma3:1b-it-qat", label: "Gemma 3 1B", ramGb: 8, size: "1.0 GB", sizeGb: 1.0, supports_vision: false },
    { id: "deepseek-r1:1.5b", label: "DeepSeek-R1 1.5B", ramGb: 8, size: "1.1 GB", sizeGb: 1.1, supports_vision: false },
    { id: "qwen3:1.7b", label: "Qwen 3 1.7B", ramGb: 8, size: "1.4 GB", sizeGb: 1.4, supports_vision: false },
    { id: "qwen2.5-coder:3b", label: "Qwen 2.5 Coder 3B", ramGb: 8, size: "1.9 GB", sizeGb: 1.9, supports_vision: false },
    { id: "llama3.2:3b", label: "Llama 3.2 3B", ramGb: 8, size: "2.0 GB", sizeGb: 2.0, supports_vision: false },
    { id: "gemma3:4b-it-qat", label: "Gemma 3 4B", ramGb: 8, size: "4.0 GB", sizeGb: 4.0, supports_vision: true },
    { id: "mistral:7b", label: "Mistral 7B", ramGb: 16, size: "4.1 GB", sizeGb: 4.1, supports_vision: false },
    { id: "qwen2.5-coder:7b", label: "Qwen 2.5 Coder 7B", ramGb: 16, size: "4.7 GB", sizeGb: 4.7, supports_vision: false },
    { id: "llama3.1:8b", label: "Llama 3.1 8B", ramGb: 16, size: "4.9 GB", sizeGb: 4.9, supports_vision: false },
    { id: "deepseek-r1:8b", label: "DeepSeek-R1 8B", ramGb: 16, size: "4.9 GB", sizeGb: 4.9, supports_vision: false },
    { id: "qwen3:8b", label: "Qwen 3 8B", ramGb: 16, size: "5.2 GB", sizeGb: 5.2, supports_vision: false },
    { id: "gemma2:9b", label: "Gemma 2 9B", ramGb: 16, size: "5.4 GB", sizeGb: 5.4, supports_vision: false },
    { id: "gemma3:12b", label: "Gemma 3 12B", ramGb: 32, size: "8.1 GB", sizeGb: 8.1, supports_vision: true },
    { id: "qwen3:14b", label: "Qwen 3 14B", ramGb: 32, size: "9.3 GB", sizeGb: 9.3, supports_vision: false },
    { id: "gemma3:27b", label: "Gemma 3 27B", ramGb: 32, size: "17 GB", sizeGb: 17.0, supports_vision: true },
    { id: "qwen3:32b", label: "Qwen 3 32B", ramGb: 32, size: "20 GB", sizeGb: 20.0, supports_vision: false },
  ];

  let modelCatalog = {};
  const downloadState = new Map();
  let activeController = null;
  let modelActivity = null;
  let connection = "checking";
  let healthRequest = null;
  let pendingImages = [];
  let attachmentReads = 0;
  let permissionMode = "ask";
  let workspacePath = "";
  let computerUseEnabled = false;
  let computerUseAllowed = false;
  const drafts = new Map();
  let toastTimer = null;
  let closePromptEditor = null;
  let chatDialogTarget = null;

  let state = loadState();
  const modelFromCatalog = new URLSearchParams(window.location.search).get("model");
  if (modelFromCatalog) {
    getActiveChat().model = modelFromCatalog;
    saveState();
    const url = new URL(window.location.href);
    url.searchParams.delete("model");
    window.history.replaceState(window.history.state, "", url);
  }

  const els = {
    appShell: document.getElementById("appShell"),
    workspace: document.querySelector(".main"),
    sidebarBackdrop: document.getElementById("sidebarBackdrop"),
    collapseSidebarBtn: document.getElementById("collapseSidebarBtn"),
    openSidebarBtn: document.getElementById("openSidebarBtn"),
    newChatBtn: document.getElementById("newChatBtn"),
    clearChatBtn: document.getElementById("clearChatBtn"),
    freeRamBtn: document.getElementById("freeRamBtn"),
    popFreeRamBtn: document.getElementById("popFreeRamBtn"),
    modelPicker: document.getElementById("modelPicker"),
    modelTrigger: document.getElementById("modelTrigger"),
    modelOptions: document.getElementById("modelOptions"),
    selectedModel: document.getElementById("selectedModel"),
    selectedModelStatus: document.getElementById("selectedModelStatus"),
    modelNotice: document.getElementById("modelNotice"),
    modelNoticeText: document.getElementById("modelNoticeText"),
    recheckModelBtn: document.getElementById("recheckModelBtn"),
    tuneBtn: document.getElementById("tuneBtn"),
    tunePopover: document.getElementById("tunePopover"),
    tuneModelBadge: document.getElementById("tuneModelBadge"),
    thinkHarderSwitch: document.getElementById("thinkHarderSwitch"),
    ctx2kBtn: document.getElementById("ctx2kBtn"),
    ctx4kBtn: document.getElementById("ctx4kBtn"),
    themeToggleBtn: document.getElementById("themeToggleBtn"),
    themeIconSun: document.getElementById("themeIconSun"),
    themeIconMoon: document.getElementById("themeIconMoon"),
    chatList: document.getElementById("chatList"),
    chatDialog: document.getElementById("chatDialog"),
    chatDialogTitle: document.getElementById("chatDialogTitle"),
    chatDialogActions: document.getElementById("chatDialogActions"),
    renameChatBtn: document.getElementById("renameChatBtn"),
    pinChatBtn: document.getElementById("pinChatBtn"),
    exportChatBtn: document.getElementById("exportChatBtn"),
    deleteChatBtn: document.getElementById("deleteChatBtn"),
    renameChatForm: document.getElementById("renameChatForm"),
    chatTitleInput: document.getElementById("chatTitleInput"),
    cancelRenameBtn: document.getElementById("cancelRenameBtn"),
    historySearch: document.getElementById("historySearch"),
    jumpLatest: document.getElementById("jumpLatest"),
    visionIndicator: document.getElementById("visionIndicator"),
    agentToggleBtn: document.getElementById("agentToggleBtn"),
    workspaceIndicator: document.getElementById("workspaceIndicator"),
    computerKillBtn: document.getElementById("computerKillBtn"),
    computerUseSwitch: document.getElementById("computerUseSwitch"),
    computerUseStatus: document.getElementById("computerUseStatus"),
    systemPrompt: document.getElementById("systemPrompt"),
    serverUrlInput: document.getElementById("serverUrlInput"),
    workspaceInput: document.getElementById("workspaceInput"),
    workspaceSaveBtn: document.getElementById("workspaceSaveBtn"),
    workspaceStatus: document.getElementById("workspaceStatus"),
    permissionPills: document.getElementById("permissionPills"),
    statusDot: document.getElementById("statusDot"),
    statusText: document.getElementById("statusText"),
    canvas: document.getElementById("canvas"),
    cherryFloorPulse: document.getElementById("cherryFloorPulse"),
    cherryPulse: document.getElementById("cherryPulse"),
    messages: document.getElementById("messages"),
    quickChips: document.getElementById("quickChips"),
    emptyDownloadPanel: document.getElementById("emptyDownloadPanel"),
    emptyDownloadList: document.getElementById("emptyDownloadList"),
    emptyDownloadSub: document.getElementById("emptyDownloadSub"),
    toast: document.getElementById("toast"),
    attachmentBar: document.getElementById("attachmentBar"),
    chatForm: document.getElementById("chatForm"),
    composerWrap: document.getElementById("composerWrap"),
    dropBanner: document.getElementById("dropBanner"),
    imageInput: document.getElementById("imageInput"),
    attachBtn: document.getElementById("attachBtn"),
    promptInput: document.getElementById("promptInput"),
    sendBtn: document.getElementById("sendBtn"),
    stopBtn: document.getElementById("stopBtn"),
    perfStats: document.getElementById("perfStats"),
  };

  function createChat(model = DEFAULT_MODEL, agent = false) {
    return {
      id: `${Date.now()}-${Math.random().toString(16).slice(2, 8)}`,
      title: "New chat",
      model,
      agent,
      messages: [],
      updatedAt: Date.now(),
    };
  }

  let detectedBackend = { base: "", mode: "avacadooh" };
  let setupStatus = "";
  let managedOllama = false;
  let setupInProgress = false;
  let setupPollTimer = null;

  function getApiBase() {
    const custom = (state.serverUrl || "").trim().replace(/\/+$/, "");
    if (custom) return custom;
    if (detectedBackend.base) return detectedBackend.base;
    if (window.location.protocol === "capacitor:" || window.location.protocol === "file:") {
      return "http://10.0.2.2:7860";
    }
    return "";
  }

  function agentSupported() {
    return detectedBackend.mode === "avacadooh" && connection !== "disconnected";
  }

  function workspaceBaseName() {
    if (!workspacePath) return "";
    const parts = workspacePath.split(/[\\/]+/).filter(Boolean);
    return parts.at(-1) || workspacePath;
  }

  function updateAgentUI() {
    const chat = getActiveChat();
    const supported = agentSupported();
    const enabled = Boolean(chat.agent) && supported;
    els.agentToggleBtn.classList.toggle("active", enabled);
    els.agentToggleBtn.setAttribute("aria-pressed", String(Boolean(chat.agent)));
    els.agentToggleBtn.disabled = Boolean(activeController) || !supported;
    els.agentToggleBtn.title = supported
      ? "Agent mode can read, edit, and run commands in a workspace"
      : "Agent mode needs the Avacadooh server";

    els.workspaceIndicator.classList.toggle("hidden", !enabled);
    if (enabled) {
      els.workspaceIndicator.textContent = workspacePath ? workspaceBaseName() : "No workspace";
      els.workspaceIndicator.classList.toggle("warn", !workspacePath);
      els.workspaceIndicator.title = workspacePath
        ? `Agent workspace: ${workspacePath}`
        : "Set a workspace in Settings to enable file and terminal tools";
    }

    if (document.activeElement !== els.workspaceInput) els.workspaceInput.value = workspacePath;
    els.workspaceInput.disabled = Boolean(activeController) || !supported;
    els.workspaceSaveBtn.disabled = Boolean(activeController) || !supported;
    els.workspaceSaveBtn.classList.toggle("is-active", Boolean(workspacePath));
    els.workspaceStatus.textContent = workspacePath
      ? `Tools only see files under ${workspacePath}`
      : "No workspace selected — file and terminal tools are off";
    els.workspaceStatus.classList.toggle("warn", !workspacePath);

    for (const button of els.permissionPills.querySelectorAll(".tune-pill")) {
      button.classList.toggle("active", button.dataset.mode === permissionMode);
      button.disabled = Boolean(activeController) || !supported;
    }

    const vision = Boolean(modelCatalog[chat.model]?.supports_vision);
    els.computerUseSwitch.setAttribute("aria-checked", String(computerUseEnabled));
    els.computerUseSwitch.disabled = Boolean(activeController) || !supported || !computerUseAllowed;
    els.computerKillBtn.classList.toggle("hidden", !computerUseEnabled || !supported);
    els.computerUseStatus.classList.toggle("warn", computerUseEnabled && !vision);
    els.computerUseStatus.textContent = !supported
      ? "Needs the Avacadooh server"
      : !computerUseAllowed
        ? "Off — restart Avacadooh with --computer-use to allow it"
        : computerUseEnabled
          ? (vision
            ? "On — every action asks for approval unless permissions are Allow"
            : "On — choose a vision model so the agent can see screenshots")
          : "Off — screenshots and desktop input are disabled";
  }

  function setAgentMode(enabled) {
    if (activeController) return;
    if (enabled && !agentSupported()) {
      showToast("Agent mode needs the Avacadooh server");
      return;
    }
    const chat = getActiveChat();
    if (enabled && pendingImages.length) {
      showToast("Remove images before enabling Agent mode");
      return;
    }
    chat.agent = Boolean(enabled);
    saveState();
    updateModelUI();
    if (enabled) {
      if (!workspacePath) {
        showToast("Choose an agent workspace in Settings");
        els.tunePopover.classList.remove("hidden");
        els.tuneBtn.setAttribute("aria-expanded", "true");
        els.workspaceInput.focus();
      } else {
        showToast(`Agent mode on — ${workspaceBaseName()}`);
      }
    } else {
      showToast("Agent mode off");
    }
  }

  async function saveWorkspace() {
    if (activeController || !agentSupported()) return;
    const requested = els.workspaceInput.value.trim();
    els.workspaceSaveBtn.disabled = true;
    try {
      const res = await fetch(`${getApiBase()}/api/workspace`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ path: requested }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
      workspacePath = data.workspace || "";
      els.workspaceInput.value = workspacePath;
      showToast(workspacePath ? `Workspace: ${workspacePath}` : "Workspace cleared");
    } catch (err) {
      showToast(err.message || "Could not set workspace");
    } finally {
      updateModelUI();
    }
  }

  async function setComputerUse(enabled, fromKill = false) {
    if (!agentSupported()) {
      showToast("Computer use needs the Avacadooh server");
      return;
    }
    if (enabled && !computerUseAllowed) {
      showToast("Restart Avacadooh with --computer-use to allow it");
      return;
    }
    if (enabled && activeController) {
      showToast("Stop the current run before enabling computer use");
      return;
    }
    if (enabled && !modelCatalog[getActiveChat().model]?.supports_vision) {
      showToast("Choose a vision model before enabling computer use");
      return;
    }
    if (enabled && !window.confirm(
      "Enable experimental computer use? The agent can take screenshots and control the mouse and keyboard after you approve each action. Wayland may block some actions. Use the red kill switch to turn it off immediately."
    )) return;
    try {
      const res = await fetch(`${getApiBase()}/api/computer-use`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ enabled }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
      computerUseEnabled = data.enabled === true;
      showToast(fromKill ? "Computer use killed" : `Computer use ${computerUseEnabled ? "on" : "off"}`);
    } catch (err) {
      showToast(err.message || "Could not change computer use");
    } finally {
      updateAgentUI();
    }
  }

  async function setPermissionMode(mode) {
    if (activeController || !agentSupported() || mode === permissionMode) return;
    try {
      const res = await fetch(`${getApiBase()}/api/permissions`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ mode }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
      permissionMode = data.mode || mode;
      showToast(`Permissions: ${permissionMode}`);
    } catch (err) {
      showToast(err.message || "Could not change permissions");
    } finally {
      updateAgentUI();
    }
  }

  function formatBytes(bytes) {
    if (!bytes) return "—";
    const GB = 1_000_000_000;
    const MB = 1_000_000;
    if (bytes >= GB) return `${(bytes / GB).toFixed(1)} GB`;
    return `${Math.round(bytes / MB)} MB`;
  }

  function formatModelLabel(id) {
    const [baseName, tag] = String(id || "").split(":");
    const prettyBase = baseName
      .split(/[-_]+/)
      .filter(Boolean)
      .map((part) => (/^\d/.test(part) ? part : part.charAt(0).toUpperCase() + part.slice(1)))
      .join(" ");
    if (!tag || tag === "latest") return prettyBase || id;
    const cleanTag = tag.replace(/-it-qat$/i, "").toUpperCase();
    return `${prettyBase} ${cleanTag}`.trim();
  }

  function detectVisionSupport(id, details = {}) {
    const hay = `${id} ${details.family || ""} ${(details.families || []).join(" ")}`.toLowerCase();
    if (/(llava|moondream|bakllava|minicpm-v|qwen2\.?5-?vl|qwen2-vl|llama3\.2-vision|vision|vl)/.test(hay)) {
      return true;
    }
    if (hay.includes("gemma3") && !/(^|:)1b\b|270m/.test(hay)) {
      return true;
    }
    return false;
  }

  async function fetchWithTimeout(url, options = {}, timeoutMs = 1800) {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), timeoutMs);
    try {
      return await fetch(url, { ...options, signal: controller.signal });
    } finally {
      clearTimeout(timer);
    }
  }

  async function probeAvacadooh(base) {
    const res = await fetchWithTimeout(`${base}/api/health`, {}, 6000);
    if (!res.ok) throw new Error("Not Avacadooh");
    const ct = res.headers.get("content-type") || "";
    if (!ct.includes("application/json")) throw new Error("Not JSON");
    const data = await res.json();
    if (typeof data.ollama_reachable !== "boolean") throw new Error("Invalid health payload");
    return { base, mode: "avacadooh", data };
  }

  async function probeOllama(base) {
    const tagsRes = await fetchWithTimeout(`${base}/api/tags`);
    if (!tagsRes.ok) throw new Error("Not Ollama");
    const tagsData = await tagsRes.json();
    if (!Array.isArray(tagsData.models)) throw new Error("Invalid tags payload");

    let loadedNames = [];
    try {
      const psRes = await fetchWithTimeout(`${base}/api/ps`);
      if (psRes.ok) {
        const psData = await psRes.json();
        if (Array.isArray(psData.models)) {
          loadedNames = psData.models.map((m) => m.name).filter(Boolean);
        }
      }
    } catch {
      // /api/ps is best-effort
    }

    const loadedSet = new Set(loadedNames);
    const models = tagsData.models
      .filter((m) => m.name)
      .map((m) => {
        const details = m.details || {};
        return {
          id: m.name,
          label: formatModelLabel(m.name),
          size: formatBytes(m.size || 0),
          size_bytes: m.size || 0,
          family: details.family || "",
          parameter_size: details.parameter_size || "",
          quantization: details.quantization_level || "",
          supports_vision: detectVisionSupport(m.name, details),
          installed: true,
          loaded: loadedSet.has(m.name),
        };
      });

    return {
      base,
      mode: "ollama",
      data: {
        ollama_reachable: true,
        models,
        loaded_models: loadedNames,
      },
    };
  }

  function loadState() {
    try {
      const raw =
        localStorage.getItem(STORAGE_KEY) ||
        localStorage.getItem("avacadooh.state.v6") ||
        localStorage.getItem("avacadooh.state.v5");
      if (raw) {
        const parsed = JSON.parse(raw);
        if (Array.isArray(parsed.chats) && parsed.chats.length > 0) {
          return {
            activeChatId: parsed.activeChatId || parsed.chats[0].id,
            systemPrompt: parsed.systemPrompt || "",
            serverUrl: parsed.serverUrl || "",
            numCtx: Number(parsed.numCtx) || 2048,
            theme: parsed.theme === "beige" ? "beige" : "black",
            chats: parsed.chats,
          };
        }
      }
    } catch {
      // Ignore corrupt storage.
    }
    const initial = createChat(DEFAULT_MODEL);
    return {
      activeChatId: initial.id,
      systemPrompt: "",
      serverUrl: "",
      numCtx: 2048,
      theme: "black",
      chats: [initial],
    };
  }

  function saveState() {
    try {
      // Screenshot previews are useful live but too large for localStorage.
      localStorage.setItem(STORAGE_KEY, JSON.stringify(state, (key, value) =>
        key === "screenshot" ? undefined : value));
    } catch {
      // Ignore quota exceeded.
    }
  }

  function getActiveChat() {
    let chat = state.chats.find((c) => c.id === state.activeChatId);
    if (!chat) {
      chat = state.chats[0] || createChat(DEFAULT_MODEL);
      state.activeChatId = chat.id;
    }
    return chat;
  }

  function applyTheme() {
    const theme = state.theme === "beige" ? "beige" : "black";
    document.documentElement.setAttribute("data-theme", theme);
    els.themeIconSun.classList.toggle("hidden", theme === "beige");
    els.themeIconMoon.classList.toggle("hidden", theme === "black");
  }

  function showToast(msg) {
    els.toast.textContent = msg;
    els.toast.classList.remove("hidden");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      els.toast.classList.add("hidden");
    }, 2200);
  }

  function escapeHtml(str) {
    return str
      .replaceAll("&", "&amp;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;")
      .replaceAll('"', "&quot;")
      .replaceAll("'", "&#39;");
  }

  function renderInline(text) {
    return escapeHtml(text).split(/(\x60[^\x60]+\x60)/g).map((part, index) => {
      if (index % 2) return "<code>" + part.slice(1, -1) + "</code>";
      return part.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
        .replace(/\*([^*]+)\*/g, "<em>$1</em>");
    }).join("");
  }

  function tableCells(line) {
    const text = line.trim();
    const cells = [];
    let cell = "";
    let fence = 0;
    let pipeCount = 0;

    for (let i = 0; i < text.length; i += 1) {
      const char = text[i];
      if (char === "\\" && text[i + 1] === "|") {
        cell += "|";
        i += 1;
      } else if (char === "\x60") {
        const ticks = text.slice(i).match(/^\x60+/)[0];
        if (!fence) fence = ticks.length;
        else if (fence === ticks.length) fence = 0;
        cell += ticks;
        i += ticks.length - 1;
      } else if (char === "|" && !fence) {
        if (i !== 0) cells.push(cell.trim());
        cell = "";
        pipeCount += 1;
      } else {
        cell += char;
      }
    }

    if (cell.trim() || !text.endsWith("|")) cells.push(cell.trim());
    return pipeCount ? cells : [];
  }

  function renderTable(lines) {
    if (lines.length < 2) return "";
    const header = tableCells(lines[0]);
    const separators = tableCells(lines[1]);
    if (!header.length || header.length !== separators.length ||
        !separators.every((cell) => /^:?-+:?$/.test(cell))) return "";

    const alignments = separators.map((cell) => {
      if (cell.endsWith(":")) return cell.startsWith(":") ? "center" : "right";
      return "left";
    });
    const row = (cells, tag) => "<tr>" + header.map((_, index) =>
      '<' + tag + ' class="table-' + alignments[index] + '"' + (tag === "th" ? ' scope="col"' : "") +
      ">" + renderInline(cells[index] || "") + "</" + tag + ">"
    ).join("") + "</tr>";

    const body = [];
    let nextLine = 2;
    for (; nextLine < lines.length; nextLine += 1) {
      const cells = tableCells(lines[nextLine]);
      if (!cells.length) break;
      body.push(row(cells, "td"));
    }

    return '<div class="table-scroll" tabindex="0" role="region" aria-label="Response table">' +
      "<table><thead>" + row(header, "th") + "</thead><tbody>" + body.join("") + "</tbody></table></div>" +
      (nextLine < lines.length ? "<p>" + lines.slice(nextLine).map(renderInline).join("<br>") + "</p>" : "");
  }

  function renderMarkdown(rawText) {
    if (!rawText) {
      return `<div class="typing-dots" aria-label="Generating"><span></span><span></span><span></span></div>`;
    }
    const parts = rawText.replace(/\r\n?/g, "\n").split(/```/);
    const htmlChunks = [];

    for (let i = 0; i < parts.length; i += 1) {
      if (i % 2 === 1) {
        const lines = parts[i].split("\n");
        const info = lines[0].trim();
        const lang = /^[\w+.#-]+(?:\s+.*)?$/.test(info) ? info.split(/\s/)[0] : "";
        const code = (lines.length > 1 && (!info || lang) ? lines.slice(1) : lines).join("\n");
        htmlChunks.push(
          `<div class="code-block">
            <div class="code-header">
              <span class="code-label"><span aria-hidden="true">&lt;/&gt;</span> ${escapeHtml(lang || "Code")}</span>
              <button class="copy-code-btn" type="button" aria-label="Copy code">Copy</button>
            </div>
            <pre tabindex="0" aria-label="${escapeHtml(lang || "Code")} block"><code>${escapeHtml(code)}</code></pre>
          </div>`
        );
      } else {
        const blocks = parts[i].trim().split(/\n{2,}/);
        for (const block of blocks) {
          if (!block.trim()) continue;
          const lines = block.split("\n");
          const table = renderTable(lines);

          if (table) {
            htmlChunks.push(table);
          } else if (lines.length === 1 && /^#{1,3}\s+/.test(lines[0])) {
            const level = lines[0].match(/^(#{1,3})/)[1].length;
            const text = lines[0].replace(/^#{1,3}\s+/, "");
            htmlChunks.push(`<h${level}>${renderInline(text)}</h${level}>`);
          } else if (lines.every((l) => /^\s*[-*]\s+/.test(l))) {
            const items = lines
              .map((l) => `<li>${renderInline(l.replace(/^\s*[-*]\s+/, ""))}</li>`)
              .join("");
            htmlChunks.push(`<ul>${items}</ul>`);
          } else if (lines.every((l) => /^\s*\d+\.\s+/.test(l))) {
            const items = lines
              .map((l) => `<li>${renderInline(l.replace(/^\s*\d+\.\s+/, ""))}</li>`)
              .join("");
            htmlChunks.push(`<ol>${items}</ol>`);
          } else if (lines.every((l) => /^\s*>\s?/.test(l))) {
            const quote = lines.map((l) => renderInline(l.replace(/^\s*>\s?/, ""))).join("<br>");
            htmlChunks.push(`<blockquote>${quote}</blockquote>`);
          } else {
            htmlChunks.push(`<p>${lines.map(renderInline).join("<br>")}</p>`);
          }
        }
      }
    }
    return htmlChunks.join("");
  }

  function updateComposerHasText() {
    const has = Boolean(els.promptInput.value.trim()) || pendingImages.length > 0;
    const agentOn = Boolean(getActiveChat().agent) && agentSupported();
    els.chatForm.classList.toggle("has-draft", els.promptInput.value.length > 0);
    els.sendBtn.disabled = !has || Boolean(activeController) || attachmentReads > 0;
    els.attachBtn.disabled = Boolean(activeController) || attachmentReads > 0 || agentOn;
    els.visionIndicator.classList.toggle("hidden", pendingImages.length === 0);
  }

  function modelLabel(modelId) {
    if (!modelId) return "Assistant";
    return modelCatalog[modelId]?.label || formatModelLabel(modelId) || modelId;
  }

  function findVisionModelId() {
    if (modelCatalog[MODEL_4B]?.supports_vision) return MODEL_4B;
    const match = Object.values(modelCatalog).find((m) => m.supports_vision);
    return match ? match.id : MODEL_4B;
  }

  function sortedInstalledModels() {
    return Object.values(modelCatalog).sort((a, b) => (a.size_bytes || 0) - (b.size_bytes || 0));
  }

  function findLightModelId() {
    const installed = sortedInstalledModels();
    if (!installed.length) return "";
    if (modelCatalog[DEFAULT_MODEL]) return DEFAULT_MODEL;
    return installed[0].id;
  }

  function updateModelUI() {
    const chat = getActiveChat();
    const fallbackId = findLightModelId();
    const modelId = modelCatalog[chat.model] ? chat.model : fallbackId;
    if (modelId) chat.model = modelId;
    const meta = modelId ? modelCatalog[modelId] : null;

    const modelName = meta
      ? (meta.label || modelId)
      : (setupInProgress ? "Setting up…" : (connection === "online" || managedOllama) ? "No models" : connection === "checking" ? "Checking…" : "Connect Ollama");
    els.tuneModelBadge.textContent = modelName;
    els.selectedModel.textContent = modelName;
    els.modelTrigger.setAttribute("aria-label", "Select model, " + modelName);
    renderModelOptions();
    renderEmptyDownloadPanel();
    renderModelStatus();
    els.thinkHarderSwitch.setAttribute("aria-checked", String(Boolean(modelId && modelId !== fallbackId && Object.keys(modelCatalog).length > 1)));

    const ctx = state.numCtx || 2048;
    els.ctx2kBtn.classList.toggle("active", ctx === 2048);
    els.ctx4kBtn.classList.toggle("active", ctx === 4096);

    const agentOn = Boolean(chat.agent) && agentSupported();
    els.promptInput.placeholder = agentOn
      ? (workspacePath
        ? `Ask ${modelName} to inspect or edit ${workspaceBaseName()}…`
        : "Ask the agent — set a workspace in Settings")
      : !meta
        ? ((connection === "online" || managedOllama) ? "Download a model below to start chatting" : "Connect Ollama to start chatting")
        : meta.supports_vision
          ? `Ask ${modelName} (or drop an image)`
          : `Ask ${modelName} anything`;

    if (meta && !meta.supports_vision && pendingImages.length > 0) {
      pendingImages = [];
      renderAttachments();
    }
    updateComposerHasText();
    updateAgentUI();
  }

  function renderSidebar() {
    const query = els.historySearch.value.trim().toLocaleLowerCase();
    const sorted = [...state.chats].sort((a, b) =>
      Number(Boolean(b.pinned)) - Number(Boolean(a.pinned)) || b.updatedAt - a.updatedAt
    );
    const today = new Date();
    today.setHours(0, 0, 0, 0);
    const yesterday = new Date(today);
    yesterday.setDate(today.getDate() - 1);
    els.chatList.replaceChildren();

    let previousGroup;
    for (const chat of sorted) {
      const draft = drafts.get(chat.id);
      if (!chat.messages.length && !chat.pinned && !chat.customTitle &&
          !draft?.text.trim() && !draft?.images.length) continue;
      const title = chat.title || "New chat";
      if (query && !title.toLocaleLowerCase().includes(query) &&
          !chat.messages.some((msg) => msg.content?.toLocaleLowerCase().includes(query))) continue;

      const group = chat.pinned ? "Pinned" : chat.updatedAt >= today ? "Today" :
        chat.updatedAt >= yesterday ? "Yesterday" : "Earlier";
      if (group !== previousGroup) {
        const heading = document.createElement("h2");
        heading.className = "history-heading";
        heading.textContent = group;
        els.chatList.appendChild(heading);
        previousGroup = group;
      }

      const row = document.createElement("div");
      const active = chat.id === state.activeChatId;
      row.className = active ? "chat-row active" : "chat-row";

      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "chat-item";
      btn.title = title;
      if (active) btn.setAttribute("aria-current", "true");

      const titleSpan = document.createElement("span");
      titleSpan.className = "chat-item-title";
      titleSpan.textContent = title;
      btn.innerHTML = '<svg class="rail-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M19 11.5a7 7 0 0 1-7 7 8 8 0 0 1-2.8-.5L5 19l1.1-3.7A7 7 0 1 1 19 11.5Z"/></svg>';
      btn.appendChild(titleSpan);
      btn.addEventListener("click", () => openChat(chat));

      const more = document.createElement("button");
      more.type = "button";
      more.className = "chat-more";
      more.dataset.chatId = chat.id;
      more.innerHTML = '<svg class="rail-icon" viewBox="0 0 24 24" aria-hidden="true"><circle cx="5" cy="12" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/></svg>';
      more.title = "Conversation options";
      more.setAttribute("aria-label", "Options for " + title);
      more.setAttribute("aria-haspopup", "dialog");
      more.addEventListener("click", () => openChatOptions(chat));
      row.append(btn, more);
      els.chatList.appendChild(row);
    }
    if (!els.chatList.childElementCount) {
      const empty = document.createElement("p");
      empty.className = "history-empty";
      empty.textContent = query ? "No matching chats" : "No conversations yet";
      els.chatList.appendChild(empty);
    }
  }

  function openChatOptions(chat) {
    chatDialogTarget = chat;
    els.chatDialogTitle.textContent = chat.title;
    els.pinChatBtn.textContent = chat.pinned ? "Unpin conversation" : "Pin conversation";
    els.exportChatBtn.disabled = !chat.messages.length;
    els.deleteChatBtn.disabled = Boolean(activeController);
    els.renameChatForm.classList.add("hidden");
    els.chatDialogActions.classList.remove("hidden");
    els.chatDialog.showModal();
    els.renameChatBtn.focus();
  }

  function downloadMarkdown(title, markdown) {
    const name = title.replace(/[<>:"/\\|?*\u0000-\u001f]+/g, "-").replace(/[. ]+$/, "") || "Avacadooh";
    const url = URL.createObjectURL(new Blob([markdown], { type: "text/markdown;charset=utf-8" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = name + ".md";
    document.body.append(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  function conversationMarkdown(chat) {
    const turns = chat.messages.map((msg) => {
      const speaker = msg.role === "user" ? "You" : modelLabel(msg.model);
      const parts = ["## " + speaker];
      if (msg.content) parts.push(msg.content);
      const previews = (msg.imagePreviews || []).filter((src) =>
        /^data:image\/(?:png|jpeg|webp|gif);base64,[\w+/=]+$/.test(src)
      );
      if (previews.length) {
        parts.push(previews.map((src, index) => "![Attached image " + (index + 1) + "](" + src + ")").join("\n"));
      } else if (msg.images?.length) {
        parts.push("_Images were attached to this message._");
      }
      if (Array.isArray(msg.agentItems) && msg.agentItems.length > 0) {
        const actions = msg.agentItems.map((item) => {
          const summary = agentArgumentSummary(item.tool || item.name, item.arguments);
          if (item.kind === "permission") {
            return `- Permission for \`${item.tool}\`${summary ? `: ${summary}` : ""} — ${item.status}`;
          }
          const status = item.status === "ok" ? "done" : item.status || "running";
          return `- Tool \`${item.name}\`${summary ? `: ${summary}` : ""} — ${status}`;
        });
        parts.push(actions.join("\n"));
      }
      if (msg.stopped) parts.push("_Generation stopped._");
      if (msg.error) parts.push("Error: " + msg.error);
      return parts.join("\n\n");
    });
    return ["# " + chat.title, ...turns].join("\n\n") + "\n";
  }

  els.renameChatBtn.addEventListener("click", () => {
    els.chatTitleInput.value = chatDialogTarget.title;
    els.chatDialogActions.classList.add("hidden");
    els.renameChatForm.classList.remove("hidden");
    els.chatTitleInput.select();
    els.chatTitleInput.focus();
  });
  els.cancelRenameBtn.addEventListener("click", () => {
    els.renameChatForm.classList.add("hidden");
    els.chatDialogActions.classList.remove("hidden");
    els.renameChatBtn.focus();
  });
  els.renameChatForm.addEventListener("submit", (event) => {
    event.preventDefault();
    const title = els.chatTitleInput.value.trim();
    if (!title || !chatDialogTarget) return;
    chatDialogTarget.title = title;
    chatDialogTarget.customTitle = true;
    saveState();
    renderSidebar();
    els.chatDialog.close();
  });
  els.pinChatBtn.addEventListener("click", () => {
    chatDialogTarget.pinned = !chatDialogTarget.pinned;
    saveState();
    renderSidebar();
    els.chatDialog.close();
  });
  els.exportChatBtn.addEventListener("click", () => {
    downloadMarkdown(chatDialogTarget.title, conversationMarkdown(chatDialogTarget));
    els.chatDialog.close();
  });
  els.deleteChatBtn.addEventListener("click", () => {
    if (activeController) return;
    deleteChat(chatDialogTarget.id);
    els.chatDialog.close();
  });
  els.chatDialog.addEventListener("close", () => {
    const id = chatDialogTarget?.id;
    chatDialogTarget = null;
    const original = [...els.chatList.querySelectorAll(".chat-more")].find((button) => button.dataset.chatId === id);
    (original || els.historySearch).focus();
  });

  function openChat(chat) {
    if (activeController) return;
    const current = getActiveChat();
    if (chat.id !== current.id) {
      drafts.set(current.id, { text: els.promptInput.value, images: pendingImages });
      state.activeChatId = chat.id;
      const draft = drafts.get(chat.id);
      els.promptInput.value = draft?.text || "";
      pendingImages = draft?.images || [];
      resizePrompt();
      renderAttachments();
      saveState();
      renderAll();
    }
    const sidebarWasOpen = els.appShell.classList.contains("mobile-open");
    if (sidebarWasOpen) {
      setMobileSidebar(false);
      els.openSidebarBtn.focus();
    }
    else if (!window.matchMedia("(pointer: coarse)").matches) els.promptInput.focus({ preventScroll: true });
  }

  function renderMessages() {
    closePromptEditor?.(false);
    const chat = getActiveChat();
    const isEmpty = chat.messages.length === 0;
    els.canvas.classList.toggle("is-empty", isEmpty);
    els.messages.replaceChildren();

    chat.messages.forEach((msg, index) => {
      els.messages.appendChild(createMessageElement(chat, msg, index));
    });
    scrollToBottom();
  }

  function createMessageElement(chat, msg, index) {
    const turn = document.createElement("div");
    turn.className = `turn ${msg.role}`;

    if (msg.role === "user") {
      const pill = document.createElement("div");
      pill.className = "user-pill";

      if (Array.isArray(msg.imagePreviews) && msg.imagePreviews.length > 0) {
        const imgWrap = document.createElement("div");
        imgWrap.className = "msg-images";
        for (const src of msg.imagePreviews) {
          const img = document.createElement("img");
          img.src = src;
          img.alt = "Attached image";
          imgWrap.appendChild(img);
        }
        pill.appendChild(imgWrap);
      }

      const textDiv = document.createElement("div");
      textDiv.className = "user-text";
      textDiv.textContent = msg.content;
      pill.appendChild(textDiv);

      const actions = document.createElement("div");
      actions.className = "user-actions";
      const edit = createTurnAction("Edit", "M5 19h4l10-10-4-4L5 15v4Zm8-12 4 4", () => {
        openPromptEditor(chat, index, pill, textDiv, actions, edit);
      });
      edit.setAttribute("aria-label", "Edit prompt");
      actions.append(edit);
      if (index === chat.messages.length - 1 && !activeController) {
        actions.append(createRepeatAction(chat, msg, true));
      }
      turn.append(pill, actions);
      return turn;
    }

    const prose = document.createElement("div");
    prose.className = "assistant-prose";
    turn.appendChild(prose);
    renderResponse(turn, chat, msg, false);
    return turn;
  }

  function createTurnAction(label, path, onClick) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "turn-action";
    button.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${path}"/></svg>`;
    button.append(label);
    button.disabled = Boolean(activeController);
    button.addEventListener("click", onClick);
    return button;
  }

  function createRepeatAction(chat, msg, retry) {
    const button = createTurnAction(retry ? "Retry" : "Regenerate", "M20 10a8 8 0 1 0-2.1 7.5M20 5v5h-5", () => {
      repeatReply(chat, msg);
    });
    button.classList.add("repeat-reply");
    return button;
  }

  function openPromptEditor(chat, index, pill, textDiv, actions, trigger) {
    if (activeController) return;
    closePromptEditor?.(false);

    const original = chat.messages[index];
    const branching = index < chat.messages.findLastIndex((msg) => msg.role === "user");
    const form = document.createElement("form");
    form.className = "prompt-editor";
    const input = document.createElement("textarea");
    input.setAttribute("aria-label", "Revised prompt");
    input.rows = 3;
    input.value = original.content;

    const buttons = document.createElement("div");
    buttons.className = "editor-actions";
    const cancel = document.createElement("button");
    cancel.type = "button";
    cancel.className = "turn-action";
    cancel.textContent = "Cancel";
    const submit = document.createElement("button");
    submit.type = "submit";
    submit.className = "turn-action editor-submit";
    submit.textContent = branching ? "Send in new chat" : "Save and resend";
    const updateSubmit = () => {
      const text = input.value.trim();
      submit.disabled = !text || text === original.content.trim();
    };
    updateSubmit();
    input.addEventListener("input", updateSubmit);

    if (branching) {
      const note = document.createElement("small");
      note.className = "editor-note";
      note.textContent = "Edits to earlier prompts start a new conversation.";
      form.append(input, note);
    } else {
      form.appendChild(input);
    }
    buttons.append(cancel, submit);
    form.append(buttons);
    pill.append(form);
    textDiv.hidden = true;
    actions.hidden = true;
    pill.classList.add("is-editing");

    closePromptEditor = (restoreFocus = true) => {
      form.remove();
      textDiv.hidden = false;
      actions.hidden = false;
      pill.classList.remove("is-editing");
      closePromptEditor = null;
      if (restoreFocus) trigger.focus();
    };

    cancel.addEventListener("click", () => closePromptEditor());
    form.addEventListener("keydown", (event) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        closePromptEditor();
      }
    });
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      if (submit.disabled || activeController) return;
      const revised = { ...original, content: input.value.trim() };
      const priorReply = chat.messages[index + 1];
      const model = replyModel(chat, revised, priorReply);
      closePromptEditor(false);

      if (branching) {
        const branch = createChat(model, Boolean(chat.agent));
        branch.messages = [...chat.messages.slice(0, index), revised];
        branch.title = promptTitle(revised.content);
        state.chats.push(branch);
        els.historySearch.value = "";
        openChat(branch);
        requestReply(branch, model);
      } else {
        chat.messages.splice(index, chat.messages.length - index, revised);
        if (index === 0 && !chat.customTitle) chat.title = promptTitle(revised.content);
        renderMessages();
        requestReply(chat, model);
      }
      els.stopBtn.focus({ preventScroll: true });
    });
    input.focus();
    input.setSelectionRange(input.value.length, input.value.length);
  }

  function latestReplyNeedsRetry(msg) {
    return msg.stopped || Boolean(msg.error) || !msg.content?.trim() ||
      msg.content.startsWith("**Error:**") || msg.content.includes("\n\n**Error:**");
  }

  function agentArgumentSummary(name, args) {
    if (!args || typeof args !== "object" || Array.isArray(args)) return "";
    let text = "";
    if (name === "run_command") {
      text = String(args.command || "");
      if (args.timeout_secs) text += `  (${args.timeout_secs}s timeout)`;
    } else if (name === "screenshot") {
      text = "full screen";
    } else if (name === "mouse_move" || name === "mouse_click") {
      text = `(${args.x}, ${args.y})`;
      if (name === "mouse_click") text += ` ${args.button || "left"} click`;
      if (args.count && args.count !== 1) text += ` ×${args.count}`;
    } else if (name === "type_text") {
      text = `"${String(args.text || "")}"`;
    } else if (name === "key_press") {
      text = String(args.keys || "");
    } else if (name === "scroll") {
      text = `${args.amount ?? 3} step(s)`;
    } else if (name === "glob") {
      text = `${args.pattern || "*"} in ${args.path || "."}`;
    } else if (name === "grep") {
      text = `${args.pattern || ""} in ${args.path || "."}`;
    } else if (typeof args.path === "string") {
      text = args.path + (args.pattern ? ` — ${args.pattern}` : "");
    } else {
      text = Object.entries(args).map(([key, value]) => `${key}: ${String(value)}`).join(", ");
    }
    return text.length > 240 ? `${text.slice(0, 237)}…` : text;
  }

  function agentToolStatusLabel(item) {
    if (item.status === "ok") return "Done";
    if (item.status === "failed") return "Failed";
    if (item.status === "cancelled") return "Cancelled";
    return "Running";
  }

  function createToolCard(item) {
    const card = document.createElement("div");
    card.className = `agent-card tool-card ${item.status || "running"}`;
    const head = document.createElement("div");
    head.className = "agent-card-head";
    const icon = document.createElement("span");
    icon.className = "agent-tool-icon";
    icon.textContent = ">";
    const name = document.createElement("strong");
    name.textContent = item.name || "tool";
    const status = document.createElement("span");
    status.className = "agent-card-status";
    status.textContent = agentToolStatusLabel(item);
    head.append(icon, name, status);

    const summaryText = agentArgumentSummary(item.name, item.arguments);
    const summary = document.createElement("code");
    summary.className = "agent-card-args";
    summary.textContent = summaryText || "No arguments";
    card.append(head, summary);

    if (typeof item.screenshot === "string" && /^[A-Za-z0-9+/=]+$/.test(item.screenshot)) {
      const shot = document.createElement("img");
      shot.className = "agent-card-shot";
      shot.src = `data:image/png;base64,${item.screenshot}`;
      shot.alt = "Screenshot seen by the agent";
      shot.loading = "lazy";
      card.appendChild(shot);
    }

    if (item.result) {
      const details = document.createElement("details");
      details.className = "agent-card-output";
      details.open = item.status === "failed";
      const label = document.createElement("summary");
      label.textContent = item.truncated ? "Output (truncated)" : "Output";
      const pre = document.createElement("pre");
      pre.textContent = item.result;
      details.append(label, pre);
      card.appendChild(details);
    }
    return card;
  }

  function renderAgentActivity(container, msg) {
    const items = Array.isArray(msg.agentItems) ? msg.agentItems : [];
    container.replaceChildren();
    container.classList.toggle("hidden", items.length === 0);
    for (const item of items) {
      if (item.kind === "permission") {
        container.appendChild(createPermissionCard(item, msg, container));
      } else {
        container.appendChild(createToolCard(item));
      }
    }
  }

  function createPermissionCard(item, msg, container) {
    const card = document.createElement("div");
    card.className = `agent-card permission-card ${item.status || "pending"}`;
    const head = document.createElement("div");
    head.className = "agent-card-head";
    const title = document.createElement("strong");
    title.textContent = item.status?.startsWith("sending")
      ? "Sending decision…"
      : item.status === "approved"
        ? "Permission approved"
        : item.status === "denied"
          ? "Permission denied"
          : item.status === "expired" || item.status === "cancelled"
            ? "Permission request closed"
            : "Permission needed";
    const name = document.createElement("span");
    name.className = "agent-card-status";
    name.textContent = item.tool || "tool";
    head.append(title, name);

    const detail = document.createElement("code");
    detail.className = "agent-card-args";
    detail.textContent = agentArgumentSummary(item.tool, item.arguments) || "No arguments";
    card.append(head, detail);

    if (item.status === "pending") {
      const actions = document.createElement("div");
      actions.className = "permission-actions";
      const allow = document.createElement("button");
      allow.type = "button";
      allow.className = "permission-btn allow";
      allow.textContent = "Allow";
      const deny = document.createElement("button");
      deny.type = "button";
      deny.className = "permission-btn deny";
      deny.textContent = "Deny";
      allow.addEventListener("click", () => respondToPermission(item, true, msg, container));
      deny.addEventListener("click", () => respondToPermission(item, false, msg, container));
      actions.append(allow, deny);
      card.appendChild(actions);
    } else if (item.error) {
      const note = document.createElement("span");
      note.className = "permission-note warn";
      note.textContent = item.error;
      card.appendChild(note);
    }
    return card;
  }

  async function respondToPermission(item, approved, msg, container) {
    if (item.status !== "pending") return;
    item.status = approved ? "sending-approve" : "sending-deny";
    item.error = "";
    renderAgentActivity(container, msg);
    try {
      const res = await fetch(`${getApiBase()}/api/permissions/respond`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ id: item.id, approved }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
      item.status = approved ? "approved" : "denied";
    } catch (err) {
      item.status = "pending";
      item.error = err.message || "Could not send the decision";
      showToast(item.error);
    }
    renderAgentActivity(container, msg);
  }

  function renderResponse(turn, chat, msg, streaming) {
    const prose = turn.querySelector(".assistant-prose");
    const fallback = msg.agent
      ? (msg.stopped ? "_Agent stopped._" : "_The agent finished without a final answer._")
      : (msg.stopped ? "_Stopped before the first token._" : "_Response interrupted._");
    prose.innerHTML = msg.content || !msg.error ? renderMarkdown(msg.content || (streaming ? "" : fallback)) : "";
    if (streaming) return;

    if (msg.error) {
      const error = document.createElement("p");
      error.className = "response-error";
      error.textContent = msg.error;
      prose.appendChild(error);
    }

    if (Array.isArray(msg.agentItems) && msg.agentItems.length > 0) {
      let activity = turn.querySelector(".agent-activity");
      if (!activity) {
        activity = document.createElement("div");
        activity.className = "agent-activity";
        turn.insertBefore(activity, prose);
      }
      renderAgentActivity(activity, msg);
    }

    const metaBar = document.createElement("div");
    metaBar.className = "turn-meta-bar";

    if (msg.content) {
      const copyBtn = document.createElement("button");
      copyBtn.type = "button";
      copyBtn.className = "copy-msg-btn";
      copyBtn.textContent = "Copy";
      copyBtn.addEventListener("click", async () => {
        try {
          await navigator.clipboard.writeText(msg.content);
          copyBtn.textContent = "Copied";
          setTimeout(() => { copyBtn.textContent = "Copy"; }, 1400);
        } catch {
          copyBtn.textContent = "Failed";
        }
      });
      const download = createTurnAction("Export", "M12 4v11m-4-4 4 4 4-4M5 16v4h14v-4", () => {
        downloadMarkdown(chat.title + " - reply", msg.content + "\n");
      });
      download.setAttribute("aria-label", "Export response as Markdown");
      metaBar.append(copyBtn, download);
    }

    if (chat.messages.at(-1) === msg) {
      metaBar.append(createRepeatAction(chat, msg, latestReplyNeedsRetry(msg)));
    }

    const info = document.createElement("span");
    const model = modelLabel(msg.model);
    const reason = msg.agentReason === "max_steps" ? "Step limit" : "";
    info.textContent = [model, msg.stats, reason, msg.stopped ? "Stopped" : ""].filter(Boolean).join(" · ");
    metaBar.appendChild(info);
    turn.appendChild(metaBar);
  }

  function renderAttachments() {
    els.attachmentBar.innerHTML = "";
    if (pendingImages.length === 0) {
      els.attachmentBar.classList.add("hidden");
      updateComposerHasText();
      return;
    }
    els.attachmentBar.classList.remove("hidden");

    pendingImages.forEach((img, idx) => {
      const thumb = document.createElement("div");
      thumb.className = "attach-thumb";

      const imageEl = document.createElement("img");
      imageEl.src = img.dataUrl;
      imageEl.alt = img.name;

      const rm = document.createElement("button");
      rm.type = "button";
      rm.className = "attach-remove";
      rm.textContent = "×";
      rm.setAttribute("aria-label", `Remove ${img.name || "image"}`);
      rm.addEventListener("click", () => {
        pendingImages.splice(idx, 1);
        renderAttachments();
      });

      thumb.append(imageEl, rm);
      els.attachmentBar.appendChild(thumb);
    });
    updateComposerHasText();
  }

  function renderAll() {
    els.perfStats.textContent = "";
    applyTheme();
    updateModelUI();
    renderSidebar();
    renderMessages();
    els.systemPrompt.value = state.systemPrompt;
    els.serverUrlInput.value = state.serverUrl || "";
  }

  function isNearLatest() {
    const thread = els.messages;
    return thread.scrollHeight - thread.scrollTop - thread.clientHeight <= 48;
  }

  function updateJumpLatest() {
    els.jumpLatest.classList.toggle("hidden", els.canvas.classList.contains("is-empty") || isNearLatest());
  }

  function scrollToBottom() {
    els.messages.scrollTop = els.messages.scrollHeight;
    updateJumpLatest();
  }

  function resizePrompt() {
    updateComposerHasText();
    els.promptInput.style.height = "auto";
    if (els.promptInput.value) {
      els.promptInput.style.height = `${els.promptInput.scrollHeight}px`;
    }
  }

  function closePopovers() {
    els.tunePopover.classList.add("hidden");
    els.tuneBtn.setAttribute("aria-expanded", "false");
  }

  function deleteChat(chatId) {
    if (activeController) return;
    const deletedActive = state.activeChatId === chatId;
    drafts.delete(chatId);
    state.chats = state.chats.filter((c) => c.id !== chatId);
    if (state.chats.length === 0) {
      const fresh = createChat(DEFAULT_MODEL);
      state.chats.push(fresh);
      state.activeChatId = fresh.id;
    } else if (state.activeChatId === chatId) {
      state.activeChatId = state.chats[0].id;
    }
    if (deletedActive) {
      const draft = drafts.get(state.activeChatId);
      els.promptInput.value = draft?.text || "";
      pendingImages = draft?.images || [];
      resizePrompt();
      renderAttachments();
    }
    saveState();
    renderAll();
  }

  function setStreamingUI(streaming) {
    els.sendBtn.classList.toggle("hidden", streaming);
    els.stopBtn.classList.toggle("hidden", !streaming);
    els.modelTrigger.disabled = streaming;
    els.newChatBtn.disabled = streaming;
    els.attachBtn.disabled = streaming;
    els.thinkHarderSwitch.disabled = streaming;
    for (const button of els.messages.querySelectorAll(".turn-action")) button.disabled = streaming;
    updateAgentUI();
    renderModelOptions();
    updateComposerHasText();
  }

  async function unloadModelById(modelId) {
    if (detectedBackend.mode === "ollama") {
      await fetch(`${getApiBase()}/api/generate`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ model: modelId, prompt: "", stream: false, keep_alive: 0 }),
      });
      return;
    }
    await fetch(`${getApiBase()}/api/unload`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ model: modelId }),
    });
  }

  async function unloadOtherModel(targetModelId) {
    const others = Object.values(modelCatalog).filter((m) => m.loaded && m.id !== targetModelId);
    if (!others.length) return;
    try {
      for (const other of others) {
        await unloadModelById(other.id);
      }
      await checkHealth();
    } catch {
      // Best-effort unload.
    }
  }

  function selectModel(modelId) {
    if (activeController) return;
    const chat = getActiveChat();
    if (!modelCatalog[modelId]?.supports_vision && pendingImages.length) {
      showToast(`Remove images to switch to ${modelLabel(modelId)}`);
      return;
    }
    closePopovers();
    if (chat.model === modelId) return;
    chat.model = modelId;
    saveState();
    updateModelUI();
    unloadOtherModel(modelId);
  }

  function modelStatus(modelId) {
    if (!modelId) {
      if (setupInProgress) return "Setting up…";
      if (connection === "checking") return "Checking…";
      return connection === "online" ? "No models" : "Offline";
    }
    if (modelActivity?.modelId === modelId) return modelActivity.phase;
    if (connection === "checking") return "Checking…";
    if (connection !== "online") return "Offline";
    const model = modelCatalog[modelId];
    if (!model) return "Not installed";
    if (model.loaded) return "In memory";
    if (model.installed === false) return "Not installed";
    return "Ready";
  }

  async function loadModelIntoRam(modelId) {
    if (!modelId) return;
    modelActivity = { modelId, phase: "Loading…" };
    renderModelStatus();
    try {
      if (detectedBackend.mode === "browser" && window.AvacadoohBrowserAI) {
        await window.AvacadoohBrowserAI.loadModel(modelId, (text) => {
          modelActivity = { modelId, phase: text };
          renderModelStatus();
        });
      } else {
        if (detectedBackend.mode === "ollama") await unloadOtherModel(modelId);
        await window.AvacadoohModels.load(getApiBase(), detectedBackend.mode, modelId, state.numCtx);
      }
    } finally {
      modelActivity = null;
    }
  }

  async function downloadAndLoadModel(modelId) {
    if (downloadState.size || (connection !== "online" && !managedOllama)) return;
    const chat = getActiveChat();
    downloadState.set(modelId, "Starting…");
    renderModelOptions();
    renderEmptyDownloadPanel();
    if (managedOllama && connection !== "online") await checkHealth();

    try {
      if (detectedBackend.mode === "browser" && window.AvacadoohBrowserAI) {
        await window.AvacadoohBrowserAI.loadModel(modelId, (label) => {
          downloadState.set(modelId, label);
          renderModelOptions();
          renderEmptyDownloadPanel();
        });
        await checkHealth();
        chat.model = modelId;
        saveState();
        showToast(`${modelCatalog[modelId]?.label || modelId} ready in browser`);
        setModelPicker(false, true);
        return;
      }

      await window.AvacadoohModels.pull(getApiBase(), modelId, (label) => {
        downloadState.set(modelId, label);
        renderModelOptions();
        renderEmptyDownloadPanel();
      });

      downloadState.set(modelId, "Loading…");
      renderModelOptions();
      renderEmptyDownloadPanel();

      await loadModelIntoRam(modelId);
      chat.model = modelId;
      saveState();
      await checkHealth();
      showToast(`${modelCatalog[modelId]?.label || modelId} ready in memory`);
      setModelPicker(false, true);
    } catch (err) {
      showToast(err.message || "Download failed");
    } finally {
      downloadState.delete(modelId);
      await checkHealth();
    }
  }

  function createDownloadButton(model) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "model-download-btn";
    const activeProgress = downloadState.get(model.id);
    btn.textContent = activeProgress || "Download";
    btn.disabled = downloadState.size > 0 || (connection !== "online" && !managedOllama);
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      downloadAndLoadModel(model.id);
    });
    return btn;
  }

  function renderEmptyDownloadPanel() {
    if (!els.emptyDownloadPanel || !els.emptyDownloadList) return;
    const installed = sortedInstalledModels();
    const shouldShow = (connection === "online" || managedOllama) && installed.length === 0;
    els.emptyDownloadPanel.classList.toggle("hidden", !shouldShow);
    if (!shouldShow) return;
    els.emptyDownloadSub.textContent = managedOllama && connection !== "online" && setupStatus !== "ready"
      ? (setupStatus || "Starting Ollama…")
      : "Choose a model to download and start chatting.";

    const catalogSource = (detectedBackend.mode === "browser" && window.AvacadoohBrowserAI)
      ? window.AvacadoohBrowserAI.MODELS
      : DOWNLOADABLE_MODELS;
    els.emptyDownloadList.innerHTML = "";
    for (const model of catalogSource) {
      const card = document.createElement("div");
      card.className = "empty-download-card";
      const left = document.createElement("div");
      const title = document.createElement("strong");
      title.textContent = model.label;
      const desc = document.createElement("small");
      desc.textContent = `${model.ramGb} GB+ RAM · ${model.size}${model.supports_vision ? " · Vision" : ""}`;
      left.append(title, desc);
      card.append(left, createDownloadButton(model));
      els.emptyDownloadList.appendChild(card);
    }
  }

  function renderModelOptions() {
    if (!els.modelOptions) return;
    const activeId = getActiveChat().model || findLightModelId();
    els.modelOptions.innerHTML = "";

    const installed = sortedInstalledModels();
    if (installed.length > 0) {
      for (const model of installed) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "model-option";
        btn.setAttribute("aria-pressed", String(model.id === activeId));
        btn.disabled = Boolean(activeController) || (!model.supports_vision && pendingImages.length > 0);

        const left = document.createElement("span");
        const title = document.createElement("strong");
        title.textContent = model.label || model.id;
        const desc = document.createElement("small");
        const caps = [
          model.parameter_size || null,
          model.supports_vision ? "Vision" : "Text",
          model.size || null,
        ]
          .filter(Boolean)
          .join(" · ");
        desc.textContent = caps;
        left.append(title, desc);

        const stateSpan = document.createElement("span");
        stateSpan.className = "model-option-state";
        stateSpan.textContent = modelStatus(model.id);

        btn.append(left, stateSpan);
        btn.addEventListener("click", () => {
          selectModel(model.id);
          setModelPicker(false, true);
        });
        els.modelOptions.appendChild(btn);
      }
    } else {
      const emptyNote = document.createElement("div");
      emptyNote.className = "model-section-label";
      emptyNote.textContent = connection === "online"
        ? "No local models installed"
        : "Not connected to Ollama";
      els.modelOptions.appendChild(emptyNote);
    }

    const manageLink = document.createElement("a");
    manageLink.className = "model-manage-link";
    manageLink.href = "/models.html";
    manageLink.innerHTML = "<span>Browse &amp; download models</span><span>→</span>";
    els.modelOptions.appendChild(manageLink);
  }

  function renderModelStatus() {
    const modelId = getActiveChat().model || findLightModelId();
    const status = modelStatus(modelId);
    els.selectedModelStatus.textContent = status;
    els.selectedModelStatus.classList.toggle("needs-attention", status === "Offline" || status === "Not installed");

    let notice = "";
    if (connection === "offline" && setupStatus && setupStatus !== "ready") {
      notice = setupStatus;
    } else if (connection === "offline") {
      notice = "Ollama is offline. Start Ollama (ollama serve), then check again.";
    } else if (connection === "disconnected") {
      const isHostedWeb = window.location.protocol.startsWith("http") &&
        window.location.hostname !== "127.0.0.1" &&
        window.location.hostname !== "localhost";
      notice = isHostedWeb
        ? `No local server found. Run the Avacadooh app or start Ollama with: OLLAMA_ORIGINS=${window.location.origin} ollama serve`
        : "Could not check Ollama. Try checking the connection again.";
    } else if (status === "Not installed") {
      notice = "Download a model to start chatting.";
    }
    if (els.modelNoticeText.textContent !== notice) els.modelNoticeText.textContent = notice;
    els.modelNotice.classList.toggle("hidden", !notice);
  }

  function checkHealth() {
    if (!healthRequest) {
      els.recheckModelBtn.disabled = true;
      healthRequest = refreshHealth().finally(() => {
        healthRequest = null;
        els.recheckModelBtn.disabled = false;
      });
    }
    return healthRequest;
  }

  async function resolveBackend() {
    const custom = (state.serverUrl || "").trim().replace(/\/+$/, "");
    if (custom) {
      try {
        return await probeAvacadooh(custom);
      } catch {
        return await probeOllama(custom);
      }
    }

    const candidates = [];
    const isLocalHost = window.location.hostname === "127.0.0.1" || window.location.hostname === "localhost";
    if (isLocalHost && window.location.protocol.startsWith("http")) {
      candidates.push({ base: "", kind: "avacadooh" });
    }
    if (window.location.protocol === "capacitor:" || window.location.protocol === "file:") {
      candidates.push({ base: "http://10.0.2.2:7860", kind: "avacadooh" });
    }
    candidates.push(
      { base: "http://127.0.0.1:7860", kind: "avacadooh" },
      { base: "http://localhost:7860", kind: "avacadooh" },
      { base: "http://127.0.0.1:11434", kind: "ollama" },
      { base: "http://localhost:11434", kind: "ollama" },
    );

    for (const candidate of candidates) {
      try {
        return candidate.kind === "avacadooh"
          ? await probeAvacadooh(candidate.base)
          : await probeOllama(candidate.base);
      } catch {
        // Try next candidate
      }
    }

    if (window.AvacadoohBrowserAI && await window.AvacadoohBrowserAI.isSupported()) {
      const cached = await window.AvacadoohBrowserAI.listCachedModels();
      const loadedId = window.AvacadoohBrowserAI.getLoadedModelId();
      return {
        base: "browser",
        mode: "browser",
        data: {
          ollama_reachable: true,
          models: cached,
          loaded_models: loadedId ? [loadedId] : [],
        },
      };
    }

    throw new Error("No local backend or WebGPU found");
  }

  async function refreshHealth() {
    let loadedNames = [];
    try {
      const resolved = await resolveBackend();
      detectedBackend = { base: resolved.base, mode: resolved.mode };
      const data = resolved.data;
      setupStatus = data.setup_status || "";
      managedOllama = data.managed_ollama === true;
      setupInProgress = data.setup_in_progress === true;
      workspacePath = typeof data.workspace === "string" ? data.workspace : "";
      if (["read-only", "ask", "allow"].includes(data.permission_mode)) {
        permissionMode = data.permission_mode;
      }
      computerUseEnabled = data.computer_use === true;
      computerUseAllowed = data.computer_use_allowed === true;
      connection = data.ollama_reachable ? "online" : "offline";
      clearTimeout(setupPollTimer);
      if (connection === "offline" && (setupInProgress || (managedOllama && downloadState.size))) {
        setupPollTimer = setTimeout(() => checkHealth(), 2000);
      }
      if (Array.isArray(data.models) && data.models.length > 0) {
        const nextCatalog = {};
        for (const model of data.models) {
          nextCatalog[model.id] = model;
        }
        modelCatalog = nextCatalog;
      } else if (connection === "online") {
        modelCatalog = {};
      }
      if (connection === "online" && Array.isArray(data.loaded_models)) {
        loadedNames = data.loaded_models;
      }
    } catch {
      connection = "disconnected";
      managedOllama = false;
      setupInProgress = false;
      modelCatalog = {};
      computerUseEnabled = false;
      computerUseAllowed = false;
    }

    const online = connection === "online";
    els.statusDot.className = online ? "status-dot ok" : "status-dot err";
    const status = online
      ? (loadedNames.length
        ? loadedNames.map((name) => modelLabel(name)).join(", ") + " loaded"
        : (detectedBackend.mode === "browser" ? "Browser AI" : "Ready"))
      : connection === "offline"
        ? (setupInProgress ? "Setting up…" : "Offline")
        : "Disconnected";
    if (els.statusText.textContent !== status) els.statusText.textContent = status;
    els.freeRamBtn.classList.toggle("hidden", !loadedNames.length);
    updateModelUI();
  }

  function responseErrorMessage(error, modelId) {
    if (/Could not reach Ollama/i.test(error)) {
      return "Could not reach Ollama. Start Ollama (ollama serve), then retry.";
    }
    if (/model.+(?:not found|not installed)/i.test(error)) {
      return modelCatalog[modelId].label + " is not installed. Run ollama pull " + modelId + ", then retry.";
    }
    return error;
  }

  async function unloadAllModels() {
    if (activeController) return;
    try {
      if (detectedBackend.mode === "browser" && window.AvacadoohBrowserAI) {
        await window.AvacadoohBrowserAI.unload();
      } else if (detectedBackend.mode === "ollama") {
        const loaded = Object.values(modelCatalog).filter((m) => m.loaded);
        for (const m of loaded) {
          await unloadModelById(m.id);
        }
      } else {
        await fetch(`${getApiBase()}/api/unload`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({}),
        });
      }
      showToast("RAM freed");
      await checkHealth();
    } catch {
      showToast("Could not unload");
    }
  }

  function promptTitle(text) {
    const title = text.trim().replace(/\s+/g, " ") || "Image chat";
    return title.slice(0, 38) + (title.length > 38 ? "…" : "");
  }

  function replyModel(chat, prompt, previousReply) {
    if (prompt.images?.length) return MODEL_4B;
    return previousReply?.model || chat.model || DEFAULT_MODEL;
  }

  function repeatReply(chat, msg) {
    if (activeController || getActiveChat() !== chat || chat.messages.at(-1) !== msg) return;
    closePromptEditor?.(false);

    const prompt = msg.role === "user" ? msg : chat.messages.at(-2);
    if (prompt?.role !== "user") return;
    const model = replyModel(chat, prompt, msg.role === "assistant" ? msg : null);
    if (msg.role === "assistant") {
      chat.messages.pop();
      els.messages.lastElementChild.remove();
    }
    requestReply(chat, model);
    els.stopBtn.focus({ preventScroll: true });
  }

  function sendMessage() {
    const text = els.promptInput.value.trim();
    if ((!text && pendingImages.length === 0) || activeController || attachmentReads > 0) return;
    const sendHadFocus = document.activeElement === els.sendBtn;
    closePromptEditor?.(false);

    const chat = getActiveChat();
    if (!chat.messages.length && !chat.customTitle) chat.title = promptTitle(text);
    const userMsg = {
      role: "user",
      content: text || "Describe this image.",
      images: pendingImages.map((img) => img.base64),
      imagePreviews: pendingImages.map((img) => img.dataUrl),
    };

    chat.messages.push(userMsg);
    els.promptInput.value = "";
    pendingImages = [];
    drafts.delete(chat.id);
    resizePrompt();
    renderAttachments();
    els.canvas.classList.remove("is-empty");
    els.messages.append(createMessageElement(chat, userMsg, chat.messages.length - 1));
    requestReply(chat, replyModel(chat, userMsg), sendHadFocus);
  }

  async function requestReply(chat, modelId, focusStop = false) {
    if (chat.agent) {
      await requestAgentReply(chat, modelId, focusStop);
      return;
    }
    activeController = new AbortController();
    const isWarm = connection === "online" && Boolean(modelCatalog[modelId]?.loaded);
    modelActivity = { modelId, phase: isWarm ? "Generating…" : "Loading…" };
    renderModelStatus();
    chat.updatedAt = Date.now();
    saveState();

    const assistantMsg = {
      role: "assistant",
      model: modelId,
      content: "",
      stats: "",
    };
    const responseTurn = document.createElement("div");
    responseTurn.className = "turn assistant";
    const prose = document.createElement("div");
    prose.className = "assistant-prose";
    responseTurn.appendChild(prose);
    renderResponse(responseTurn, chat, assistantMsg, true);
    for (const button of els.messages.querySelectorAll(".repeat-reply")) button.remove();
    els.messages.append(responseTurn);
    renderSidebar();
    scrollToBottom();

    const apiMessages = [];
    if (state.systemPrompt.trim()) {
      apiMessages.push({ role: "system", content: state.systemPrompt.trim() });
    }
    for (const m of chat.messages) {
      if (m.role === "assistant" && latestReplyNeedsRetry(m)) continue;
      const entry = { role: m.role, content: m.content };
      if (Array.isArray(m.images) && m.images.length > 0 && modelId === MODEL_4B) {
        entry.images = m.images;
      }
      apiMessages.push(entry);
    }

    setStreamingUI(true);
    if (focusStop) els.stopBtn.focus({ preventScroll: true });
    const label = modelLabel(modelId);
    els.perfStats.textContent = isWarm ? "Generating…" : `Loading ${label}…`;

    let renderFrame = 0;
    const updateResponse = (streaming) => {
      const follow = isNearLatest();
      renderResponse(responseTurn, chat, assistantMsg, streaming);
      if (follow) scrollToBottom();
      else updateJumpLatest();
    };
    const scheduleRender = () => {
      if (renderFrame) return;
      renderFrame = requestAnimationFrame(() => {
        renderFrame = 0;
        updateResponse(true);
      });
    };

    try {
      let lastChunk = null;
      if (detectedBackend.mode === "browser" && window.AvacadoohBrowserAI) {
        lastChunk = await window.AvacadoohBrowserAI.streamChat(modelId, apiMessages, {
          signal: activeController.signal,
          onLoadProgress: (text) => {
            modelActivity.phase = text;
            els.perfStats.textContent = text;
            renderModelStatus();
          },
          onToken: (delta) => {
            assistantMsg.content += delta;
            if (modelActivity.phase !== "Generating…") {
              modelActivity.phase = "Generating…";
              els.perfStats.textContent = "Generating…";
              renderModelStatus();
            }
            scheduleRender();
          },
        });
      } else {
        if (detectedBackend.mode === "ollama") {
          await unloadOtherModel(modelId);
        }
        const payload = {
          model: modelId,
          messages: apiMessages,
          options: {
            num_ctx: state.numCtx || 2048,
            num_thread: 4,
          },
        };
        if (detectedBackend.mode === "ollama") {
          payload.stream = true;
          payload.keep_alive = "5m";
        }
        const res = await fetch(`${getApiBase()}/api/chat`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(payload),
          signal: activeController.signal,
        });

        if (!res.ok || !res.body) {
          const errData = await res.json().catch(() => ({ error: `HTTP ${res.status}` }));
          throw new Error(errData.error || `Request failed (${res.status})`);
        }

        const reader = res.body.getReader();
        const decoder = new TextDecoder();
        let buffer = "";
        const consumeLine = (line) => {
          if (!line.trim()) return;
          const parsed = JSON.parse(line);
          if (parsed.error) throw new Error(parsed.error);
          lastChunk = parsed;
          if (parsed.message?.content) {
            assistantMsg.content += parsed.message.content;
            if (modelActivity.phase !== "Generating…") {
              modelActivity.phase = "Generating…";
              els.perfStats.textContent = "Generating…";
              renderModelStatus();
            }
            scheduleRender();
          }
        };

        while (true) {
          const { done, value } = await reader.read();
          if (done) break;

          buffer += decoder.decode(value, { stream: true });
          const lines = buffer.split("\n");
          buffer = lines.pop() || "";

          lines.forEach(consumeLine);
        }
        consumeLine(buffer + decoder.decode());
      }

      if (lastChunk && lastChunk.eval_count && lastChunk.eval_duration) {
        const tokPerSec = lastChunk.eval_count / (lastChunk.eval_duration / 1e9);
        assistantMsg.stats = `${tokPerSec.toFixed(1)} tok/s`;
      }
      if (!assistantMsg.content.trim()) throw new Error(`${modelLabel(modelId)} returned no text.`);
      els.perfStats.textContent = "";
    } catch (err) {
      if (err.name === "AbortError") {
        assistantMsg.stopped = true;
        els.perfStats.textContent = "Stopped";
      } else {
        assistantMsg.error = responseErrorMessage(err.message, modelId);
        els.perfStats.textContent = "Response failed";
      }
    } finally {
      cancelAnimationFrame(renderFrame);
      const stopHadFocus = document.activeElement === els.stopBtn;
      activeController = null;
      modelActivity = null;
      setStreamingUI(false);
      renderModelStatus();
      if (stopHadFocus && !window.matchMedia("(pointer: coarse)").matches) {
        els.promptInput.focus({ preventScroll: true });
      }
      chat.messages.push(assistantMsg);
      chat.updatedAt = Date.now();
      saveState();
      updateResponse(false);
      renderSidebar();
      checkHealth();
    }
  }

  async function requestAgentReply(chat, modelId, focusStop = false) {
    if (!agentSupported()) {
      showToast("Agent mode needs the Avacadooh server");
      return;
    }
    activeController = new AbortController();
    const isWarm = connection === "online" && Boolean(modelCatalog[modelId]?.loaded);
    modelActivity = { modelId, phase: isWarm ? "Thinking…" : "Loading…" };
    renderModelStatus();
    chat.updatedAt = Date.now();
    saveState();

    const assistantMsg = {
      role: "assistant",
      model: modelId,
      content: "",
      stats: "",
      agent: true,
      agentSteps: 0,
      agentReason: "",
      agentItems: [],
    };
    const responseTurn = document.createElement("div");
    responseTurn.className = "turn assistant agent-turn";
    const activity = document.createElement("div");
    activity.className = "agent-activity hidden";
    const prose = document.createElement("div");
    prose.className = "assistant-prose";
    responseTurn.append(activity, prose);
    renderResponse(responseTurn, chat, assistantMsg, true);
    for (const button of els.messages.querySelectorAll(".repeat-reply")) button.remove();
    els.messages.append(responseTurn);
    renderSidebar();
    scrollToBottom();

    const apiMessages = [];
    if (state.systemPrompt.trim()) {
      apiMessages.push({ role: "system", content: state.systemPrompt.trim() });
    }
    for (const m of chat.messages) {
      if (m.role === "assistant" && latestReplyNeedsRetry(m)) continue;
      const entry = { role: m.role, content: m.content };
      if (Array.isArray(m.images) && m.images.length > 0 && modelId === MODEL_4B) {
        entry.images = m.images;
      }
      apiMessages.push(entry);
    }

    setStreamingUI(true);
    if (focusStop) els.stopBtn.focus({ preventScroll: true });
    const label = modelLabel(modelId);
    els.perfStats.textContent = isWarm ? "Thinking…" : `Loading ${label}…`;

    let renderFrame = 0;
    const updateResponse = (streaming) => {
      const follow = isNearLatest();
      renderResponse(responseTurn, chat, assistantMsg, streaming);
      if (follow) scrollToBottom();
      else updateJumpLatest();
    };
    const scheduleRender = () => {
      if (renderFrame) return;
      renderFrame = requestAnimationFrame(() => {
        renderFrame = 0;
        updateResponse(true);
      });
    };
    const setPhase = (text) => {
      if (modelActivity && modelActivity.phase === text) return;
      if (modelActivity) modelActivity.phase = text;
      els.perfStats.textContent = text;
      renderModelStatus();
    };
    const updateActivity = () => {
      const follow = isNearLatest();
      renderAgentActivity(activity, assistantMsg);
      if (follow) scrollToBottom();
      else updateJumpLatest();
    };

    let sawDone = false;
    let doneEvent = null;
    try {
      if (detectedBackend.mode === "ollama") {
        await unloadOtherModel(modelId);
      }
      const payload = {
        model: modelId,
        messages: apiMessages,
        options: {
          num_ctx: state.numCtx || 2048,
          num_thread: 4,
        },
      };
      const res = await fetch(`${getApiBase()}/api/agent`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
        signal: activeController.signal,
      });

      if (!res.ok || !res.body) {
        const errData = await res.json().catch(() => ({ error: `HTTP ${res.status}` }));
        throw new Error(errData.error || `Request failed (${res.status})`);
      }

      const reader = res.body.getReader();
      const decoder = new TextDecoder();
      let buffer = "";
      const consumeLine = (line) => {
        if (!line.trim()) return;
        const event = JSON.parse(line);
        switch (event.type) {
          case "start":
            assistantMsg.agentSteps = event.max_steps || 0;
            setPhase("Thinking…");
            break;
          case "assistant":
            if (event.content) {
              assistantMsg.content += event.content;
              setPhase("Generating…");
              scheduleRender();
            }
            break;
          case "tool_call":
            assistantMsg.agentItems.push({
              kind: "tool",
              id: event.id,
              name: event.name,
              arguments: event.arguments,
              status: "running",
              result: "",
              truncated: false,
            });
            setPhase(`Running ${event.name}…`);
            updateActivity();
            break;
          case "permission_request":
            assistantMsg.agentItems.push({
              kind: "permission",
              id: event.id,
              tool: event.tool,
              arguments: event.arguments,
              status: "pending",
            });
            setPhase("Waiting for approval…");
            updateActivity();
            break;
          case "tool_result": {
            const tool = assistantMsg.agentItems.find((item) =>
              item.kind === "tool" && item.id === event.id);
            if (tool) {
              tool.status = event.ok ? "ok" : "failed";
              tool.result = event.result || "";
              tool.truncated = Boolean(event.truncated);
              tool.screenshot = typeof event.screenshot === "string" ? event.screenshot : "";
            }
            setPhase("Thinking…");
            updateActivity();
            break;
          }
          case "done":
            sawDone = true;
            doneEvent = event;
            assistantMsg.agentSteps = event.steps || assistantMsg.agentSteps;
            assistantMsg.agentReason = event.reason || "";
            for (const item of assistantMsg.agentItems) {
              if (item.kind === "permission" && item.status === "pending") item.status = "expired";
            }
            updateActivity();
            break;
          case "error":
            throw new Error(event.message || "Agent run failed");
          default:
            break;
        }
      };

      while (true) {
        const { done, value } = await reader.read();
        if (done) break;

        buffer += decoder.decode(value, { stream: true });
        const lines = buffer.split("\n");
        buffer = lines.pop() || "";

        lines.forEach(consumeLine);
      }
      consumeLine(buffer + decoder.decode());

      if (!sawDone) throw new Error("Agent stream ended before the run finished.");
      if (doneEvent?.stats?.tokens_per_second) {
        const rate = Number(doneEvent.stats.tokens_per_second);
        if (Number.isFinite(rate)) assistantMsg.stats = `${rate.toFixed(1)} tok/s`;
      }
      if (!assistantMsg.content.trim() && assistantMsg.agentItems.length === 0) {
        throw new Error(`${label} returned no text.`);
      }
      els.perfStats.textContent = "";
    } catch (err) {
      if (err.name === "AbortError") {
        assistantMsg.stopped = true;
        els.perfStats.textContent = "Stopped";
      } else {
        assistantMsg.error = responseErrorMessage(err.message, modelId);
        els.perfStats.textContent = "Response failed";
      }
      for (const item of assistantMsg.agentItems) {
        if (item.kind === "permission" && item.status === "pending") item.status = "cancelled";
      }
      updateActivity();
    } finally {
      cancelAnimationFrame(renderFrame);
      const stopHadFocus = document.activeElement === els.stopBtn;
      activeController = null;
      modelActivity = null;
      setStreamingUI(false);
      renderModelStatus();
      if (stopHadFocus && !window.matchMedia("(pointer: coarse)").matches) {
        els.promptInput.focus({ preventScroll: true });
      }
      chat.messages.push(assistantMsg);
      chat.updatedAt = Date.now();
      saveState();
      updateResponse(false);
      renderSidebar();
      checkHealth();
    }
  }

  async function handleFiles(files) {
    if (activeController) return;
    const chat = getActiveChat();
    if (chat.agent) {
      showToast("Agent mode does not support images yet");
      return;
    }
    const attachments = pendingImages;
    const images = [...files].filter((file) => /^image\/(png|jpeg|webp|gif)$/.test(file.type));
    if (!images.length) {
      showToast("Choose a PNG, JPEG, WebP, or GIF image");
      return;
    }

    attachmentReads += 1;
    updateComposerHasText();
    try {
      const added = await Promise.all(images.map((file) => new Promise((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => {
          const dataUrl = String(reader.result);
          resolve({ name: file.name, dataUrl, base64: dataUrl.slice(dataUrl.indexOf(",") + 1) });
        };
        reader.onerror = reject;
        reader.readAsDataURL(file);
      })));
      if (activeController || chat !== getActiveChat() || attachments !== pendingImages) return;
      if (!modelCatalog[chat.model]?.supports_vision) {
        const visionId = findVisionModelId();
        if (visionId && modelCatalog[visionId]) {
          selectModel(visionId);
          showToast(`Using ${modelLabel(visionId)} for images`);
        }
      }
      pendingImages.push(...added);
      renderAttachments();
    } catch {
      showToast("Could not read the selected images");
    } finally {
      attachmentReads -= 1;
      updateComposerHasText();
    }
  }

  function startNewThread() {
    if (activeController) return;
    const current = getActiveChat();
    if (!current.messages.length && !current.pinned && !current.customTitle) {
      openChat(current);
      return;
    }
    const chat = state.chats.find((entry) => !entry.messages.length &&
      !entry.pinned && !entry.customTitle && entry.model === current.model &&
      Boolean(entry.agent) === Boolean(current.agent))
      || createChat(current.model || DEFAULT_MODEL, Boolean(current.agent));
    if (!state.chats.includes(chat)) state.chats.push(chat);
    els.historySearch.value = "";
    openChat(chat);
  }

  els.chatForm.addEventListener("pointermove", (event) => {
    if (event.pointerType !== "mouse") return;
    const bounds = els.chatForm.getBoundingClientRect();
    const x = 100 * (event.clientX - bounds.left) / bounds.width;
    const y = 100 * (event.clientY - bounds.top) / bounds.height;
    els.chatForm.style.setProperty("--mx", `${x.toFixed(1)}%`);
    els.chatForm.style.setProperty("--my", `${y.toFixed(1)}%`);
  });

  els.chatForm.addEventListener("dragover", (e) => {
    if (!e.dataTransfer?.types.includes("Files")) return;
    e.preventDefault();
    if (activeController) return;
    els.chatForm.classList.add("drag-over");
    els.dropBanner.classList.remove("hidden");
  });

  els.chatForm.addEventListener("dragleave", (e) => {
    if (!els.chatForm.contains(e.relatedTarget)) {
      els.chatForm.classList.remove("drag-over");
      els.dropBanner.classList.add("hidden");
    }
  });

  els.chatForm.addEventListener("drop", (e) => {
    e.preventDefault();
    els.chatForm.classList.remove("drag-over");
    els.dropBanner.classList.add("hidden");
    if (e.dataTransfer?.files?.length) {
      handleFiles(e.dataTransfer.files);
    }
  });

  const compactSidebar = window.matchMedia("(max-width: 820px)");
  const onMac = /Mac|iPhone|iPad/.test(navigator.platform);
  document.getElementById("newChatShortcut").textContent = onMac ? "⌘ K" : "Ctrl K";
  els.newChatBtn.setAttribute("aria-keyshortcuts", onMac ? "Meta+K" : "Control+K");

  function setMobileSidebar(open) {
    els.appShell.classList.toggle("mobile-open", open);
    els.workspace.inert = open;
    els.openSidebarBtn.setAttribute("aria-expanded", String(open));
  }

  function closeSidebar() {
    if (compactSidebar.matches) {
      setMobileSidebar(false);
    } else {
      els.appShell.classList.add("sidebar-collapsed");
    }
    els.openSidebarBtn.focus();
  }

  els.collapseSidebarBtn.addEventListener("click", closeSidebar);

  els.openSidebarBtn.addEventListener("click", () => {
    els.appShell.classList.remove("sidebar-collapsed");
    setMobileSidebar(compactSidebar.matches);
    els.collapseSidebarBtn.focus();
  });

  compactSidebar.addEventListener("change", () => setMobileSidebar(false));

  els.thinkHarderSwitch.addEventListener("click", () => {
    const installed = sortedInstalledModels();
    if (installed.length < 2) return;
    const chat = getActiveChat();
    const lightest = installed[0].id;
    const largest = installed[installed.length - 1].id;
    const next = chat.model === largest ? lightest : largest;
    selectModel(next);
    if (getActiveChat().model !== next) return;
    showToast(`Switched to ${modelLabel(next)}`);
  });

  els.sidebarBackdrop.addEventListener("click", closeSidebar);

  els.tuneBtn.addEventListener("click", (e) => {
    e.stopPropagation();
    const opening = els.tunePopover.classList.contains("hidden");
    closePopovers();
    if (opening) {
      els.tunePopover.classList.remove("hidden");
      els.tuneBtn.setAttribute("aria-expanded", "true");
    }
  });

  document.addEventListener("click", (e) => {
    if (
      !els.tunePopover.contains(e.target) &&
      !els.tuneBtn.contains(e.target)
    ) {
      closePopovers();
    }
  });

  function setModelPicker(open, restoreFocus = false) {
    els.modelOptions.classList.toggle("hidden", !open);
    els.modelTrigger.setAttribute("aria-expanded", String(open));
    if (open) {
      const selected = els.modelOptions.querySelector('[aria-pressed="true"]:not(:disabled)');
      const firstAvailable = els.modelOptions.querySelector("button:not(:disabled)");
      (selected || firstAvailable)?.focus();
      checkHealth();
    } else if (restoreFocus) {
      els.modelTrigger.focus();
    }
  }

  els.modelTrigger.addEventListener("click", () => {
    closePopovers();
    setModelPicker(els.modelOptions.classList.contains("hidden"));
  });
  els.modelPicker.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !els.modelOptions.classList.contains("hidden")) {
      event.stopPropagation();
      setModelPicker(false, true);
    }
  });
  els.modelPicker.addEventListener("focusout", (event) => {
    if (event.relatedTarget && !els.modelPicker.contains(event.relatedTarget)) setModelPicker(false);
  });
  document.addEventListener("click", (event) => {
    if (!els.modelPicker.contains(event.target)) setModelPicker(false);
  });
  els.recheckModelBtn.addEventListener("click", checkHealth);
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) checkHealth();
  });
  window.setInterval(() => {
    if (!document.hidden && !activeController) checkHealth();
  }, 15000);

  const setCtx = (val) => {
    state.numCtx = val;
    saveState();
    updateModelUI();
    showToast(`Context: ${val === 2048 ? "2K" : "4K"}`);
  };
  els.ctx2kBtn.addEventListener("click", () => setCtx(2048));
  els.ctx4kBtn.addEventListener("click", () => setCtx(4096));

  els.themeToggleBtn.addEventListener("click", () => {
    state.theme = state.theme === "black" ? "beige" : "black";
    saveState();
    applyTheme();
  });

  els.newChatBtn.addEventListener("click", startNewThread);

  document.addEventListener("keydown", (e) => {
    if (els.chatDialog.open) return;
    if (e.key === "Escape" && els.appShell.classList.contains("mobile-open")) {
      closeSidebar();
    }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      startNewThread();
    }
  });

  els.clearChatBtn.addEventListener("click", () => {
    if (activeController) return;
    const chat = getActiveChat();
    chat.messages = [];
    if (!chat.customTitle) chat.title = "New chat";
    saveState();
    closePopovers();
    renderAll();
  });

  els.freeRamBtn.addEventListener("click", unloadAllModels);
  els.popFreeRamBtn.addEventListener("click", () => {
    closePopovers();
    unloadAllModels();
  });

  els.systemPrompt.addEventListener("input", () => {
    state.systemPrompt = els.systemPrompt.value;
    saveState();
  });

  els.serverUrlInput.addEventListener("change", () => {
    state.serverUrl = els.serverUrlInput.value.trim();
    saveState();
    checkHealth();
    showToast(state.serverUrl ? `Server: ${state.serverUrl}` : "Server: Local");
  });

  els.agentToggleBtn.addEventListener("click", () => setAgentMode(!getActiveChat().agent));
  els.workspaceSaveBtn.addEventListener("click", saveWorkspace);
  els.workspaceInput.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      saveWorkspace();
    }
  });
  els.permissionPills.addEventListener("click", (event) => {
    const button = event.target.closest("[data-mode]");
    if (button) setPermissionMode(button.dataset.mode);
  });

  els.computerUseSwitch.addEventListener("click", () => setComputerUse(!computerUseEnabled));
  els.computerKillBtn.addEventListener("click", () => {
    if (activeController) activeController.abort();
    setComputerUse(false, true);
  });

  els.attachBtn.addEventListener("click", () => els.imageInput.click());

  els.imageInput.addEventListener("change", (e) => {
    if (e.target.files) {
      handleFiles(e.target.files);
      e.target.value = "";
    }
  });

  els.promptInput.addEventListener("paste", (e) => {
    const items = e.clipboardData?.files;
    if (items && items.length > 0) {
      handleFiles(items);
    }
  });

  const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
  const cherryPulses = [els.cherryPulse, els.cherryFloorPulse];
  let cherryPointerFrame = 0;

  function pulseCherry() {
    if (reduceMotion.matches) return;
    for (const glow of cherryPulses) {
      const opacity = Number(getComputedStyle(glow).opacity);
      for (const animation of glow.getAnimations()) animation.cancel();
      glow.animate(
        [{ opacity }, { opacity: 1, offset: 0.19 }, { opacity: 0 }],
        { duration: 1100, easing: "ease-out" },
      );
    }
  }

  els.canvas.addEventListener("pointermove", (event) => {
    if (event.pointerType !== "mouse" || reduceMotion.matches) return;
    cancelAnimationFrame(cherryPointerFrame);
    cherryPointerFrame = requestAnimationFrame(() => {
      const bounds = els.canvas.getBoundingClientRect();
      const x = (event.clientX - bounds.left - bounds.width * 0.5) * 0.31;
      const y = (event.clientY - bounds.top - bounds.height * 0.5) * 0.28;
      els.canvas.style.setProperty("--cherry-x", `${x}px`);
      els.canvas.style.setProperty("--cherry-y", `${y}px`);
    });
  }, { passive: true });

  function resetCherryPointer() {
    cancelAnimationFrame(cherryPointerFrame);
    els.canvas.style.removeProperty("--cherry-x");
    els.canvas.style.removeProperty("--cherry-y");
  }

  els.canvas.addEventListener("pointerleave", resetCherryPointer);
  reduceMotion.addEventListener("change", () => {
    resetCherryPointer();
    for (const glow of cherryPulses) {
      for (const animation of glow.getAnimations()) animation.cancel();
    }
  });

  els.promptInput.addEventListener("input", () => {
    pulseCherry();
    if (!activeController) els.perfStats.textContent = "";
    resizePromptPreservingScroll();
  });

  function resizePromptPreservingScroll() {
    const follow = isNearLatest();
    resizePrompt();
    if (follow) scrollToBottom();
    else updateJumpLatest();
  }

  els.composerWrap.addEventListener("transitionend", (event) => {
    if (event.target === els.composerWrap && event.propertyName === "max-width") {
      resizePromptPreservingScroll();
    }
  });

  els.historySearch.addEventListener("input", renderSidebar);
  els.messages.addEventListener("scroll", updateJumpLatest, { passive: true });
  els.jumpLatest.addEventListener("click", () => {
    els.messages.focus({ preventScroll: true });
    scrollToBottom();
  });

  if (window.visualViewport) {
    const fitViewport = () => {
      const viewport = window.visualViewport;
      if (viewport.scale === 1) {
        els.appShell.style.setProperty("--app-height", `${viewport.height}px`);
        els.appShell.style.top = `${viewport.offsetTop}px`;
        els.appShell.classList.toggle("compact-height", viewport.height < 460);
        if (window.scrollY !== 0) window.scrollTo(0, 0);
      } else {
        els.appShell.style.removeProperty("--app-height");
        els.appShell.style.top = "0px";
        els.appShell.classList.remove("compact-height");
      }
    };
    window.visualViewport.addEventListener("resize", fitViewport);
    window.visualViewport.addEventListener("scroll", fitViewport);
    fitViewport();
  }

  els.promptInput.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      sendMessage();
    }
  });

  els.chatForm.addEventListener("submit", (e) => {
    e.preventDefault();
    sendMessage();
  });

  els.stopBtn.addEventListener("click", () => {
    if (activeController) {
      activeController.abort();
    }
  });

  els.quickChips.addEventListener("click", (e) => {
    const chip = e.target.closest(".chip");
    if (!chip) return;
    els.promptInput.value = chip.dataset.prompt || "";
    pulseCherry();
    resizePrompt();
    els.promptInput.focus();
  });

  els.messages.addEventListener("click", async (e) => {
    const btn = e.target.closest(".copy-code-btn");
    if (!btn) return;
    const code = btn.closest(".code-block")?.querySelector("code")?.textContent || "";
    try {
      await navigator.clipboard.writeText(code);
      btn.textContent = "Copied";
      setTimeout(() => {
        btn.textContent = "Copy";
      }, 1400);
    } catch {
      btn.textContent = "Failed";
    }
  });

  renderAll();
  checkHealth();
})();
