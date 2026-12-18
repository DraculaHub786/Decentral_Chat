# DecentralChat

> **Secure • Decentralized • Private**

A full-featured, end-to-end encrypted messaging platform powered by a **Rust (`axum` + `tokio`) backend**, a **React JS (`vite`) frontend**, and a **375-route Python media & document conversion worker**, with real-time WebSockets, WebRTC voice/video calls, E2EE file sharing, and Redis + Firebase Firestore persistence.

> **Legacy Branch Notice**: The original pre-migration Python (`aiohttp`) + Vanilla JS implementation is preserved intact on the [`legacy/python-js`](../../tree/legacy/python-js) branch.

---

## Screenshots (Live v0.3.0 — Rust + React)

| Login (Dark) | Register |
|---|---|
| ![Login](docs/login.png) | ![Register](docs/register.png) |

| Desktop Chat (Dark) | Desktop Chat (Light) |
|---|---|
| ![Chat Dark](docs/chat_dark.png) | ![Chat Light](docs/chat_light.png) |

| Contacts Split View | Calls History & Detail |
|---|---|
| ![Contacts](docs/contacts.png) | ![Calls](docs/calls.png) |

| Integrated 375-Route File Converter | Mobile Responsive View (`390×844`) |
|---|---|
| ![Converter](docs/converter.png) | ![Mobile Chat](docs/mobile_chat.png) |

---

## Features

- **End-to-End Encryption (E2EE)** — Web Crypto API ECDH P-256 key agreement + AES-GCM 256-bit client-side encryption for text messages and uploaded attachments (`X-File-Encrypted: 1`), plus signed `?mt=` HMAC media URLs.
- **Real-Time Messaging** — Rust Tokio WebSocket hub (`/api/ws`) with typing indicators, read receipts, replies, forwarding, edits, delete-for-me / delete-for-all, and message search.
- **Voice & Video Calls** — WebRTC peer-to-peer 1:1 and multi-party group calls with Google STUN + OpenRelay TURN configuration and real-time call history tracking.
- **375-Route File Conversion Engine** — Integrated async converter v2 (`/api/files/jobs`) and batch ZIP converter (`/api/files/batch`) supporting documents, PDFs, Office files, raster images, audio, video, and archives.
- **Multi-Device Responsive UI** — Adaptive 3-pane desktop layout, collapsible tablet workspace, and mobile-first WhatsApp/Telegram dual-screen navigation with native bottom sheets and Dark/Light themes.
- **Dual Persistence & Graceful Degradation** — Redis + Firebase Firestore sync when configured, falling back automatically to in-memory storage when local services are offline.
- **Auth & Verification** — Username/email/phone signup, bcrypt hashing, JWT access + rotating refresh tokens, Google OAuth Sign-In, and optional Twilio SMS verification.

---

## Tech Stack

| Layer | Technology |
|---|---|
| **Backend Server** | Rust, Axum 0.7, Tokio, Tower-HTTP, Reqwest (`rustls-tls`), `jsonwebtoken`, `bcrypt`, HMAC-SHA256 |
| **Frontend App** | React 18, Vite 5, Web Crypto API (ECDH P-256 + AES-GCM), WebRTC |
| **Media & Document Converter** | Standalone Python worker (`backend/converter_py/`): Pillow, FFmpeg, LibreOffice, Pandoc, `pdf2docx`, Poppler, PyPDF2, `python-docx`, `python-pptx`, `openpyxl` |
| **Database & Cache** | Firebase Firestore (REST v1 OAuth2 sync) + Redis (with in-memory store fallback) |
| **Storage** | Local filesystem (`backend/uploads/`) with magic-byte validation & path-traversal protection |

---

## Prerequisites

