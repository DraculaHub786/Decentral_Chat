use crate::routes::{auth_uid, json_err, json_ok};
use crate::security::{is_admin, resolve_safe_path};
use crate::state::AppState;
use axum::{
    body::Body,
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::Utc;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;

async fn serve_file_res(path: &std::path::Path) -> Response {
    let Ok(bytes) = tokio::fs::read(path).await else {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    };
    let mime = mime_guess::from_path(path)
        .first_or_octet_stream()
        .as_ref()
        .to_string();
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .body(Body::from(bytes))
        .unwrap_or_else(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Error").into_response())
}

pub async fn serve_frontend(State(state): State<Arc<AppState>>) -> Response {
    let index = state.config.frontend_dir.join("index.html");
    if index.is_file() {
        serve_file_res(&index).await
    } else {
        (
            StatusCode::NOT_FOUND,
            format!("Frontend not found at {}", index.display()),
        )
            .into_response()
    }
}

pub async fn serve_favicon(State(state): State<Arc<AppState>>) -> Response {
    let fav = state.config.frontend_dir.join("favicon.ico");
    if fav.is_file() {
        serve_file_res(&fav).await
    } else {
        StatusCode::NO_CONTENT.into_response()
    }
}

pub async fn serve_static_asset(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
) -> Response {
    let clean = filename.trim_start_matches('/');
    let Ok(target) = resolve_safe_path(&state.config.frontend_dir, std::path::Path::new(clean)) else {
        return (StatusCode::FORBIDDEN, "Forbidden").into_response();
    };
    if target.is_file() {
        return serve_file_res(&target).await;
    }
    (StatusCode::NOT_FOUND, "Not Found").into_response()
}

pub async fn api_index(headers: HeaderMap) -> Response {
    let host = headers
        .get("host")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("localhost:8080");
    json_ok(json!({
        "service": "DecentralChat API",
        "version": "0.3.0",
        "runtime": "Rust (Axum)",
        "frontend": "React JS",
        "features": [
            "Firebase Authentication",
            "WebRTC Voice/Video Calls",
            "File Uploads (images, videos, audio, documents)",
            "Voice Messages",
            "End-to-end Encryption",
            "Group Chats",
            "Decentralized Storage (Redis)",
            "Real-time WebSocket Communication",
            "Read Receipts",
            "Typing Indicators",
            "Call History"
        ],
        "status": "running",
        "websocket": format!("ws://{host}/api/ws"),
        "endpoints": {
            "auth": "/api/auth/*",
            "users": "/api/users/*",
            "contacts": "/api/contacts",
            "chats": "/api/chats/*",
            "messages": "/api/chats/{chat_id}/messages",
            "files": "/api/upload/*",
            "calls": "/api/calls/*",
            "websocket": "/api/ws",
            "health": "/health"
        }
    }))
}

pub async fn health_check(State(state): State<Arc<AppState>>) -> Response {
    let redis_ok = state.store.ping().await;
    let redis_status = if redis_ok { "connected" } else { "disconnected" };

    let db_status = match state.firestore {
        Some(ref fb) => {
            if fb.ping().await {
                "connected"
            } else {
                "disconnected"
            }
        }
        None => "unavailable",
    };

    let deps_up = redis_ok && db_status != "disconnected";
    let status = if deps_up { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    let body = json!({
        "status": if deps_up { "healthy" } else { "unhealthy" },
        "timestamp": Utc::now().to_rfc3339(),
        "active_connections": state.active_ws_count().await,
        "active_calls": state.active_calls.read().await.len(),
        "redis": redis_status,
        "storage": db_status,
        "firebase": if state.firestore.is_some() { "connected" } else { "disconnected" }
    });
    (status, Json(body)).into_response()
}

pub async fn debug_check_user(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(username): Path<String>,
) -> Response {
    if !is_admin(&state.config, &headers) {
        return json_err(StatusCode::NOT_FOUND, "Not found");
    }
    let uid = state.store.hget("username_map", &username.to_lowercase()).await;
    let redis_user_data = if let Some(ref id) = uid {
        let u = state.store.hgetall(&format!("user:{id}")).await;
        Some(json!({
            "id": u.get("id"),
            "username": u.get("username"),
            "has_password_hash": u.get("password_hash").is_some_and(|s| !s.is_empty()),
            "auth_provider": u.get("auth_provider")
        }))
    } else {
        None
    };
    json_ok(json!({
        "username": username,
        "redis_username_map": uid,
        "redis_user_data": redis_user_data,
        "firestore_user": null
    }))
}

pub async fn debug_redis_state(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(username): Path<String>,
) -> Response {
    if !is_admin(&state.config, &headers) {
        return json_err(StatusCode::NOT_FOUND, "Not found");
    }
    if username == "all" {
        let all_users = state.store.smembers("users:all").await;
        let mut map = HashMap::new();
        for k in state.store.hkeys("username_map").await {
            if let Some(v) = state.store.hget("username_map", &k).await {
                map.insert(k, v);
            }
        }
        return json_ok(json!({
            "total_users": all_users.len(),
            "user_ids": all_users,
            "username_mappings": map
        }));
    }
    if let Some(uid) = state.store.hget("username_map", &username.to_lowercase()).await {
        let u = state.store.hgetall(&format!("user:{uid}")).await;
        let fields: Vec<String> = u.keys().cloned().collect();
        return json_ok(json!({
            "found": true,
            "user_id": uid,
            "has_password": u.get("password_hash").is_some_and(|s| !s.is_empty()),
            "fields": fields
        }));
    }
    json_ok(json!({ "found": false }))
}

pub async fn debug_user_chats(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if !is_admin(&state.config, &headers) {
        return json_err(StatusCode::NOT_FOUND, "Not found");
    }
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let chat_ids = state.store.smembers(&format!("user_chats:{uid}")).await;
    let mut chats_info = Vec::new();
    for cid in &chat_ids {
        let chat = state.store.hgetall(&format!("chat:{cid}")).await;
        let members = state.store.smembers(&format!("chat_members:{cid}")).await;
        chats_info.push(json!({
            "chat_id": cid,
            "type": chat.get("type"),
            "name": chat.get("name"),
            "member_count": members.len(),
            "members": members
        }));
    }
    json_ok(json!({
        "user_id": uid,
        "total_chats": chat_ids.len(),
        "chats": chats_info
    }))
}
