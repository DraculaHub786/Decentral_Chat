use crate::config::AppConfig;
use crate::store::Store;
use axum::{
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::Utc;
use hmac::{Hmac, Mac};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::Sha256;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;
use urlencoding::decode as url_decode;
use uuid::Uuid;

pub const MEDIA_TOKEN_TTL_SECS: i64 = 3600;
pub const MEDIA_TOKEN_QUERY_PARAM: &str = "mt";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub user_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_id: Option<String>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub token_type: Option<String>,
    pub exp: usize,
    pub iat: usize,
}

#[derive(Clone)]
pub struct RateLimiter {
    max_attempts: usize,
    window: Duration,
    entries: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
}

impl RateLimiter {
    pub fn new(max_attempts: usize, window_seconds: u64) -> Self {
        Self {
            max_attempts,
            window: Duration::from_secs(window_seconds),
            entries: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn is_rate_limited(&self, key: &str) -> bool {
        let now = Instant::now();
        let mut map = self.entries.lock().unwrap();
        let list = map.entry(key.to_string()).or_default();
        list.retain(|t| now.duration_since(*t) < self.window);
        if list.len() >= self.max_attempts {
            return true;
        }
        list.push(now);
        false
    }
}

pub fn generate_token(secret: &str, user_id: &str, days: i64) -> String {
    let now = Utc::now().timestamp();
    let claims = Claims {
        user_id: user_id.to_string(),
        token_id: None,
        token_type: None,
        exp: (now + days * 86400) as usize,
        iat: now as usize,
    };
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .unwrap_or_default()
}

pub async fn generate_refresh_token(
    secret: &str,
    store: &Store,
    user_id: &str,
    days: i64,
    device_fp: &str,
) -> String {
    let now = Utc::now().timestamp();
    let token_id = Uuid::new_v4().to_string();
    let claims = Claims {
        user_id: user_id.to_string(),
        token_id: Some(token_id.clone()),
        token_type: Some("refresh".to_string()),
        exp: (now + days * 86400) as usize,
        iat: now as usize,
    };
    let tok = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .unwrap_or_default();

    let key = format!("refresh_token:{token_id}");
    store
        .hset_map(
            &key,
            &[
                ("user_id", user_id.to_string()),
                ("device_fingerprint", device_fp.to_string()),
                ("created_at", Utc::now().to_rfc3339()),
            ],
        )
        .await;
    store.expire(&key, days * 86400).await;
    tok
}

pub fn decode_token(secret: &str, token: &str) -> Result<Claims, jsonwebtoken::errors::Error> {
    decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &Validation::default(),
    )
    .map(|d| d.claims)
}

pub fn user_id_from_headers(secret: &str, headers: &HeaderMap) -> Option<String> {
    let auth = headers.get("authorization")?.to_str().ok()?;
    let token = auth.strip_prefix("Bearer ")?;
    decode_token(secret, token).ok().map(|c| c.user_id)
}

pub fn validate_password(password: &str) -> Result<(), &'static str> {
    if password.len() < 8 {
        return Err("Password must be at least 8 characters");
    }
    if !password.chars().any(|c| c.is_ascii_uppercase()) {
        return Err("Password must contain at least one uppercase letter");
    }
    if !password.chars().any(|c| c.is_ascii_digit()) {
        return Err("Password must contain at least one digit");
    }
    Ok(())
}

pub fn resolve_safe_path(base: &Path, user_path: &Path) -> Result<PathBuf, &'static str> {
    let base_canon = std::fs::canonicalize(base).unwrap_or_else(|_| base.to_path_buf());
    let mut built = base_canon.clone();
    if user_path.is_absolute() {
        let target_canon = std::fs::canonicalize(user_path).unwrap_or_else(|_| user_path.to_path_buf());
        if target_canon.starts_with(&base_canon) {
            return Ok(target_canon);
        }
        return Err("Path traversal blocked");
    }
    for comp in user_path.components() {
        match comp {
            Component::Normal(p) => built.push(p),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err("Path traversal blocked");
            }
        }
    }
    if let Ok(canon) = std::fs::canonicalize(&built) {
        if !canon.starts_with(&base_canon) {
            return Err("Path traversal blocked");
        }
        return Ok(canon);
    }
    if !built.starts_with(&base_canon) {
        return Err("Path traversal blocked");
    }
    Ok(built)
}

