use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tracing::{info, warn};

#[derive(Default)]
pub struct MemData {
    hashes: HashMap<String, HashMap<String, String>>,
    sets: HashMap<String, HashSet<String>>,
    lists: HashMap<String, VecDeque<String>>,
    kv: HashMap<String, String>,
    expiries: HashMap<String, Instant>,
}

impl MemData {
    fn purge_if_expired(&mut self, key: &str) {
        if let Some(exp) = self.expiries.get(key) {
            if Instant::now() >= *exp {
                self.expiries.remove(key);
                self.hashes.remove(key);
                self.sets.remove(key);
                self.lists.remove(key);
                self.kv.remove(key);
            }
        }
    }

    fn cleanup_all_expired(&mut self) {
        let now = Instant::now();
        let expired: Vec<String> = self
            .expiries
            .iter()
            .filter_map(|(k, v)| if now >= *v { Some(k.clone()) } else { None })
            .collect();
        for k in expired {
            self.expiries.remove(&k);
            self.hashes.remove(&k);
            self.sets.remove(&k);
            self.lists.remove(&k);
            self.kv.remove(&k);
        }
    }
}

#[derive(Clone)]
pub enum Store {
    Redis(ConnectionManager),
    Memory(Arc<RwLock<MemData>>),
}

fn glob_match(pattern: &str, text: &str) -> bool {
    if let Some(prefix) = pattern.strip_suffix('*') {
        if !prefix.contains('*') && !prefix.contains('?') {
            return text.starts_with(prefix);
        }
    }
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut i, mut j) = (0usize, 0usize);
    let (mut star, mut mat) = (None, 0usize);
    while j < t.len() {
        if i < p.len() && (p[i] == '?' || p[i] == t[j]) {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some(i);
            mat = j;
            i += 1;
        } else if let Some(s) = star {
            i = s + 1;
            mat += 1;
            j = mat;
        } else {
            return false;
        }
    }
    while i < p.len() && p[i] == '*' {
        i += 1;
    }
    i == p.len()
}

impl Store {
    pub async fn connect(redis_url: &str, env: &str) -> Result<Self, String> {
        let is_prod = matches!(env.to_ascii_lowercase().as_str(), "production" | "prod");
        match redis::Client::open(redis_url) {
            Ok(client) => match tokio::time::timeout(
                Duration::from_secs(3),
                ConnectionManager::new(client),
            )
            .await
            {
                Ok(Ok(mut mgr)) => {
                    let pong: redis::RedisResult<String> = redis::cmd("PING").query_async(&mut mgr).await;
                    if pong.is_ok() {
                        info!("Redis connected cleanly ({})", redis_url);
                        return Ok(Store::Redis(mgr));
                    }
                    if is_prod {
                        return Err("Redis PING failed in production".to_string());
                    }
                }
                Ok(Err(err)) => {
                    if is_prod {
                        return Err(format!("Redis connection failed in production: {err}"));
                    }
                    warn!("Redis unavailable ({}); using in-memory store", err);
                }
                Err(_) => {
                    if is_prod {
                        return Err("Redis connection timed out in production".to_string());
                    }
                    warn!("Redis timed out; using in-memory store");
                }
            },
            Err(err) => {
                if is_prod {
                    return Err(format!("Invalid REDIS_URL: {err}"));
                }
                warn!("Invalid REDIS_URL ({}); using in-memory store", err);
            }
        }
        Ok(Store::Memory(Arc::new(RwLock::new(MemData::default()))))
    }

