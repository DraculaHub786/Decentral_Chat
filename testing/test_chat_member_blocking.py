"""Per-group member blocking via Rust HTTP API."""
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import requests
from _rust_harness import rust_server

failures = []


def check(label, condition, detail=""):
    print(f"{'PASS' if condition else 'FAIL'}  {label}")
    if not condition:
        failures.append(label)
        if detail:
            print(f"      {detail}")


def reg(base, uname):
    r = requests.post(
        f"{base}/api/auth/register",
        json={"username": uname, "password": "Password123!", "email": f"{uname}@example.com"},
        timeout=10,
    ).json()
    return r["token"], r["user"]["id"]


def main():
    with rust_server() as base:
        ts = int(time.time())
        t_alice, alice = reg(base, f"blk_alice_{ts}")
        t_bob, bob = reg(base, f"blk_bob_{ts}")
        t_carol, carol = reg(base, f"blk_carol_{ts}")
        t_stranger, _ = reg(base, f"blk_stranger_{ts}")

        ha = {"Authorization": f"Bearer {t_alice}"}
        hb = {"Authorization": f"Bearer {t_bob}"}
        hs = {"Authorization": f"Bearer {t_stranger}"}

        g1 = requests.post(f"{base}/api/chats", headers=ha, json={"type": "group", "name": "G1", "participants": [bob, carol]}, timeout=10).json()["chat_id"]
        g2 = requests.post(f"{base}/api/chats", headers=ha, json={"type": "group", "name": "G2", "participants": [bob, carol]}, timeout=10).json()["chat_id"]

        check("no blocks initially", requests.get(f"{base}/api/chats/{g1}/blocked", headers=ha, timeout=5).json()["blocked"] == [])

        ok = requests.post(f"{base}/api/chats/{g1}/blocked", headers=ha, json={"user_id": bob}, timeout=5)
        check("alice can block bob in g1", ok.status_code == 200)
        blk_ids = [b["id"] for b in requests.get(f"{base}/api/chats/{g1}/blocked", headers=ha, timeout=5).json()["blocked"]]
        check("bob is listed in g1 blocks for alice", blk_ids == [bob])
        check("block invisible to bob", requests.get(f"{base}/api/chats/{g1}/blocked", headers=hb, timeout=5).json()["blocked"] == [])
        check("block scoped to g1 (not g2)", requests.get(f"{base}/api/chats/{g2}/blocked", headers=ha, timeout=5).json()["blocked"] == [])

        # Authorisation guards
        check("cannot block yourself", requests.post(f"{base}/api/chats/{g1}/blocked", headers=ha, json={"user_id": alice}, timeout=5).status_code == 400)
        check("non-member cannot block", requests.post(f"{base}/api/chats/{g1}/blocked", headers=hs, json={"user_id": bob}, timeout=5).status_code == 403)

        # Hidden on read for alice, visible to carol
        requests.post(f"{base}/api/chats/{g1}/messages", headers=hb, json={"content": "From Bob", "type": "text"}, timeout=5)
        alice_msgs = requests.get(f"{base}/api/chats/{g1}/messages", headers=ha, timeout=5).json()["messages"]
        carol_msgs = requests.get(f"{base}/api/chats/{g1}/messages", headers={"Authorization": f"Bearer {t_carol}"}, timeout=5).json()["messages"]
        check("alice does not see bob message while blocked", all(m["sender"]["id"] != bob for m in alice_msgs))
        check("carol still sees bob message (not destroyed)", any(m["sender"]["id"] == bob for m in carol_msgs))

        # Unblock brings visibility back
        requests.delete(f"{base}/api/chats/{g1}/blocked/{bob}", headers=ha, timeout=5)
        alice_msgs2 = requests.get(f"{base}/api/chats/{g1}/messages", headers=ha, timeout=5).json()["messages"]
        check("alice sees bob message after unblock", any(m["sender"]["id"] == bob for m in alice_msgs2))

    print()
    if failures:
        print(f"{len(failures)} CHECK(S) FAILED")
        return 1
    print("CHAT MEMBER BLOCKING CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
