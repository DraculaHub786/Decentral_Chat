"""Guards the React converter UI contract against the Rust backend it talks to."""
import io
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
JS_PATH = ROOT / "frontend" / "src" / "runtime" / "legacyController.js"
CHAT_JSX_PATH = ROOT / "frontend" / "src" / "components" / "ChatArea.jsx"
RUST_CONV_PATH = ROOT / "backend" / "src" / "routes" / "converter.rs"

failures = []


def check(label, condition):
    print(f"{'PASS' if condition else 'FAIL'}  {label}")
    if not condition:
        failures.append(label)


def main():
    js = io.open(JS_PATH, encoding="utf-8").read()
    jsx = io.open(CHAT_JSX_PATH, encoding="utf-8").read()

    # 1. Client fallback map must not advertise unsupported targets
    start = js.index("const LOCAL_CONVERSION_MAP")
    end = js.index("function getFileExtension", start)
    conv_map = js[start:end]

    for dead_target in ("gz:", "'7z':", "rar:"):
        check(f"conversion map offers no {dead_target.rstrip(':')}",
              dead_target not in conv_map)
    check("conversion map: zip -> tar only",
          re.search(r"zip:\s*\['tar'\]", conv_map) is not None)
    check("conversion map: tar -> zip only",
          re.search(r"tar:\s*\['zip'\]", conv_map) is not None)

    # 2. Every element the batch flow touches must exist in the JSX markup.
    for element_id in ("convertAllBtn", "convertAllBtnText",
                       "convertAllBtnSpinner", "convertFileBtn",
                       "targetFormatSelect", "conversionProgress",
                       "progressFill", "progressText", "filePreviewItems"):
        check(f"#{element_id} defined in ChatArea.jsx",
              f'id="{element_id}"' in jsx)

    # 3. The handler must be defined once and reachable from the button.
    check("convertAllSelectedFiles defined exactly once",
          len(re.findall(r"function\s+convertAllSelectedFiles\s*\(", js)) == 1)
    check("convertAllSelectedFiles wired to button in ChatArea.jsx",
          "convertAllSelectedFiles" in jsx)
    check("convertAllSelectedFiles exported on window",
          "window.convertAllSelectedFiles" in js)

    # 4. Endpoints must match Rust routes.
    check("batch create endpoint used", "/files/batch" in js)
    check("batch status endpoint polled", "/files/batch/${batchId}" in js)
    check("batch result endpoint used",
          "/result?token=${encodeURIComponent(batch.result_token)}" in js)

    # 5. The ZIP must stay a normal File so E2EE applies cleanly on send.
    check("batch result wrapped in a File",
          re.search(r"new File\(\[zipBlob\]", js) is not None)

    # 6. Client cap matches Rust MAX_BATCH_FILES.
    rust_conv = io.open(RUST_CONV_PATH, encoding="utf-8").read()
    server_cap = re.search(r"MAX_BATCH_FILES:\s*usize\s*=\s*(\d+)", rust_conv)
    client_cap = re.search(r"BATCH_MAX_FILES\s*=\s*(\d+)", js)
    if server_cap and client_cap:
        check(f"batch cap matches Rust server ({client_cap.group(1)})",
              server_cap.group(1) == client_cap.group(1))
    else:
        check("batch cap constant found in both files", False)

    print()
    if failures:
        print(f"{len(failures)} CHECK(S) FAILED")
        return 1
    print("FRONTEND BATCH UI CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
