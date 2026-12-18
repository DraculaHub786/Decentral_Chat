"""End-to-end browser verification for file/image converter button clicks and sidebar file preview."""
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import requests
from PIL import Image
from selenium import webdriver
from selenium.webdriver.chrome.options import Options
from selenium.webdriver.common.by import By
from selenium.webdriver.support.ui import Select, WebDriverWait
from _rust_harness import rust_server


def check(label, condition, detail=""):
    print(f"{'PASS' if condition else 'FAIL'}  {label}" + (f" ({detail})" if not condition and detail else ""))
    if not condition:
        raise AssertionError(f"{label}: {detail}")


def main():
    with rust_server() as base:
        ts = int(time.time())
        u1, u2, pwd = f"ui_conv_1_{ts}", f"ui_conv_2_{ts}", "Password123!"
        r1 = requests.post(f"{base}/api/auth/register", json={"username": u1, "password": pwd, "email": f"{u1}@x.com"}, timeout=10).json()
        r2 = requests.post(f"{base}/api/auth/register", json={"username": u2, "password": pwd, "email": f"{u2}@x.com"}, timeout=10).json()
        h1 = {"Authorization": f"Bearer {r1['token']}"}
        requests.post(f"{base}/api/contacts", headers=h1, json={"identifier": u2}, timeout=5)
        requests.post(f"{base}/api/chats", headers=h1, json={"type": "direct", "participants": [r2["user"]["id"]]}, timeout=5)

        opts = Options()
        opts.add_argument("--headless=new")
        opts.add_argument("--window-size=1440,900")
        opts.add_argument("--no-sandbox")
        opts.add_argument("--disable-dev-shm-usage")
        opts.set_capability("goog:loggingPrefs", {"browser": "SEVERE"})

        driver = webdriver.Chrome(options=opts)
        try:
            driver.get(base)
            time.sleep(1.2)
            driver.find_element(By.ID, "username").send_keys(u1)
            driver.find_element(By.ID, "password").send_keys(pwd)
            driver.find_element(By.ID, "authSubmitBtn").click()
            time.sleep(3.2)

            driver.find_element(By.CSS_SELECTOR, "#contactsList .contact-item").click()
            time.sleep(1.0)

            with tempfile.TemporaryDirectory() as tmp:
                # 1. Image converter click flow: attach PNG -> select WEBP -> real .click() on #convertFileBtn
                png_path = Path(tmp) / "photo.png"
                Image.new("RGB", (64, 64), (80, 140, 230)).save(png_path)
                driver.find_element(By.ID, "fileInput").send_keys(str(png_path))
                time.sleep(1.2)

                btn = driver.find_element(By.ID, "convertFileBtn")
                sel = Select(driver.find_element(By.ID, "targetFormatSelect"))
                sel.select_by_value("")
                time.sleep(0.2)
                check("convertFileBtn disables when blank option selected", not btn.is_enabled())

                sel.select_by_value("webp")
                time.sleep(0.3)
                check("convertFileBtn enables after selecting webp", btn.is_enabled())

                # Real DOM click (exact user interaction)
                btn.click()
                converted_ok = False
                deadline = time.time() + 15.0
                while time.time() < deadline:
                    pt = driver.find_element(By.ID, "progressText").text
                    badge_els = driver.find_elements(By.CSS_SELECTOR, "#filePreviewItems .file-preview-convert-badge.converted")
                    if "complete" in pt.lower() or badge_els:
                        converted_ok = True
                        break
                    time.sleep(0.25)
                check("real click on #convertFileBtn converted image to WEBP", converted_ok)

                # Wait for conversion panel auto-hide
                time.sleep(1.0)
                badge_name = driver.find_element(By.CSS_SELECTOR, "#filePreviewItems .file-preview-item").get_attribute("data-file-name")
                check("converted file replaced preview with .webp", badge_name and badge_name.lower().endswith(".webp"), str(badge_name))

                # Send converted image -> verify sidebar preview is Image
                driver.find_element(By.ID, "sendBtn").click()
                time.sleep(1.8)
                prev_img = driver.find_element(By.CSS_SELECTOR, "#contactsList .contact-last-message").text
                check("image attachment preview shows Image", "Image" in prev_img, prev_img)

                # 2. Document converter click flow (md -> docx) + document send sidebar preview
                md_path = Path(tmp) / "notes.md"
                md_path.write_text("# Hello DecentralChat\n\nTest line.", encoding="utf-8")
                driver.find_element(By.ID, "fileInput").send_keys(str(md_path))
                time.sleep(1.2)

                sel = Select(driver.find_element(By.ID, "targetFormatSelect"))
                sel.select_by_value("docx")
                time.sleep(0.3)
                btn = driver.find_element(By.ID, "convertFileBtn")
                check("convertFileBtn enables for md -> docx", btn.is_enabled())
                btn.click()
                doc_conv_ok = False
                deadline = time.time() + 15.0
                last_pt = ""
                while time.time() < deadline:
                    last_pt = driver.find_element(By.ID, "progressText").text
                    badge_els = driver.find_elements(By.CSS_SELECTOR, "#filePreviewItems .file-preview-convert-badge.converted")
                    if badge_els:
                        doc_conv_ok = True
                        break
                    time.sleep(0.25)
                if not doc_conv_ok:
                    print("DEBUG progressText:", repr(last_pt))
                    print("DEBUG toast:", [e.text for e in driver.find_elements(By.CSS_SELECTOR, ".toast-item, .toast")])
                    print("DEBUG browser logs:", driver.get_log("browser"))
                check("real click on #convertFileBtn converted document to DOCX", doc_conv_ok, last_pt)

                time.sleep(1.0)
                driver.find_element(By.ID, "sendBtn").click()
                time.sleep(1.8)

                prev_file = driver.find_element(By.CSS_SELECTOR, "#contactsList .contact-last-message").text
                check("file attachment preview shows File (not No messages yet)", "File" in prev_file and "No messages yet" not in prev_file, prev_file)

                # Verify backend GET /api/chats for sender & recipient returns last_message_type=document
                h2 = {"Authorization": f"Bearer {r2['token']}"}
                for role, hdr in (("sender", h1), ("recipient", h2)):
                    chats_res = requests.get(f"{base}/api/chats", headers=hdr, timeout=5).json()["chats"]
                    check(f"{role} GET /api/chats has document last_message_type", chats_res[0].get("last_message_type") == "document", str(chats_res[0]))

                # Reload full page and check GET /api/chats UI persistence
                driver.refresh()
                WebDriverWait(driver, 10).until(lambda d: d.find_elements(By.CSS_SELECTOR, "#contactsList .contact-last-message"))
                prev_reload = driver.find_element(By.CSS_SELECTOR, "#contactsList .contact-last-message").text
                check("file attachment preview survives full reload", "File" in prev_reload and "No messages yet" not in prev_reload, prev_reload)

            severe = [l for l in driver.get_log("browser") if l.get("level") == "SEVERE"]
            check("zero browser SEVERE errors", len(severe) == 0, str(severe))
        finally:
            driver.quit()

    print("\nUI CONVERTER & FILE PREVIEW E2E PASSED")


if __name__ == "__main__":
    main()
