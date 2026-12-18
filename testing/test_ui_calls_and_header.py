"""End-to-end verification of header call icon alignment and 2-peer WebRTC audio/video calling."""
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import requests
from selenium import webdriver
from selenium.webdriver.chrome.options import Options
from selenium.webdriver.common.by import By
from selenium.webdriver.support.ui import WebDriverWait
from _rust_harness import rust_server


def check(label, condition, detail=""):
    print(f"{'PASS' if condition else 'FAIL'}  {label}" + (f" ({detail})" if not condition and detail else ""))
    if not condition:
        raise AssertionError(f"{label}: {detail}")


def make_driver():
    opts = Options()
    opts.add_argument("--headless=new")
    opts.add_argument("--window-size=1280,800")
    opts.add_argument("--use-fake-ui-for-media-stream")
    opts.add_argument("--use-fake-device-for-media-stream")
    opts.add_argument("--no-sandbox")
    opts.add_argument("--disable-dev-shm-usage")
    opts.set_capability("goog:loggingPrefs", {"browser": "SEVERE"})
    return webdriver.Chrome(options=opts)


def main():
    with rust_server() as base:
        ts = int(time.time())
        u1, u2, pwd = f"call_a_{ts}", f"call_b_{ts}", "Password123!"
        r1 = requests.post(f"{base}/api/auth/register", json={"username": u1, "password": pwd, "email": f"{u1}@x.com"}, timeout=10).json()
        r2 = requests.post(f"{base}/api/auth/register", json={"username": u2, "password": pwd, "email": f"{u2}@x.com"}, timeout=10).json()
        h1 = {"Authorization": f"Bearer {r1['token']}"}
        requests.post(f"{base}/api/contacts", headers=h1, json={"identifier": u2}, timeout=5)
        requests.post(f"{base}/api/chats", headers=h1, json={"type": "direct", "participants": [r2["user"]["id"]]}, timeout=5)

        d1 = make_driver()
        d2 = make_driver()
        try:
            for d, u in ((d1, u1), (d2, u2)):
                d.get(base)
                time.sleep(1.0)
                d.find_element(By.ID, "username").send_keys(u)
                d.find_element(By.ID, "password").send_keys(pwd)
                d.find_element(By.ID, "authSubmitBtn").click()

            def wait_ready(drv):
                WebDriverWait(drv, 12).until(
                    lambda d: (
                        d.execute_script("return getComputedStyle(document.getElementById('encryptionSplash')).display") == "none"
                        and len(d.find_elements(By.CSS_SELECTOR, "#contactsList .contact-item")) > 0
                        and d.find_element(By.CSS_SELECTOR, "#contactsList .contact-item").is_displayed()
                    )
                )

            wait_ready(d1)
            wait_ready(d2)
            d1.find_element(By.CSS_SELECTOR, "#contactsList .contact-item").click()
            d2.find_element(By.CSS_SELECTOR, "#contactsList .contact-item").click()
            time.sleep(0.8)

            # 1. Verify header button icon centering
            align = d1.execute_script("""
                return ['audioCallBtn', 'videoCallBtn', 'chatSearchBtn'].map(id => {
                    const b = document.getElementById(id);
                    const s = b.querySelector('svg');
                    const br = b.getBoundingClientRect();
                    const sr = s.getBoundingClientRect();
                    return {
                        id,
                        display: getComputedStyle(b).display,
                        leftGap: Math.round(sr.left - br.left),
                        rightGap: Math.round(br.right - sr.right),
                        topGap: Math.round(sr.top - br.top),
                        bottomGap: Math.round(br.bottom - sr.bottom),
                    };
                });
            """)
            for item in align:
                check(
                    f"{item['id']} icon horizontally centered",
                    abs(item["leftGap"] - item["rightGap"]) <= 2,
                    str(item),
                )
                check(
                    f"{item['id']} icon vertically centered",
                    abs(item["topGap"] - item["bottomGap"]) <= 2,
                    str(item),
                )

            # 2. D1 -> D2 video call
            d1.find_element(By.ID, "videoCallBtn").click()
            WebDriverWait(d1, 8).until(lambda d: d.find_element(By.ID, "callOverlay").value_of_css_property("display") == "flex")
            WebDriverWait(d2, 8).until(lambda d: d.find_element(By.ID, "callOverlay").value_of_css_property("display") == "flex")
            check("caller sees CallOverlay", d1.find_element(By.ID, "callOverlay").is_displayed())
            check("callee sees incoming CallOverlay", d2.find_element(By.ID, "callOverlay").is_displayed())
            check("callee sees Answer button", d2.find_element(By.ID, "answerCallBtn").is_displayed())
            check("caller sees camera toggle wrapper", d1.find_element(By.ID, "videoToggleWrap").is_displayed())

            d2.find_element(By.ID, "answerCallBtn").click()
            WebDriverWait(d1, 15).until(lambda d: d.find_element(By.ID, "callStatus").text == "Connected")
            WebDriverWait(d2, 15).until(lambda d: d.find_element(By.ID, "callStatus").text == "Connected")
            check("caller ICE connected", d1.find_element(By.ID, "callStatus").text == "Connected")
            check("callee ICE connected", d2.find_element(By.ID, "callStatus").text == "Connected")

            d1.find_element(By.ID, "endCallBtn").click()
            WebDriverWait(d1, 6).until(lambda d: d.find_element(By.ID, "callOverlay").value_of_css_property("display") == "none")
            WebDriverWait(d2, 6).until(lambda d: d.find_element(By.ID, "callOverlay").value_of_css_property("display") == "none")
            check("video call ended cleanly on both peers", True)

            # 3. D2 -> D1 audio call (reverse direction: other device initiates!)
            d2.find_element(By.ID, "audioCallBtn").click()
            WebDriverWait(d2, 8).until(lambda d: d.find_element(By.ID, "callOverlay").value_of_css_property("display") == "flex")
            WebDriverWait(d1, 8).until(lambda d: d.find_element(By.ID, "callOverlay").value_of_css_property("display") == "flex")
            check("reverse audio call shows incoming CallOverlay on D1", d1.find_element(By.ID, "answerCallBtn").is_displayed())

            d1.find_element(By.ID, "answerCallBtn").click()
            WebDriverWait(d1, 15).until(lambda d: d.find_element(By.ID, "callStatus").text == "Connected")
            WebDriverWait(d2, 15).until(lambda d: d.find_element(By.ID, "callStatus").text == "Connected")
            check("reverse audio call ICE connected on both peers", True)

            d2.find_element(By.ID, "endCallBtn").click()
            WebDriverWait(d1, 6).until(lambda d: d.find_element(By.ID, "callOverlay").value_of_css_property("display") == "none")
            WebDriverWait(d2, 6).until(lambda d: d.find_element(By.ID, "callOverlay").value_of_css_property("display") == "none")
            check("audio call ended cleanly on both peers", True)

            for name, d in (("caller", d1), ("callee", d2)):
                severe = [l for l in d.get_log("browser") if l.get("level") == "SEVERE"]
                check(f"{name} has zero SEVERE browser errors", len(severe) == 0, str(severe))
        finally:
            d1.quit()
            d2.quit()

    print("\nCALL UI & 2-PEER WEBRTC E2E PASSED")


if __name__ == "__main__":
    main()
