use crate::routes::chats::{blocked_sender_set, is_chat_member};
use crate::routes::{auth_uid, json_err, json_ok};
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Deserialize)]
pub struct MessagesQuery {
    pub limit: Option<isize>,
    pub offset: Option<isize>,
}

#[derive(Deserialize)]
pub struct SearchMessagesQuery {
    pub q: Option<String>,
}

pub async fn bind_file_to_chat(state: &AppState, file_id: &str, chat_id: &str) {
    if file_id.is_empty() || chat_id.is_empty() {
        return;
    }
    state.store.hset(&format!("file:{file_id}"), "chat_id", chat_id).await;
    if let Some(ref fb) = state.firestore {
        fb.set_doc(&format!("files/{file_id}"), json!({ "chat_id": chat_id }), true).await;
    }
}

pub async fn create_message(
    state: &AppState,
    chat_id: &str,
    sender_id: &str,
    content: &str,
    message_type: &str,
    encrypted: bool,
    attachments: &[String],
    reply_to: Option<&str>,
) -> String {
    let msg_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    let reply_to_data: Option<Value> = if let Some(rid) = reply_to.filter(|s| !s.is_empty()) {
        let rmsg = state.store.hgetall(&format!("message:{rid}")).await;
        if rmsg.is_empty() {
            None
        } else {
            let rsid = rmsg.get("sender_id").cloned().unwrap_or_default();
            let rs = state.store.hgetall(&format!("user:{rsid}")).await;
            Some(json!({
                "id": rid,
                "content": rmsg.get("content").cloned().unwrap_or_default(),
                "sender": {
                    "id": rsid,
                    "username": rs.get("username").cloned().unwrap_or_else(|| "Unknown".into()),
                    "avatar_url": rs.get("avatar_url").cloned().unwrap_or_default()
                },
                "message_type": rmsg.get("message_type").cloned().unwrap_or_else(|| "text".into())
            }))
        }
    } else {
        None
    };

    let att_json = serde_json::to_string(attachments).unwrap_or_else(|_| "[]".to_string());
    let mut pairs = vec![
        ("id", msg_id.clone()),
        ("chat_id", chat_id.to_string()),
        ("sender_id", sender_id.to_string()),
        ("content", content.to_string()),
        ("encrypted", if encrypted { "True" } else { "False" }.to_string()),
        ("message_type", message_type.to_string()),
        ("reply_to", reply_to.unwrap_or("").to_string()),
        ("attachments", att_json),
        ("created_at", now.clone()),
        ("edited", "False".to_string()),
        ("deleted", "False".to_string()),
    ];
    if let Some(ref rd) = reply_to_data {
        pairs.push(("reply_to_data", rd.to_string()));
    }

    state.store.hset_map(&format!("message:{msg_id}"), &pairs).await;
    for aid in attachments {
        bind_file_to_chat(state, aid, chat_id).await;
    }

    if let Some(ref fb) = state.firestore {
        let mut fs_doc = json!({
            "id": msg_id,
            "sender_id": sender_id,
            "content": content,
            "message_type": message_type,
            "encrypted": encrypted,
            "attachments": attachments,
            "reply_to": reply_to.filter(|s| !s.is_empty()),
            "created_at": now,
            "edited": false,
            "deleted": false,
        });
        if let Some(ref rd) = reply_to_data {
            if let Some(obj) = fs_doc.as_object_mut() {
                obj.insert("reply_to_data".into(), rd.clone());
            }
        }
        fb.set_doc(&format!("chats/{chat_id}/messages/{msg_id}"), fs_doc, false).await;
    }

    state.store.lpush(&format!("chat_messages:{chat_id}"), &msg_id).await;
    state.store.ltrim(&format!("chat_messages:{chat_id}"), 0, 999).await;

    let preview: String = if message_type == "text" {
        content.chars().take(50).collect()
    } else {
        String::new()
    };
    state
        .store
        .hset_map(
            &format!("chat:{chat_id}"),
            &[
                ("last_message", preview),
                ("last_message_type", message_type.to_string()),
                ("last_message_time", now),
            ],
        )
        .await;

    broadcast_message(state, chat_id, &msg_id, sender_id).await;
    msg_id
}

