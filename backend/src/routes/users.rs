use crate::routes::{auth_uid, json_err, json_ok};
use crate::state::AppState;
use axum::{
    extract::{Multipart, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Deserialize)]
pub struct SearchQuery {
    pub q: Option<String>,
}

pub async fn get_current_user(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let u = state.store.hgetall(&format!("user:{uid}")).await;
    if u.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "User not found");
    }
    let settings: Value = serde_json::from_str(u.get("settings").map(String::as_str).unwrap_or("{}"))
        .unwrap_or_else(|_| json!({}));
    json_ok(json!({
        "user": {
            "id": uid,
            "username": u.get("username"),
            "email": u.get("email"),
            "phone": u.get("phone"),
            "role": u.get("role"),
            "status": u.get("status"),
            "avatar_url": u.get("avatar_url"),
            "bio": u.get("bio"),
            "public_key": u.get("public_key"),
            "created_at": u.get("created_at"),
            "settings": settings
        }
    }))
}

pub async fn update_profile(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut updates_pairs: Vec<(&str, String)> = Vec::new();
    let mut updates_json = Map::new();

    if let Some(new_uname) = data.get("username").and_then(|v| v.as_str()).map(str::trim) {
        if new_uname.len() < 3 {
            return json_err(StatusCode::BAD_REQUEST, "Username must be at least 3 characters");
        }
        let existing = state.store.hget("username_map", &new_uname.to_lowercase()).await;
        if let Some(ref ex) = existing {
            if ex != &uid {
                return json_err(StatusCode::BAD_REQUEST, "Username already taken");
            }
        }
        if let Some(old) = state.store.hget(&format!("user:{uid}"), "username").await {
            if old != new_uname {
                state.store.hdel("username_map", &old.to_lowercase()).await;
                state.store.hdel("username_map", &old).await;
            }
        }
        state.store.hset("username_map", &new_uname.to_lowercase(), &uid).await;
        updates_pairs.push(("username", new_uname.to_string()));
        updates_json.insert("username".into(), Value::String(new_uname.to_string()));
    }

    if let Some(bio) = data.get("bio").and_then(|v| v.as_str()) {
        let clipped: String = bio.chars().take(500).collect();
        updates_pairs.push(("bio", clipped.clone()));
        updates_json.insert("bio".into(), Value::String(clipped));
    }

    if let Some(pk) = data.get("public_key").and_then(|v| v.as_str()).map(str::trim) {
        if !pk.is_empty() && pk.len() < 2000 {
            updates_pairs.push(("public_key", pk.to_string()));
            updates_json.insert("public_key".into(), Value::String(pk.to_string()));
        }
    }

    if let Some(av) = data.get("avatar_url").and_then(|v| v.as_str()) {
        updates_pairs.push(("avatar_url", av.to_string()));
        updates_json.insert("avatar_url".into(), Value::String(av.to_string()));
    }

    if !updates_pairs.is_empty() {
        state.store.hset_map(&format!("user:{uid}"), &updates_pairs).await;
        if let Some(ref fb) = state.firestore {
            fb.set_doc(&format!("users/{uid}"), Value::Object(updates_json.clone()), true).await;
        }
        let contacts = state.store.smembers(&format!("user_contacts:{uid}")).await;
        if !contacts.is_empty() {
            state
                .broadcast_to_users(
                    &contacts,
                    &json!({
                        "type": "user_profile_updated",
                        "user_id": uid,
                        "updates": updates_json
                    }),
                )
                .await;
        }
    }

    json_ok(json!({ "success": true, "updates": updates_json }))
}

pub async fn get_user_public_key(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(target_uid): Path<String>,
) -> Response {
    if let Err(r) = auth_uid(&state, &headers) {
        return r;
    }
    let mut pk = state.store.hget(&format!("user:{target_uid}"), "public_key").await;
    if pk.is_none() {
        if let Some(ref fb) = state.firestore {
            if let Some((_, doc)) = fb.get_doc(&format!("users/{target_uid}")).await {
                pk = doc.get("public_key").and_then(|v| v.as_str()).map(ToString::to_string);
            }
        }
    }
    match pk {
        Some(key) if !key.is_empty() => json_ok(json!({ "success": true, "public_key": key })),
        _ => json_ok(json!({ "success": false, "public_key": null, "message": "User has not set up E2E encryption" })),
    }
}

