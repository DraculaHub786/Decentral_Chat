"""Attachment chat binding & authorization checks against the Rust server."""
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import requests
from PIL import Image
import io
from _rust_harness import rust_server

PASSED = []
FAILED = []


def check(name, cond, detail=""):
    if cond:
        PASSED.append(name)
        print("  PASS  " + name)
    else:
        FAILED.append(f"{name} ({detail})")
        print("  FAIL  " + name + "  " + str(detail))


def make_png():
    buf = io.BytesIO()
    Image.new("RGB", (16, 16), (40, 120, 220)).save(buf, format="PNG")
    return buf.getvalue()


def reg(base, uname):
    r = requests.post(
        f"{base}/api/auth/register",
        json={"username": uname, "password": "Password123!", "email": f"{uname}@example.com"},
        timeout=10,
    ).json()
    return r["token"], r["user"]["id"]


def main():
    print("[attachments] chat binding & entitlement")
    with rust_server() as base:
        ts = int(time.time())
        ta, ua = reg(base, f"att_alice_{ts}")
        tb, ub = reg(base, f"att_bob_{ts}")
        tc, _ = reg(base, f"att_mallory_{ts}")
        ha = {"Authorization": f"Bearer {ta}"}
        hb = {"Authorization": f"Bearer {tb}"}
        hc = {"Authorization": f"Bearer {tc}"}

        chat_id = requests.post(f"{base}/api/chats", headers=ha, json={"type": "direct", "participants": [ub]}, timeout=10).json()["chat_id"]
        up = requests.post(f"{base}/api/upload/file", headers=ha, files={"file": ("clip.png", make_png(), "image/png")}, timeout=10).json()["file"]
        fid = up["id"]
        furl = up["url"]

        # Before attachment message, bob cannot access alice's unattached file; after message, bob can
        check("unattached file denied to bob", requests.get(f"{base}{furl}", headers=hb, timeout=5).status_code == 403)
        msg = requests.post(f"{base}/api/chats/{chat_id}/messages", headers=ha, json={"content": "file", "type": "image", "attachments": [fid]}, timeout=10)
        check("message binds attachment to chat", msg.status_code == 200)
        check("chat member bob can download bound file", requests.get(f"{base}{furl}", headers=hb, timeout=5).status_code == 200)
        check("non-member mallory still refused", requests.get(f"{base}{furl}", headers=hc, timeout=5).status_code == 403)

    print(f"\n{len(PASSED)} passed, {len(FAILED)} failed")
    return 1 if FAILED else 0


if __name__ == "__main__":
    sys.exit(main())
