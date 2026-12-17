use crate::routes::{auth_uid, json_err, json_ok};
use crate::security::{
    client_ip, decode_token, generate_refresh_token, generate_token, validate_password,
};
use crate::state::AppState;
use axum::{
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::Utc;
use rand::Rng;
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::Arc;
use uuid::Uuid;

const REFRESH_ROTATION_GRACE_SECS: f64 = 120.0;

fn default_settings_json() -> Value {
    json!({
        "notifications": true,
        "read_receipts": true,
        "typing_indicator": true,
        "online_status": true
    })
}

pub async fn handle_register(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    addr: Option<ConnectInfo<SocketAddr>>,
    Json(data): Json<Value>,
) -> Response {
    let ip = client_ip(&state.config, &headers, addr.map(|a| a.0));
    if state.rate_limiter.is_rate_limited(&format!("register:{ip}")) {
        return json_err(StatusCode::TOO_MANY_REQUESTS, "Too many attempts. Please try again later.");
    }
    let Some(obj) = data.as_object() else {
        return json_err(StatusCode::BAD_REQUEST, "Invalid request format");
    };
    let username = obj.get("username").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let password = obj.get("password").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let email = obj.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let phone = obj.get("phone").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();

    if username.len() < 3 {
        return json_err(StatusCode::BAD_REQUEST, "Username must be at least 3 characters");
    }
    if password.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Password is required");
    }
    if let Err(msg) = validate_password(&password) {
        return json_err(StatusCode::BAD_REQUEST, msg);
    }

    if let Some(existing_id) = state.store.hget("username_map", &username.to_lowercase()).await {
        let user_check = state.store.hgetall(&format!("user:{existing_id}")).await;
        if user_check.is_empty() {
            state.store.hdel("username_map", &username.to_lowercase()).await;
        } else {
            return json_err(StatusCode::CONFLICT, format!("Username '{username}' is already taken"));
        }
    }

    if let Some(ref fb) = state.firestore {
        if !fb.query_equal("users", "username", &username, 1).await.is_empty() {
            return json_err(StatusCode::CONFLICT, format!("Username '{username}' is already taken"));
        }
    }

    if !email.is_empty() && state.store.hget("email_map", &email.to_lowercase()).await.is_some() {
        return json_err(StatusCode::CONFLICT, "Email already exists");
    }

    let pw_copy = password.clone();
    let Ok(Ok(pw_hash)) = tokio::task::spawn_blocking(move || bcrypt::hash(pw_copy, bcrypt::DEFAULT_COST)).await else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Password hashing failed");
    };

    let user_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let settings_str = default_settings_json().to_string();

    state
        .store
        .hset_map(
            &format!("user:{user_id}"),
            &[
                ("id", user_id.clone()),
                ("username", username.clone()),
                ("email", email.clone()),
                ("phone", phone.clone()),
                ("password_hash", pw_hash.clone()),
                ("role", "user".to_string()),
                ("status", "offline".to_string()),
                ("avatar_url", String::new()),
                ("bio", String::new()),
                ("created_at", now.clone()),
                ("last_seen", String::new()),
                ("auth_provider", "local".to_string()),
                ("settings", settings_str),
            ],
        )
        .await;
    state.store.sadd("users:all", &user_id).await;
    state.store.hset("username_map", &username.to_lowercase(), &user_id).await;
    if !email.is_empty() {
        state.store.hset("email_map", &email.to_lowercase(), &user_id).await;
    }
    if !phone.is_empty() {
        state.store.hset("phone_map", &phone, &user_id).await;
    }

    if let Some(ref fb) = state.firestore {
        fb.set_doc(
            &format!("users/{user_id}"),
            json!({
                "id": user_id,
                "username": username,
                "email": email,
                "phone": phone,
                "password_hash": pw_hash,
                "role": "user",
                "status": "offline",
                "avatar_url": "",
                "bio": "",
                "created_at": now,
                "auth_provider": "local",
                "last_seen": now,
                "settings": default_settings_json(),
            }),
            false,
        )
        .await;
    }

    let token = generate_token(&state.config.secret_key, &user_id, state.config.access_token_lifetime_days);
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .chars()
        .take(128)
        .collect::<String>();
    let refresh = generate_refresh_token(
        &state.config.secret_key,
        &state.store,
        &user_id,
        state.config.refresh_token_lifetime_days,
        &ua,
    )
    .await;

    json_ok(json!({
        "success": true,
        "token": token,
        "refresh_token": refresh,
        "user": {
            "id": user_id,
            "username": username,
            "email": email,
            "phone": phone,
            "role": "user",
            "avatar_url": "",
            "bio": ""
        }
    }))
}