async fn resolve_attachments(state: &AppState, att_ids_json: &str, include_duration: bool) -> Vec<Value> {
    let ids: Vec<String> = serde_json::from_str(att_ids_json).unwrap_or_default();
    let mut out = Vec::new();
    for aid in ids {
        if aid.is_empty() {
            continue;
        }
        let meta = state.store.hgetall(&format!("file:{aid}")).await;
        if meta.is_empty() {
            continue;
        }
        let mut obj = Map::new();
        obj.insert("id".into(), Value::String(aid));
        obj.insert("filename".into(), meta.get("filename").cloned().map(Value::String).unwrap_or(Value::Null));
        obj.insert("type".into(), meta.get("file_type").cloned().map(Value::String).unwrap_or(Value::Null));
        obj.insert(
            "size".into(),
            json!(meta.get("size").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0)),
        );
        obj.insert("url".into(), meta.get("url").cloned().map(Value::String).unwrap_or(Value::Null));
        obj.insert(
            "thumbnail_url".into(),
            meta.get("thumbnail_url").cloned().map(Value::String).unwrap_or(Value::Null),
        );
        if include_duration {
            if let Some(dur) = meta.get("duration") {
                obj.insert("duration".into(), Value::String(dur.clone()));
            }
        }
        out.push(Value::Object(obj));
    }
    out
}

pub async fn broadcast_message(state: &AppState, chat_id: &str, msg_id: &str, sender_id: &str) {
    let msg = state.store.hgetall(&format!("message:{msg_id}")).await;
    if msg.is_empty() {
        return;
    }
    let sender = state.store.hgetall(&format!("user:{sender_id}")).await;
    let reply_to_info: Option<Value> = if let Some(raw) = msg.get("reply_to_data") {
        serde_json::from_str(raw).ok()
    } else if let Some(rid) = msg.get("reply_to").filter(|s| !s.is_empty()) {
        let rmsg = state.store.hgetall(&format!("message:{rid}")).await;
        if rmsg.is_empty() {
            None
        } else {
            let rsid = rmsg.get("sender_id").cloned().unwrap_or_default();
            let rs = state.store.hgetall(&format!("user:{rsid}")).await;
            Some(json!({
                "id": rid,
                "content": rmsg.get("content").cloned().unwrap_or_default(),
                "sender": {
                    "id": rsid,
                    "username": rs.get("username").cloned().unwrap_or_else(|| "Unknown".into()),
                    "avatar_url": rs.get("avatar_url").cloned().unwrap_or_default()
                },
                "message_type": rmsg.get("message_type").cloned().unwrap_or_else(|| "text".into())
            }))
        }
    } else {
        None
    };

    let attachments = resolve_attachments(
        state,
        msg.get("attachments").map(String::as_str).unwrap_or("[]"),
        true,
    )
    .await;

    let members = state.store.smembers(&format!("chat_members:{chat_id}")).await;
    let chat = state.store.hgetall(&format!("chat:{chat_id}")).await;
    let is_direct = chat.get("type").map(String::as_str) == Some("direct");

    let mut recipients = Vec::new();
    for mid in members {
        if mid == sender_id {
            recipients.push(mid);
            continue;
        }
        if is_direct {
            let b1 = state.store.sismember(&format!("user_blocked:{mid}"), sender_id).await;
            let b2 = state.store.sismember(&format!("user_blocked:{sender_id}"), &mid).await;
            if b1 || b2 {
                continue;
            }
        }
        recipients.push(mid);
    }

    let enc = matches!(
        msg.get("encrypted").map(String::as_str).unwrap_or("false").to_ascii_lowercase().as_str(),
        "true" | "1"
    );

    let payload = json!({
        "type": "new_message",
        "chat_id": chat_id,
        "message": {
            "id": msg_id,
            "chat_id": chat_id,
            "content": msg.get("content").cloned().unwrap_or_default(),
            "encrypted": enc,
            "message_type": msg.get("message_type").cloned().unwrap_or_else(|| "text".into()),
            "attachments": attachments,
            "created_at": msg.get("created_at"),
            "edited": false,
            "reply_to": msg.get("reply_to").filter(|s| !s.is_empty()),
            "reply_to_data": reply_to_info,
            "sender": {
                "id": sender_id,
                "username": sender.get("username"),
                "avatar_url": sender.get("avatar_url")
            }
        }
    });

    state.broadcast_to_users(&recipients, &payload).await;
}

