"""Phase 5b: batch conversion over live Rust HTTP."""
import io
import sys
import time
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import requests
from PIL import Image
from _rust_harness import rust_server


def make_png(color):
    buf = io.BytesIO()
    Image.new("RGB", (32, 24), color).save(buf, format="PNG")
    return buf.getvalue()


def register_user(base, username):
    r = requests.post(
        f"{base}/api/auth/register",
        json={"username": username, "password": "Password123!", "email": f"{username}@example.com"},
        timeout=10,
    )
    assert r.status_code in (200, 201), r.text
    return r.json()["token"]


def check(label, condition):
    print(("PASS  " if condition else "FAIL  ") + label)
    if not condition:
        raise AssertionError(label)


def post_batch(base, headers, files, target):
    mfiles = [("file", (name, payload, "application/octet-stream")) for name, payload in files]
    return requests.post(
        f"{base}/api/files/batch",
        headers=headers,
        data={"target": target},
        files=mfiles,
        timeout=20,
    )


def wait_batch(base, headers, batch_id, timeout=30.0):
    deadline = time.time() + timeout
    last = None
    while time.time() < deadline:
        resp = requests.get(f"{base}/api/files/batch/{batch_id}", headers=headers, timeout=5)
        last = resp.json()
        if last.get("state") in ("done", "failed"):
            return last
        time.sleep(0.15)
    raise AssertionError("batch never finished; last=" + repr(last))


def main():
    with rust_server() as base:
        tok_owner = register_user(base, f"batch_owner_{int(time.time())}")
        tok_intruder = register_user(base, f"batch_intr_{int(time.time())}")
        h_owner = {"Authorization": f"Bearer {tok_owner}"}
        h_intr = {"Authorization": f"Bearer {tok_intruder}"}

        # 1. Two files, one target -> one batch, two jobs
        resp = post_batch(
            base,
            h_owner,
            [("red.png", make_png((255, 0, 0))), ("blue.png", make_png((0, 0, 255)))],
            "jpg",
        )
        body = resp.json()
        check("batch accepted 202", resp.status_code == 202)
        check("two job ids returned", len(body["job_ids"]) == 2)
        batch_id = body["batch_id"]

        status = wait_batch(base, h_owner, batch_id)
        check("batch rolled up to done", status["state"] == "done")
        check("total is 2", status["total"] == 2)
        check("both done", status["done"] == 2)

        token = status["result_token"]
        check("shared batch token present", bool(token))
        check("per-file tokens are not the batch token", all(f["result_token"] != token for f in status["files"]))

        # 2. Wrong token -> 403
        denied = requests.get(f"{base}/api/files/batch/{batch_id}/result?token=nope", headers=h_owner, timeout=5)
        check("bad token rejected 403", denied.status_code == 403)

        # 3. Correct token -> one ZIP with both results plus manifest
        ok = requests.get(f"{base}/api/files/batch/{batch_id}/result?token={token}", headers=h_owner, timeout=15)
        blob = ok.content
        check("result 200", ok.status_code == 200)
        check("result is a zip", blob[:2] == b"PK")

        with zipfile.ZipFile(io.BytesIO(blob)) as bundle:
            names = bundle.namelist()
        print("      zip entries:", names)
        check("manifest included", "manifest.json" in names)
        check("two converted files", len([n for n in names if n.lower().endswith(".jpg")]) == 2)

        # 4. Single-use result token
        again = requests.get(f"{base}/api/files/batch/{batch_id}/result?token={token}", headers=h_owner, timeout=5)
        check("batch result is single-use", again.status_code in (403, 404, 409, 410))

        # 5. Mixed batch rejected atomically
        bad = post_batch(base, h_owner, [("ok.png", make_png((1, 2, 3))), ("weird.xyz", b"junk")], "jpg")
        bad_body = bad.json()
        check("mixed batch rejected", bad.status_code == 400)
        check("rejection is E_UNSUPPORTED", bad_body.get("code") == "E_UNSUPPORTED")
        check("nothing half-queued", bad_body.get("job_ids") is None)

        # 6. Cross-user isolation
        steal = requests.get(f"{base}/api/files/batch/{batch_id}", headers=h_intr, timeout=5)
        check("cross-user status is 404", steal.status_code == 404)

    print("\nPHASE 5b BATCH API OK")


if __name__ == "__main__":
    main()