pub async fn handle_login(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    addr: Option<ConnectInfo<SocketAddr>>,
    Json(data): Json<Value>,
) -> Response {
    let ip = client_ip(&state.config, &headers, addr.map(|a| a.0));
    if state.rate_limiter.is_rate_limited(&format!("login:{ip}")) {
        return json_err(StatusCode::TOO_MANY_REQUESTS, "Too many attempts. Please try again later.");
    }
    let identifier = data.get("username").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let password = data.get("password").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if identifier.is_empty() || password.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Username/email and password required");
    }

    let mut user_id = state.store.hget("username_map", &identifier.to_lowercase()).await;
    if user_id.is_none() && identifier.contains('@') {
        user_id = state.store.hget("email_map", &identifier.to_lowercase()).await;
    }
    if user_id.is_none() && identifier.starts_with('+') {
        user_id = state.store.hget("phone_map", &identifier).await;
    }

    let mut user_data = if let Some(ref uid) = user_id {
        state.store.hgetall(&format!("user:{uid}")).await
    } else {
        Default::default()
    };

    if (user_data.is_empty() || !user_data.get("password_hash").is_some_and(|s| !s.is_empty()))
        && state.firestore.is_some()
    {
        if let Some(ref fb) = state.firestore {
            let mut docs = fb.query_equal("users", "username", &identifier, 1).await;
            if docs.is_empty() && identifier.contains('@') {
                docs = fb.query_equal("users", "email", &identifier, 1).await;
            }
            if docs.is_empty() && identifier.starts_with('+') {
                docs = fb.query_equal("users", "phone", &identifier, 1).await;
            }
            if let Some((doc_id, m)) = docs.into_iter().next() {
                user_id = Some(doc_id.clone());
                let gstr = |k: &str| m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
                let settings_str = m
                    .get("settings")
                    .map(|v| serde_json::to_string(v).unwrap_or_else(|_| "{}".into()))
                    .unwrap_or_else(|| default_settings_json().to_string());
                let uname = gstr("username");
                let uemail = gstr("email");
                let uphone = gstr("phone");
                let ugid = gstr("google_id");
                state
                    .store
                    .hset_map(
                        &format!("user:{doc_id}"),
                        &[
                            ("id", doc_id.clone()),
                            ("username", uname.clone()),
                            ("email", uemail.clone()),
                            ("phone", uphone.clone()),
                            ("password_hash", gstr("password_hash")),
                            ("role", m.get("role").and_then(|v| v.as_str()).unwrap_or("user").to_string()),
                            ("status", "offline".to_string()),
                            ("avatar_url", gstr("avatar_url")),
                            ("bio", gstr("bio")),
                            ("auth_provider", m.get("auth_provider").and_then(|v| v.as_str()).unwrap_or("local").to_string()),
                            ("google_id", ugid.clone()),
                            ("created_at", Utc::now().to_rfc3339()),
                            ("last_seen", String::new()),
                            ("settings", settings_str),
                        ],
                    )
                    .await;
                state.store.sadd("users:all", &doc_id).await;
                if !uname.is_empty() {
                    state.store.hset("username_map", &uname.to_lowercase(), &doc_id).await;
                }
                if !uemail.is_empty() {
                    state.store.hset("email_map", &uemail.to_lowercase(), &doc_id).await;
                }
                if !uphone.is_empty() {
                    state.store.hset("phone_map", &uphone, &doc_id).await;
                }
                if !ugid.is_empty() {
                    state.store.hset("google_id_map", &ugid, &doc_id).await;
                }
                user_data = state.store.hgetall(&format!("user:{doc_id}")).await;
            }
        }
    }

    let Some(uid) = user_id else {
        return json_err(StatusCode::NOT_FOUND, "User not found");
    };
    if user_data.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "User not found");
    }
    let stored_hash = user_data.get("password_hash").cloned().unwrap_or_default();
    if stored_hash.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Account has no password set");
    }
    if user_data.get("auth_provider").map(String::as_str) == Some("google") {
        return json_err(StatusCode::BAD_REQUEST, "This account uses Google Sign-In");
    }

    let verified = tokio::task::spawn_blocking(move || bcrypt::verify(password, &stored_hash))
        .await
        .ok()
        .and_then(|r| r.ok())
        .unwrap_or(false);
    if !verified {
        return json_err(StatusCode::UNAUTHORIZED, "Invalid password");
    }

    let now = Utc::now().to_rfc3339();
    state
        .store
        .hset_map(
            &format!("user:{uid}"),
            &[("status", "online".into()), ("last_seen", now.clone()), ("last_login", now)],
        )
        .await;

    let token = generate_token(&state.config.secret_key, &uid, state.config.access_token_lifetime_days);
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .chars()
        .take(128)
        .collect::<String>();
    let refresh = generate_refresh_token(
        &state.config.secret_key,
        &state.store,
        &uid,
        state.config.refresh_token_lifetime_days,
        &ua,
    )
    .await;

    json_ok(json!({
        "success": true,
        "token": token,
        "refresh_token": refresh,
        "user": {
            "id": uid,
            "username": user_data.get("username").cloned().unwrap_or_default(),
            "email": user_data.get("email").cloned().unwrap_or_default(),
            "phone": user_data.get("phone").cloned().unwrap_or_default(),
            "role": user_data.get("role").cloned().unwrap_or_else(|| "user".into()),
            "avatar_url": user_data.get("avatar_url").cloned().unwrap_or_default(),
            "bio": user_data.get("bio").cloned().unwrap_or_default(),
            "status": "online"
        }
    }))
}