pub async fn get_messages(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(chat_id): Path<String>,
    Query(q): Query<MessagesQuery>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !is_chat_member(&state, &chat_id, &uid).await {
        return json_err(StatusCode::FORBIDDEN, "Forbidden");
    }
    let limit = q.limit.unwrap_or(50).max(1);
    let offset = q.offset.unwrap_or(0).max(0);

    let deleted_for_me: HashSet<String> = state
        .store
        .smembers(&format!("deleted_messages:{uid}"))
        .await
        .into_iter()
        .collect();
    let blocked_senders = blocked_sender_set(&state, &chat_id, &uid).await;

    let msg_ids = state
        .store
        .lrange(&format!("chat_messages:{chat_id}"), offset, offset + limit - 1)
        .await;

    let mut messages = Vec::new();
    let mut seen = HashSet::new();

    for msg_id in msg_ids {
        if !seen.insert(msg_id.clone()) || deleted_for_me.contains(&msg_id) {
            continue;
        }
        let msg = state.store.hgetall(&format!("message:{msg_id}")).await;
        if msg.is_empty() {
            continue;
        }
        let sender_id = msg.get("sender_id").cloned().unwrap_or_default();
        if blocked_senders.contains(&sender_id) {
            continue;
        }
        if msg.get("deleted").map(String::as_str) == Some("True") {
            messages.push(json!({
                "id": msg_id,
                "content": "🚫 This message was deleted",
                "deleted": true,
                "deleted_for_everyone": true,
                "created_at": msg.get("created_at"),
                "edited": false,
                "reply_to": null,
                "reply_to_data": null,
                "sender": {
                    "id": sender_id,
                    "username": "Deleted",
                    "avatar_url": ""
                }
            }));
            continue;
        }

        let sender = state.store.hgetall(&format!("user:{sender_id}")).await;
        let attachments = resolve_attachments(
            &state,
            msg.get("attachments").map(String::as_str).unwrap_or("[]"),
            false,
        )
        .await;

        let reply_to_info: Option<Value> = if let Some(raw) = msg.get("reply_to_data") {
            serde_json::from_str(raw).ok()
        } else if let Some(rid) = msg.get("reply_to").filter(|s| !s.is_empty()) {
            let rmsg = state.store.hgetall(&format!("message:{rid}")).await;
            if rmsg.is_empty() {
                None
            } else {
                let rsid = rmsg.get("sender_id").cloned().unwrap_or_default();
                let rs = state.store.hgetall(&format!("user:{rsid}")).await;
                Some(json!({
                    "id": rid,
                    "content": rmsg.get("content").cloned().unwrap_or_default(),
                    "sender": {
                        "id": rsid,
                        "username": rs.get("username").cloned().unwrap_or_else(|| "Unknown".into()),
                        "avatar_url": rs.get("avatar_url").cloned().unwrap_or_default()
                    },
                    "message_type": rmsg.get("message_type").cloned().unwrap_or_else(|| "text".into())
                }))
            }
        } else {
            None
        };

        let enc = matches!(
            msg.get("encrypted").map(String::as_str).unwrap_or("false").to_ascii_lowercase().as_str(),
            "true" | "1"
        );
        messages.push(json!({
            "id": msg_id,
            "content": msg.get("content"),
            "encrypted": enc,
            "message_type": msg.get("message_type"),
            "attachments": attachments,
            "created_at": msg.get("created_at"),
            "edited": msg.get("edited").map(String::as_str) == Some("True"),
            "reply_to": msg.get("reply_to").filter(|s| !s.is_empty()),
            "reply_to_data": reply_to_info,
            "sender": {
                "id": sender_id,
                "username": sender.get("username"),
                "avatar_url": sender.get("avatar_url")
            }
        }));
    }

    messages.reverse();
    json_ok(json!({ "messages": messages }))
}