1. **Rust Toolchain** (1.78+ / `cargo`) — [rustup.rs](https://rustup.rs/)
2. **Node.js & npm** (18+) — [nodejs.org](https://nodejs.org/)
3. **Python 3.10+** (for `backend/converter_py/` conversion worker & test suite)
4. **Optional System Conversion Tools**:
   - **FFmpeg** (audio/video conversion & thumbnails)
   - **LibreOffice** (high-fidelity Office/PDF document conversion)
   - **Pandoc / Poppler** (document & PDF raster routes)
   - **Redis** (optional in development — server falls back cleanly to in-memory store)

---

## Installation & Build

### 1. Clone the repository

```bash
git clone https://github.com/DraculaHub786/Decentral_Chat.git
cd Decentral_Chat
```

### 2. Build the React JS frontend (`frontend/`)

```bash
cd frontend
pnpm install
pnpm run build
cd ..
```

This emits the production bundle to `frontend/dist/`, which the Rust server serves automatically at `/`.

### 3. Set up the Python converter worker environment

```bash
python -m venv .venv
# Windows:
.venv\Scripts\activate
# Linux / macOS:
source .venv/bin/activate

pip install -r backend/requirements-converter.txt
```

### 4. Configure environment & Firebase credentials

Copy `backend/.env.example` to `backend/.env` and customize:

```env
SECRET_KEY=replace-with-strong-secret
REDIS_URL=redis://127.0.0.1:6379
FIREBASE_CRED_PATH=firebase-config.json
PORT=8080

# Optional — Twilio for phone verification
TWILIO_ACCOUNT_SID=
TWILIO_AUTH_TOKEN=
TWILIO_PHONE_NUMBER=
```

Place your Firebase service account JSON at `backend/firebase-config.json` (optional in local dev — server runs in local/in-memory mode if absent). To enable Google Sign-In, set `window.GOOGLE_CLIENT_ID` in `frontend/index.html`.

### 5. Build and run the Rust backend (`backend/`)

```bash
cd backend
cargo build --release
cargo run --release (Usage/production command)
```

Expected startup log:

```text
INFO decentral_chat_server: DecentralChat Rust server starting on port 8080
INFO decentral_chat_server: Frontend directory: .../frontend/dist
INFO decentral_chat_server: Python converter binary: .../.venv/Scripts/python.exe
INFO decentral_chat_server: Converter probe loaded: 375 routes
INFO decentral_chat_server: Listening on http://0.0.0.0:8080
```

Open **`http://localhost:8080`** in your browser (or visit `/api` for the route manifest and `/health` for health status).

For live frontend HMR during development, run `pnpm dev` in `frontend/` (proxies `/api` and `/health` to `http://127.0.0.1:8080`).

---

## API Overview

| Method | Endpoint | Description |
|---|---|---|
| POST | `/api/auth/register` | Register user (returns JWT + refresh token) |
| POST | `/api/auth/login` | Login via username, email, or phone |
| POST | `/api/auth/refresh` | Rotate refresh token (with grace window) |
| POST | `/api/auth/google` | Google Sign-In OAuth verification |
| GET/POST | `/api/chats` | List user chats or create direct/group chat |
| GET/POST | `/api/chats/{id}/messages` | Fetch paginated messages or send message |
| POST/DELETE | `/api/chats/{id}/blocked` | Manage per-group member blocking |
| POST | `/api/upload/file` | Upload encrypted or validated media file |
| POST | `/api/files/media-urls` | Issue signed `?mt=` HMAC media URLs |
| GET | `/api/files/capabilities` | Advertised 375-route converter capabilities |
| POST/GET | `/api/files/jobs` | Queue & poll async v2 file conversions |
| POST/GET | `/api/files/batch` | Batch convert up to 20 files into a single ZIP |
| POST | `/api/calls/initiate` | Start 1:1 WebRTC call (`group/initiate` for groups) |
| GET | `/health` | Health check (`status`, `firebase`, `redis`) |
| WS | `/api/ws` | Real-time messaging, presence, typing & WebRTC signaling |

---

## Project Structure

```text
Decentral_Chat/
├── backend/
│   ├── Cargo.toml                   # Rust server crate manifest (v0.3.0)
│   ├── src/
│   │   ├── main.rs                  # Axum router, startup preload, server lifecycle
│   │   ├── config.rs                # Environment, converter limits, directory resolution
│   │   ├── store.rs                 # Async Redis store with in-memory TTL fallback
│   │   ├── firestore.rs             # Firestore v1 REST client & background sync
│   │   ├── security.rs              # JWT, ?mt= media HMAC tokens, magic-byte & CSRF guards
│   │   ├── state.rs                 # Shared AppState & WebSocket broadcast hub
│   │   └── routes/                  # auth, users, contacts, chats, messages, files, calls, ws, converter, static_admin
│   ├── converter_py/                # Standalone Python converter CLI invoked by Rust
│   └── requirements-converter.txt   # Python converter dependencies
├── frontend/
│   ├── package.json                 # React 18 + Vite 5 manifest (v0.3.0)
│   ├── vite.config.js               # Dev proxy & production build config
│   ├── index.html                   # SPA root entry
│   ├── public/                      # Static icons
│   └── src/
│       ├── App.jsx                  # Root React layout & controller mount
│       ├── components/              # AuthScreen, EncryptionSplash, NavRail, Sidebar, ChatArea, CallOverlay, Modals, Icon, SvgSprite
│       ├── data/                    # Emoji dataset
│       ├── runtime/                 # E2EE CryptoEngine, WebRTC, WebSockets, UI controller
│       └── styles/                  # Midnight Glass design tokens & responsive CSS
├── testing/                         # 18 automated test scripts + isolated Rust harness
├── docs/                            # Live application screenshots
├── RELEASE_NOTES.md                 # Changelog (v0.3.0 & prior releases)
└── README.md
```

---

## Running Tests

Ensure `frontend/dist/` (`npm run build`) and `backend/target/release/` (`cargo build --release`) are built, then run any script in `testing/` or execute all 18 tests together:

```bash
python testing/check_frontend_syntax.py
python testing/check_frontend_batch_ui.py
python testing/check_server_imports.py
python testing/test_security_regressions.py
python testing/test_v2_api.py
python testing/test_phase5b_batch_api.py
python testing/test_encrypted_upload.py
python testing/test_chat_member_blocking.py
python testing/test_attachment_backfill.py
python testing/test_converter_health.py
```

---

## Acknowledgements

Built by **DraculaHub786** with Rust (`axum`/`tokio`), React + Vite, Firebase Firestore, Redis, WebRTC, OpenRelay, FFmpeg, LibreOffice, and Pillow.
