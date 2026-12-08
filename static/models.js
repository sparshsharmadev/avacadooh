(() => {
  const STORAGE_KEY = "avacadooh.state.v7";

  const CATALOG = [
    // 8 GB RAM tier
    { id: "qwen2.5:0.5b", label: "Qwen 2.5 0.5B", ramGb: 8, size: "0.4 GB", sizeGb: 0.4, supports_vision: false, note: "Ultra-fast micro assistant" },
    { id: "gemma3:1b-it-qat", label: "Gemma 3 1B", ramGb: 8, size: "1.0 GB", sizeGb: 1.0, supports_vision: false, note: "Fastest everyday chat" },
    { id: "deepseek-r1:1.5b", label: "DeepSeek-R1 1.5B", ramGb: 8, size: "1.1 GB", sizeGb: 1.1, supports_vision: false, note: "Lightweight step-by-step reasoning" },
    { id: "llama3.2:1b", label: "Llama 3.2 1B", ramGb: 8, size: "1.3 GB", sizeGb: 1.3, supports_vision: false, note: "Compact Meta 1B assistant" },
    { id: "qwen3:1.7b", label: "Qwen 3 1.7B", ramGb: 8, size: "1.4 GB", sizeGb: 1.4, supports_vision: false, note: "Compact general + reasoning" },
    { id: "smollm2:1.7b", label: "SmolLM2 1.7B", ramGb: 8, size: "1.8 GB", sizeGb: 1.8, supports_vision: false, note: "Efficient on-device chat" },
    { id: "moondream:1.8b", label: "Moondream 1.8B", ramGb: 8, size: "1.7 GB", sizeGb: 1.7, supports_vision: true, note: "Lightweight vision model" },
    { id: "qwen2.5-coder:3b", label: "Qwen 2.5 Coder 3B", ramGb: 8, size: "1.9 GB", sizeGb: 1.9, supports_vision: false, note: "Fast local coding" },
    { id: "llama3.2:3b", label: "Llama 3.2 3B", ramGb: 8, size: "2.0 GB", sizeGb: 2.0, supports_vision: false, note: "Balanced 3B assistant" },
    { id: "phi4-mini:3.8b", label: "Phi-4 Mini 3.8B", ramGb: 8, size: "2.5 GB", sizeGb: 2.5, supports_vision: false, note: "Microsoft 3.8B reasoning & math" },
    { id: "qwen2.5vl:3b", label: "Qwen 2.5 VL 3B", ramGb: 8, size: "3.2 GB", sizeGb: 3.2, supports_vision: true, note: "Compact vision + OCR" },
    { id: "gemma3:4b-it-qat", label: "Gemma 3 4B", ramGb: 8, size: "4.0 GB", sizeGb: 4.0, supports_vision: true, note: "Vision + text (tight on 8 GB)" },

    // 16 GB RAM tier
    { id: "mistral:7b", label: "Mistral 7B", ramGb: 16, size: "4.1 GB", sizeGb: 4.1, supports_vision: false, note: "Classic 7B general" },
    { id: "qwen2.5-coder:7b", label: "Qwen 2.5 Coder 7B", ramGb: 16, size: "4.7 GB", sizeGb: 4.7, supports_vision: false, note: "Strong coding model" },
    { id: "llama3.1:8b", label: "Llama 3.1 8B", ramGb: 16, size: "4.9 GB", sizeGb: 4.9, supports_vision: false, note: "Meta 8B general" },
    { id: "deepseek-r1:8b", label: "DeepSeek-R1 8B", ramGb: 16, size: "4.9 GB", sizeGb: 4.9, supports_vision: false, note: "Deep reasoning" },
    { id: "qwen3:8b", label: "Qwen 3 8B", ramGb: 16, size: "5.2 GB", sizeGb: 5.2, supports_vision: false, note: "All-rounder for 16 GB" },
    { id: "gemma2:9b", label: "Gemma 2 9B", ramGb: 16, size: "5.4 GB", sizeGb: 5.4, supports_vision: false, note: "Writing & analysis" },
    { id: "qwen2.5vl:7b", label: "Qwen 2.5 VL 7B", ramGb: 16, size: "6.0 GB", sizeGb: 6.0, supports_vision: true, note: "High-accuracy vision + documents" },
    { id: "llama3.2-vision:11b", label: "Llama 3.2 Vision 11B", ramGb: 16, size: "7.9 GB", sizeGb: 7.9, supports_vision: true, note: "Multimodal image reasoning" },

    // 32 GB+ RAM tier
    { id: "gemma3:12b", label: "Gemma 3 12B", ramGb: 32, size: "8.1 GB", sizeGb: 8.1, supports_vision: true, note: "Multimodal 12B" },
    { id: "phi4:14b", label: "Phi-4 14B", ramGb: 32, size: "9.1 GB", sizeGb: 9.1, supports_vision: false, note: "Strong STEM & coding" },
    { id: "deepseek-r1:14b", label: "DeepSeek-R1 14B", ramGb: 32, size: "9.0 GB", sizeGb: 9.0, supports_vision: false, note: "Advanced reasoning" },
    { id: "qwen3:14b", label: "Qwen 3 14B", ramGb: 32, size: "9.3 GB", sizeGb: 9.3, supports_vision: false, note: "Heavy reasoning & coding" },
    { id: "codestral:22b", label: "Codestral 22B", ramGb: 32, size: "13 GB", sizeGb: 13.0, supports_vision: false, note: "Mistral 22B code specialist" },
    { id: "gemma3:27b", label: "Gemma 3 27B", ramGb: 32, size: "17 GB", sizeGb: 17.0, supports_vision: true, note: "Flagship vision + text" },
    { id: "qwen2.5-coder:32b", label: "Qwen 2.5 Coder 32B", ramGb: 32, size: "20 GB", sizeGb: 20.0, supports_vision: false, note: "Workstation coding model" },
    { id: "deepseek-r1:32b", label: "DeepSeek-R1 32B", ramGb: 32, size: "20 GB", sizeGb: 20.0, supports_vision: false, note: "Flagship reasoning" },
    { id: "qwen3:32b", label: "Qwen 3 32B", ramGb: 32, size: "20 GB", sizeGb: 20.0, supports_vision: false, note: "Maximum local reasoning" },
  ];

  let state = loadState();
  let detectedBackend = { base: "", mode: "avacadooh" };
  let connection = "checking";
  let installedMap = {};
  let activeRamFilter = "all";
  let systemSpec = {
    ramGb: navigator.deviceMemory || null,
    ramExact: false,
    threads: navigator.hardwareConcurrency || null,
  };
  let setupStatus = "";
  let setupPollTimer = null;
  const downloadState = new Map();
  let toastTimer = null;

  const els = {
    themeToggleBtn: document.getElementById("themeToggleBtn"),
    themeIconSun: document.getElementById("themeIconSun"),
    themeIconMoon: document.getElementById("themeIconMoon"),
    statusDot: document.getElementById("statusDot"),
    statusText: document.getElementById("statusText"),
    freeRamBtn: document.getElementById("freeRamBtn"),
    systemCheckText: document.getElementById("systemCheckText"),
    ramTabs: document.getElementById("ramTabs"),
    phoneTip: document.getElementById("phoneTip"),
    installedSection: document.getElementById("installedSection"),
    installedCount: document.getElementById("installedCount"),
    installedList: document.getElementById("installedList"),
    availableList: document.getElementById("availableList"),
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

  function inferRamTierFromBytes(bytes) {
    if (!bytes) return 8;
    const gb = bytes / 1e9;
    if (gb >= 8.0) return 32;
    if (gb >= 4.05) return 16;
    return 8;
  }

  function getCompatibility(item) {
    const ram = systemSpec.ramGb;
    if (!ram) return null;
    if (!systemSpec.ramExact && ram >= 8 && item.ramGb <= 8) {
      return { cls: "ok", label: "Can run" };
    }
    if (!systemSpec.ramExact && ram >= 8 && item.ramGb > 8) {
      return { cls: "warn", label: `Needs ${item.ramGb} GB+` };
    }
    if (ram >= item.ramGb) {
      if (ram === 8 && item.sizeGb >= 3.5) {
        return { cls: "tight", label: "Tight fit" };
      }
      return { cls: "ok", label: "Runs smoothly" };
    }
    return { cls: "warn", label: `Needs ${item.ramGb} GB+` };
  }

  function renderSystemCheck() {
    const parts = [];
    if (systemSpec.ramGb) {
      parts.push(systemSpec.ramExact ? `${systemSpec.ramGb} GB RAM` : `${systemSpec.ramGb} GB+ RAM (browser)`);
    }
    if (systemSpec.threads) {
      parts.push(`${systemSpec.threads} CPU threads`);
    }
    if (!parts.length) {
      els.systemCheckText.textContent = "System check: Connect Avacadooh locally to inspect exact RAM & CPU threads.";
      return;
    }
    const maxTier = systemSpec.ramGb >= 32 ? "All models (up to 32 GB+)"
      : systemSpec.ramGb >= 16 ? "8 GB & 16 GB models"
      : "8 GB lightweight models";
    els.systemCheckText.textContent = `System check: ${parts.join(" · ")} — ${maxTier} recommended.`;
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
    if (window.AvacadoohBrowserAI && await window.AvacadoohBrowserAI.isSupported()) {
      const cached = await window.AvacadoohBrowserAI.listCachedModels();
      return {
        base: "browser",
        mode: "browser",
        data: {
          ollama_reachable: true,
          loaded_models: [],
          models: cached,
        },
      };
    }
    throw new Error("No backend");
  }

  function updatePhoneTip() {
    if (connection === "online" || connection === "checking") {
      els.phoneTip.classList.add("hidden");
      return;
    }

    const isMobile = /iPhone|iPad|iPod|Android/i.test(navigator.userAgent);
    const isHttps = window.location.protocol === "https:";
    let msg = "";
    if (connection === "offline" && setupStatus && setupStatus !== "ready") {
      msg = setupStatus;
    } else if (isMobile && isHttps) {
      msg = "On phone Safari/Chrome, open http://<YOUR-PC-IP>:7860/models directly over Wi-Fi (start Avacadooh on your laptop with HOST=0.0.0.0 PORT=7860) so HTTPS doesn't block local LAN requests.";
    } else if (isHttps) {
      msg = `No local server detected. Run the Avacadooh app or start Ollama with: OLLAMA_ORIGINS=${window.location.origin} ollama serve`;
    } else {
      msg = "Ollama is offline. Start Ollama (ollama serve) to download and run models.";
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
      setupStatus = resolved.data.setup_status || "";
      connection = resolved.data.ollama_reachable ? "online" : "offline";
      clearTimeout(setupPollTimer);
      if (connection === "offline" && setupStatus && setupStatus !== "ready" && !setupStatus.startsWith("Setup failed")) {
        setupPollTimer = setTimeout(() => refreshHealth(), 2000);
      }
      if (resolved.data.system_ram_gb) {
        systemSpec.ramGb = resolved.data.system_ram_gb;
        systemSpec.ramExact = true;
      }
      if (resolved.data.cpu_threads) {
        systemSpec.threads = resolved.data.cpu_threads;
      }
      installedMap = {};
      for (const m of resolved.data.models || []) {
        installedMap[m.id] = m;
      }
    } catch {
      connection = "disconnected";
      installedMap = {};
    }
    renderConnection();
    renderSystemCheck();
    updatePhoneTip();
    renderCatalog();
  }

  function renderConnection() {
    const online = connection === "online";
    els.statusDot.className = online ? "status-dot ok" : "status-dot err";
    els.statusText.textContent = online
      ? (detectedBackend.mode === "browser" ? "Browser AI" : "Connected")
      : connection === "checking" ? "Checking…" : "Disconnected";
    const hasLoaded = Object.values(installedMap).some((m) => m.loaded);
    els.freeRamBtn.classList.toggle("hidden", !online || !hasLoaded);
  }

  async function loadModelIntoRam(modelId) {
    if (connection !== "online") return;
    try {
      if (detectedBackend.mode === "browser" && window.AvacadoohBrowserAI) {
        await window.AvacadoohBrowserAI.loadModel(modelId);
      } else if (detectedBackend.mode === "ollama") {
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
      showToast(`${modelId} ready in memory`);
    } catch (err) {
      showToast(err?.message || "Failed to load model");
    }
  }

  async function downloadAndLoadModel(modelId) {
    const trimmed = String(modelId || "").trim();
    if (!trimmed || downloadState.has(trimmed)) return;
    if (connection !== "online") {
      updatePhoneTip();
      showToast("Connect to Ollama first");
      return;
    }

    downloadState.set(trimmed, "Starting…");
    renderCatalog();
    try {
      if (detectedBackend.mode === "browser" && window.AvacadoohBrowserAI) {
        await window.AvacadoohBrowserAI.loadModel(trimmed, (label) => {
          downloadState.set(trimmed, label);
          renderCatalog();
        });
        const active = (state.chats || []).find((c) => c.id === state.activeChatId);
        if (active) active.model = trimmed;
        saveState();
        showToast(`${trimmed} cached & ready in browser`);
        return;
      }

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

  function activeCatalogList() {
    if (detectedBackend.mode === "browser" && window.AvacadoohBrowserAI) {
      return window.AvacadoohBrowserAI.MODELS;
    }
    return CATALOG;
  }

  function renderCatalog() {
    const sourceCatalog = activeCatalogList();
    // 1. Installed section (completely separate from downloadable models)
    const installedList = Object.values(installedMap)
      .sort((a, b) => (a.size_bytes || 0) - (b.size_bytes || 0));

    els.installedSection.classList.toggle("hidden", installedList.length === 0);
    els.installedCount.textContent = String(installedList.length);
    els.installedList.innerHTML = "";
    for (const m of installedList) {
      const preset = sourceCatalog.find((c) => c.id === m.id);
      els.installedList.appendChild(createModelCard({
        id: m.id,
        label: preset?.label || m.label || m.id,
        ramGb: preset?.ramGb || inferRamTierFromBytes(m.size_bytes),
        size: m.size || preset?.size || "—",
        sizeGb: (m.size_bytes || 0) / 1e9,
        supports_vision: m.supports_vision || preset?.supports_vision,
        note: preset?.note || (m.parameter_size ? `${m.parameter_size} local model` : "Installed locally"),
      }));
    }

    // 2. Available to download (exclude already installed)
    const available = sourceCatalog.filter((item) => !installedMap[item.id]);
    const filtered = activeRamFilter === "all"
      ? available
      : activeRamFilter === "8"
        ? available.filter((item) => item.ramGb <= 8)
        : available.filter((item) => item.ramGb === Number(activeRamFilter));

    els.availableList.innerHTML = "";
    if (!filtered.length) {
      const empty = document.createElement("div");
      empty.className = "model-card";
      empty.innerHTML = '<div class="model-card-info"><small>All models in this tier are already installed.</small></div>';
      els.availableList.appendChild(empty);
      return;
    }

    for (const item of filtered) {
      els.availableList.appendChild(createModelCard(item));
    }
  }

  function createModelCard(item) {
    const installed = installedMap[item.id];
    const progress = downloadState.get(item.id);
    const compat = getCompatibility(item);
    const card = document.createElement("article");
    card.className = installed ? "model-card is-installed" : "model-card";

    const info = document.createElement("div");
    info.className = "model-card-info";

    const head = document.createElement("div");
    head.className = "model-card-head";
    const title = document.createElement("strong");
    title.textContent = item.label;
    head.appendChild(title);

    if (installed?.loaded) {
      const badge = document.createElement("span");
      badge.className = "model-badge loaded";
      badge.textContent = "In memory";
      head.appendChild(badge);
    } else if (item.supports_vision) {
      const badge = document.createElement("span");
      badge.className = "model-badge";
      badge.textContent = "Vision";
      head.appendChild(badge);
    }

    if (compat) {
      const compatBadge = document.createElement("span");
      compatBadge.className = `model-badge compat-${compat.cls}`;
      compatBadge.textContent = compat.label;
      head.appendChild(compatBadge);
    }

    const meta = document.createElement("small");
    meta.textContent = [
      `${item.ramGb} GB+`,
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

  els.ramTabs.addEventListener("click", (e) => {
    const tab = e.target.closest(".models-tab");
    if (!tab) return;
    activeRamFilter = tab.dataset.ram || "all";
    for (const btn of els.ramTabs.querySelectorAll(".models-tab")) {
      const active = btn === tab;
      btn.classList.toggle("active", active);
      btn.setAttribute("aria-selected", String(active));
    }
    renderCatalog();
  });

  els.themeToggleBtn.addEventListener("click", () => {
    state.theme = state.theme === "beige" ? "black" : "beige";
    saveState();
    applyTheme();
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

  applyTheme();
  renderSystemCheck();
  renderCatalog();
  refreshHealth();
})();
