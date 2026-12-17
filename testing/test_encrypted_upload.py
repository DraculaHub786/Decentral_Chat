"""Regression checks for client-encrypted E2EE uploads + DOCX table conversion preservation."""
import io
import os
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import requests
from docx import Document
from converter_py import routes_table
from converter_py.documents import convert_document_format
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


def make_docx_with_table():
    doc = Document()
    doc.add_paragraph("Before table")
    table = doc.add_table(rows=2, cols=2)
    table.cell(0, 0).text = "Header A"
    table.cell(0, 1).text = "Header B"
    table.cell(1, 0).text = "Val 1"
    table.cell(1, 1).text = "Val 2"
    doc.add_paragraph("After table")
    buf = io.BytesIO()
    doc.save(buf)
    return buf.getvalue()


def main():
    with rust_server() as base:
        ts = int(time.time())
        u1 = f"enc_u1_{ts}"
        u2 = f"enc_u2_{ts}"
        r1 = requests.post(f"{base}/api/auth/register", json={"username": u1, "password": "Password123!", "email": f"{u1}@example.com"}, timeout=10).json()
        r2 = requests.post(f"{base}/api/auth/register", json={"username": u2, "password": "Password123!", "email": f"{u2}@example.com"}, timeout=10).json()
        h1 = {"Authorization": f"Bearer {r1['token']}"}
        h2 = {"Authorization": f"Bearer {r2['token']}"}
        chat_id = requests.post(f"{base}/api/chats", headers=h1, json={"type": "direct", "participants": [r2["user"]["id"]]}, timeout=10).json()["chat_id"]

        # 1. Encrypted image upload (magic bytes masked with AES-GCM IV) with X-File-Encrypted: 1
        cipher_blob = os.urandom(28) + b"\x9f\x11encrypted-payload-not-a-png"
        up1 = requests.post(
            f"{base}/api/upload/file",
            headers={**h1, "X-File-Encrypted": "1"},
            files={"file": ("secret_photo.png", cipher_blob, "application/octet-stream")},
            timeout=10,
        )
        check("encrypted png upload accepted with X-File-Encrypted: 1", up1.status_code == 200, up1.text)
        f1 = up1.json().get("file", {})
        check("encrypted png metadata returned", f1.get("filename") == "secret_photo.png")

        # 2. Encrypted document/archive without header would be blocked if unflagged; succeeds when flagged
        up2 = requests.post(
            f"{base}/api/upload/file",
            headers={**h1, "X-File-Encrypted": "1"},
            files={"file": ("report.docx", os.urandom(36), "application/octet-stream")},
            timeout=10,
        )
        check("encrypted docx upload accepted with X-File-Encrypted: 1", up2.status_code == 200, up2.text)

        # 3. Unflagged spoofed .png rejected by magic-byte check
        up_bad = requests.post(
            f"{base}/api/upload/file",
            headers=h1,
            files={"file": ("fake.png", b"NOT_A_PNG_HEADER_AT_ALL_123456", "image/png")},
            timeout=10,
        )
        check("spoofed unencrypted png still rejected", up_bad.status_code == 400, up_bad.status_code)

        # 4. Bind encrypted upload to message & verify recipient signed download returns exact ciphertext
        fid = f1["id"]
        msg_resp = requests.post(
            f"{base}/api/chats/{chat_id}/messages",
            headers=h1,
            json={"content": "[Encrypted file]", "type": "image", "attachments": [fid]},
            timeout=10,
        )
        check("message with encrypted attachment succeeds", msg_resp.status_code == 200, msg_resp.text)
        msgs = requests.get(f"{base}/api/chats/{chat_id}/messages", headers=h2, timeout=10).json()["messages"]
        raw_url = msgs[-1]["attachments"][0]["url"]
        hyd = requests.post(f"{base}/api/files/media-urls", headers=h2, json={"paths": [raw_url]}, timeout=10).json()
        signed_url = hyd.get("urls", {}).get(raw_url, "")
        check("recipient gets signed media URL", "?mt=" in signed_url, str(hyd))
        dl = requests.get(f"{base}{signed_url}", timeout=10)
        check("recipient signed download returns exact encrypted bytes", dl.status_code == 200 and dl.content == cipher_blob)

    # 5. DOCX table conversion preservation (direct converter_py check)
    with tempfile.TemporaryDirectory() as tmp:
        tmp_p = Path(tmp)
        docx_path = tmp_p / "table_doc.docx"
        docx_path.write_bytes(make_docx_with_table())
        html_path = tmp_p / "table_doc.html"
        txt_path = tmp_p / "table_doc.txt"
        convert_document_format(str(docx_path), str(html_path), "docx", "html")
        convert_document_format(str(docx_path), str(txt_path), "docx", "txt")
        html_out = html_path.read_text(encoding="utf-8")
        txt_out = txt_path.read_text(encoding="utf-8")
        check("docx -> html preserves table tag and cells", "<table" in html_out and "Header A" in html_out and "Val 2" in html_out)
        check("docx -> txt preserves separated cells", "Header A\tHeader B" in txt_out and "Val 1\tVal 2" in txt_out)
        check("pdf -> txt advertised by converter_py", "txt" in routes_table.supported_targets("pdf"))

    print(f"\n{len(PASSED)} passed, {len(FAILED)} failed")
    return 1 if FAILED else 0


if __name__ == "__main__":
    sys.exit(main())
