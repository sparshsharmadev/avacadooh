"""Exercise the packaged desktop backend against a fresh Ollama runtime."""

import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import tempfile
import time
from urllib.request import Request, urlopen


def free_port():
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        return listener.getsockname()[1]


def call(base, route, payload=None, timeout=8):
    if payload is None:
        request = Request(base + route)
    else:
        request = Request(base + route, json.dumps(payload).encode(), {"Content-Type": "application/json"})
    return urlopen(request, timeout=timeout)


def verify(executable):
    with tempfile.TemporaryDirectory() as work:
        work = Path(work)
        port, ollama_port = free_port(), free_port()
        while ollama_port == port:
            ollama_port = free_port()
        base = f"http://127.0.0.1:{port}"
        environment = {**os.environ, "OLLAMA_HOST": f"http://127.0.0.1:{ollama_port}", "OLLAMA_MODELS": str(work / "models"),
                       "XDG_DATA_HOME": str(work), "AVACADOOH_COMPUTE": "cpu", "AVACADOOH_NUM_THREADS": "2"}
        if sys.platform == "win32":
            environment["LOCALAPPDATA"] = str(work)
        model = "qwen2.5:0.5b"
        with (work / "avacadooh.log").open("w+", encoding="utf-8") as log:
            process = subprocess.Popen([executable, "--host", "127.0.0.1", "--port", str(port), "--no-open"],
                                       env=environment, stdout=log, stderr=subprocess.STDOUT)
            try:
                for _ in range(20):
                    if process.poll() is not None:
                        raise RuntimeError(f"Avacadooh exited with {process.returncode}")
                    try:
                        with call(base, "/api/health") as response:
                            health = json.load(response)
                        break
                    except OSError:
                        time.sleep(0.5)
                else:
                    raise TimeoutError("Avacadooh health endpoint did not respond")

                assert health["version"] == "2.0.0" and health["managed_ollama"]
                assert health["hardware"]["ram_total_bytes"] > 0 and health["compute"]["cpu_only"]
                assert health["setup_in_progress"] and not health["ollama_reachable"] and not health["models"]
                for route, asset in [("/", "index.html"), ("/models", "models.html"), ("/styles.css", "styles.css")]:
                    with call(base, route) as response:
                        assert response.read() == Path("static", asset).read_bytes(), route
                print("Desktop web assets match the source and clean runtime setup has started.", flush=True)
                with call(base, "/api/pull", {"model": model}, timeout=780) as response:
                    status = ""
                    for line in response:
                        update = json.loads(line)
                        assert not update.get("error"), update
                        if update.get("status") != status:
                            status = update.get("status", "")
                            print(status, flush=True)
                assert status == "success", status
                with call(base, "/api/load", {"model": model}, timeout=150) as response:
                    assert json.load(response)["loaded"] == model
                with call(base, "/api/chat", {"model": model, "messages": [{"role": "user", "content": "Say hello."}],
                                              "options": {"num_predict": 16}}, timeout=150) as response:
                    updates = [json.loads(line) for line in response]
                assert updates[-1]["done"] and any(update.get("message", {}).get("content") for update in updates)
                print("Packaged backend installed Ollama, downloaded the selected model, and completed a local reply.", flush=True)
            except Exception:
                log.seek(0)
                print(log.read()[-4000:], file=sys.stderr)
                for ollama_log in work.rglob("ollama.log"):
                    print(ollama_log.read_text(encoding="utf-8", errors="replace")[-4000:], file=sys.stderr)
                raise
            finally:
                if process.poll() is None:
                    if sys.platform == "win32":
                        subprocess.run(["taskkill", "/T", "/F", "/PID", str(process.pid)], check=False, capture_output=True)
                    else:
                        process.send_signal(signal.SIGINT)
                    try:
                        process.wait(timeout=10)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()


if __name__ == "__main__":
    verify(str(Path(sys.argv[1]).resolve()))
