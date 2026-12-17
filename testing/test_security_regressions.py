"""Regression tests for refresh rotation grace window, file-access entitlement, and signed media tokens."""
import io
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import requests
from PIL import Image
from _rust_harness import rust_server

PASSED = []
FAILED = []


def check(name, condition, detail=""):
    if condition:
        PASSED.append(name)
        print("  PASS  " + name)
    else:
        FAILED.append(f"{name} ({detail})")
        print("  FAIL  " + name + "  " + str(detail))


def make_png():
    buf = io.BytesIO()
    Image.new("RGB", (16, 16), (220, 40, 90)).save(buf, format="PNG")
    return buf.getvalue()


def main():
    with rust_server() as base:
        ts = int(time.time())
        r_a = requests.post(f"{base}/api/auth/register", json={"username": f"sec_a_{ts}", "password": "Password123!", "email": f"sec_a_{ts}@example.com"}, timeout=10).json()
        r_b = requests.post(f"{base}/api/auth/register", json={"username": f"sec_b_{ts}", "password": "Password123!", "email": f"sec_b_{ts}@example.com"}, timeout=10).json()
        r_m = requests.post(f"{base}/api/auth/register", json={"username": f"sec_m_{ts}", "password": "Password123!", "email": f"sec_m_{ts}@example.com"}, timeout=10).json()

        ha = {"Authorization": f"Bearer {r_a['token']}"}
        hb = {"Authorization": f"Bearer {r_b['token']}"}
        hm = {"Authorization": f"Bearer {r_m['token']}"}

        # 1. Refresh rotation & grace window
        print("\n[refresh] rotation grace window")
        ref1 = r_a["refresh_token"]
        f1 = requests.post(f"{base}/api/auth/refresh", json={"refresh_token": ref1}, timeout=5)
        check("first refresh succeeds", f1.status_code == 200, f1.status_code)
        replay = requests.post(f"{base}/api/auth/refresh", json={"refresh_token": ref1}, timeout=5)
        check("replay inside grace window succeeds", replay.status_code == 200, replay.status_code)
        bad_ref = requests.post(f"{base}/api/auth/refresh", json={"refresh_token": "not-a-jwt"}, timeout=5)
        check("invalid refresh refused", bad_ref.status_code == 401, bad_ref.status_code)

        # 2. File upload entitlement & path traversal guards
        print("\n[files] serve_upload entitlement")
        up = requests.post(f"{base}/api/upload/file", headers=ha, files={"file": ("ok.png", make_png(), "image/png")}, timeout=10).json()["file"]
        furl = up["url"]
        check("anonymous request rejected", requests.get(f"{base}{furl}", timeout=5).status_code == 401)
        check("logged-in stranger rejected", requests.get(f"{base}{furl}", headers=hm, timeout=5).status_code == 403)
        check("uploader allowed", requests.get(f"{base}{furl}", headers=ha, timeout=5).status_code == 200)
        check("path traversal rejected", requests.get(f"{base}/api/uploads/../../etc/passwd", headers=ha, timeout=5).status_code in (400, 403, 404))

        # 3. Signed media tokens bound to user & chat
        print("\n[media] signed URL tokens")
        chat_id = requests.post(f"{base}/api/chats", headers=ha, json={"type": "direct", "participants": [r_b["user"]["id"]]}, timeout=10).json()["chat_id"]
        requests.post(f"{base}/api/chats/{chat_id}/messages", headers=ha, json={"content": "img", "type": "image", "attachments": [up["id"]]}, timeout=10)
        b_msgs = requests.get(f"{base}/api/chats/{chat_id}/messages", headers=hb, timeout=5).json()["messages"]
        raw_url = b_msgs[-1]["attachments"][0]["url"]
        hyd = requests.post(f"{base}/api/files/media-urls", headers=hb, json={"paths": [raw_url]}, timeout=5).json()
        mt_url = hyd.get("urls", {}).get(raw_url, "")
        check("recipient gets ?mt= signed URL", "?mt=" in mt_url, str(hyd))
        check("signed URL downloads without Authorization header", requests.get(f"{base}{mt_url}", timeout=5).status_code == 200)
        check("signed URL refused when mismatched user header sent", requests.get(f"{base}{mt_url}", headers=hm, timeout=5).status_code == 403)
        tampered = mt_url[:-3] + ("aaa" if not mt_url.endswith("aaa") else "bbb")
        check("tampered signed token refused", requests.get(f"{base}{tampered}", timeout=5).status_code in (401, 403))

    print(f"\n{len(PASSED)} passed, {len(FAILED)} failed")
    return 1 if FAILED else 0


if __name__ == "__main__":
    sys.exit(main())