pub async fn search_messages_in_chat(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(chat_id): Path<String>,
    Query(q): Query<SearchMessagesQuery>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let needle = q.q.unwrap_or_default().trim().to_lowercase();
    if needle.is_empty() {
        return json_ok(json!({ "messages": [] }));
    }
    if !is_chat_member(&state, &chat_id, &uid).await {
        return json_err(StatusCode::FORBIDDEN, "Forbidden");
    }

    let deleted_for_me: HashSet<String> = state
        .store
        .smembers(&format!("deleted_messages:{uid}"))
        .await
        .into_iter()
        .collect();
    let msg_ids = state.store.lrange(&format!("chat_messages:{chat_id}"), 0, -1).await;
    let mut results = Vec::new();
    for msg_id in msg_ids {
        if deleted_for_me.contains(&msg_id) {
            continue;
        }
        let msg = state.store.hgetall(&format!("message:{msg_id}")).await;
        if msg.is_empty() || msg.get("deleted").map(String::as_str) == Some("True") {
            continue;
        }
        let content = msg.get("content").cloned().unwrap_or_default();
        if !content.to_lowercase().contains(&needle) {
            continue;
        }
        let sender_id = msg.get("sender_id").cloned().unwrap_or_default();
        let sender = state.store.hgetall(&format!("user:{sender_id}")).await;
        results.push(json!({
            "id": msg_id,
            "content": content,
            "created_at": msg.get("created_at"),
            "sender": {
                "id": sender_id,
                "username": sender.get("username").cloned().unwrap_or_else(|| "Unknown".into()),
                "avatar_url": sender.get("avatar_url").cloned().unwrap_or_default()
            }
        }));
    }
    results.sort_by(|a, b| {
        let ta = a.get("created_at").and_then(|v| v.as_str()).unwrap_or("");
        let tb = b.get("created_at").and_then(|v| v.as_str()).unwrap_or("");
        tb.cmp(ta)
    });
    results.truncate(50);
    json_ok(json!({ "messages": results }))
}

pub async fn send_message_http(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(chat_id): Path<String>,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !is_chat_member(&state, &chat_id, &uid).await {
        return json_err(StatusCode::FORBIDDEN, "Forbidden");
    }
    let content = data.get("content").and_then(|v| v.as_str()).unwrap_or("");
    let message_type = data.get("message_type").and_then(|v| v.as_str()).unwrap_or("text");
    let encrypted = data.get("encrypted").and_then(|v| v.as_bool()).unwrap_or(true);
    let attachments: Vec<String> = data
        .get("attachments")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_str().map(ToString::to_string)).collect())
        .unwrap_or_default();
    let reply_to = data.get("reply_to").and_then(|v| v.as_str());

    let message_id = create_message(
        &state,
        &chat_id,
        &uid,
        content,
        message_type,
        encrypted,
        &attachments,
        reply_to,
    )
    .await;
    json_ok(json!({ "success": true, "message_id": message_id }))
}

