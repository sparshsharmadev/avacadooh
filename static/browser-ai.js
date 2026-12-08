(() => {
  const WEBLLM_CDN = "https://esm.run/@mlc-ai/web-llm";

  const BROWSER_MODELS = [
    { id: "SmolLM2-360M-Instruct-q4f16_1-MLC", label: "SmolLM2 360M", ramGb: 4, size: "0.3 GB", sizeGb: 0.3, supports_vision: false, note: "Tiny & instant · works on phones & 4 GB RAM" },
    { id: "Qwen2.5-0.5B-Instruct-q4f16_1-MLC", label: "Qwen 2.5 0.5B", ramGb: 4, size: "0.4 GB", sizeGb: 0.4, supports_vision: false, note: "Ultra-fast · works on phones & 4 GB+ RAM" },
    { id: "Qwen3-0.6B-q4f16_1-MLC", label: "Qwen 3 0.6B", ramGb: 4, size: "0.5 GB", sizeGb: 0.5, supports_vision: false, note: "Fast reasoning · 4 GB+ RAM" },
    { id: "gemma3-1b-it-q4f16_1-MLC", label: "Gemma 3 1B", ramGb: 8, size: "0.8 GB", sizeGb: 0.8, supports_vision: false, note: "Google Gemma 3 1B in browser" },
    { id: "Llama-3.2-1B-Instruct-q4f16_1-MLC", label: "Llama 3.2 1B", ramGb: 8, size: "0.9 GB", sizeGb: 0.9, supports_vision: false, note: "Fast general assistant" },
    { id: "Qwen2.5-1.5B-Instruct-q4f16_1-MLC", label: "Qwen 2.5 1.5B", ramGb: 8, size: "1.1 GB", sizeGb: 1.1, supports_vision: false, note: "Compact general + coding" },
    { id: "Qwen2.5-Coder-1.5B-Instruct-q4f16_1-MLC", label: "Qwen 2.5 Coder 1.5B", ramGb: 8, size: "1.1 GB", sizeGb: 1.1, supports_vision: false, note: "Lightweight coding in browser" },
    { id: "SmolLM2-1.7B-Instruct-q4f16_1-MLC", label: "SmolLM2 1.7B", ramGb: 8, size: "1.1 GB", sizeGb: 1.1, supports_vision: false, note: "Efficient on-device chat" },
    { id: "Qwen3-1.7B-q4f16_1-MLC", label: "Qwen 3 1.7B", ramGb: 8, size: "1.3 GB", sizeGb: 1.3, supports_vision: false, note: "Step-by-step reasoning in browser" },
    { id: "gemma-2-2b-it-q4f16_1-MLC", label: "Gemma 2 2B", ramGb: 8, size: "1.6 GB", sizeGb: 1.6, supports_vision: false, note: "Google Gemma 2 in browser" },
    { id: "Llama-3.2-3B-Instruct-q4f16_1-MLC", label: "Llama 3.2 3B", ramGb: 8, size: "2.0 GB", sizeGb: 2.0, supports_vision: false, note: "Balanced 3B assistant" },
    { id: "Qwen2.5-3B-Instruct-q4f16_1-MLC", label: "Qwen 2.5 3B", ramGb: 8, size: "2.0 GB", sizeGb: 2.0, supports_vision: false, note: "Strong 3B general + coding" },
    { id: "Phi-3.5-mini-instruct-q4f16_1-MLC", label: "Phi-3.5 Mini", ramGb: 8, size: "2.3 GB", sizeGb: 2.3, supports_vision: false, note: "Microsoft 3.8B reasoning" },
    { id: "Phi-4-mini-instruct-q4f16_1-MLC", label: "Phi-4 Mini", ramGb: 8, size: "2.5 GB", sizeGb: 2.5, supports_vision: false, note: "Microsoft Phi-4 Mini" },
    { id: "Qwen3-4B-q4f16_1-MLC", label: "Qwen 3 4B", ramGb: 8, size: "2.6 GB", sizeGb: 2.6, supports_vision: false, note: "Strong reasoning (tight on 8 GB)" },
    { id: "Qwen2.5-7B-Instruct-q4f16_1-MLC", label: "Qwen 2.5 7B", ramGb: 16, size: "4.5 GB", sizeGb: 4.5, supports_vision: false, note: "16 GB+ RAM desktop WebGPU" },
    { id: "DeepSeek-R1-Distill-Qwen-7B-q4f16_1-MLC", label: "DeepSeek-R1 7B", ramGb: 16, size: "4.5 GB", sizeGb: 4.5, supports_vision: false, note: "16 GB+ RAM deep reasoning" },
    { id: "Qwen3-8B-q4f16_1-MLC", label: "Qwen 3 8B", ramGb: 16, size: "5.0 GB", sizeGb: 5.0, supports_vision: false, note: "16 GB+ RAM flagship" },
  ];

  let webllmPromise = null;
  let engine = null;
  let loadedModelId = null;
  let supportPromise = null;
  let supportsF16 = false;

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
          if (!adapter) return false;
          supportsF16 = Boolean(adapter.features && adapter.features.has("shader-f16"));
          return true;
        } catch {
          return false;
        }
      })();
    }
    return supportPromise;
  }

  function pickVariantId(modelId, webllm, forceF32 = false) {
    const list = webllm?.prebuiltAppConfig?.model_list || [];
    const hasRecord = (id) => list.some((r) => r.model_id === id);
    if ((forceF32 || !supportsF16) && modelId.includes("-q4f16_1-")) {
      const f32 = modelId.replace("-q4f16_1-", "-q4f32_1-");
      if (hasRecord(f32)) return f32;
    }
    if (hasRecord(modelId)) return modelId;
    const f32 = modelId.replace("-q4f16_1-", "-q4f32_1-");
    if (hasRecord(f32)) return f32;
    return modelId;
  }

  async function listCachedModels() {
    const supported = await isSupported();
    if (!supported) return [];
    const webllm = await getWebLLM();
    const cached = [];
    for (const m of BROWSER_MODELS) {
      try {
        const f32 = m.id.replace("-q4f16_1-", "-q4f32_1-");
        const hit16 = await webllm.hasModelInCache(m.id, webllm.prebuiltAppConfig);
        const hit32 = !hit16 && f32 !== m.id
          ? await webllm.hasModelInCache(f32, webllm.prebuiltAppConfig)
          : false;
        if (hit16 || hit32) {
          const runtimeId = hit32 ? f32 : m.id;
          cached.push({
            id: m.id,
            label: m.label,
            size: m.size,
            size_bytes: Math.round(m.sizeGb * 1e9),
            parameter_size: "",
            supports_vision: false,
            installed: true,
            loaded: loadedModelId === m.id || loadedModelId === runtimeId,
          });
        }
      } catch {
        // Ignore single cache check failure
      }
    }
    return cached;
  }

  async function loadVariant(runtimeId, webllm, initProgressCallback) {
    if (!engine) {
      engine = await webllm.CreateMLCEngine(runtimeId, { initProgressCallback });
    } else if (loadedModelId !== runtimeId) {
      await engine.reload(runtimeId, undefined, { initProgressCallback });
    }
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

    const primaryId = pickVariantId(modelId, webllm, false);
    try {
      await loadVariant(primaryId, webllm, initProgressCallback);
      loadedModelId = modelId;
      return engine;
    } catch (firstErr) {
      const fallbackId = pickVariantId(modelId, webllm, true);
      if (fallbackId !== primaryId) {
        engine = null;
        await loadVariant(fallbackId, webllm, initProgressCallback);
        loadedModelId = modelId;
        return engine;
      }
      throw firstErr;
    }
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
