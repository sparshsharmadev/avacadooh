(() => {
  async function requireOk(response) {
    if (response.ok) return response;
    const body = await response.json().catch(() => ({}));
    throw new Error(body.error || `Request failed (HTTP ${response.status})`);
  }

  async function pull(base, model, onProgress) {
    const response = await requireOk(await fetch(`${base}/api/pull`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ model, stream: true }),
    }));
    const reader = response.body.getReader();
    const decoder = new TextDecoder();
    let buffer = "";
    let succeeded = false;

    function handleLine(line) {
      if (!line.trim()) return;
      const update = JSON.parse(line);
      if (update.error) throw new Error(update.error);
      if (update.status === "success") succeeded = true;
      const label = update.total > 0 && typeof update.completed === "number"
        ? `${Math.min(100, Math.round(update.completed / update.total * 100))}%`
        : (update.status || "Downloading…");
      onProgress(label);
    }

    try {
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        const lines = buffer.split("\n");
        buffer = lines.pop();
        lines.forEach(handleLine);
      }
      handleLine(buffer + decoder.decode());
    } finally {
      await reader.cancel().catch(() => {});
    }
    if (!succeeded) throw new Error("The model download was interrupted. Select Download to retry.");
  }

  async function load(base, mode, model, numCtx = 2048) {
    const direct = mode === "ollama";
    await requireOk(await fetch(`${base}/api/${direct ? "generate" : "load"}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(direct
        ? { model, prompt: "", stream: false, keep_alive: "5m", options: { num_ctx: numCtx } }
        : { model }),
    }));
  }

  window.AvacadoohModels = { pull, load };
})();
