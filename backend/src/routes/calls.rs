use crate::routes::chats::is_chat_member;
use crate::routes::{auth_uid, json_err, json_ok};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::time::Duration;
use uuid::Uuid;

fn default_ice_servers() -> Value {
    json!([
        { "urls": "stun:stun.l.google.com:19302" },
        { "urls": "stun:stun1.l.google.com:19302" },
        {
            "urls": "turn:openrelay.metered.ca:80",
            "username": "openrelayproject",
            "credential": "openrelayproject"
        },
        {
            "urls": "turn:openrelay.metered.ca:443",
            "username": "openrelayproject",
            "credential": "openrelayproject"
        },
        {
            "urls": "turn:openrelay.metered.ca:443?transport=tcp",
            "username": "openrelayproject",
            "credential": "openrelayproject"
        }
    ])
}

pub async fn initiate_call(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let recipient_id = data.get("recipient_id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let call_type = data.get("type").and_then(|v| v.as_str()).unwrap_or("audio").to_string();
    if recipient_id.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Recipient required");
    }
    if state.store.sismember(&format!("user_blocked:{uid}"), &recipient_id).await {
        return json_err(StatusCode::FORBIDDEN, "Cannot call this user. You have blocked them.");
    }
    if state.store.sismember(&format!("user_blocked:{recipient_id}"), &uid).await {
        return json_err(StatusCode::FORBIDDEN, "Cannot call this user. They have blocked you.");
    }

    let call_id = Uuid::new_v4().to_string();
    let started_at = Utc::now().to_rfc3339();
    state
        .store
        .hset_map(
            &format!("call:{call_id}"),
            &[
                ("id", call_id.clone()),
                ("caller_id", uid.clone()),
                ("recipient_id", recipient_id.clone()),
                ("type", call_type.clone()),
                ("status", "ringing".into()),
                ("started_at", started_at.clone()),
            ],
        )
        .await;
    state.store.setex(&format!("active_call:{call_id}"), 300, "true").await;
    state.active_calls.write().await.insert(
        call_id.clone(),
        json!({
            "id": call_id,
            "caller_id": uid,
            "recipient_id": recipient_id,
            "type": call_type,
            "status": "ringing",
            "started_at": started_at
        }),
    );

    let caller = state.store.hgetall(&format!("user:{uid}")).await;
    state
        .broadcast_to_users(
            &[recipient_id],
            &json!({
                "type": "incoming_call",
                "call": {
                    "id": call_id,
                    "caller_id": uid,
                    "type": call_type,
                    "status": "ringing",
                    "started_at": started_at,
                    "caller_name": caller.get("username"),
                    "caller_avatar": caller.get("avatar_url")
                }
            }),
        )
        .await;

    json_ok(json!({
        "success": true,
        "call_id": call_id,
        "ice_servers": default_ice_servers()
    }))
}

pub async fn handle_call_signal(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(call_id): Path<String>,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let signal_type = data.get("signal_type").and_then(|v| v.as_str()).unwrap_or("");
    let signal_data = data.get("signal_data").cloned().unwrap_or(Value::Null);
    if signal_type.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Signal type required");
    }
    let call = state.store.hgetall(&format!("call:{call_id}")).await;
    if call.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "Call not found");
    }
    let caller = call.get("caller_id").cloned().unwrap_or_default();
    let recip = call.get("recipient_id").cloned().unwrap_or_default();
    let target = if uid == caller { recip } else { caller };

    if signal_type == "offer" || signal_type == "answer" {
        let key = format!("call_signal:{call_id}:{signal_type}");
        state.store.setex(&key, 600, &signal_data.to_string()).await;
    }

    let ws_type = match signal_type {
        "offer" => "call_offer",
        "answer" => "call_answer",
        other => other,
    };
    state
        .broadcast_to_users(
            &[target],
            &json!({
                "type": ws_type,
                "call_id": call_id,
                "signal_data": signal_data,
                "from_user": uid
            }),
        )
        .await;

    if signal_type == "answer" {
        state.store.hset(&format!("call:{call_id}"), "status", "active").await;
    }
    json_ok(json!({ "success": true }))
}