pub fn normalise_media_name(name: &str) -> String {
    let mut clean = name.replace('\\', "/").trim().to_string();
    if let Some(idx) = clean.find('?') {
        clean.truncate(idx);
    }
    if let Some(idx) = clean.find('#') {
        clean.truncate(idx);
    }
    for prefix in ["/api/uploads/", "api/uploads/"] {
        if let Some(rest) = clean.strip_prefix(prefix) {
            clean = rest.to_string();
            break;
        }
    }
    clean.trim_matches('/').to_string()
}

#[derive(Serialize, Deserialize)]
struct MediaPayload {
    p: String,
    u: String,
    e: i64,
}

fn sign_body(secret: &str, body: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC key");
    mac.update(body.as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

pub fn issue_media_token(secret: &str, media_name: &str, user_id: &str) -> String {
    let payload = MediaPayload {
        p: normalise_media_name(media_name),
        u: user_id.to_string(),
        e: Utc::now().timestamp() + MEDIA_TOKEN_TTL_SECS,
    };
    let json = serde_json::to_string(&payload).unwrap_or_default();
    let body = URL_SAFE_NO_PAD.encode(json.as_bytes());
    let sig = sign_body(secret, &body);
    format!("{body}.{sig}")
}

pub fn verify_media_token(secret: &str, token: &str, media_name: &str) -> Option<String> {
    let (body, sig) = token.rsplit_once('.')?;
    if body.is_empty() || sig.is_empty() {
        return None;
    }
    let expected = sign_body(secret, body);
    if expected.as_bytes().ct_eq(sig.as_bytes()).unwrap_u8() != 1 {
        return None;
    }
    let raw = URL_SAFE_NO_PAD.decode(body).ok()?;
    let payload = serde_json::from_slice::<MediaPayload>(&raw).ok()?;
    if payload.e < Utc::now().timestamp() {
        return None;
    }
    if payload.p != normalise_media_name(media_name) || payload.u.is_empty() {
        return None;
    }
    Some(payload.u)
}

pub fn signed_media_url(secret: &str, media_name: &str, user_id: &str) -> String {
    let norm = normalise_media_name(media_name);
    let tok = issue_media_token(secret, &norm, user_id);
    format!("/api/uploads/{norm}?{MEDIA_TOKEN_QUERY_PARAM}={tok}")
}

pub fn query_param(query: Option<&str>, name: &str) -> Option<String> {
    let q = query?;
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == name {
                return Some(url_decode(v).unwrap_or_else(|_| v.into()).into_owned());
            }
        }
    }
    None
}

pub fn validate_file_magic(path: &Path, expected_ext: &str) -> bool {
    let ext = expected_ext.to_ascii_lowercase();
    let ext = ext.trim_start_matches('.');
    let Ok(bytes) = std::fs::read(path) else { return false; };
    if bytes.is_empty() {
        return false;
    }
    let header = &bytes[..bytes.len().min(65536)];

    let zip_marker: Option<&[u8]> = match ext {
        "docx" => Some(b"word/"),
        "xlsx" => Some(b"xl/"),
        "pptx" => Some(b"ppt/"),
        "odt" | "ods" | "odp" | "epub" => Some(b"mimetype"),
        "jar" => Some(b""),
        _ => None,
    };
    if let Some(marker) = zip_marker {
        if !header.starts_with(b"PK\x03\x04") {
            return false;
        }
        return marker.is_empty() || header.windows(marker.len()).any(|w| w == marker);
    }

    if matches!(ext, "doc" | "xls" | "ppt") {
        return header.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1");
    }

    if matches!(ext, "html" | "htm") {
        return true;
    }
    if matches!(ext, "txt" | "md" | "csv" | "rtf" | "svg" | "json" | "xml") {
        let lower = String::from_utf8_lossy(&header[..header.len().min(4096)]).to_ascii_lowercase();
        return !lower.contains("<script") && !lower.contains("<?php");
    }

    match ext {
        "webp" => header.len() >= 12 && &header[..4] == b"RIFF" && &header[8..12] == b"WEBP",
        "mp4" | "m4a" | "mov" => header.len() >= 8 && &header[4..8] == b"ftyp",
        "png" => header.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" => header.starts_with(b"\xff\xd8\xff"),
        "gif" => header.starts_with(b"GIF87a") || header.starts_with(b"GIF89a"),
        "bmp" => header.starts_with(b"BM"),
        "ico" => header.starts_with(b"\x00\x00\x01\x00"),
        "tiff" | "tif" => header.starts_with(b"II*\x00") || header.starts_with(b"MM\x00*"),
        "pdf" => header.starts_with(b"%PDF"),
        "mp3" => {
            header.starts_with(b"ID3")
                || header.starts_with(b"\xff\xfb")
                || header.starts_with(b"\xff\xf3")
                || header.starts_with(b"\xff\xf2")
        }
        "flac" => header.starts_with(b"fLaC"),
        "ogg" | "opus" => header.starts_with(b"OggS"),
        "webm" | "mkv" => header.starts_with(b"\x1a\x45\xdf\xa3"),
        "wav" | "avi" => header.starts_with(b"RIFF"),
        _ => {
            let lower = String::from_utf8_lossy(&header[..header.len().min(4096)]).to_ascii_lowercase();
            !lower.contains("<script") && !lower.contains("<?php")
        }
    }
}

