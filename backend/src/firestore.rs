use crate::store::Store;
use chrono::Utc;
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tracing::{info, warn};

#[derive(Deserialize)]
struct ServiceAccount {
    project_id: String,
    private_key: String,
    client_email: String,
}

#[derive(Serialize)]
struct OAuthClaims<'a> {
    iss: &'a str,
    scope: &'a str,
    aud: &'a str,
    iat: i64,
    exp: i64,
}

#[derive(Deserialize)]
struct TokenResp {
    access_token: String,
    expires_in: Option<u64>,
}

struct CachedToken {
    token: String,
    expires_at: Instant,
}

#[derive(Clone)]
pub struct FirestoreClient {
    project_id: String,
    client_email: String,
    private_key_pem: String,
    http: Client,
    cached: Arc<Mutex<Option<CachedToken>>>,
}

impl FirestoreClient {
    pub fn from_file(path: &Path, http: Client) -> Option<Self> {
        if !path.exists() {
            warn!("Firebase config not found at {}; running local-only", path.display());
            return None;
        }
        let raw = std::fs::read_to_string(path).ok()?;
        let sa: ServiceAccount = serde_json::from_str(&raw).ok()?;
        info!("Firebase service account loaded for project '{}'", sa.project_id);
        Some(Self {
            project_id: sa.project_id,
            client_email: sa.client_email,
            private_key_pem: sa.private_key,
            http,
            cached: Arc::new(Mutex::new(None)),
        })
    }