pub async fn get_call_signals(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(call_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let call = state.store.hgetall(&format!("call:{call_id}")).await;
    if call.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "Call not found");
    }
    if call.get("caller_id").map(String::as_str) != Some(&uid)
        && call.get("recipient_id").map(String::as_str) != Some(&uid)
    {
        return json_err(StatusCode::FORBIDDEN, "Forbidden");
    }

    let mut offer: Option<Value> = None;
    for attempt in 0..20 {
        if let Some(raw) = state.store.get(&format!("call_signal:{call_id}:offer")).await {
            if let Ok(parsed) = serde_json::from_str(&raw) {
                offer = Some(parsed);
                break;
            }
        }
        if attempt < 19 {
            let ms = ((100.0 * 1.5f64.powi(attempt)) as u64).min(1000);
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }
    }
    let Some(offer_val) = offer else {
        return json_err(StatusCode::NOT_FOUND, "Offer not available");
    };
    let answer_val: Option<Value> = state
        .store
        .get(&format!("call_signal:{call_id}:answer"))
        .await
        .and_then(|s| serde_json::from_str(&s).ok());
    let mut signals = json!({ "offer": offer_val });
    if let Some(ans) = answer_val {
        if let Some(obj) = signals.as_object_mut() {
            obj.insert("answer".into(), ans);
        }
    }
    json_ok(json!({ "success": true, "signals": signals }))
}

pub async fn end_call(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(call_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let call = state.store.hgetall(&format!("call:{call_id}")).await;
    if call.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "Call not found");
    }
    let duration = call
        .get("started_at")
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| (Utc::now() - dt.with_timezone(&Utc)).num_seconds().max(0))
        .unwrap_or(0);
    state
        .store
        .hset_map(
            &format!("call:{call_id}"),
            &[
                ("status", "ended".into()),
                ("ended_at", Utc::now().to_rfc3339()),
                ("duration", duration.to_string()),
            ],
        )
        .await;
    state.active_calls.write().await.remove(&call_id);
    let caller = call.get("caller_id").cloned().unwrap_or_default();
    let recip = call.get("recipient_id").cloned().unwrap_or_default();
    let other = if uid == caller { recip } else { caller };
    state
        .broadcast_to_users(
            &[other],
            &json!({ "type": "call_ended", "call_id": call_id, "duration": duration }),
        )
        .await;
    json_ok(json!({ "success": true, "duration": duration }))
}

pub async fn get_call_history(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let keys = state.store.keys("call:*").await;
    let mut calls = Vec::new();
    for key in keys {
        let c = state.store.hgetall(&key).await;
        if c.is_empty() {
            continue;
        }
        let caller = c.get("caller_id").cloned().unwrap_or_default();
        let recip = c.get("recipient_id").cloned().unwrap_or_default();
        if caller != uid && recip != uid {
            continue;
        }
        let other_id = if caller == uid { recip } else { caller.clone() };
        let other = state.store.hgetall(&format!("user:{other_id}")).await;
        calls.push(json!({
            "id": c.get("id"),
            "type": c.get("type"),
            "status": c.get("status"),
            "duration": c.get("duration").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0),
            "started_at": c.get("started_at"),
            "ended_at": c.get("ended_at"),
            "is_outgoing": caller == uid,
            "other_user": {
                "id": other_id,
                "username": other.get("username"),
                "avatar_url": other.get("avatar_url")
            }
        }));
    }
    calls.sort_by(|a, b| {
        let ta = a.get("started_at").and_then(|v| v.as_str()).unwrap_or("");
        let tb = b.get("started_at").and_then(|v| v.as_str()).unwrap_or("");
        tb.cmp(ta)
    });
    calls.truncate(50);
    json_ok(json!({ "calls": calls }))
}