pub async fn handle_google_auth(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    let email = data.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let picture = data.get("picture").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let google_id = data.get("google_id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();

    if email.is_empty() || google_id.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Invalid Google data");
    }

    let user_id = if let Some(uid) = state.store.hget("google_id_map", &google_id).await {
        let cur_avatar = state.store.hget(&format!("user:{uid}"), "avatar_url").await.unwrap_or_default();
        if cur_avatar != picture {
            state.store.hset(&format!("user:{uid}"), "avatar_url", &picture).await;
        }
        uid
    } else if let Some(uid) = state
        .store
        .hget("email_map", &email.to_lowercase())
        .await
        .or(state.store.hget("email_map", &email).await)
    {
        state
            .store
            .hset_map(
                &format!("user:{uid}"),
                &[
                    ("google_id", google_id.clone()),
                    ("auth_provider", "google".into()),
                    ("avatar_url", picture.clone()),
                ],
            )
            .await;
        state.store.hset("google_id_map", &google_id, &uid).await;
        uid
    } else {
        let uid = Uuid::new_v4().to_string();
        let base: String = email
            .split('@')
            .next()
            .unwrap_or("user")
            .to_lowercase()
            .replace(['.', '-'], "_");
        let mut username = base.clone();
        let mut counter = 1;
        while state.store.hget("username_map", &username).await.is_some() {
            username = format!("{base}_{counter}");
            counter += 1;
        }
        let now = Utc::now().to_rfc3339();
        state
            .store
            .hset_map(
                &format!("user:{uid}"),
                &[
                    ("id", uid.clone()),
                    ("username", username.clone()),
                    ("email", email.clone()),
                    ("phone", String::new()),
                    ("google_id", google_id.clone()),
                    ("avatar_url", picture.clone()),
                    ("role", "user".into()),
                    ("status", "offline".into()),
                    ("bio", String::new()),
                    ("created_at", now.clone()),
                    ("auth_provider", "google".into()),
                    ("password_hash", String::new()),
                    ("settings", default_settings_json().to_string()),
                ],
            )
            .await;
        state.store.sadd("users:all", &uid).await;
        state.store.hset("google_id_map", &google_id, &uid).await;
        state.store.hset("email_map", &email.to_lowercase(), &uid).await;
        state.store.hset("username_map", &username.to_lowercase(), &uid).await;

        if let Some(ref fb) = state.firestore {
            fb.set_doc(
                &format!("users/{uid}"),
                json!({
                    "id": uid,
                    "username": username,
                    "email": email,
                    "google_id": google_id,
                    "avatar_url": picture,
                    "phone": "",
                    "password_hash": "",
                    "role": "user",
                    "status": "offline",
                    "bio": "",
                    "created_at": now,
                    "auth_provider": "google",
                    "settings": default_settings_json(),
                }),
                false,
            )
            .await;
        }
        uid
    };

    let user_data = state.store.hgetall(&format!("user:{user_id}")).await;
    let now = Utc::now().to_rfc3339();
    state
        .store
        .hset_map(&format!("user:{user_id}"), &[("status", "online".into()), ("last_login", now)])
        .await;

    let token = generate_token(&state.config.secret_key, &user_id, state.config.access_token_lifetime_days);
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .chars()
        .take(128)
        .collect::<String>();
    let refresh = generate_refresh_token(
        &state.config.secret_key,
        &state.store,
        &user_id,
        state.config.refresh_token_lifetime_days,
        &ua,
    )
    .await;

    json_ok(json!({
        "success": true,
        "token": token,
        "refresh_token": refresh,
        "user": {
            "id": user_id,
            "username": user_data.get("username").cloned().unwrap_or_default(),
            "email": user_data.get("email").cloned().unwrap_or_default(),
            "avatar_url": user_data.get("avatar_url").cloned().unwrap_or_default(),
            "role": user_data.get("role").cloned().unwrap_or_else(|| "user".into()),
            "bio": user_data.get("bio").cloned().unwrap_or_default(),
            "status": "online"
        }
    }))
}

