import time
import json
import os
import requests
from selenium import webdriver
from selenium.webdriver.chrome.options import Options
from selenium.webdriver.common.by import By

OUTPUT_DIR = r"C:\Users\afjal\.gemini\antigravity\brain\0b31ed40-553f-487e-b6bf-aa8eb2e1a8fc"
os.makedirs(OUTPUT_DIR, exist_ok=True)

ts = int(time.time())
u1 = f"alice_{ts}"
u2 = f"bob_{ts}"
pwd = "Password123!"

# Register 2 users
r1 = requests.post("http://127.0.0.1:8080/api/auth/register", json={
    "username": u1, "password": pwd, "email": f"{u1}@example.com"
}).json()

r2 = requests.post("http://127.0.0.1:8080/api/auth/register", json={
    "username": u2, "password": pwd, "email": f"{u2}@example.com"
}).json()

token1 = r1["token"]
user1 = r1["user"]
token2 = r2["token"]
user2 = r2["user"]

headers1 = {"Authorization": f"Bearer {token1}"}
headers2 = {"Authorization": f"Bearer {token2}"}

# Create chat
chat_res = requests.post("http://127.0.0.1:8080/api/chats", headers=headers1, json={
    "type": "direct",
    "participants": [user2["id"]]
}).json()
print("Chat created:", chat_res)

options = Options()
options.add_argument('--headless=new')
options.add_argument('--window-size=1400,900')
options.add_argument('--no-sandbox')
options.add_argument('--disable-dev-shm-usage')

driver = webdriver.Chrome(options=options)

try:
    driver.get("http://127.0.0.1:8080/")
    time.sleep(1)

    driver.execute_script(f"""
        localStorage.setItem('auth_token', '{token1}');
        localStorage.setItem('current_user', JSON.stringify({json.dumps(user1)}));
        location.reload();
    """)
    time.sleep(3)

    # Click the chat in the sidebar
    try:
        items = driver.find_elements(By.CLASS_NAME, "contact-item")
        print("Found contact items:", len(items))
        if items:
            driver.execute_script("arguments[0].click();", items[0])
            time.sleep(2)
    except Exception as e:
        print("Click contact error:", e)

    # Type messages into the input field and send
    try:
        msg_input = driver.find_element(By.ID, "messageInput")
        msg_input.send_keys("Hello Bob! Welcome to the new DecentralChat interface.")
        time.sleep(0.5)
        send_btn = driver.find_element(By.ID, "sendBtn")
        driver.execute_script("arguments[0].click();", send_btn)
        time.sleep(2)

        msg_input.send_keys("Notice how sleek the message bubbles, header, and sidebar are now!")
        time.sleep(0.5)
        driver.execute_script("arguments[0].click();", send_btn)
        time.sleep(2)
    except Exception as e:
        print("Send message error:", e)

    # Desktop active chat screenshot
    active_desktop_path = os.path.join(OUTPUT_DIR, "ui_active_chat_with_messages.png")
    driver.save_screenshot(active_desktop_path)
    print(f"Saved: {active_desktop_path}")

    # Mobile active chat view (390 x 844)
    driver.set_window_size(390, 844)
    time.sleep(1)
    mobile_chat_path = os.path.join(OUTPUT_DIR, "ui_mobile_active_chat_with_messages.png")
    driver.save_screenshot(mobile_chat_path)
    print(f"Saved: {mobile_chat_path}")

    print("ALL SCREENSHOTS CAPTURED!")
finally:
    driver.quit()
