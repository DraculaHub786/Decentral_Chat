use crate::config::AppConfig;
use crate::firestore::FirestoreClient;
use crate::security::RateLimiter;
use crate::store::Store;
use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex, RwLock, Semaphore};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RouteSpec {
    pub src: String,
    pub dst: String,
    pub engines: Vec<String>,
    pub tier: String,
    #[serde(default)]
    pub options: Value,
    #[serde(default)]
    pub warnings_possible: Vec<String>,
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub limits: Option<Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProbeCache {
    pub capabilities: Value,
    pub engines: Value,
    pub routes: Vec<RouteSpec>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConvJob {
    pub job_id: String,
    pub user_id: String,
    pub source_ext: String,
    pub target_ext: String,
    pub tier: String,
    pub state: String,
    pub stage: String,
    pub engine: String,
    pub percent: Option<u8>,
    pub warnings: Vec<String>,
    pub error_code: String,
    pub error_message: String,
    pub result_files: Vec<String>,
    pub result_name: String,
    pub result_token: String,
    pub result_token_expires_at: f64,
    pub created_at: f64,
    pub updated_at: f64,
    pub cancelled: bool,
    pub batch_id: String,
    pub source_name: String,
    pub batch_token: String,
}

impl ConvJob {
    pub fn as_status(&self) -> Value {
        json!({
            "job_id": self.job_id,
            "state": self.state,
            "stage": self.stage,
            "source_ext": self.source_ext,
            "target_ext": self.target_ext,
            "engine": self.engine,
            "tier": self.tier,
            "percent": self.percent,
            "warnings": self.warnings,
            "error_code": self.error_code,
            "error_message": self.error_message,
            "result_name": self.result_name,
            "result_files": self.result_files,
            "result_token": if self.state == "done" { self.result_token.clone() } else { String::new() },
            "created_at": self.created_at,
            "updated_at": self.updated_at,
        })
    }
}

#[derive(Default)]
pub struct ConverterStore {
    pub jobs: HashMap<String, ConvJob>,
    pub user_submissions: HashMap<String, Vec<f64>>,
    pub v1_progress: HashMap<String, Value>,
    pub probe: ProbeCache,
}

pub fn now_epoch() -> f64 {
    Utc::now().timestamp_millis() as f64 / 1000.0
}

pub struct AppState {
    pub config: AppConfig,
    pub store: Store,
    pub firestore: Option<FirestoreClient>,
    pub rate_limiter: RateLimiter,
    pub http: Client,
    pub active_connections: RwLock<HashMap<String, Vec<(u64, mpsc::UnboundedSender<String>)>>>,
    pub active_calls: RwLock<HashMap<String, Value>>,
    pub converter: RwLock<ConverterStore>,
    pub converter_semaphore: Arc<Semaphore>,
    pub next_conn_id: Mutex<u64>,
}

impl AppState {
    pub fn new(
        config: AppConfig,
        store: Store,
        firestore: Option<FirestoreClient>,
        http: Client,
        probe: ProbeCache,
    ) -> Arc<Self> {
        let max_conc = config.converter_max_concurrent.max(1);
        let mut conv = ConverterStore::default();
        conv.probe = probe;
        Arc::new(Self {
            config,
            store,
            firestore,
            rate_limiter: RateLimiter::new(5, 60),
            http,
            active_connections: RwLock::new(HashMap::new()),
            active_calls: RwLock::new(HashMap::new()),
            converter: RwLock::new(conv),
            converter_semaphore: Arc::new(Semaphore::new(max_conc)),
            next_conn_id: Mutex::new(1),
        })
    }

    pub async fn alloc_conn_id(&self) -> u64 {
        let mut g = self.next_conn_id.lock().await;
        let id = *g;
        *g += 1;
        id
    }

    pub async fn broadcast_to_users(&self, user_ids: &[String], payload: &Value) {
        let Ok(text) = serde_json::to_string(payload) else { return; };
        let conns = self.active_connections.read().await;
        for uid in user_ids {
            if let Some(list) = conns.get(uid) {
                for (_, tx) in list {
                    let _ = tx.send(text.clone());
                }
            }
        }
    }

    pub async fn active_ws_count(&self) -> usize {
        self.active_connections
            .read()
            .await
            .values()
            .map(|v| v.len())
            .sum()
    }

    pub async fn broadcast_user_status(&self, user_id: &str, status: &str) {
        let mut contacts = self.store.smembers(&format!("user_contacts:{user_id}")).await;
        let chat_ids = self.store.smembers(&format!("user_chats:{user_id}")).await;
        for cid in chat_ids {
            for m in self.store.smembers(&format!("chat_members:{cid}")).await {
                if m != user_id && !contacts.contains(&m) {
                    contacts.push(m);
                }
            }
        }
        if contacts.is_empty() {
            return;
        }
        let payload = json!({
            "type": "user_status",
            "user_id": user_id,
            "status": status,
            "last_seen": Utc::now().to_rfc3339(),
        });
        self.broadcast_to_users(&contacts, &payload).await;
    }

    pub async fn broadcast_typing(&self, user_id: &str, chat_id: &str, is_typing: bool) {
        if chat_id.is_empty() {
            return;
        }
        let members = self.store.smembers(&format!("chat_members:{chat_id}")).await;
        if !members.contains(&user_id.to_string()) {
            return;
        }
        let user_data = self.store.hgetall(&format!("user:{user_id}")).await;
        let recipients: Vec<String> = members.into_iter().filter(|m| m != user_id).collect();
        self.broadcast_to_users(
            &recipients,
            &json!({
                "type": "typing",
                "chat_id": chat_id,
                "user_id": user_id,
                "username": user_data.get("username").cloned().unwrap_or_default(),
                "is_typing": is_typing,
            }),
        )
        .await;
    }
}