pub async fn handle_logout(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    state
        .store
        .hset_map(
            &format!("user:{uid}"),
            &[("status", "offline".into()), ("last_seen", Utc::now().to_rfc3339())],
        )
        .await;
    state.active_connections.write().await.remove(&uid);
    state.broadcast_user_status(&uid, "offline").await;
    json_ok(json!({ "success": true }))
}

pub async fn refresh_token(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    let refresh_str = data.get("refresh_token").and_then(|v| v.as_str()).unwrap_or("");
    if refresh_str.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Refresh token required");
    }
    let claims = match decode_token(&state.config.secret_key, refresh_str) {
        Ok(c) => c,
        Err(err) => {
            if matches!(err.kind(), jsonwebtoken::errors::ErrorKind::ExpiredSignature) {
                return json_err(StatusCode::UNAUTHORIZED, "Refresh token expired. Please log in again.");
            }
            return json_err(StatusCode::UNAUTHORIZED, "Invalid refresh token");
        }
    };
    if claims.token_type.as_deref() != Some("refresh") {
        return json_err(StatusCode::UNAUTHORIZED, "Invalid token type");
    }
    let Some(token_id) = claims.token_id else {
        return json_err(StatusCode::UNAUTHORIZED, "Invalid refresh token payload");
    };
    let user_id = claims.user_id;
    let key = format!("refresh_token:{token_id}");
    let stored = state.store.hgetall(&key).await;
    if stored.get("revoked").map(String::as_str) == Some("true") {
        let rotated_at: f64 = stored
            .get("rotated_at")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.0);
        let now = Utc::now().timestamp_millis() as f64 / 1000.0;
        if !(rotated_at > 0.0 && (now - rotated_at) <= REFRESH_ROTATION_GRACE_SECS) {
            return json_err(StatusCode::UNAUTHORIZED, "Refresh token revoked. Please log in again.");
        }
    }
    if !stored.is_empty() {
        let ts = (Utc::now().timestamp_millis() as f64 / 1000.0).to_string();
        state
            .store
            .hset_map(&key, &[("revoked", "true".into()), ("rotated_at", ts)])
            .await;
    }

    let token = generate_token(&state.config.secret_key, &user_id, state.config.access_token_lifetime_days);
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .chars()
        .take(128)
        .collect::<String>();
    let new_refresh = generate_refresh_token(
        &state.config.secret_key,
        &state.store,
        &user_id,
        state.config.refresh_token_lifetime_days,
        &ua,
    )
    .await;

    json_ok(json!({
        "success": true,
        "token": token,
        "refresh_token": new_refresh
    }))
}

