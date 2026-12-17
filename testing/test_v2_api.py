"""End-to-end test of the converter v2 HTTP API over the live Rust server."""
import io
import json
import sys
import time
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import requests
from PIL import Image
from _rust_harness import rust_server


def make_png_bytes(size=(40, 30), color=(200, 30, 90)) -> bytes:
    buf = io.BytesIO()
    Image.new("RGB", size, color).save(buf, format="PNG")
    return buf.getvalue()


def register_user(base, username):
    r = requests.post(
        f"{base}/api/auth/register",
        json={"username": username, "password": "Password123!", "email": f"{username}@example.com"},
        timeout=10,
    )
    assert r.status_code in (200, 201), r.text
    return r.json()["token"]


def post_job(base, headers, filename, data, target, options=None):
    form_data = {"target": target}
    if options:
        form_data["options"] = json.dumps(options)
    return requests.post(
        f"{base}/api/files/jobs",
        headers=headers,
        data=form_data,
        files={"file": (filename, data, "application/octet-stream")},
        timeout=15,
    )


def wait_for_state(base, headers, job_id, wanted, timeout=25.0):
    deadline = time.time() + timeout
    last = None
    while time.time() < deadline:
        resp = requests.get(f"{base}/api/files/jobs/{job_id}", headers=headers, timeout=5)
        last = resp.json()
        if last.get("state") in wanted:
            return last
        time.sleep(0.15)
    raise AssertionError(f"job {job_id} never reached {wanted}; last={last}")


def check(label, condition):
    print(f"{'PASS' if condition else 'FAIL'}  {label}")
    if not condition:
        raise AssertionError(label)


def main():
    with rust_server() as base:
        tok_a = register_user(base, f"v2_user_a_{int(time.time())}")
        tok_b = register_user(base, f"v2_user_b_{int(time.time())}")
        h_a = {"Authorization": f"Bearer {tok_a}"}
        h_b = {"Authorization": f"Bearer {tok_b}"}

        # 1. Capabilities + ETag revalidation
        caps = requests.get(f"{base}/api/files/capabilities", timeout=5)
        payload = caps.json()
        check("capabilities 200", caps.status_code == 200)
        print(f"      {len(payload['routes'])} routes, version {payload['version']}")
        again = requests.get(
            f"{base}/api/files/capabilities",
            headers={"If-None-Match": caps.headers["ETag"]},
            timeout=5,
        )
        check("ETag revalidation returns 304", again.status_code == 304)

        # 2. Formats
        fmt = requests.get(f"{base}/api/files/formats?ext=png", timeout=5)
        check("formats lists png targets", "webp" in fmt.json()["formats"])

        # 3. Async job: PNG -> WEBP
        resp = post_job(base, h_a, "sample.png", make_png_bytes(), "webp")
        body = resp.json()
        check("create job returns 202", resp.status_code == 202)
        check("job starts queued/running", body["state"] in ("queued", "running", "done"))
        job_id = body["job_id"]

        status = wait_for_state(base, h_a, job_id, ("done", "failed"))
        check("job finished done", status["state"] == "done")
        check("engine recorded", status["engine"] == "raster")
        check("tier reported", status["tier"] in ("A", "B", "C"))
        token = status["result_token"]

        # 4. Result access control
        bad = requests.get(f"{base}/api/files/jobs/{job_id}/result?token=nope", headers=h_a, timeout=5)
        check("bad token rejected 403", bad.status_code == 403)

        ok = requests.get(f"{base}/api/files/jobs/{job_id}/result?token={token}", headers=h_a, timeout=10)
        blob = ok.content
        check("result 200", ok.status_code == 200)
        check("result is real WEBP", blob[:4] == b"RIFF" and blob[8:12] == b"WEBP")

        # 5. Single-use token
        again_resp = requests.get(f"{base}/api/files/jobs/{job_id}/result?token={token}", headers=h_a, timeout=5)
        check("token is single-use", again_resp.status_code in (403, 404, 410))

        # 6. Unsupported pair -> 400 E_UNSUPPORTED
        bad_resp = post_job(base, h_a, "sample.png", make_png_bytes(), "gz")
        check(
            "png->gz is 400 E_UNSUPPORTED",
            bad_resp.status_code == 400 and bad_resp.json()["code"] == "E_UNSUPPORTED",
        )

        # zip -> tar
        archive = io.BytesIO()
        with zipfile.ZipFile(archive, "w") as bundle:
            bundle.writestr("inside.txt", b"hello")
        arc_resp = post_job(base, h_a, "bundle.zip", archive.getvalue(), "tar")
        arc_body = arc_resp.json()
        check("zip->tar accepted", arc_resp.status_code == 202)
        arc_status = wait_for_state(base, h_a, arc_body["job_id"], ("done", "failed"))
        check("zip->tar done via archive engine", arc_status["state"] == "done" and arc_status["engine"] == "archive")
        arc_get = requests.get(
            f"{base}/api/files/jobs/{arc_body['job_id']}/result?token={arc_status['result_token']}",
            headers=h_a,
            timeout=10,
        )
        check("zip->tar result is a real tar", arc_get.content[257:262] == b"ustar")

        # 7. Cross-user isolation
        resp2 = post_job(base, h_a, "second.png", make_png_bytes(color=(10, 120, 200)), "jpg")
        draft2 = resp2.json()
        status2 = wait_for_state(base, h_a, draft2["job_id"], ("done", "failed"))
        check("second job done", status2["state"] == "done")

        steal = requests.get(f"{base}/api/files/jobs/{draft2['job_id']}", headers=h_b, timeout=5)
        check("cross-user status is 404", steal.status_code == 404)
        steal2 = requests.get(
            f"{base}/api/files/jobs/{draft2['job_id']}/result?token={status2['result_token']}",
            headers=h_b,
            timeout=5,
        )
        check("cross-user result is 404", steal2.status_code == 404)

        # 8. Cancel removes the job
        resp3 = post_job(base, h_a, "third.png", make_png_bytes(color=(1, 2, 3)), "bmp")
        draft3 = resp3.json()
        cancelled = requests.delete(f"{base}/api/files/jobs/{draft3['job_id']}", headers=h_a, timeout=5)
        check("cancel accepted", cancelled.status_code == 200)
        gone = requests.get(f"{base}/api/files/jobs/{draft3['job_id']}", headers=h_a, timeout=5)
        check("cancelled job is gone", gone.status_code == 404)

    print("\nALL V2 API CHECKS PASSED")


if __name__ == "__main__":
    main()