pub async fn delete_message(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(message_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let msg = state.store.hgetall(&format!("message:{message_id}")).await;
    if msg.get("sender_id").map(String::as_str) != Some(uid.as_str()) {
        return json_err(StatusCode::FORBIDDEN, "Can only delete own messages");
    }
    state.store.hset(&format!("message:{message_id}"), "deleted", "True").await;
    json_ok(json!({ "success": true }))
}

pub async fn edit_message(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(message_id): Path<String>,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let new_content = data.get("content").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if new_content.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Content required");
    }
    let msg = state.store.hgetall(&format!("message:{message_id}")).await;
    if msg.get("sender_id").map(String::as_str) != Some(uid.as_str()) {
        return json_err(StatusCode::FORBIDDEN, "Can only edit own messages");
    }
    state
        .store
        .hset_map(
            &format!("message:{message_id}"),
            &[
                ("content", new_content),
                ("edited", "True".into()),
                ("edited_at", Utc::now().to_rfc3339()),
            ],
        )
        .await;
    json_ok(json!({ "success": true }))
}

pub async fn delete_message_for_all(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(message_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let msg = state.store.hgetall(&format!("message:{message_id}")).await;
    if msg.is_empty() || msg.get("sender_id").map(String::as_str) != Some(uid.as_str()) {
        return json_err(StatusCode::FORBIDDEN, "Cannot delete");
    }
    if let Some(ts) = msg.get("created_at") {
        if let Ok(dt) = DateTime::parse_from_rfc3339(ts) {
            if Utc::now() - dt.with_timezone(&Utc) > Duration::hours(1) {
                return json_err(StatusCode::BAD_REQUEST, "Can only delete within 1 hour");
            }
        }
    }
    let now = Utc::now().to_rfc3339();
    state
        .store
        .hset_map(
            &format!("message:{message_id}"),
            &[
                ("deleted", "True".into()),
                ("deleted_for_everyone", "True".into()),
                ("content", "This message was deleted".into()),
                ("deleted_at", now.clone()),
            ],
        )
        .await;
    let chat_id = msg.get("chat_id").cloned().unwrap_or_default();
    if let Some(ref fb) = state.firestore {
        if !chat_id.is_empty() {
            fb.set_doc(
                &format!("chats/{chat_id}/messages/{message_id}"),
                json!({
                    "deleted": true,
                    "deleted_for_everyone": true,
                    "content": "This message was deleted",
                    "deleted_at": now
                }),
                true,
            )
            .await;
        }
    }
    let members = state.store.smembers(&format!("chat_members:{chat_id}")).await;
    state
        .broadcast_to_users(
            &members,
            &json!({
                "type": "message_deleted",
                "message_id": message_id,
                "chat_id": chat_id,
                "deleted_for_everyone": true
            }),
        )
        .await;
    json_ok(json!({ "success": true }))
}

pub async fn delete_message_for_me(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(message_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    state.store.sadd(&format!("deleted_messages:{uid}"), &message_id).await;
    if let Some(ref fb) = state.firestore {
        fb.set_doc(
            &format!("users/{uid}/deleted_messages/{message_id}"),
            json!({ "deleted_at": Utc::now().to_rfc3339() }),
            true,
        )
        .await;
    }
    json_ok(json!({ "success": true }))
}

pub async fn forward_message(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let message_id = data.get("message_id").and_then(|v| v.as_str()).unwrap_or("");
    let target_chats: Vec<String> = data
        .get("chat_ids")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_str().map(ToString::to_string)).collect())
        .unwrap_or_default();
    if message_id.is_empty() || target_chats.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Invalid request");
    }
    let msg = state.store.hgetall(&format!("message:{message_id}")).await;
    if msg.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "Message not found");
    }
    let content = msg.get("content").cloned().unwrap_or_default();
    let msg_type = msg.get("message_type").cloned().unwrap_or_else(|| "text".into());
    let enc = msg.get("encrypted").map(String::as_str) == Some("True");
    let atts: Vec<String> = serde_json::from_str(msg.get("attachments").map(String::as_str).unwrap_or("[]"))
        .unwrap_or_default();

    let mut count = 0usize;
    for cid in target_chats {
        if !is_chat_member(&state, &cid, &uid).await {
            continue;
        }
        create_message(&state, &cid, &uid, &content, &msg_type, enc, &atts, None).await;
        count += 1;
    }
    json_ok(json!({ "success": true, "forwarded_count": count }))
}