    async fn access_token(&self) -> Result<String, String> {
        let mut guard = self.cached.lock().await;
        if let Some(ref c) = *guard {
            if Instant::now() < c.expires_at {
                return Ok(c.token.clone());
            }
        }
        let now = Utc::now().timestamp();
        let claims = OAuthClaims {
            iss: &self.client_email,
            scope: "https://www.googleapis.com/auth/datastore",
            aud: "https://oauth2.googleapis.com/token",
            iat: now,
            exp: now + 3500,
        };
        let key = EncodingKey::from_rsa_pem(self.private_key_pem.as_bytes())
            .map_err(|e| format!("Invalid Firebase RSA key: {e}"))?;
        let assertion = encode(&Header::new(Algorithm::RS256), &claims, &key)
            .map_err(|e| format!("JWT assertion encode error: {e}"))?;

        let resp = tokio::time::timeout(
            Duration::from_secs(6),
            self.http
                .post("https://oauth2.googleapis.com/token")
                .form(&[
                    ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                    ("assertion", assertion.as_str()),
                ])
                .send(),
        )
        .await
        .map_err(|_| "OAuth token timeout".to_string())?
        .map_err(|e| format!("OAuth request error: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!("OAuth HTTP {}", resp.status()));
        }
        let tok: TokenResp = resp.json().await.map_err(|e| format!("OAuth JSON error: {e}"))?;
        let ttl = tok.expires_in.unwrap_or(3600).saturating_sub(120);
        *guard = Some(CachedToken {
            token: tok.access_token.clone(),
            expires_at: Instant::now() + Duration::from_secs(ttl),
        });
        Ok(tok.access_token)
    }

    fn base_url(&self) -> String {
        format!(
            "https://firestore.googleapis.com/v1/projects/{}/databases/(default)/documents",
            self.project_id
        )
    }

    pub async fn ping(&self) -> bool {
        let Ok(tok) = self.access_token().await else { return false; };
        let url = format!("{}/health_check?pageSize=1", self.base_url());
        tokio::time::timeout(
            Duration::from_secs(4),
            self.http.get(url).bearer_auth(tok).send(),
        )
        .await
        .map(|r| r.map(|resp| resp.status().is_success()).unwrap_or(false))
        .unwrap_or(false)
    }

    pub async fn set_doc(&self, rel_path: &str, data: Value, merge: bool) {
        let Ok(tok) = self.access_token().await else { return; };
        let fields = to_fs_fields(&data);
        let mut req = self
            .http
            .patch(format!("{}/{}", self.base_url(), rel_path))
            .bearer_auth(tok)
            .json(&json!({ "fields": fields }));
        if merge {
            if let Some(obj) = data.as_object() {
                let pairs: Vec<(&str, String)> = obj
                    .keys()
                    .map(|k| ("updateMask.fieldPaths", k.clone()))
                    .collect();
                req = req.query(&pairs);
            }
        }
        let _ = tokio::time::timeout(Duration::from_secs(6), req.send()).await;
    }

    pub async fn delete_doc(&self, rel_path: &str) {
        let Ok(tok) = self.access_token().await else { return; };
        let _ = tokio::time::timeout(
            Duration::from_secs(6),
            self.http
                .delete(format!("{}/{}", self.base_url(), rel_path))
                .bearer_auth(tok)
                .send(),
        )
        .await;
    }

    pub async fn get_doc(&self, rel_path: &str) -> Option<(String, Map<String, Value>)> {
        let tok = self.access_token().await.ok()?;
        let resp = tokio::time::timeout(
            Duration::from_secs(6),
            self.http
                .get(format!("{}/{}", self.base_url(), rel_path))
                .bearer_auth(tok)
                .send(),
        )
        .await
        .ok()?
        .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let doc: Value = resp.json().await.ok()?;
        parse_fs_doc(&doc)
    }

    pub async fn list_collection(&self, col_path: &str, page_size: u32) -> Vec<(String, Map<String, Value>)> {
        let Ok(tok) = self.access_token().await else { return Vec::new(); };
        let url = format!("{}/{}?pageSize={}", self.base_url(), col_path, page_size);
        let Ok(Ok(resp)) = tokio::time::timeout(
            Duration::from_secs(8),
            self.http.get(url).bearer_auth(tok).send(),
        )
        .await else {
            return Vec::new();
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        let Ok(body) = resp.json::<Value>().await else { return Vec::new(); };
        body.get("documents")
            .and_then(|d| d.as_array())
            .map(|arr| arr.iter().filter_map(parse_fs_doc).collect())
            .unwrap_or_default()
    }

    pub async fn query_equal(&self, collection: &str, field: &str, value: &str, limit: i32) -> Vec<(String, Map<String, Value>)> {
        let Ok(tok) = self.access_token().await else { return Vec::new(); };
        let url = format!("{}:runQuery", self.base_url());
        let body = json!({
            "structuredQuery": {
                "from": [{ "collectionId": collection }],
                "where": {
                    "fieldFilter": {
                        "field": { "fieldPath": field },
                        "op": "EQUAL",
                        "value": { "stringValue": value }
                    }
                },
                "limit": limit
            }
        });
        let Ok(Ok(resp)) = tokio::time::timeout(
            Duration::from_secs(6),
            self.http.post(url).bearer_auth(tok).json(&body).send(),
        )
        .await else {
            return Vec::new();
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        let Ok(arr) = resp.json::<Vec<Value>>().await else { return Vec::new(); };
        arr.iter()
            .filter_map(|item| item.get("document").and_then(parse_fs_doc))
            .collect()
    }

    pub async fn preload_to_store(&self, store: &Store) {
        let users = self.list_collection("users", 500).await;
        if users.is_empty() {
            info!("Firestore preload: 0 users or offline/unavailable");
            return;
        }
        for (uid, u) in &users {
            let username = get_str(u, "username");
            let email = get_str(u, "email");
            let phone = get_str(u, "phone");
            let google_id = get_str(u, "google_id");
            let settings_str = u
                .get("settings")
                .map(|v| serde_json::to_string(v).unwrap_or_else(|_| "{}".to_string()))
                .unwrap_or_else(|| "{\"notifications\":true,\"read_receipts\":true,\"typing_indicator\":true,\"online_status\":true}".to_string());
            store
                .hset_map(
                    &format!("user:{uid}"),
                    &[
                        ("id", uid.clone()),
                        ("username", username.clone()),
                        ("email", email.clone()),
                        ("phone", phone.clone()),
                        ("password_hash", get_str(u, "password_hash")),
                        ("role", get_str_or(u, "role", "user")),
                        ("status", "offline".to_string()),
                        ("avatar_url", get_str(u, "avatar_url")),
                        ("bio", get_str(u, "bio")),
                        ("auth_provider", get_str_or(u, "auth_provider", "local")),
                        ("google_id", google_id.clone()),
                        ("created_at", get_str_or(u, "created_at", &Utc::now().to_rfc3339())),
                        ("last_seen", String::new()),
                        ("phone_verified", get_bool(u, "phone_verified").to_string()),
                        ("settings", settings_str),
                    ],
                )
                .await;
            store.sadd("users:all", uid).await;
            if !username.is_empty() {
                store.hset("username_map", &username.to_lowercase(), uid).await;
            }
            if !email.is_empty() {
                store.hset("email_map", &email.to_lowercase(), uid).await;
            }
            if !phone.is_empty() {
                store.hset("phone_map", &phone, uid).await;
            }
            if !google_id.is_empty() {
                store.hset("google_id_map", &google_id, uid).await;
            }
        }
        info!("Preloaded {} user(s) from Firestore", users.len());

        let chats = self.list_collection("chats", 500).await;
        for (cid, c) in &chats {
            store
                .hset_map(
                    &format!("chat:{cid}"),
                    &[
                        ("id", cid.clone()),
                        ("type", get_str_or(c, "type", "direct")),
                        ("name", get_str(c, "name")),
                        ("description", get_str(c, "description")),
                        ("avatar_url", get_str(c, "avatar_url")),
                        ("created_by", get_str(c, "created_by")),
                        ("created_at", get_str_or(c, "created_at", &Utc::now().to_rfc3339())),
                    ],
                )
                .await;
            store.sadd("chats:all", cid).await;
            if let Some(members) = c.get("members").and_then(|v| v.as_array()) {
                for m in members.iter().filter_map(|x| x.as_str()) {
                    store.sadd(&format!("chat_members:{cid}"), m).await;
                    store.sadd(&format!("user_chats:{m}"), cid).await;
                }
            }
        }
        info!("Preloaded {} chat(s) from Firestore", chats.len());
    }
}

fn get_str(m: &Map<String, Value>, k: &str) -> String {
    m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

fn get_str_or(m: &Map<String, Value>, k: &str, def: &str) -> String {
    m.get(k)
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(def)
        .to_string()
}

fn get_bool(m: &Map<String, Value>, k: &str) -> bool {
    m.get(k).and_then(|v| v.as_bool()).unwrap_or(false)
}

fn to_fs_fields(val: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(obj) = val.as_object() {
        for (k, v) in obj {
            out.insert(k.clone(), to_fs_value(v));
        }
    }
    out
}

fn to_fs_value(v: &Value) -> Value {
    match v {
        Value::Null => json!({"nullValue": null}),
        Value::Bool(b) => json!({"booleanValue": b}),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                json!({"integerValue": i.to_string()})
            } else {
                json!({"doubleValue": n.as_f64().unwrap_or(0.0)})
            }
        }
        Value::String(s) => json!({"stringValue": s}),
        Value::Array(arr) => json!({"arrayValue": {"values": arr.iter().map(to_fs_value).collect::<Vec<_>>()}}),
        Value::Object(obj) => json!({"mapValue": {"fields": obj.iter().map(|(k, vv)| (k.clone(), to_fs_value(vv))).collect::<Map<String, Value>>()}}),
    }
}

fn parse_fs_doc(doc: &Value) -> Option<(String, Map<String, Value>)> {
    let name = doc.get("name")?.as_str()?;
    let id = name.rsplit('/').next()?.to_string();
    let fields = doc.get("fields").and_then(|f| f.as_object())?;
    let mut map = Map::new();
    for (k, v) in fields {
        map.insert(k.clone(), from_fs_value(v));
    }
    Some((id, map))
}

fn from_fs_value(v: &Value) -> Value {
    if let Some(s) = v.get("stringValue").and_then(|x| x.as_str()) {
        return Value::String(s.to_string());
    }
    if let Some(b) = v.get("booleanValue").and_then(|x| x.as_bool()) {
        return Value::Bool(b);
    }
    if let Some(i) = v.get("integerValue").and_then(|x| x.as_str()).and_then(|s| s.parse::<i64>().ok()) {
        return Value::Number(i.into());
    }
    if let Some(d) = v.get("doubleValue").and_then(|x| x.as_f64()) {
        return serde_json::Number::from_f64(d).map(Value::Number).unwrap_or(Value::Null);
    }
    if let Some(t) = v.get("timestampValue").and_then(|x| x.as_str()) {
        return Value::String(t.to_string());
    }
    if let Some(arr) = v.get("arrayValue").and_then(|a| a.get("values")).and_then(|x| x.as_array()) {
        return Value::Array(arr.iter().map(from_fs_value).collect());
    }
    if let Some(fields) = v.get("mapValue").and_then(|m| m.get("fields")).and_then(|x| x.as_object()) {
        let mut obj = Map::new();
        for (k, vv) in fields {
            obj.insert(k.clone(), from_fs_value(vv));
        }
        return Value::Object(obj);
    }
    Value::Null
}
