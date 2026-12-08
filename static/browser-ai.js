(() => {
  const WEBLLM_CDN = "https://esm.run/@mlc-ai/web-llm";

  const BROWSER_MODELS = [
    { id: "Qwen2.5-0.5B-Instruct-q4f16_1-MLC", label: "Qwen 2.5 0.5B", ramGb: 4, size: "0.4 GB", sizeGb: 0.4, supports_vision: false, note: "Ultra-fast · works on phones & 4 GB+ RAM" },
    { id: "Llama-3.2-1B-Instruct-q4f16_1-MLC", label: "Llama 3.2 1B", ramGb: 8, size: "0.9 GB", sizeGb: 0.9, supports_vision: false, note: "Fast general assistant in browser" },
    { id: "SmolLM2-1.7B-Instruct-q4f16_1-MLC", label: "SmolLM2 1.7B", ramGb: 8, size: "1.1 GB", sizeGb: 1.1, supports_vision: false, note: "Lightweight on-device chat" },
    { id: "Qwen2.5-1.5B-Instruct-q4f16_1-MLC", label: "Qwen 2.5 1.5B", ramGb: 8, size: "1.1 GB", sizeGb: 1.1, supports_vision: false, note: "Compact general + coding" },
    { id: "DeepSeek-R1-Distill-Qwen-1.5B-q4f16_1-MLC", label: "DeepSeek-R1 1.5B", ramGb: 8, size: "1.1 GB", sizeGb: 1.1, supports_vision: false, note: "Step-by-step reasoning in browser" },
    { id: "gemma-2-2b-it-q4f16_1-MLC", label: "Gemma 2 2B", ramGb: 8, size: "1.6 GB", sizeGb: 1.6, supports_vision: false, note: "Google Gemma 2 in browser" },
    { id: "Llama-3.2-3B-Instruct-q4f16_1-MLC", label: "Llama 3.2 3B", ramGb: 8, size: "2.0 GB", sizeGb: 2.0, supports_vision: false, note: "Balanced 3B assistant" },
    { id: "Qwen2.5-3B-Instruct-q4f16_1-MLC", label: "Qwen 2.5 3B", ramGb: 8, size: "2.0 GB", sizeGb: 2.0, supports_vision: false, note: "Strong 3B general + coding" },
    { id: "Phi-3.5-mini-instruct-q4f16_1-MLC", label: "Phi-3.5 Mini", ramGb: 8, size: "2.3 GB", sizeGb: 2.3, supports_vision: false, note: "Microsoft 3.8B reasoning" },
    { id: "Qwen2.5-7B-Instruct-q4f16_1-MLC", label: "Qwen 2.5 7B", ramGb: 16, size: "4.5 GB", sizeGb: 4.5, supports_vision: false, note: "16 GB+ RAM desktop WebGPU" },
  ];

  let webllmPromise = null;
  let engine = null;
  let loadedModelId = null;
  let supportPromise = null;

  async function getWebLLM() {
    if (!webllmPromise) {
      webllmPromise = import(WEBLLM_CDN);
    }
    return webllmPromise;
  }

  async function isSupported() {
    if (!supportPromise) {
      supportPromise = (async () => {
        if (!navigator.gpu) return false;
        try {
          const adapter = await navigator.gpu.requestAdapter();
          return Boolean(adapter);
        } catch {
          return false;
        }
      })();
    }
    return supportPromise;
  }

  async function listCachedModels() {
    const supported = await isSupported();
    if (!supported) return [];
    const webllm = await getWebLLM();
    const cached = [];
    for (const m of BROWSER_MODELS) {
      try {
        const hit = await webllm.hasModelInCache(m.id, webllm.prebuiltAppConfig);
        if (hit) {
          cached.push({
            id: m.id,
            label: m.label,
            size: m.size,
            size_bytes: Math.round(m.sizeGb * 1e9),
            parameter_size: "",
            supports_vision: false,
            installed: true,
            loaded: loadedModelId === m.id,
          });
        }
      } catch {
        // Ignore single cache check failure
      }
    }
    return cached;
  }

  async function loadModel(modelId, onProgress) {
    const supported = await isSupported();
    if (!supported) {
      throw new Error("WebGPU is not available in this browser. Use Chrome, Edge, Brave, or Safari 18+.");
    }
    const webllm = await getWebLLM();
    const initProgressCallback = (report) => {
      if (!onProgress) return;
      const pct = typeof report.progress === "number" ? Math.round(report.progress * 100) : 0;
      onProgress(pct > 0 && pct < 100 ? `${pct}%` : (report.text || "Loading…"), pct);
    };

    if (!engine) {
      engine = await webllm.CreateMLCEngine(modelId, { initProgressCallback });
    } else if (loadedModelId !== modelId) {
      await engine.reload(modelId, undefined, { initProgressCallback });
    }
    loadedModelId = modelId;
    return engine;
  }

  async function unload() {
    if (engine) {
      try {
        await engine.unload();
      } catch {}
    }
    loadedModelId = null;
  }

  async function streamChat(modelId, messages, { onLoadProgress, onToken, signal }) {
    const activeEngine = await loadModel(modelId, onLoadProgress);
    if (signal?.aborted) throw new DOMException("Aborted", "AbortError");

    const cleanMessages = messages.map((m) => ({
      role: m.role,
      content: typeof m.content === "string" ? m.content : String(m.content || ""),
    }));

    const start = performance.now();
    let tokenCount = 0;
    const chunks = await activeEngine.chat.completions.create({
      messages: cleanMessages,
      stream: true,
      stream_options: { include_usage: true },
    });

    for await (const chunk of chunks) {
      if (signal?.aborted) {
        try { await activeEngine.interruptGenerate(); } catch {}
        throw new DOMException("Aborted", "AbortError");
      }
      const delta = chunk.choices?.[0]?.delta?.content;
      if (delta) {
        tokenCount += 1;
        onToken?.(delta);
      }
      if (chunk.usage?.completion_tokens) {
        tokenCount = chunk.usage.completion_tokens;
      }
    }

    const elapsedSec = Math.max(0.05, (performance.now() - start) / 1000);
    return {
      eval_count: tokenCount,
      eval_duration: Math.round(elapsedSec * 1e9),
    };
  }

  window.AvacadoohBrowserAI = {
    MODELS: BROWSER_MODELS,
    isSupported,
    listCachedModels,
    loadModel,
    unload,
    streamChat,
    getLoadedModelId: () => loadedModelId,
  };
})();
