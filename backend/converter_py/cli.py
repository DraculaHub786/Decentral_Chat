"""Standalone CLI bridge for the Rust backend to run DecentralChat's converter engines."""
import asyncio
import json
import os
import sys
from pathlib import Path

_THIS_DIR = str(Path(__file__).resolve().parent)
_BACKEND_DIR = str(Path(__file__).resolve().parent.parent)
# Prevent converter_py/queue.py from shadowing Python stdlib `queue` when invoked as a script.
sys.path = [p for p in sys.path if os.path.abspath(p or ".") != os.path.abspath(_THIS_DIR)]
if _BACKEND_DIR not in sys.path:
    sys.path.insert(0, _BACKEND_DIR)

from converter_py import dispatch, jobs, registry, routes_table, settings, workspace  # noqa: E402


def cmd_probe() -> int:
    """Return engine availability and the full v2 capabilities payload as JSON."""
    caps = routes_table.capabilities()
    engines = {}
    for name, spec in registry.ENGINES.items():
        engines[name] = {
            "available": spec.available,
            "binary": spec.binary,
            "needs": list(spec.binaries) or list(spec.modules) or ["python stdlib"],
        }
    out = {
        "capabilities": caps,
        "engines": engines,
    }
    print(json.dumps(out))
    return 0


async def _run_job_cmd(args: list[str]) -> int:
    if len(args) < 5:
        print(json.dumps({"ok": False, "code": "E_CORRUPT", "error": "Invalid cli args"}))
        return 2
    job_id, input_path_str, orig_name, target_ext, options_json = args[:5]
    try:
        options = json.loads(options_json) if options_json else {}
    except json.JSONDecodeError:
        options = {}

    settings.ensure_work_dir()
    payload = Path(input_path_str).read_bytes()
    job = jobs.Job(
        job_id=job_id,
        user_id="rust-worker",
        source_ext=(orig_name.rsplit(".", 1)[-1].lower() if "." in orig_name else ""),
        target_ext=target_ext.lower().lstrip("."),
        tier="B",
    )
    try:
        ws = await dispatch.run_job(job, orig_name, payload, target_ext, options)
        res = {
            "ok": True,
            "job_id": job.job_id,
            "engine": job.engine,
            "tier": job.tier,
            "warnings": job.warnings,
            "result_files": job.result_files,
            "result_name": job.result_name,
            "output_dir": str(ws.output_dir),
        }
        print(json.dumps(res))
        return 0
    except dispatch.DispatchError as err:
        print(json.dumps({
            "ok": False,
            "code": err.code,
            "error": err.message,
        }))
        return 1
    except Exception as err:
        print(json.dumps({
            "ok": False,
            "code": "E_VERIFY_FAILED",
            "error": str(err),
        }))
        return 1


def main() -> int:
    if len(sys.argv) < 2:
        return 2
    sub = sys.argv[1]
    if sub == "probe":
        return cmd_probe()
    if sub == "run-job":
        return asyncio.run(_run_job_cmd(sys.argv[2:]))
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