pub fn is_admin(cfg: &AppConfig, headers: &HeaderMap) -> bool {
    let Some(uid) = user_id_from_headers(&cfg.secret_key, headers) else { return false; };
    if !cfg.admin_user_ids.is_empty() {
        return cfg.admin_user_ids.iter().any(|a| a == &uid);
    }
    cfg.debug
}

pub fn client_ip(cfg: &AppConfig, headers: &HeaderMap, addr: Option<SocketAddr>) -> String {
    if cfg.trust_proxy {
        if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            if let Some(first) = xff.split(',').map(str::trim).find(|s| !s.is_empty()) {
                return first.to_string();
            }
        }
    }
    addr.map(|a| a.ip().to_string()).unwrap_or_else(|| "unknown".to_string())
}

pub fn is_truthy_header(headers: &HeaderMap, name: &str) -> bool {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false)
}

fn origin_host_scheme(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let host_port = rest.split('/').next()?;
    Some((scheme.to_ascii_lowercase(), host_port.to_ascii_lowercase()))
}

pub async fn csrf_and_security_headers(
    State(state): State<Arc<crate::state::AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let method = req.method().clone();
    let headers = req.headers().clone();
    let host = headers
        .get("host")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("localhost:8080")
        .to_string();
    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("http")
        .to_string();

    if !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS) {
        let origin = headers.get("origin").and_then(|v| v.to_str().ok()).unwrap_or("").trim();
        let referer = headers.get("referer").and_then(|v| v.to_str().ok()).unwrap_or("").trim();
        if !origin.is_empty() || !referer.is_empty() {
            let check = if !origin.is_empty() { origin } else { referer };
            let mut allowed = vec![
                "http://localhost:8080".to_string(),
                "http://127.0.0.1:8080".to_string(),
                "http://localhost:5173".to_string(),
                "http://127.0.0.1:5173".to_string(),
                format!("{scheme}://{host}"),
            ];
            if !state.config.allowed_origin.is_empty() && state.config.allowed_origin != "*" {
                allowed.push(state.config.allowed_origin.clone());
            }
            let ok = origin_host_scheme(check).is_some_and(|(cs, cn)| {
                allowed
                    .iter()
                    .filter_map(|a| origin_host_scheme(a))
                    .any(|(as_, an)| cs == as_ && cn == an)
            });
            if !ok {
                return (StatusCode::FORBIDDEN, Json(json!({"error": "Forbidden"}))).into_response();
            }
        }
    }

    let mut resp = next.run(req).await;
    let own = format!("{scheme}://{host}");
    let csp = format!(
        "default-src 'self'; img-src 'self' data: blob: https:; media-src 'self' blob: https:; \
         connect-src 'self' {own} ws: wss: https://www.googleapis.com https://accounts.google.com; \
         font-src 'self' https:; style-src 'self' 'unsafe-inline' https:; \
         script-src 'self' 'unsafe-inline' https:; frame-src 'self' {own} https://accounts.google.com https://*.google.com"
    );
    let h = resp.headers_mut();
    h.insert("X-Content-Type-Options", HeaderValue::from_static("nosniff"));
    h.insert("X-Frame-Options", HeaderValue::from_static("DENY"));
    h.insert("X-XSS-Protection", HeaderValue::from_static("1; mode=block"));
    if let Ok(val) = HeaderValue::from_str(&csp) {
        h.insert("Content-Security-Policy", val);
    }
    resp
}
