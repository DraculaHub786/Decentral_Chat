use crate::routes::{auth_uid, json_err, json_ok};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use chrono::Utc;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::sync::Arc;
use uuid::Uuid;

pub async fn is_chat_member(state: &AppState, chat_id: &str, user_id: &str) -> bool {
    if state.store.sismember(&format!("chat_members:{chat_id}"), user_id).await {
        return true;
    }
    if let Some(ref fb) = state.firestore {
        if let Some((_, doc)) = fb.get_doc(&format!("chats/{chat_id}")).await {
            if let Some(arr) = doc.get("members").and_then(|v| v.as_array()) {
                for m in arr {
                    if m.as_str() == Some(user_id) {
                        state.store.sadd(&format!("chat_members:{chat_id}"), user_id).await;
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub async fn blocked_sender_set(state: &AppState, chat_id: &str, viewer_id: &str) -> HashSet<String> {
    state
        .store
        .smembers(&format!("chat_blocks:{chat_id}:{viewer_id}"))
        .await
        .into_iter()
        .collect()
}

pub async fn get_chats(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let chat_ids = state.store.smembers(&format!("user_chats:{uid}")).await;
    let mut chats: Vec<Value> = Vec::new();

    for chat_id in chat_ids {
        let mut chat = state.store.hgetall(&format!("chat:{chat_id}")).await;
        if chat.is_empty() {
            if let Some(ref fb) = state.firestore {
                if let Some((_, doc)) = fb.get_doc(&format!("chats/{chat_id}")).await {
                    let g = |k: &str, def: &str| {
                        doc.get(k).and_then(|v| v.as_str()).unwrap_or(def).to_string()
                    };
                    state
                        .store
                        .hset_map(
                            &format!("chat:{chat_id}"),
                            &[
                                ("id", chat_id.clone()),
                                ("type", g("type", "direct")),
                                ("name", g("name", "")),
                                ("description", g("description", "")),
                                ("avatar_url", g("avatar_url", "")),
                                ("created_by", g("created_by", "")),
                                ("created_at", g("created_at", "")),
                            ],
                        )
                        .await;
                    if let Some(members) = doc.get("members").and_then(|v| v.as_array()) {
                        for m in members.iter().filter_map(|x| x.as_str()) {
                            state.store.sadd(&format!("chat_members:{chat_id}"), m).await;
                            state.store.sadd(&format!("user_chats:{m}"), &chat_id).await;
                        }
                    }
                    chat = state.store.hgetall(&format!("chat:{chat_id}")).await;
                }
            }
            if chat.is_empty() {
                continue;
            }
        }

        let last_ids = state.store.lrange(&format!("chat_messages:{chat_id}"), 0, 0).await;
        let mut last_message = chat.get("last_message").cloned().unwrap_or_default();
        let mut last_message_time: Option<String> = chat.get("last_message_time").cloned().filter(|s| !s.is_empty());
        let mut last_message_type = chat
            .get("last_message_type")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "text".to_string());
        if let Some(mid) = last_ids.first() {
            let msg = state.store.hgetall(&format!("message:{mid}")).await;
            if !msg.is_empty() {
                last_message = msg.get("content").cloned().unwrap_or_default().chars().take(50).collect();
                last_message_time = msg.get("created_at").cloned();
                last_message_type = msg.get("message_type").cloned().unwrap_or_else(|| "text".into());
            }
        }

        let member_ids = state.store.smembers(&format!("chat_members:{chat_id}")).await;
        let ctype = chat.get("type").cloned().unwrap_or_else(|| "direct".into());
        let mut obj = Map::new();
        obj.insert("id".into(), Value::String(chat_id.clone()));
        obj.insert("type".into(), Value::String(ctype.clone()));
        obj.insert("last_message".into(), Value::String(last_message));
        obj.insert(
            "last_message_time".into(),
            last_message_time.map(Value::String).unwrap_or(Value::Null),
        );
        obj.insert("last_message_type".into(), Value::String(last_message_type));
        obj.insert("unread_count".into(), json!(0));

        if ctype == "direct" {
            if let Some(other_id) = member_ids.iter().find(|m| m.as_str() != uid) {
                let other = state.store.hgetall(&format!("user:{other_id}")).await;
                obj.insert(
                    "name".into(),
                    other.get("username").cloned().map(Value::String).unwrap_or(Value::Null),
                );
                obj.insert(
                    "avatar_url".into(),
                    other.get("avatar_url").cloned().map(Value::String).unwrap_or(Value::Null),
                );
                obj.insert(
                    "status".into(),
                    other.get("status").cloned().map(Value::String).unwrap_or(Value::Null),
                );
                obj.insert(
                    "last_seen".into(),
                    other.get("last_seen").cloned().map(Value::String).unwrap_or(Value::Null),
                );
                obj.insert("other_user_id".into(), Value::String(other_id.clone()));
            }
        } else {
            obj.insert(
                "name".into(),
                chat.get("name").cloned().map(Value::String).unwrap_or(Value::Null),
            );
            obj.insert(
                "description".into(),
                chat.get("description").cloned().map(Value::String).unwrap_or(Value::Null),
            );
            obj.insert(
                "avatar_url".into(),
                chat.get("avatar_url").cloned().map(Value::String).unwrap_or(Value::Null),
            );
            obj.insert("member_count".into(), json!(member_ids.len()));
            obj.insert("member_ids".into(), json!(member_ids));
        }
        chats.push(Value::Object(obj));
    }

    chats.sort_by(|a, b| {
        let ta = a.get("last_message_time").and_then(|v| v.as_str()).unwrap_or("");
        let tb = b.get("last_message_time").and_then(|v| v.as_str()).unwrap_or("");
        tb.cmp(ta)
    });

    json_ok(json!({ "chats": chats }))
}

pub async fn create_chat(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let chat_type = data.get("type").and_then(|v| v.as_str()).unwrap_or("direct");
    let participants: Vec<String> = data
        .get("participants")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_str().map(ToString::to_string)).collect())
        .unwrap_or_default();

    if chat_type == "direct" {
        if participants.len() != 1 {
            return json_err(StatusCode::BAD_REQUEST, "Direct chat requires 1 participant");
        }
        let other_id = &participants[0];
        let existing_chats = state.store.smembers(&format!("user_chats:{uid}")).await;
        for cid in existing_chats {
            let cd = state.store.hgetall(&format!("chat:{cid}")).await;
            if cd.get("type").map(String::as_str) == Some("direct") {
                let members = state.store.smembers(&format!("chat_members:{cid}")).await;
                if members.contains(&uid) && members.contains(other_id) {
                    return json_ok(json!({ "success": true, "chat_id": cid, "message": "Chat already exists" }));
                }
            }
        }
        let chat_id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        state
            .store
            .hset_map(
                &format!("chat:{chat_id}"),
                &[
                    ("id", chat_id.clone()),
                    ("type", "direct".into()),
                    ("created_by", uid.clone()),
                    ("created_at", now.clone()),
                ],
            )
            .await;
        state.store.sadd("chats:all", &chat_id).await;
        for mid in [&uid, other_id] {
            state.store.sadd(&format!("chat_members:{chat_id}"), mid).await;
            state.store.sadd(&format!("user_chats:{mid}"), &chat_id).await;
        }
        if let Some(ref fb) = state.firestore {
            fb.set_doc(
                &format!("chats/{chat_id}"),
                json!({
                    "id": chat_id,
                    "type": "direct",
                    "created_by": uid,
                    "created_at": now,
                    "members": [uid, other_id]
                }),
                false,
            )
            .await;
        }
        return json_ok(json!({ "success": true, "chat_id": chat_id }));
    }

    if participants.len() < 2 {
        return json_err(StatusCode::BAD_REQUEST, "Group requires at least 2 participants");
    }
    let name = data.get("name").and_then(|v| v.as_str()).unwrap_or("New Group").to_string();
    let description = data.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let chat_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    state
        .store
        .hset_map(
            &format!("chat:{chat_id}"),
            &[
                ("id", chat_id.clone()),
                ("type", "group".into()),
                ("name", name.clone()),
                ("description", description.clone()),
                ("avatar_url", String::new()),
                ("created_by", uid.clone()),
                ("created_at", now.clone()),
            ],
        )
        .await;
    state.store.sadd("chats:all", &chat_id).await;
    state
        .store
        .hset_map(
            &format!("chat_member:{chat_id}:{uid}"),
            &[("role", "admin".into()), ("joined_at", now.clone())],
        )
        .await;
    state.store.sadd(&format!("chat_members:{chat_id}"), &uid).await;
    state.store.sadd(&format!("user_chats:{uid}"), &chat_id).await;

    let mut all_members = vec![uid.clone()];
    for mid in participants {
        state
            .store
            .hset_map(
                &format!("chat_member:{chat_id}:{mid}"),
                &[("role", "member".into()), ("joined_at", now.clone())],
            )
            .await;
        state.store.sadd(&format!("chat_members:{chat_id}"), &mid).await;
        state.store.sadd(&format!("user_chats:{mid}"), &chat_id).await;
        all_members.push(mid);
    }

    if let Some(ref fb) = state.firestore {
        fb.set_doc(
            &format!("chats/{chat_id}"),
            json!({
                "id": chat_id,
                "type": "group",
                "name": name,
                "description": description,
                "created_by": uid,
                "created_at": now,
                "members": all_members
            }),
            false,
        )
        .await;
    }

    json_ok(json!({ "success": true, "chat_id": chat_id }))
}

pub async fn get_chat(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(chat_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !is_chat_member(&state, &chat_id, &uid).await {
        return json_err(StatusCode::FORBIDDEN, "Forbidden");
    }
    let chat = state.store.hgetall(&format!("chat:{chat_id}")).await;
    if chat.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "Chat not found");
    }
    let member_ids = state.store.smembers(&format!("chat_members:{chat_id}")).await;
    let ctype = chat.get("type").cloned().unwrap_or_else(|| "direct".into());
    let created_by = chat.get("created_by").cloned().unwrap_or_default();

    let mut members = Vec::new();
    for mid in member_ids {
        let u = state.store.hgetall(&format!("user:{mid}")).await;
        let role = if ctype == "group" {
            if mid == created_by {
                Some("admin".to_string())
            } else {
                let mr = state.store.hgetall(&format!("chat_member:{chat_id}:{mid}")).await;
                Some(mr.get("role").cloned().unwrap_or_else(|| "member".into()))
            }
        } else {
            None
        };
        members.push(json!({
            "id": mid,
            "username": u.get("username").cloned().unwrap_or_else(|| "Unknown".into()),
            "email": u.get("email").cloned().unwrap_or_default(),
            "avatar_url": u.get("avatar_url").cloned().unwrap_or_default(),
            "status": u.get("status").cloned().unwrap_or_else(|| "offline".into()),
            "role": role
        }));
    }

    json_ok(json!({
        "chat": {
            "id": chat_id,
            "type": chat.get("type"),
            "name": chat.get("name"),
            "description": chat.get("description"),
            "avatar_url": chat.get("avatar_url"),
            "created_by": chat.get("created_by"),
            "created_at": chat.get("created_at"),
            "members": members
        }
    }))
}

pub async fn delete_chat(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(chat_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let chat = state.store.hgetall(&format!("chat:{chat_id}")).await;
    if chat.get("created_by").map(String::as_str) != Some(uid.as_str()) {
        return json_err(StatusCode::FORBIDDEN, "Only creator can delete chat");
    }
    for mid in state.store.smembers(&format!("chat_members:{chat_id}")).await {
        state.store.srem(&format!("user_chats:{mid}"), &chat_id).await;
    }
    state.store.del(&format!("chat:{chat_id}")).await;
    state.store.del(&format!("chat_members:{chat_id}")).await;
    state.store.del(&format!("chat_messages:{chat_id}")).await;
    state.store.srem("chats:all", &chat_id).await;
    json_ok(json!({ "success": true }))
}

pub async fn add_chat_member(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(chat_id): Path<String>,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let new_member = data.get("user_id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if new_member.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "User ID required");
    }
    let chat = state.store.hgetall(&format!("chat:{chat_id}")).await;
    if chat.get("type").map(String::as_str) != Some("group") {
        return json_err(StatusCode::BAD_REQUEST, "Not a group chat");
    }
    let is_creator = chat.get("created_by").map(String::as_str) == Some(uid.as_str());
    let role = state.store.hget(&format!("chat_member:{chat_id}:{uid}"), "role").await;
    if !is_creator && role.as_deref() != Some("admin") {
        return json_err(StatusCode::FORBIDDEN, "Only admins can add members");
    }
    if state.store.sismember(&format!("chat_members:{chat_id}"), &new_member).await {
        return json_err(StatusCode::BAD_REQUEST, "User is already a member");
    }

    let now = Utc::now().to_rfc3339();
    state
        .store
        .hset_map(
            &format!("chat_member:{chat_id}:{new_member}"),
            &[("role", "member".into()), ("joined_at", now)],
        )
        .await;
    state.store.sadd(&format!("chat_members:{chat_id}"), &new_member).await;
    state.store.sadd(&format!("user_chats:{new_member}"), &chat_id).await;

    let members = state.store.smembers(&format!("chat_members:{chat_id}")).await;
    if let Some(ref fb) = state.firestore {
        fb.set_doc(&format!("chats/{chat_id}"), json!({ "members": members }), true).await;
    }
    state
        .broadcast_to_users(
            &members,
            &json!({ "type": "member_added", "chat_id": chat_id, "member_id": new_member }),
        )
        .await;
    json_ok(json!({ "success": true }))
}

pub async fn remove_chat_member(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((chat_id, target)): Path<(String, String)>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let role = state.store.hget(&format!("chat_member:{chat_id}:{uid}"), "role").await;
    if role.as_deref() != Some("admin") && uid != target {
        return json_err(StatusCode::FORBIDDEN, "Only admins can remove members");
    }
    state.store.del(&format!("chat_member:{chat_id}:{target}")).await;
    state.store.srem(&format!("chat_members:{chat_id}"), &target).await;
    state.store.srem(&format!("user_chats:{target}"), &chat_id).await;
    json_ok(json!({ "success": true }))
}

pub async fn update_group_chat(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(chat_id): Path<String>,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let chat = state.store.hgetall(&format!("chat:{chat_id}")).await;
    if chat.get("type").map(String::as_str) != Some("group") {
        return json_err(StatusCode::BAD_REQUEST, "Not a group chat");
    }
    let role = state.store.hget(&format!("chat_member:{chat_id}:{uid}"), "role").await;
    if role.as_deref() != Some("admin") && chat.get("created_by").map(String::as_str) != Some(uid.as_str()) {
        return json_err(StatusCode::FORBIDDEN, "Only admins can update group");
    }

    let mut pairs: Vec<(&str, String)> = Vec::new();
    let mut updates_json = Map::new();
    if let Some(n) = data.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
        let clipped: String = n.chars().take(100).collect();
        pairs.push(("name", clipped.clone()));
        updates_json.insert("name".into(), Value::String(clipped));
    }
    if let Some(d) = data.get("description").and_then(|v| v.as_str()) {
        let clipped: String = d.trim().chars().take(500).collect();
        pairs.push(("description", clipped.clone()));
        updates_json.insert("description".into(), Value::String(clipped));
    }
    if let Some(av) = data.get("avatar_url").and_then(|v| v.as_str()) {
        pairs.push(("avatar_url", av.to_string()));
        updates_json.insert("avatar_url".into(), Value::String(av.to_string()));
    }

    if !pairs.is_empty() {
        let now = Utc::now().to_rfc3339();
        pairs.push(("updated_at", now.clone()));
        updates_json.insert("updated_at".into(), Value::String(now));
        state.store.hset_map(&format!("chat:{chat_id}"), &pairs).await;
        if let Some(ref fb) = state.firestore {
            fb.set_doc(&format!("chats/{chat_id}"), Value::Object(updates_json.clone()), true).await;
        }
        let members = state.store.smembers(&format!("chat_members:{chat_id}")).await;
        state
            .broadcast_to_users(
                &members,
                &json!({ "type": "group_updated", "chat_id": chat_id, "updates": updates_json }),
            )
            .await;
    }

    json_ok(json!({ "success": true, "updates": updates_json }))
}

pub async fn block_chat_member(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(chat_id): Path<String>,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let target_id = data.get("user_id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if target_id.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "user_id is required");
    }
    if target_id == uid {
        return json_err(StatusCode::BAD_REQUEST, "You cannot block yourself");
    }
    let chat = state.store.hgetall(&format!("chat:{chat_id}")).await;
    if chat.get("type").map(String::as_str) == Some("direct") {
        return json_err(StatusCode::BAD_REQUEST, "Use /api/users/block for direct chats");
    }
    if !is_chat_member(&state, &chat_id, &uid).await || !is_chat_member(&state, &chat_id, &target_id).await {
        return json_err(StatusCode::FORBIDDEN, "Both you and that user must be members of this chat");
    }
    state.store.sadd(&format!("chat_blocks:{chat_id}:{uid}"), &target_id).await;
    json_ok(json!({ "success": true, "blocked_user_id": target_id }))
}

pub async fn unblock_chat_member(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((chat_id, target_id)): Path<(String, String)>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !is_chat_member(&state, &chat_id, &uid).await {
        return json_err(StatusCode::FORBIDDEN, "Forbidden");
    }
    state.store.srem(&format!("chat_blocks:{chat_id}:{uid}"), &target_id).await;
    json_ok(json!({ "success": true, "unblocked_user_id": target_id }))
}

pub async fn list_blocked_chat_members(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(chat_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut blocked_ids = state.store.smembers(&format!("chat_blocks:{chat_id}:{uid}")).await;
    blocked_ids.sort();
    let mut blocked = Vec::new();
    for mid in blocked_ids {
        let u = state.store.hgetall(&format!("user:{mid}")).await;
        blocked.push(json!({
            "id": mid,
            "username": u.get("username").cloned().unwrap_or_else(|| "Unknown".into()),
            "avatar_url": u.get("avatar_url").cloned().unwrap_or_default()
        }));
    }
    json_ok(json!({ "success": true, "blocked": blocked }))
}
