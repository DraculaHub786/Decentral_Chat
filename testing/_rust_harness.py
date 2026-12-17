"""Shared test harness launching the compiled Rust DecentralChat server in isolated memory mode."""
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
from contextlib import contextmanager
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BACKEND = ROOT / "backend"
if str(BACKEND) not in sys.path:
    sys.path.insert(0, str(BACKEND))


def _find_server_binary() -> Path:
    candidates = [
        BACKEND / "target" / "release" / "decentral_chat_server.exe",
        BACKEND / "target" / "release" / "decentral_chat_server",
        BACKEND / "target" / "debug" / "decentral_chat_server.exe",
        BACKEND / "target" / "debug" / "decentral_chat_server",
    ]
    for p in candidates:
        if p.exists():
            return p
    raise RuntimeError(
        "Compiled Rust binary not found in backend/target/{release,debug}. Run `cargo build --release` in backend/."
    )


def _free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


@contextmanager
def rust_server():
    ext_url = os.environ.get("DECENTRAL_CHAT_TEST_URL", "").strip()
    if ext_url:
        yield ext_url.rstrip("/")
        return

    bin_path = _find_server_binary()
    port = _free_port()
    tmp_dir = Path(tempfile.mkdtemp(prefix="dc_rust_test_"))
    work_dir = tmp_dir / "work"
    work_dir.mkdir(parents=True, exist_ok=True)

    env = os.environ.copy()
    env["PORT"] = str(port)
    env["REDIS_URL"] = "redis://127.0.0.1:6399"  # fast connection-refused -> clean in-memory store
    env["FIREBASE_CRED"] = str(tmp_dir / "_disabled_firebase.json")
    env["CONVERTER_WORK_DIR"] = str(work_dir)
    env["PYTHON_BIN"] = sys.executable
    env["CONVERTER_USER_HOURLY_CAP"] = "500"
    env["ENVIRONMENT"] = "test"

    proc = subprocess.Popen(
        [str(bin_path)],
        cwd=str(BACKEND),
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    base = f"http://127.0.0.1:{port}"
    try:
        deadline = time.time() + 30.0
        while time.time() < deadline:
            if proc.poll() is not None:
                out = proc.stdout.read() if proc.stdout else ""
                raise RuntimeError(f"Rust test server exited early ({proc.returncode}): {out}")
            try:
                with urllib.request.urlopen(f"{base}/health", timeout=1.5) as r:
                    if r.status == 200:
                        break
            except Exception:
                time.sleep(0.25)
        else:
            raise TimeoutError("Rust test server did not become healthy within 30s")
        yield base
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
        shutil.rmtree(tmp_dir, ignore_errors=True)