pub async fn initiate_group_call(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let group_id = data.get("group_id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let call_type = data.get("type").and_then(|v| v.as_str()).unwrap_or("audio").to_string();
    if group_id.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Group ID required");
    }
    if !is_chat_member(&state, &group_id, &uid).await {
        return json_err(StatusCode::FORBIDDEN, "Not a member of this group");
    }
    let members = state.store.smembers(&format!("chat_members:{group_id}")).await;
    if members.len() < 2 {
        return json_err(StatusCode::BAD_REQUEST, "Group must have at least 2 members");
    }

    let call_id = Uuid::new_v4().to_string();
    let started_at = Utc::now().to_rfc3339();
    let mut parts = HashMap::new();
    parts.insert(uid.clone(), "active".to_string());
    let parts_json = serde_json::to_string(&parts).unwrap_or_default();

    state
        .store
        .hset_map(
            &format!("group_call:{call_id}"),
            &[
                ("id", call_id.clone()),
                ("group_id", group_id.clone()),
                ("initiator_id", uid.clone()),
                ("type", call_type.clone()),
                ("status", "active".into()),
                ("started_at", started_at.clone()),
                ("participants", parts_json),
            ],
        )
        .await;
    state.store.setex(&format!("active_group_call:{call_id}"), 3600, "true").await;

    let init = state.store.hgetall(&format!("user:{uid}")).await;
    let grp = state.store.hgetall(&format!("chat:{group_id}")).await;
    state
        .broadcast_to_users(
            &members,
            &json!({
                "type": "group_call_started",
                "call_id": call_id,
                "group_id": group_id,
                "group_name": grp.get("name").cloned().unwrap_or_else(|| "Group".into()),
                "call_type": call_type,
                "initiator": {
                    "id": uid,
                    "username": init.get("username"),
                    "avatar_url": init.get("avatar_url")
                }
            }),
        )
        .await;

    json_ok(json!({
        "success": true,
        "call_id": call_id,
        "group_id": group_id,
        "ice_servers": default_ice_servers()
    }))
}

pub async fn join_group_call(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(call_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let call = state.store.hgetall(&format!("group_call:{call_id}")).await;
    if call.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "Call not found");
    }
    let group_id = call.get("group_id").cloned().unwrap_or_default();
    if !is_chat_member(&state, &group_id, &uid).await {
        return json_err(StatusCode::FORBIDDEN, "Not a member of this group");
    }
    let mut parts: HashMap<String, String> =
        serde_json::from_str(call.get("participants").map(String::as_str).unwrap_or("{}")).unwrap_or_default();
    parts.insert(uid.clone(), "active".into());
    state
        .store
        .hset(
            &format!("group_call:{call_id}"),
            "participants",
            &serde_json::to_string(&parts).unwrap_or_default(),
        )
        .await;

    let user = state.store.hgetall(&format!("user:{uid}")).await;
    let others: Vec<String> = parts.keys().filter(|k| *k != &uid).cloned().collect();
    state
        .broadcast_to_users(
            &others,
            &json!({
                "type": "group_call_participant_joined",
                "call_id": call_id,
                "user": {
                    "id": uid,
                    "username": user.get("username"),
                    "avatar_url": user.get("avatar_url")
                }
            }),
        )
        .await;

    let mut info = Vec::new();
    for pid in others {
        let pu = state.store.hgetall(&format!("user:{pid}")).await;
        info.push(json!({
            "id": pid,
            "username": pu.get("username"),
            "avatar_url": pu.get("avatar_url"),
            "status": parts.get(&pid).cloned().unwrap_or_else(|| "active".into())
        }));
    }

    json_ok(json!({
        "success": true,
        "call_id": call_id,
        "participants": info,
        "ice_servers": default_ice_servers()
    }))
}

pub async fn leave_group_call(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(call_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let call = state.store.hgetall(&format!("group_call:{call_id}")).await;
    if call.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "Call not found");
    }
    let mut parts: HashMap<String, String> =
        serde_json::from_str(call.get("participants").map(String::as_str).unwrap_or("{}")).unwrap_or_default();
    parts.remove(&uid);
    if parts.is_empty() {
        state
            .store
            .hset_map(
                &format!("group_call:{call_id}"),
                &[
                    ("status", "ended".into()),
                    ("ended_at", Utc::now().to_rfc3339()),
                    ("participants", "{}".into()),
                ],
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
    json_ok(json!({ "success": true }))
}

pub async fn get_group_call_participants(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(call_id): Path<String>,
) -> Response {
    if let Err(r) = auth_uid(&state, &headers) {
        return r;
    }
    let call = state.store.hgetall(&format!("group_call:{call_id}")).await;
    if call.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "Call not found");
    }
    let parts: HashMap<String, String> =
        serde_json::from_str(call.get("participants").map(String::as_str).unwrap_or("{}")).unwrap_or_default();
    let mut list = Vec::new();
    for (pid, st) in parts {
        let pu = state.store.hgetall(&format!("user:{pid}")).await;
        list.push(json!({
            "id": pid,
            "username": pu.get("username"),
            "avatar_url": pu.get("avatar_url"),
            "status": st
        }));
    }
    json_ok(json!({ "success": true, "participants": list }))
}