pub async fn upload_avatar(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut saved: Option<(String, Vec<u8>)> = None;
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() == Some("file") {
            let fname = field.file_name().unwrap_or("avatar.jpg").to_string();
            if let Ok(bytes) = field.bytes().await {
                saved = Some((fname, bytes.to_vec()));
            }
            break;
        }
    }
    let Some((filename, bytes)) = saved else {
        return json_err(StatusCode::BAD_REQUEST, "No file provided");
    };
    let ext = filename
        .rsplit('.')
        .next()
        .unwrap_or("jpg")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "gif" | "webp") {
        return json_err(StatusCode::BAD_REQUEST, "Invalid image format");
    }
    if bytes.len() > 5 * 1024 * 1024 {
        return json_err(StatusCode::BAD_REQUEST, "File too large (max 5MB)");
    }
    let file_id = Uuid::new_v4().to_string();
    let target = state.config.upload_dir.join("avatars").join(format!("{file_id}.{ext}"));
    if tokio::fs::write(&target, &bytes).await.is_err() {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to save avatar");
    }

    let avatar_url = format!("/api/uploads/avatars/{file_id}.{ext}");
    if let Some(old_av) = state.store.hget(&format!("user:{uid}"), "avatar_url").await {
        for prefix in ["/api/uploads/avatars/", "/uploads/avatars/"] {
            if let Some(name) = old_av.strip_prefix(prefix) {
                let _ = tokio::fs::remove_file(state.config.upload_dir.join("avatars").join(name)).await;
            }
        }
    }
    state.store.hset(&format!("user:{uid}"), "avatar_url", &avatar_url).await;
    if let Some(ref fb) = state.firestore {
        fb.set_doc(&format!("users/{uid}"), json!({ "avatar_url": avatar_url }), true).await;
    }
    json_ok(json!({ "success": true, "avatar_url": avatar_url }))
}

pub async fn update_email(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let new_email = data.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_lowercase();
    if new_email.is_empty() || !new_email.contains('@') {
        return json_err(StatusCode::BAD_REQUEST, "Invalid email");
    }
    if let Some(existing) = state.store.hget("email_map", &new_email).await {
        if existing != uid {
            return json_err(StatusCode::BAD_REQUEST, "Email already in use");
        }
    }
    if let Some(old) = state.store.hget(&format!("user:{uid}"), "email").await {
        if !old.is_empty() {
            state.store.hdel("email_map", &old.to_lowercase()).await;
        }
    }
    state.store.hset(&format!("user:{uid}"), "email", &new_email).await;
    state.store.hset("email_map", &new_email, &uid).await;
    if let Some(ref fb) = state.firestore {
        fb.set_doc(&format!("users/{uid}"), json!({ "email": new_email }), true).await;
    }
    json_ok(json!({ "success": true, "email": new_email }))
}

pub async fn update_phone(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let new_phone = data.get("phone").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let code = data.get("code").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if new_phone.is_empty() || !new_phone.starts_with('+') {
        return json_err(StatusCode::BAD_REQUEST, "Invalid phone format (must include country code)");
    }
    if code.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Verification code required");
    }
    if state.store.get(&format!("otp:{new_phone}")).await.as_deref() != Some(code.as_str()) {
        return json_err(StatusCode::BAD_REQUEST, "Invalid or expired verification code");
    }
    if let Some(existing) = state.store.hget("phone_map", &new_phone).await {
        if existing != uid {
            return json_err(StatusCode::BAD_REQUEST, "Phone already in use");
        }
    }
    if let Some(old) = state.store.hget(&format!("user:{uid}"), "phone").await {
        if !old.is_empty() {
            state.store.hdel("phone_map", &old).await;
        }
    }
    state
        .store
        .hset_map(&format!("user:{uid}"), &[("phone", new_phone.clone()), ("phone_verified", "true".into())])
        .await;
    state.store.hset("phone_map", &new_phone, &uid).await;
    state.store.del(&format!("otp:{new_phone}")).await;
    if let Some(ref fb) = state.firestore {
        fb.set_doc(&format!("users/{uid}"), json!({ "phone": new_phone, "phone_verified": true }), true)
            .await;
    }
    json_ok(json!({ "success": true, "phone": new_phone }))
}

