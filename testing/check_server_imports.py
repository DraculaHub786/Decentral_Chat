"""Confirm the compiled Rust server boots and serves all v2, health, and converter capabilities."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import requests
from converter_py import routes_table
from _rust_harness import rust_server

with rust_server() as base:
    health = requests.get(f"{base}/health", timeout=5)
    assert health.status_code == 200, health.text

    conv_health = requests.get(f"{base}/api/files/convert/health", timeout=5)
    assert conv_health.status_code == 200, conv_health.text
    print("converter health:", conv_health.json().get("status"))

    caps = requests.get(f"{base}/api/files/capabilities", timeout=5)
    assert caps.status_code == 200, caps.text
    routes = caps.json().get("routes", [])
    print("capabilities routes:", len(routes))
    assert len(routes) >= 350

    fmts = requests.get(f"{base}/api/files/formats", timeout=5)
    assert fmts.status_code == 200, fmts.text
    assert "docx" in fmts.json().get("sources", []), f"missing docx source: {fmts.json()}"
    docx_q = requests.get(f"{base}/api/files/formats?ext=docx", timeout=5)
    assert docx_q.status_code == 200 and "pdf" in docx_q.json().get("formats", []), docx_q.text

    # Registry coherence checks
    docx_targets = routes_table.supported_targets("docx")
    zip_targets = routes_table.supported_targets("zip")
    print("docx targets:", docx_targets)
    print("zip targets :", zip_targets)
    assert "zip" in docx_targets, "docx -> zip should be advertised"
    assert zip_targets == ["tar"], f"zip should only re-pack to tar, got {zip_targets!r}"

    for ext in ("docx", "png", "pdf", "zip"):
        for target in routes_table.supported_targets(ext):
            route = routes_table.lookup(ext, target)
            assert route is not None, f"advertised {ext}->{target} has no usable route"
            assert route.available_engine(), f"advertised {ext}->{target} has no engine"

print("\nRUST SERVER & CONVERTER CAPABILITIES OK")
