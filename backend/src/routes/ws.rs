use crate::routes::chats::is_chat_member;
use crate::routes::messages::create_message;
use crate::security::decode_token;
use crate::state::AppState;
use axum::{
    extract::{
        ws::{Message, WebSocket},
        State, WebSocketUpgrade,
    },
    response::IntoResponse,
};
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::mpsc;
use uuid::Uuid;

pub async fn websocket_handler(
    State(state): State<Arc<AppState>>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(state, socket))
}

async fn handle_socket(state: Arc<AppState>, socket: WebSocket) {
    let conn_id = state.alloc_conn_id().await;
    let (mut sender, mut receiver) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();

    let write_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if sender.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    let mut authed_uid: Option<String> = None;

    while let Some(Ok(frame)) = receiver.next().await {
        let text = match frame {
            Message::Text(t) => t.to_string(),
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => continue,
        };
        let Ok(data) = serde_json::from_str::<Value>(&text) else { continue; };
        let msg_type = data.get("type").and_then(|v| v.as_str()).unwrap_or("");

        if msg_type == "auth" {
            let token = data.get("token").and_then(|v| v.as_str()).unwrap_or("");
            match decode_token(&state.config.secret_key, token) {
                Ok(claims) => {
                    let uid = claims.user_id;
                    state
                        .active_connections
                        .write()
                        .await
                        .entry(uid.clone())
                        .or_default()
                        .push((conn_id, tx.clone()));
                    authed_uid = Some(uid.clone());
                    state.store.hset(&format!("user:{uid}"), "status", "online").await;
                    let _ = tx.send(json!({ "type": "auth_success", "message": "Connected" }).to_string());
                    state.broadcast_user_status(&uid, "online").await;
                }
                Err(err) => {
                    if matches!(err.kind(), jsonwebtoken::errors::ErrorKind::ExpiredSignature) {
                        let _ = tx.send(json!({ "type": "token_expired", "message": "Token expired" }).to_string());
                    } else {
                        let _ = tx.send(json!({ "type": "error", "message": "Invalid token" }).to_string());
                    }
                    break;
                }
            }
            continue;
        }

        let Some(ref uid) = authed_uid else { continue; };
        match msg_type {
            "ping" => {
                let _ = tx.send(json!({ "type": "pong" }).to_string());
            }
            "message" => {
                let chat_id = data.get("chat_id").and_then(|v| v.as_str()).unwrap_or("");
                if chat_id.is_empty() {
                    continue;
                }
                if !is_chat_member(&state, chat_id, uid).await {
                    let _ = tx.send(json!({ "type": "error", "message": "Not a member of this chat" }).to_string());
                    continue;
                }
                let chat = state.store.hgetall(&format!("chat:{chat_id}")).await;
                if chat.get("type").map(String::as_str) == Some("direct") {
                    let members = state.store.smembers(&format!("chat_members:{chat_id}")).await;
                    if let Some(other) = members.into_iter().find(|m| m != uid) {
                        if state.store.sismember(&format!("user_blocked:{uid}"), &other).await {
                            let _ = tx.send(json!({ "type": "error", "message": "You have blocked this user. Unblock them to send messages." }).to_string());
                            continue;
                        }
                        if state.store.sismember(&format!("user_blocked:{other}"), uid).await {
                            let _ = tx.send(json!({ "type": "error", "message": "This user has blocked you. Cannot send messages." }).to_string());
                            continue;
                        }
                    }
                }
                let content: String = data.get("content").and_then(|v| v.as_str()).unwrap_or("").trim().chars().take(10000).collect();
                let mtype = data.get("message_type").and_then(|v| v.as_str()).unwrap_or("text");
                let enc = data.get("encrypted").and_then(|v| v.as_bool()).unwrap_or(true);
                let reply_to = data.get("reply_to").and_then(|v| v.as_str());
                let atts: Vec<String> = data
                    .get("attachments")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(ToString::to_string)).collect())
                    .unwrap_or_default();
                create_message(&state, chat_id, uid, &content, mtype, enc, &atts, reply_to).await;
            }
            "typing" => {
                let cid = data.get("chat_id").and_then(|v| v.as_str()).unwrap_or("");
                let is_t = data.get("is_typing").and_then(|v| v.as_bool()).unwrap_or(false);
                state.broadcast_typing(uid, cid, is_t).await;
            }
            "read_receipt" => {
                let cid = data.get("chat_id").and_then(|v| v.as_str()).unwrap_or("");
                let mids: Vec<String> = data
                    .get("message_ids")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(ToString::to_string)).collect())
                    .unwrap_or_default();
                if !cid.is_empty() && !mids.is_empty() {
                    for mid in &mids {
                        state.store.hset(&format!("message_read:{mid}"), uid, "true").await;
                    }
                    for mid in &mids {
                        let m = state.store.hgetall(&format!("message:{mid}")).await;
                        if let Some(sid) = m.get("sender_id") {
                            if sid != uid {
                                state
                                    .broadcast_to_users(
                                        std::slice::from_ref(sid),
                                        &json!({
                                            "type": "message_read",
                                            "chat_id": cid,
                                            "message_ids": mids,
                                            "read_by": uid
                                        }),
                                    )
                                    .await;
                            }
                        }
                    }
                }
            }
            "call_offer" | "call_answer" | "ice_candidate" | "call_end" | "call_reject" => {
                let call_id = data.get("call_id").and_then(|v| v.as_str()).unwrap_or("");
                if !call_id.is_empty() {
                    let call = state.store.hgetall(&format!("call:{call_id}")).await;
                    let caller = call.get("caller_id").cloned().unwrap_or_default();
                    let recip = call.get("recipient_id").cloned().unwrap_or_default();
                    if uid == &caller || uid == &recip {
                        let target = if uid == &caller { recip } else { caller };
                        let out_type = match msg_type {
                            "call_end" => "call_ended",
                            "call_reject" => "call_rejected",
                            other => other,
                        };
                        state
                            .broadcast_to_users(
                                &[target],
                                &json!({
                                    "type": out_type,
                                    "call_id": call_id,
                                    "signal_data": data.get("signal_data").cloned().unwrap_or(Value::Null),
                                    "from_user": uid
                                }),
                            )
                            .await;
                        if msg_type == "call_answer" {
                            state.store.hset(&format!("call:{call_id}"), "status", "active").await;
                        }
                    }
                }
            }
            "group_call_start" => {
                let gid = data.get("group_id").and_then(|v| v.as_str()).unwrap_or("");
                let ctype = data.get("call_type").and_then(|v| v.as_str()).unwrap_or("audio");
                if !gid.is_empty() && is_chat_member(&state, gid, uid).await {
                    let members = state.store.smembers(&format!("chat_members:{gid}")).await;
                    let call_id = Uuid::new_v4().to_string();
                    let mut parts = HashMap::new();
                    parts.insert(uid.clone(), "active".to_string());
                    state
                        .store
                        .hset_map(
                            &format!("group_call:{call_id}"),
                            &[
                                ("id", call_id.clone()),
                                ("group_id", gid.to_string()),
                                ("initiator_id", uid.clone()),
                                ("type", ctype.to_string()),
                                ("status", "active".into()),
                                ("started_at", Utc::now().to_rfc3339()),
                                ("participants", serde_json::to_string(&parts).unwrap_or_default()),
                            ],
                        )
                        .await;
                    state.store.setex(&format!("active_group_call:{call_id}"), 3600, "true").await;
                    let init = state.store.hgetall(&format!("user:{uid}")).await;
                    let grp = state.store.hgetall(&format!("chat:{gid}")).await;
                    state
                        .broadcast_to_users(
                            &members,
                            &json!({
                                "type": "group_call_started",
                                "call_id": call_id,
                                "group_id": gid,
                                "group_name": grp.get("name").cloned().unwrap_or_else(|| "Group".into()),
                                "call_type": ctype,
                                "initiator": {
                                    "id": uid,
                                    "username": init.get("username"),
                                    "avatar_url": init.get("avatar_url")
                                }
                            }),
                        )
                        .await;
                }
            }
            "group_call_offer" | "group_call_answer" | "group_call_ice" => {
                let call_id = data.get("call_id").and_then(|v| v.as_str()).unwrap_or("");
                let target = data.get("target_user").and_then(|v| v.as_str()).unwrap_or("");
                if !call_id.is_empty() && !target.is_empty() {
                    let mut fwd = json!({
                        "type": msg_type,
                        "call_id": call_id,
                        "from_user": uid,
                    });
                    if let Some(obj) = fwd.as_object_mut() {
                        if let Some(sd) = data.get("signal_data") {
                            obj.insert("signal_data".into(), sd.clone());
                        }
                        if let Some(cand) = data.get("candidate") {
                            obj.insert("candidate".into(), cand.clone());
                        }
                    }
                    state.broadcast_to_users(&[target.to_string()], &fwd).await;
                }
            }
            "group_call_leave" => {
                let call_id = data.get("call_id").and_then(|v| v.as_str()).unwrap_or("");
                if !call_id.is_empty() {
                    let call = state.store.hgetall(&format!("group_call:{call_id}")).await;
                    if !call.is_empty() {
                        let mut parts: HashMap<String, String> = serde_json::from_str(
                            call.get("participants").map(String::as_str).unwrap_or("{}"),
                        )
                        .unwrap_or_default();
                        parts.remove(uid);
                        if parts.is_empty() {
                            state
                                .store
                                .hset_map(
                                    &format!("group_call:{call_id}"),
                                    &[("status", "ended".into()), ("ended_at", Utc::now().to_rfc3339()), ("participants", "{}".into())],
                                )
                                .await;
                        } else {
                            state
                                .store
                                .hset(
                                    &format!("group_call:{call_id}"),
                                    "participants",
                                    &serde_json::to_string(&parts).unwrap_or_default(),
                                )
                                .await;
                            let rem: Vec<String> = parts.keys().cloned().collect();
                            state
                                .broadcast_to_users(
                                    &rem,
                                    &json!({ "type": "group_call_participant_left", "call_id": call_id, "user_id": uid }),
                                )
                                .await;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if let Some(uid) = authed_uid {
        let mut remaining = false;
        {
            let mut map = state.active_connections.write().await;
            if let Some(list) = map.get_mut(&uid) {
                list.retain(|(id, _)| *id != conn_id);
                if list.is_empty() {
                    map.remove(&uid);
                } else {
                    remaining = true;
                }
            }
        }
        if !remaining {
            state
                .store
                .hset_map(
                    &format!("user:{uid}"),
                    &[("status", "offline".into()), ("last_seen", Utc::now().to_rfc3339())],
                )
                .await;
            state.broadcast_user_status(&uid, "offline").await;
        }
    }

    write_task.abort();
}