pub async fn send_verification_code(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    if let Err(r) = auth_uid(&state, &headers) {
        return r;
    }
    let raw_phone = data.get("phone").and_then(|v| v.as_str()).unwrap_or("").trim();
    if raw_phone.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Phone number required");
    }
    let phone = raw_phone.replace([' ', '-', '(', ')'], "");
    if !phone.starts_with('+') {
        return json_err(
            StatusCode::BAD_REQUEST,
            "Phone must include country code (e.g., +1234567890)",
        );
    }

    let otp_num: u32 = rand::thread_rng().gen_range(0..1_000_000);
    let otp = format!("{otp_num:06}");
    state.store.setex(&format!("otp:{phone}"), 600, &otp).await;

    if let (Some(sid), Some(tok), Some(from_num)) = (
        &state.config.twilio_account_sid,
        &state.config.twilio_auth_token,
        &state.config.twilio_phone_number,
    ) {
        let auth_hdr = format!("Basic {}", STANDARD.encode(format!("{sid}:{tok}")));
        let url = format!("https://api.twilio.com/2010-04-01/Accounts/{sid}/Messages.json");
        let body = format!("Your DecentralChat verification code is: {otp}\n\nThis code expires in 10 minutes.");
        match state
            .http
            .post(url)
            .header("Authorization", auth_hdr)
            .form(&[("Body", body.as_str()), ("From", from_num.as_str()), ("To", phone.as_str())])
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                return json_ok(json!({ "success": true, "message": "Verification code sent to your phone" }));
            }
            Ok(resp) => {
                let err_txt = resp.text().await.unwrap_or_default();
                return json_ok(json!({
                    "success": true,
                    "message": "SMS failed, showing code for testing",
                    "dev_otp": otp,
                    "error_details": err_txt
                }));
            }
            Err(err) => {
                return json_ok(json!({
                    "success": true,
                    "message": "SMS failed, showing code for testing",
                    "dev_otp": otp,
                    "error_details": err.to_string()
                }));
            }
        }
    }

    json_ok(json!({
        "success": true,
        "message": "DEV MODE: OTP shown in response",
        "dev_otp": otp,
        "note": "Configure Twilio environment variables"
    }))
}

pub async fn verify_phone_code(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let phone = data.get("phone").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let code = data.get("code").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if phone.is_empty() || code.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Phone and code required");
    }
    let stored = state.store.get(&format!("otp:{phone}")).await;
    if stored.as_deref() != Some(code.as_str()) {
        return json_err(StatusCode::BAD_REQUEST, "Invalid or expired code");
    }
    state
        .store
        .hset_map(&format!("user:{uid}"), &[("phone", phone.clone()), ("phone_verified", "true".into())])
        .await;
    state.store.hset("phone_map", &phone, &uid).await;
    state.store.del(&format!("otp:{phone}")).await;
    if let Some(ref fb) = state.firestore {
        fb.set_doc(&format!("users/{uid}"), json!({ "phone": phone, "phone_verified": true }), true)
            .await;
    }
    json_ok(json!({ "success": true, "phone": phone }))
}
