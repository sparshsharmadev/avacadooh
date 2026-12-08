(() => {
  const STORAGE_KEY = "avacadooh.state.v7";

  const CATALOG = [
    { id: "gemma3:1b-it-qat", label: "Gemma 3 1B", ramGb: 8, size: "1.0 GB", supports_vision: false, note: "Fastest everyday chat for 8 GB laptops" },
    { id: "deepseek-r1:1.5b", label: "DeepSeek-R1 1.5B", ramGb: 8, size: "1.1 GB", supports_vision: false, note: "Lightweight step-by-step reasoning" },
    { id: "qwen3:1.7b", label: "Qwen 3 1.7B", ramGb: 8, size: "1.4 GB", supports_vision: false, note: "Compact general + reasoning model" },
    { id: "qwen2.5-coder:3b", label: "Qwen 2.5 Coder 3B", ramGb: 8, size: "1.9 GB", supports_vision: false, note: "Fast local code completion & debugging" },
    { id: "llama3.2:3b", label: "Llama 3.2 3B", ramGb: 8, size: "2.0 GB", supports_vision: false, note: "Balanced 3B general assistant" },
    { id: "gemma3:4b-it-qat", label: "Gemma 3 4B", ramGb: 8, size: "4.0 GB", supports_vision: true, note: "Vision + text (close heavy apps on 8 GB)" },
    { id: "mistral:7b", label: "Mistral 7B", ramGb: 16, size: "4.1 GB", supports_vision: false, note: "Classic 7B general model" },
    { id: "qwen2.5-coder:7b", label: "Qwen 2.5 Coder 7B", ramGb: 16, size: "4.7 GB", supports_vision: false, note: "Strong coding model for 16 GB laptops" },
    { id: "llama3.1:8b", label: "Llama 3.1 8B", ramGb: 16, size: "4.9 GB", supports_vision: false, note: "Meta 8B general purpose" },
    { id: "deepseek-r1:8b", label: "DeepSeek-R1 8B", ramGb: 16, size: "4.9 GB", supports_vision: false, note: "Deep reasoning for 16 GB RAM" },
    { id: "qwen3:8b", label: "Qwen 3 8B", ramGb: 16, size: "5.2 GB", supports_vision: false, note: "Best all-rounder for 16 GB RAM" },
    { id: "gemma2:9b", label: "Gemma 2 9B", ramGb: 16, size: "5.4 GB", supports_vision: false, note: "High quality writing & analysis" },
    { id: "gemma3:12b", label: "Gemma 3 12B", ramGb: 32, size: "8.1 GB", supports_vision: true, note: "Multimodal 12B for 32 GB+ workstations" },
    { id: "qwen3:14b", label: "Qwen 3 14B", ramGb: 32, size: "9.3 GB", supports_vision: false, note: "Heavy reasoning & coding" },
    { id: "gemma3:27b", label: "Gemma 3 27B", ramGb: 32, size: "17 GB", supports_vision: true, note: "Flagship local vision + text" },
    { id: "qwen3:32b", label: "Qwen 3 32B", ramGb: 32, size: "20 GB", supports_vision: false, note: "Maximum local reasoning capability" },
  ];

  let state = loadState();
  let detectedBackend = { base: "", mode: "avacadooh" };
  let connection = "checking";
  let installedMap = {};
  const downloadState = new Map();
  let toastTimer = null;

  const els = {
    themeToggleBtn: document.getElementById("themeToggleBtn"),
    themeIconSun: document.getElementById("themeIconSun"),
    themeIconMoon: document.getElementById("themeIconMoon"),
    statusDot: document.getElementById("statusDot"),
    statusText: document.getElementById("statusText"),
    serverUrlInput: document.getElementById("serverUrlInput"),
    connectBtn: document.getElementById("connectBtn"),
    freeRamBtn: document.getElementById("freeRamBtn"),
    customPullForm: document.getElementById("customPullForm"),
    customModelInput: document.getElementById("customModelInput"),
    customPullBtn: document.getElementById("customPullBtn"),
    phoneTip: document.getElementById("phoneTip"),
    modelsCatalog: document.getElementById("modelsCatalog"),
    toast: document.getElementById("toast"),
  };

  function loadState() {
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (raw) return JSON.parse(raw);
    } catch {}
    return { theme: "black", serverUrl: "", chats: [], activeChatId: "" };
  }

  function saveState() {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
    } catch {}
  }

  function applyTheme() {
    const theme = state.theme === "beige" ? "beige" : "black";
    document.documentElement.dataset.theme = theme;
    els.themeIconSun.classList.toggle("hidden", theme === "beige");
    els.themeIconMoon.classList.toggle("hidden", theme !== "beige");
  }

  function showToast(text) {
    els.toast.textContent = text;
    els.toast.classList.remove("hidden");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => els.toast.classList.add("hidden"), 2800);
  }

  function getApiBase() {
    const custom = (state.serverUrl || "").trim().replace(/\/+$/, "");
    if (custom) return custom;
    if (detectedBackend.base) return detectedBackend.base;
    return "";
  }

  function formatBytes(bytes) {
    if (!bytes) return "—";
    if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
    return `${Math.round(bytes / 1e6)} MB`;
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
    const res = await fetchWithTimeout(`${base}/api/health`);
    if (!res.ok) throw new Error("Not Avacadooh");
    const ct = res.headers.get("content-type") || "";
    if (!ct.includes("application/json")) throw new Error("Not JSON");
    const data = await res.json();
    if (typeof data.ollama_reachable !== "boolean") throw new Error("Invalid health");
    return { base, mode: "avacadooh", data };
  }

  async function probeOllama(base) {
    const res = await fetchWithTimeout(`${base}/api/tags`);
    if (!res.ok) throw new Error("Not Ollama");
    const tags = await res.json();
    if (!Array.isArray(tags.models)) throw new Error("Invalid tags");
    let loadedNames = [];
    try {
      const ps = await fetchWithTimeout(`${base}/api/ps`);
      if (ps.ok) {
        const psData = await ps.json();
        loadedNames = (psData.models || []).map((m) => m.name).filter(Boolean);
      }
    } catch {}
    const loadedSet = new Set(loadedNames);
    return {
      base,
      mode: "ollama",
      data: {
        ollama_reachable: true,
        loaded_models: loadedNames,
        models: tags.models.filter((m) => m.name).map((m) => ({
          id: m.name,
          label: m.name,
          size: formatBytes(m.size || 0),
          size_bytes: m.size || 0,
          parameter_size: m.details?.parameter_size || "",
          supports_vision: /vision|vl|llava|moondream|gemma3:(4|12|27)b/i.test(m.name),
          installed: true,
          loaded: loadedSet.has(m.name),
        })),
      },
    };
  }

  async function resolveBackend() {
    const custom = (state.serverUrl || "").trim().replace(/\/+$/, "");
    if (custom) {
      try { return await probeAvacadooh(custom); } catch { return await probeOllama(custom); }
    }
    const candidates = [];
    const isLocalHost = window.location.hostname === "127.0.0.1" || window.location.hostname === "localhost";
    if (isLocalHost && window.location.protocol.startsWith("http")) {
      candidates.push({ base: "", kind: "avacadooh" });
    }
    candidates.push(
      { base: "http://127.0.0.1:7860", kind: "avacadooh" },
      { base: "http://localhost:7860", kind: "avacadooh" },
      { base: "http://127.0.0.1:11434", kind: "ollama" },
      { base: "http://localhost:11434", kind: "ollama" },
    );
    for (const c of candidates) {
      try {
        return c.kind === "avacadooh" ? await probeAvacadooh(c.base) : await probeOllama(c.base);
      } catch {}
    }
    throw new Error("No backend");
  }

  function updatePhoneTip() {
    const isMobile = /iPhone|iPad|iPod|Android/i.test(navigator.userAgent);
    const isHttps = window.location.protocol === "https:";
    const custom = (state.serverUrl || "").trim();

    if (connection === "online") {
      els.phoneTip.classList.add("hidden");
      return;
    }

    let msg = "";
    if (isMobile && isHttps) {
      msg = "On iPhone/Android Safari, HTTPS pages cannot connect to an HTTP LAN IP (http://192.168.x.x). Start Avacadooh on your laptop with HOST=0.0.0.0 PORT=7860 and open http://<YOUR-PC-IP>:7860/models.html directly on your phone.";
    } else if (isMobile || custom) {
      msg = "Could not reach your PC server. Run HOST=0.0.0.0 PORT=7860 ./avacadooh on your laptop and enter http://<YOUR-PC-IP>:7860 above.";
    } else if (isHttps) {
      msg = "No local server detected. Run the Avacadooh app (port 7860) or start Ollama with OLLAMA_ORIGINS=" + window.location.origin + " ollama serve (and allow Localhost access if using Brave).";
    } else {
      msg = "Ollama is not reachable. Start Ollama (ollama serve) and click Connect.";
    }

    els.phoneTip.textContent = msg;
    els.phoneTip.classList.remove("hidden");
  }

  async function refreshHealth() {
    connection = "checking";
    renderConnection();
    try {
      const resolved = await resolveBackend();
      detectedBackend = { base: resolved.base, mode: resolved.mode };
      connection = resolved.data.ollama_reachable ? "online" : "offline";
      installedMap = {};
      for (const m of resolved.data.models || []) {
        installedMap[m.id] = m;
      }
    } catch {
      connection = "disconnected";
      installedMap = {};
    }
    renderConnection();
    updatePhoneTip();
    renderCatalog();
  }

  function renderConnection() {
    const online = connection === "online";
    els.statusDot.className = online ? "status-dot ok" : "status-dot err";
    els.statusText.textContent = online ? "Connected" : connection === "checking" ? "Checking…" : "Disconnected";
    els.freeRamBtn.disabled = !online;
    els.customPullBtn.disabled = !online;
  }

  async function loadModelIntoRam(modelId) {
    if (connection !== "online") return;
    try {
      if (detectedBackend.mode === "ollama") {
        await fetch(`${getApiBase()}/api/generate`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ model: modelId, prompt: "", stream: false, keep_alive: "5m" }),
        });
      } else {
        await fetch(`${getApiBase()}/api/load`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ model: modelId }),
        });
      }
      await refreshHealth();
      showToast(`${modelId} loaded in memory`);
    } catch {
      showToast("Failed to load model");
    }
  }

  async function downloadAndLoadModel(modelId) {
    const trimmed = String(modelId || "").trim();
    if (!trimmed || downloadState.has(trimmed)) return;
    if (connection !== "online") {
      updatePhoneTip();
      showToast("Connect to Ollama / PC server first");
      return;
    }

    downloadState.set(trimmed, "Starting…");
    renderCatalog();
    try {
      const payload = detectedBackend.mode === "ollama"
        ? { name: trimmed, stream: true }
        : { name: trimmed };
      const res = await fetch(`${getApiBase()}/api/pull`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      if (!res.ok || !res.body) {
        const err = await res.json().catch(() => ({ error: `HTTP ${res.status}` }));
        throw new Error(err.error || `HTTP ${res.status}`);
      }

      const reader = res.body.getReader();
      const decoder = new TextDecoder();
      let buf = "";
      const onLine = (line) => {
        if (!line.trim()) return;
        const parsed = JSON.parse(line);
        if (parsed.error) throw new Error(parsed.error);
        let label = parsed.status || "Downloading…";
        if (parsed.total > 0 && typeof parsed.completed === "number") {
          label = `${Math.min(100, Math.round((parsed.completed / parsed.total) * 100))}%`;
        }
        downloadState.set(trimmed, label);
        renderCatalog();
      };
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        buf += decoder.decode(value, { stream: true });
        const lines = buf.split("\n");
        buf = lines.pop() || "";
        lines.forEach(onLine);
      }
      onLine(buf + decoder.decode());

      downloadState.set(trimmed, "Loading…");
      renderCatalog();
      await loadModelIntoRam(trimmed);

      const active = (state.chats || []).find((c) => c.id === state.activeChatId);
      if (active) active.model = trimmed;
      saveState();
    } catch (err) {
      showToast(err.message || "Download failed");
    } finally {
      downloadState.delete(trimmed);
      await refreshHealth();
    }
  }

  function openInChat(modelId) {
    const active = (state.chats || []).find((c) => c.id === state.activeChatId);
    if (active) {
      active.model = modelId;
      saveState();
    }
    window.location.href = "/";
  }

  function renderCatalog() {
    els.modelsCatalog.innerHTML = "";
    const tiers = [
      { ramGb: 8, title: "8 GB RAM · Fast & Lightweight" },
      { ramGb: 16, title: "16 GB RAM · Balanced & Coding" },
      { ramGb: 32, title: "32 GB+ RAM · Flagship Local" },
    ];

    const customInstalled = Object.values(installedMap).filter(
      (m) => !CATALOG.some((c) => c.id === m.id)
    );

    if (customInstalled.length) {
      const sec = document.createElement("section");
      sec.className = "models-tier";
      const h = document.createElement("h2");
      h.textContent = "Other Installed Models";
      const grid = document.createElement("div");
      grid.className = "models-grid";
      for (const m of customInstalled) {
        grid.appendChild(createModelCard({
          id: m.id,
          label: m.label || m.id,
          size: m.size || "—",
          supports_vision: m.supports_vision,
          note: m.parameter_size ? `${m.parameter_size} installed locally` : "Installed locally",
        }));
      }
      sec.append(h, grid);
      els.modelsCatalog.appendChild(sec);
    }

    for (const tier of tiers) {
      const sec = document.createElement("section");
      sec.className = "models-tier";
      const h = document.createElement("h2");
      h.textContent = tier.title;
      const grid = document.createElement("div");
      grid.className = "models-grid";
      for (const item of CATALOG.filter((m) => m.ramGb === tier.ramGb)) {
        grid.appendChild(createModelCard(item));
      }
      sec.append(h, grid);
      els.modelsCatalog.appendChild(sec);
    }
  }

  function createModelCard(item) {
    const installed = installedMap[item.id];
    const progress = downloadState.get(item.id);
    const card = document.createElement("article");
    card.className = "model-card";

    const info = document.createElement("div");
    info.className = "model-card-info";

    const head = document.createElement("div");
    head.className = "model-card-head";
    const title = document.createElement("strong");
    title.textContent = item.label;
    head.appendChild(title);

    if (installed?.loaded || installed || item.supports_vision) {
      const badge = document.createElement("span");
      badge.className = installed?.loaded ? "model-badge loaded" : "model-badge";
      badge.textContent = installed?.loaded ? "In memory" : installed ? "Installed" : "Vision";
      head.appendChild(badge);
    }

    const meta = document.createElement("small");
    meta.textContent = [
      item.id,
      installed?.size || item.size,
      item.note || null,
    ].filter(Boolean).join(" · ");

    info.append(head, meta);

    const actions = document.createElement("div");
    actions.className = "model-card-actions";

    if (installed) {
      if (!installed.loaded) {
        const loadBtn = document.createElement("button");
        loadBtn.type = "button";
        loadBtn.className = "models-action-btn secondary";
        loadBtn.textContent = "Load";
        loadBtn.addEventListener("click", () => loadModelIntoRam(item.id));
        actions.appendChild(loadBtn);
      }
      const chatBtn = document.createElement("button");
      chatBtn.type = "button";
      chatBtn.className = "models-action-btn";
      chatBtn.textContent = "Chat";
      chatBtn.addEventListener("click", () => openInChat(item.id));
      actions.appendChild(chatBtn);
    } else {
      const dlBtn = document.createElement("button");
      dlBtn.type = "button";
      dlBtn.className = "models-action-btn secondary";
      dlBtn.textContent = progress || "Download";
      dlBtn.disabled = Boolean(progress);
      dlBtn.addEventListener("click", () => downloadAndLoadModel(item.id));
      actions.appendChild(dlBtn);
    }

    card.append(info, actions);
    return card;
  }

  els.themeToggleBtn.addEventListener("click", () => {
    state.theme = state.theme === "beige" ? "black" : "beige";
    saveState();
    applyTheme();
  });

  els.connectBtn.addEventListener("click", () => {
    state.serverUrl = els.serverUrlInput.value.trim();
    saveState();
    refreshHealth();
  });

  els.freeRamBtn.addEventListener("click", async () => {
    if (connection !== "online") return;
    try {
      if (detectedBackend.mode === "ollama") {
        for (const m of Object.values(installedMap).filter((x) => x.loaded)) {
          await fetch(`${getApiBase()}/api/generate`, {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ model: m.id, prompt: "", stream: false, keep_alive: 0 }),
          });
        }
      } else {
        await fetch(`${getApiBase()}/api/unload`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: "{}",
        });
      }
      showToast("RAM freed");
      await refreshHealth();
    } catch {
      showToast("Could not unload");
    }
  });

  els.customPullForm.addEventListener("submit", (e) => {
    e.preventDefault();
    const id = els.customModelInput.value.trim();
    if (!id) return;
    downloadAndLoadModel(id);
  });

  els.serverUrlInput.value = state.serverUrl || "";
  applyTheme();
  renderCatalog();
  refreshHealth();
})();
