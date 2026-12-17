"""Converter health endpoint: shape, status code and degraded detection."""
import asyncio
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import requests
from aiohttp import web
from aiohttp.test_utils import TestClient, TestServer
from converter_py import health, registry
from _rust_harness import rust_server

failures = []


def check(label, condition, detail=""):
    print(f"{'PASS' if condition else 'FAIL'}  {label}")
    if not condition:
        failures.append(label)
        if detail:
            print(f"      {detail}")


async def main():
    # 1. Live Rust endpoint verification
    with rust_server() as base:
        resp = requests.get(f"{base}/api/files/convert/health", timeout=5)
        payload = resp.json()
        check("Rust endpoint answers", resp.status_code in (200, 503), f"got {resp.status_code}")
        check("payload is JSON object", isinstance(payload, dict))
        missing = payload.get("missing_engines", [])
        check("status matches engine availability",
              (resp.status_code == 200) == (not missing),
              f"status={resp.status_code} missing={missing}")
        check("status field is coherent", payload.get("status") in ("ok", "degraded", "disabled"))
        check("route counts add up",
              payload["routes"]["available"] + payload["routes"]["unavailable"] == payload["routes"]["total"],
              str(payload["routes"]))
        check("every engine is reported", set(payload["engines"]) == set(registry.ENGINES))
        check("each engine reports availability as a bool",
              all(isinstance(info["available"], bool) for info in payload["engines"].values()))
        check("queue depth is an integer", isinstance(payload["queue"]["depth"], int))
        check("response is not cacheable", resp.headers.get("Cache-Control") == "no-store")

    # 2. Degraded path check against converter_py.health
    app = web.Application()
    app.router.add_get("/api/files/convert/health", health.health_handler)
    async with TestClient(TestServer(app)) as client:
        original_available = registry.EngineSpec.available
        try:
            registry.EngineSpec.available = property(lambda self: False)
            resp2 = await client.get("/api/files/convert/health")
            payload2 = await resp2.json()
            check("all engines missing -> 503", resp2.status == 503, f"got {resp2.status}")
            check("all engines missing -> status degraded", payload2.get("status") == "degraded")
            check("all engines listed as missing", len(payload2["missing_engines"]) == len(registry.ENGINES))
        finally:
            registry.EngineSpec.available = original_available

    print()
    if failures:
        print(f"{len(failures)} CHECK(S) FAILED")
        return 1
    print("CONVERTER HEALTH CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
