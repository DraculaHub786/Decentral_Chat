"""Regression test for E2EE attachments hitting magic-byte validation.

Non-image files are encrypted client-side with AES-GCM before upload, so the
server receives ciphertext that cannot look like a DOCX/PPTX zip. The upload
handler must store explicitly-encrypted attachments without content inspection
while continuing to reject plaintext files whose bytes don't match the
extension.
"""
import asyncio
import json
import pathlib
import sys

BACKEND = pathlib.Path(__file__).resolve().parent.parent / "backend"
sys.path.insert(0, str(BACKEND))

from app.globals import g
from app.core._mockredis import MockRedis
from app.core.config import UPLOAD_DIR
from app.files import handlers
from app.files.converters import routes_table
from app.files.converters.documents import convert_document_format

PASSED = []
FAILED = []
SAMPLE_PDF = pathlib.Path(__file__).resolve().parent.parent / "test_conversions" / "test_output.pdf"


def check(name, condition, detail=""):
    if condition:
        PASSED.append(name)
        print("  PASS  " + name)
    else:
        FAILED.append(name + " (" + str(detail) + ")")
        print("  FAIL  " + name + "  " + str(detail))


class Part:
    def __init__(self, filename, data):
        self.filename = filename
        self._data = data
        self._sent = False

    async def read_chunk(self):
        if self._sent:
            return b""
        self._sent = True
        return self._data


class Reader:
    def __init__(self, part):
        self.part = part
        self._sent = False

    async def next(self):
        if self._sent:
            return None
        self._sent = True
        return self.part


class StubRequest:
    def __init__(self, filename, data, encrypted=False):
        self.headers = {"User-Agent": "Mozilla/5.0"}
        if encrypted:
            self.headers["X-File-Encrypted"] = "1"
        self._reader = Reader(Part(filename, data))

    async def multipart(self):
        return self._reader


async def test_auto_targets_are_registry_backed():
    print("\n[converter] target auto-detection")
    targets = routes_table.supported_targets("pdf")
    check("pdf has conversion targets", len(targets) > 0, targets)
    check("pdf -> docx available", "docx" in targets, targets)
    check("pdf -> pptx available", "pptx" in targets, targets)
    check("auto resolves a valid target",
          routes_table.resolve_target("pdf") in targets,
          routes_table.resolve_target("pdf"))
    check("requested valid target honoured",
          routes_table.resolve_target("pdf", "docx") == "docx")
    check("unsupported request falls back",
          routes_table.resolve_target("pdf", "exe") in targets)
    check("unknown source has no target",
          routes_table.resolve_target("exe") is None)


async def test_encrypted_upload_bypasses_magic_check():
    print("\n[upload] E2EE ciphertext")
    g.redis_client = MockRedis()
    g.db = None

    async def user(request):
        return "test-user"

    original = handlers.get_user_from_token
    handlers.get_user_from_token = user
    created = []
    try:
        out = pathlib.Path("tmp/test_converted.pptx")
        convert_document_format(str(SAMPLE_PDF), str(out), "pdf", "pptx")
        plain = out.read_bytes()
        out.unlink(missing_ok=True)

        # AES-GCM layout used by CryptoEngine: 12-byte IV + ciphertext + tag.
        ciphertext = b"\x00" * 12 + plain + b"\x00" * 16

        res = await handlers.upload_file(StubRequest("converted.pptx", ciphertext, True))
        body = json.loads(res.text)
        check("encrypted pptx accepted", res.status == 200, res.status)
        if res.status == 200:
            created.append(body["file"]["id"])
            check("encrypted flag returned", body["file"].get("encrypted") is True, body)
            stored = await g.redis_client.hgetall("file:" + body["file"]["id"])
            check("encrypted flag persisted", stored.get("encrypted") == "true", stored)

        res = await handlers.upload_file(StubRequest("converted.pptx", plain))
        body = json.loads(res.text)
        check("plaintext pptx still accepted", res.status == 200, res.status)
        if res.status == 200:
            created.append(body["file"]["id"])

        res = await handlers.upload_file(StubRequest("fake.pptx", ciphertext))
        check("fake plaintext pptx still rejected", res.status == 400, res.status)
    finally:
        handlers.get_user_from_token = original
        for file_id in created:
            path = pathlib.Path(UPLOAD_DIR) / "documents" / f"{file_id}.pptx"
            path.unlink(missing_ok=True)


async def main():
    await test_auto_targets_are_registry_backed()
    await test_encrypted_upload_bypasses_magic_check()
    print("\n" + str(len(PASSED)) + " passed, " + str(len(FAILED)) + " failed")
    if FAILED:
        for failure in FAILED:
            print("  - " + failure)
        return 1
    print("ALL ENCRYPTED-UPLOAD CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