pub async fn search_users(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<SearchQuery>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let needle = q.q.unwrap_or_default().trim().to_lowercase();
    if needle.is_empty() {
        return json_ok(json!({ "users": [] }));
    }
    let ids = state.store.smembers("users:all").await;
    let mut results = Vec::new();
    for id in ids {
        if id == uid {
            continue;
        }
        let u = state.store.hgetall(&format!("user:{id}")).await;
        if u.is_empty() {
            continue;
        }
        let uname = u.get("username").cloned().unwrap_or_default();
        let email = u.get("email").cloned().unwrap_or_default();
        if uname.to_lowercase().contains(&needle) || email.to_lowercase().contains(&needle) {
            results.push(json!({
                "id": id,
                "username": uname,
                "email": email,
                "avatar_url": u.get("avatar_url").cloned().unwrap_or_default(),
                "status": u.get("status").cloned().unwrap_or_else(|| "offline".into())
            }));
            if results.len() >= 20 {
                break;
            }
        }
    }
    json_ok(json!({ "users": results }))
}

pub async fn search_all_users(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<SearchQuery>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let needle = q.q.unwrap_or_default().trim().to_lowercase();
    if needle.len() < 2 {
        return json_ok(json!({ "users": [] }));
    }
    // Same search across indexed store (+ Firestore fallback if needed)
    let ids = state.store.smembers("users:all").await;
    let mut results = Vec::new();
    for id in ids {
        if id == uid {
            continue;
        }
        let u = state.store.hgetall(&format!("user:{id}")).await;
        if u.is_empty() {
            continue;
        }
        let uname = u.get("username").cloned().unwrap_or_default();
        let email = u.get("email").cloned().unwrap_or_default();
        if uname.to_lowercase().contains(&needle) || email.to_lowercase().contains(&needle) {
            results.push(json!({
                "id": id,
                "username": uname,
                "email": email,
                "avatar_url": u.get("avatar_url").cloned().unwrap_or_default(),
                "status": u.get("status").cloned().unwrap_or_else(|| "offline".into())
            }));
            if results.len() >= 20 {
                break;
            }
        }
    }
    json_ok(json!({ "users": results }))
}

pub async fn update_user_profile(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    update_profile(State(state), headers, Json(data)).await
}

pub async fn get_user_by_id(
    State(state): State<Arc<AppState>>,
    Path(target_id): Path<String>,
) -> Response {
    let u = state.store.hgetall(&format!("user:{target_id}")).await;
    if u.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "User not found");
    }
    json_ok(json!({
        "user": {
            "id": target_id,
            "username": u.get("username"),
            "email": u.get("email"),
            "avatar_url": u.get("avatar_url"),
            "status": u.get("status"),
            "bio": u.get("bio")
        }
    }))
}

pub async fn get_user_settings(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let u = state.store.hgetall(&format!("user:{uid}")).await;
    let settings: Value = serde_json::from_str(u.get("settings").map(String::as_str).unwrap_or("{}"))
        .unwrap_or_else(|_| json!({}));
    json_ok(json!({
        "settings": settings,
        "user": {
            "id": uid,
            "username": u.get("username"),
            "email": u.get("email"),
            "phone": u.get("phone"),
            "bio": u.get("bio"),
            "avatar_url": u.get("avatar_url"),
            "phone_verified": u.get("phone_verified").map(String::as_str) == Some("true")
        }
    }))
}

pub async fn update_user_settings(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let settings = data.get("settings").cloned().unwrap_or_else(|| json!({}));
    state.store.hset(&format!("user:{uid}"), "settings", &settings.to_string()).await;
    if let Some(ref fb) = state.firestore {
        fb.set_doc(&format!("users/{uid}"), json!({ "settings": settings }), true).await;
    }
    json_ok(json!({ "success": true }))
}
