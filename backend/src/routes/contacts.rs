use crate::routes::{auth_uid, json_err, json_ok};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::Utc;
use serde_json::{json, Value};
use std::sync::Arc;

pub async fn get_contacts(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let ids = state.store.smembers(&format!("user_contacts:{uid}")).await;
    let mut contacts = Vec::new();
    for cid in ids {
        let u = state.store.hgetall(&format!("user:{cid}")).await;
        if !u.is_empty() {
            contacts.push(json!({
                "id": cid,
                "username": u.get("username"),
                "email": u.get("email"),
                "avatar_url": u.get("avatar_url"),
                "status": u.get("status"),
                "last_seen": u.get("last_seen"),
            }));
        }
    }
    json_ok(json!({ "contacts": contacts }))
}

pub async fn add_contact(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let ident = data.get("identifier").and_then(|v| v.as_str()).unwrap_or("").trim();
    let mut contact_id = state.store.hget("username_map", ident).await;
    if contact_id.is_none() {
        contact_id = state.store.hget("username_map", &ident.to_lowercase()).await;
    }
    if contact_id.is_none() && ident.contains('@') {
        contact_id = state
            .store
            .hget("email_map", ident)
            .await
            .or(state.store.hget("email_map", &ident.to_lowercase()).await);
    }
    let Some(cid) = contact_id else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "User not found", "success": false }))).into_response();
    };
    if cid == uid {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "Cannot add yourself", "success": false }))).into_response();
    }
    if state.store.sismember(&format!("user_contacts:{uid}"), &cid).await {
        return json_ok(json!({ "success": true, "message": "Contact already added" }));
    }
    state.store.sadd(&format!("user_contacts:{uid}"), &cid).await;
    state.store.sadd(&format!("user_contacts:{cid}"), &uid).await;

    if let Some(ref fb) = state.firestore {
        let now = Utc::now().to_rfc3339();
        fb.set_doc(
            &format!("users/{uid}/contacts/{cid}"),
            json!({ "added_at": now, "status": "active" }),
            false,
        )
        .await;
        fb.set_doc(
            &format!("users/{cid}/contacts/{uid}"),
            json!({ "added_at": now, "status": "active" }),
            false,
        )
        .await;
    }
    json_ok(json!({ "success": true }))
}

pub async fn remove_contact(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(contact_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    state.store.srem(&format!("user_contacts:{uid}"), &contact_id).await;
    state.store.srem(&format!("user_contacts:{contact_id}"), &uid).await;

    let user_chats = state.store.smembers(&format!("user_chats:{uid}")).await;
    for chat_id in user_chats {
        let chat = state.store.hgetall(&format!("chat:{chat_id}")).await;
        if chat.get("type").map(String::as_str) == Some("direct") {
            let members = state.store.smembers(&format!("chat_members:{chat_id}")).await;
            if members.len() == 2 && members.contains(&uid) && members.contains(&contact_id) {
                state.store.srem(&format!("user_chats:{uid}"), &chat_id).await;
                state.store.srem(&format!("user_chats:{contact_id}"), &chat_id).await;
                state.store.del(&format!("chat_members:{chat_id}")).await;
                let msg_ids = state.store.lrange(&format!("chat_messages:{chat_id}"), 0, -1).await;
                for mid in msg_ids {
                    state.store.del(&format!("message:{mid}")).await;
                }
                state.store.del(&format!("chat_messages:{chat_id}")).await;
                state.store.del(&format!("chat:{chat_id}")).await;
                state.store.srem("chats:all", &chat_id).await;
                if let Some(ref fb) = state.firestore {
                    fb.delete_doc(&format!("chats/{chat_id}")).await;
                }
            }
        }
    }

    if let Some(ref fb) = state.firestore {
        fb.delete_doc(&format!("users/{uid}/contacts/{contact_id}")).await;
        fb.delete_doc(&format!("users/{contact_id}/contacts/{uid}")).await;
    }
    json_ok(json!({ "success": true }))
}

pub async fn block_user(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let blocked_id = data.get("user_id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if blocked_id.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "User ID required");
    }
    if blocked_id == uid {
        return json_err(StatusCode::BAD_REQUEST, "Cannot block yourself");
    }
    if state.store.sismember(&format!("user_blocked:{uid}"), &blocked_id).await {
        return json_err(StatusCode::BAD_REQUEST, "User already blocked");
    }
    state.store.sadd(&format!("user_blocked:{uid}"), &blocked_id).await;
    state.store.srem(&format!("user_contacts:{uid}"), &blocked_id).await;
    state.store.srem(&format!("user_contacts:{blocked_id}"), &uid).await;

    if let Some(ref fb) = state.firestore {
        fb.set_doc(
            &format!("users/{uid}/blocked/{blocked_id}"),
            json!({ "blocked_at": Utc::now().to_rfc3339(), "status": "blocked" }),
            false,
        )
        .await;
        fb.delete_doc(&format!("users/{uid}/contacts/{blocked_id}")).await;
        fb.delete_doc(&format!("users/{blocked_id}/contacts/{uid}")).await;
    }

    state
        .broadcast_to_users(
            std::slice::from_ref(&blocked_id),
            &json!({ "type": "user_blocked", "blocked_by": uid }),
        )
        .await;
    json_ok(json!({ "success": true, "message": "User blocked successfully" }))
}

pub async fn unblock_user(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let blocked_id = data.get("user_id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if blocked_id.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "User ID required");
    }
    if !state.store.sismember(&format!("user_blocked:{uid}"), &blocked_id).await {
        return json_err(StatusCode::BAD_REQUEST, "User is not blocked");
    }
    state.store.srem(&format!("user_blocked:{uid}"), &blocked_id).await;
    if let Some(ref fb) = state.firestore {
        fb.delete_doc(&format!("users/{uid}/blocked/{blocked_id}")).await;
    }
    state
        .broadcast_to_users(
            std::slice::from_ref(&blocked_id),
            &json!({ "type": "user_unblocked", "unblocked_by": uid }),
        )
        .await;
    json_ok(json!({ "success": true, "message": "User unblocked successfully" }))
}

pub async fn check_blocked_status(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(other_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if other_id.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "User ID required");
    }
    let i_blocked = state.store.sismember(&format!("user_blocked:{uid}"), &other_id).await;
    let they_blocked = state.store.sismember(&format!("user_blocked:{other_id}"), &uid).await;
    json_ok(json!({
        "i_blocked_them": i_blocked,
        "they_blocked_me": they_blocked,
        "is_blocked": i_blocked || they_blocked
    }))
}

pub async fn get_blocked_users(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let ids = state.store.smembers(&format!("user_blocked:{uid}")).await;
    let mut blocked = Vec::new();
    for bid in ids {
        let u = state.store.hgetall(&format!("user:{bid}")).await;
        if !u.is_empty() {
            blocked.push(json!({
                "id": bid,
                "username": u.get("username"),
                "avatar_url": u.get("avatar_url")
            }));
        }
    }
    json_ok(json!({ "blocked_users": blocked }))
}