    pub async fn ping(&self) -> bool {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                let res: redis::RedisResult<String> = redis::cmd("PING").query_async(&mut c).await;
                res.is_ok()
            }
            Store::Memory(_) => true,
        }
    }

    pub async fn get(&self, key: &str) -> Option<String> {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                c.get(key).await.ok().flatten()
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.purge_if_expired(key);
                g.kv.get(key).cloned()
            }
        }
    }

    pub async fn setex(&self, key: &str, secs: u64, val: &str) {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                let _: redis::RedisResult<()> = c.set_ex(key, val, secs).await;
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.kv.insert(key.to_string(), val.to_string());
                g.expiries.insert(key.to_string(), Instant::now() + Duration::from_secs(secs));
            }
        }
    }

    pub async fn incr(&self, key: &str) -> i64 {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                c.incr(key, 1).await.unwrap_or(1)
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.purge_if_expired(key);
                let next = g.kv.get(key).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0) + 1;
                g.kv.insert(key.to_string(), next.to_string());
                next
            }
        }
    }

    pub async fn expire(&self, key: &str, secs: i64) {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                let _: redis::RedisResult<()> = c.expire(key, secs).await;
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                if secs <= 0 {
                    g.expiries.insert(key.to_string(), Instant::now());
                } else {
                    g.expiries.insert(key.to_string(), Instant::now() + Duration::from_secs(secs as u64));
                }
            }
        }
    }

    pub async fn del(&self, key: &str) {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                let _: redis::RedisResult<()> = c.del(key).await;
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.expiries.remove(key);
                g.hashes.remove(key);
                g.sets.remove(key);
                g.lists.remove(key);
                g.kv.remove(key);
            }
        }
    }

    pub async fn keys(&self, pattern: &str) -> Vec<String> {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                c.keys(pattern).await.unwrap_or_default()
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.cleanup_all_expired();
                let mut out = HashSet::new();
                for k in g
                    .hashes
                    .keys()
                    .chain(g.sets.keys())
                    .chain(g.lists.keys())
                    .chain(g.kv.keys())
                {
                    if glob_match(pattern, k) {
                        out.insert(k.clone());
                    }
                }
                out.into_iter().collect()
            }
        }
    }

    pub async fn hget(&self, key: &str, field: &str) -> Option<String> {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                c.hget(key, field).await.ok().flatten()
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.purge_if_expired(key);
                g.hashes.get(key).and_then(|m| m.get(field)).cloned()
            }
        }
    }

    pub async fn hset(&self, key: &str, field: &str, val: &str) {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                let _: redis::RedisResult<()> = c.hset(key, field, val).await;
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.purge_if_expired(key);
                g.hashes
                    .entry(key.to_string())
                    .or_default()
                    .insert(field.to_string(), val.to_string());
            }
        }
    }

    pub async fn hset_map(&self, key: &str, pairs: &[(&str, String)]) {
        if pairs.is_empty() {
            return;
        }
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                let items: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (*k, v.as_str())).collect();
                let _: redis::RedisResult<()> = c.hset_multiple(key, &items).await;
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.purge_if_expired(key);
                let map = g.hashes.entry(key.to_string()).or_default();
                for (k, v) in pairs {
                    map.insert((*k).to_string(), v.clone());
                }
            }
        }
    }

    pub async fn hgetall(&self, key: &str) -> HashMap<String, String> {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                c.hgetall(key).await.unwrap_or_default()
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.purge_if_expired(key);
                g.hashes.get(key).cloned().unwrap_or_default()
            }
        }
    }

    pub async fn hdel(&self, key: &str, field: &str) {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                let _: redis::RedisResult<()> = c.hdel(key, field).await;
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                if let Some(m) = g.hashes.get_mut(key) {
                    m.remove(field);
                }
            }
        }
    }

    pub async fn hkeys(&self, key: &str) -> Vec<String> {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                c.hkeys(key).await.unwrap_or_default()
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.purge_if_expired(key);
                g.hashes.get(key).map(|m| m.keys().cloned().collect()).unwrap_or_default()
            }
        }
    }

    pub async fn sadd(&self, key: &str, member: &str) {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                let _: redis::RedisResult<()> = c.sadd(key, member).await;
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.purge_if_expired(key);
                g.sets.entry(key.to_string()).or_default().insert(member.to_string());
            }
        }
    }

    pub async fn srem(&self, key: &str, member: &str) {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                let _: redis::RedisResult<()> = c.srem(key, member).await;
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                if let Some(s) = g.sets.get_mut(key) {
                    s.remove(member);
                }
            }
        }
    }

    pub async fn smembers(&self, key: &str) -> Vec<String> {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                c.smembers(key).await.unwrap_or_default()
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.purge_if_expired(key);
                g.sets.get(key).map(|s| s.iter().cloned().collect()).unwrap_or_default()
            }
        }
    }

    pub async fn sismember(&self, key: &str, member: &str) -> bool {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                c.sismember(key, member).await.unwrap_or(false)
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.purge_if_expired(key);
                g.sets.get(key).map(|s| s.contains(member)).unwrap_or(false)
            }
        }
    }

    pub async fn lpush(&self, key: &str, val: &str) {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                let _: redis::RedisResult<()> = c.lpush(key, val).await;
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.purge_if_expired(key);
                g.lists.entry(key.to_string()).or_default().push_front(val.to_string());
            }
        }
    }

    pub async fn lrange(&self, key: &str, start: isize, stop: isize) -> Vec<String> {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                c.lrange(key, start, stop).await.unwrap_or_default()
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                g.purge_if_expired(key);
                let Some(lst) = g.lists.get(key) else { return Vec::new(); };
                let len = lst.len() as isize;
                if len == 0 {
                    return Vec::new();
                }
                let s = if start < 0 { (len + start).max(0) } else { start };
                let e = if stop < 0 { len + stop } else { stop.min(len - 1) };
                if s > e || s >= len {
                    return Vec::new();
                }
                lst.iter()
                    .skip(s as usize)
                    .take((e - s + 1) as usize)
                    .cloned()
                    .collect()
            }
        }
    }

    pub async fn ltrim(&self, key: &str, start: isize, stop: isize) {
        match self {
            Store::Redis(mgr) => {
                let mut c = mgr.clone();
                let _: redis::RedisResult<()> = c.ltrim(key, start, stop).await;
            }
            Store::Memory(mem) => {
                let mut g = mem.write().await;
                let Some(lst) = g.lists.get_mut(key) else { return; };
                let len = lst.len() as isize;
                if len == 0 {
                    return;
                }
                let s = if start < 0 { (len + start).max(0) } else { start };
                let e = if stop < 0 { len + stop } else { stop.min(len - 1) };
                if s > e || s >= len {
                    lst.clear();
                } else {
                    *lst = lst.iter().skip(s as usize).take((e - s + 1) as usize).cloned().collect();
                }
            }
        }
    }
}
