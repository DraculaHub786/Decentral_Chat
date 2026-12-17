"""Check React frontend modules (legacyController + emojiDatabase) for syntax errors and v2/E2EE wiring."""
import shutil
import subprocess
import sys
from pathlib import Path

root = Path(__file__).resolve().parent.parent
controller_js = root / "frontend" / "src" / "runtime" / "legacyController.js"
emoji_js = root / "frontend" / "src" / "data" / "emojiDatabase.js"
text = controller_js.read_text(encoding="utf-8", errors="replace")

# 1. Syntax check via node if available.
node = shutil.which("node")
failed = False
if node:
    for path in (emoji_js, controller_js):
        result = subprocess.run([node, "--check", str(path)], capture_output=True, text=True)
        print(f"node --check ({path.name}):", "OK" if result.returncode == 0 else "FAILED")
        if result.returncode != 0:
            print(result.stderr[:2000])
            failed = True
else:
    print("node not found; skipping syntax check")

# 2. Leftover v1 endpoint usage.
print("\nleftover v1 references:")
for needle in ("files/convert`", "files/convert?", "conversion-formats",
               "conversion-progress", "__converted"):
    hits = [i for i, line in enumerate(text.splitlines(), 1) if needle in line]
    print(f"  {needle:24s} -> {len(hits)} hit(s) {hits[:6]}")

# 3. New v2 wiring present.
print("\nv2 wiring present:")
for needle in ("files/capabilities", "files/formats", "files/jobs",
               "result?token=", "CryptoEngine.encryptBuffer"):
    cnt = text.count(needle)
    print(f"  {needle:26s} -> {cnt} occurrence(s)")
    if cnt == 0:
        failed = True

# 4. Ensure built bundle exists
dist_index = root / "frontend" / "dist" / "index.html"
print("dist/index.html present:", dist_index.exists())

sys.exit(1 if failed else 0)
