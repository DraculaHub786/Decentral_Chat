use base64::{engine::general_purpose::URL_SAFE, Engine as _};
use rand::RngCore;
use std::path::{Path, PathBuf};
use tracing::{info, warn};

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub backend_dir: PathBuf,
    pub upload_dir: PathBuf,
    pub work_dir: PathBuf,
    pub frontend_dir: PathBuf,
    pub port: u16,
    pub redis_url: String,
    pub secret_key: String,
    pub firebase_cred: PathBuf,
    pub environment: String,
    pub allowed_origin: String,
    pub admin_user_ids: Vec<String>,
    pub debug: bool,
    pub trust_proxy: bool,
    pub access_token_lifetime_days: i64,
    pub refresh_token_lifetime_days: i64,
    pub max_file_size: usize,
    pub converter_v2_enabled: bool,
    pub converter_max_concurrent: usize,
    pub converter_user_max_running: usize,
    pub converter_user_hourly_cap: usize,
    pub converter_limits_max_bytes: usize,
    pub converter_job_ttl_secs: u64,
    pub converter_result_token_ttl_secs: u64,
    pub converter_janitor_interval_secs: u64,
    pub python_bin: String,
    pub twilio_account_sid: Option<String>,
    pub twilio_auth_token: Option<String>,
    pub twilio_phone_number: Option<String>,
}

fn resolve_dirs() -> (PathBuf, PathBuf) {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if cwd.join("Cargo.toml").exists() && cwd.join("converter_py").exists() {
        let backend_dir = cwd.clone();
        let repo_root = cwd.parent().map(Path::to_path_buf).unwrap_or(cwd);
        return (repo_root, backend_dir);
    }
    if cwd.join("backend").join("Cargo.toml").exists() {
        return (cwd.clone(), cwd.join("backend"));
    }
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors() {
            if anc.join("Cargo.toml").exists() && anc.join("converter_py").exists() {
                let backend_dir = anc.to_path_buf();
                let repo_root = anc.parent().map(Path::to_path_buf).unwrap_or_else(|| backend_dir.clone());
                return (repo_root, backend_dir);
            }
        }
    }
    (cwd.clone(), cwd.join("backend"))
}

fn load_or_create_key(env_names: &[&str], path: &Path, label: &str) -> String {
    for name in env_names {
        if let Ok(val) = std::env::var(name) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    if let Ok(raw) = std::fs::read_to_string(path) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            info!("Loaded {} from {}", label, path.display());
            return trimmed.to_string();
        }
    }
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    let generated = URL_SAFE.encode(bytes);
    if let Err(err) = std::fs::write(path, &generated) {
        warn!("Could not persist {}: {}", label, err);
    } else {
        info!("Generated and saved {} to {}", label, path.display());
    }
    generated
}

fn resolve_python_bin(repo_root: &Path) -> String {
    for rel in &[
        ".venv/Scripts/python.exe",
        ".venv/bin/python",
        "backend/.venv/Scripts/python.exe",
        "backend/.venv/bin/python",
    ] {
        let p = repo_root.join(rel);
        if p.exists() {
            return p.to_string_lossy().to_string();
        }
    }
    if cfg!(windows) {
        "python".to_string()
    } else {
        "python3".to_string()
    }
}

fn resolve_frontend_dir(repo_root: &Path, backend_dir: &Path) -> PathBuf {
    let dist = repo_root.join("frontend").join("dist");
    if dist.join("index.html").exists() {
        return dist;
    }
    let fe = repo_root.join("frontend");
    if fe.join("index.html").exists() {
        return fe;
    }
    backend_dir.join("frontend")
}

fn is_truthy(val: Option<String>, default: bool) -> bool {
    match val {
        Some(v) => matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        None => default,
    }
}

impl AppConfig {
    pub fn load() -> Self {
        let (repo_root, backend_dir) = resolve_dirs();
        let _ = dotenvy::from_path(backend_dir.join(".env"));
        let _ = dotenvy::from_path(repo_root.join(".env"));

        let upload_dir = backend_dir.join("uploads");
        for sub in &[
            "images",
            "videos",
            "audio",
            "documents",
            "archives",
            "voices",
            "avatars",
            "thumbnails",
        ] {
            let _ = std::fs::create_dir_all(upload_dir.join(sub));
        }

        let work_dir = std::env::var("CONVERTER_WORK_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| backend_dir.join("work"));
        let _ = std::fs::create_dir_all(&work_dir);

        let firebase_raw = std::env::var("FIREBASE_CRED")
            .or_else(|_| std::env::var("FIREBASE_CRED_PATH"))
            .unwrap_or_else(|_| "firebase-config.json".to_string());
        let fb_path = PathBuf::from(&firebase_raw);
        let firebase_cred = if fb_path.is_absolute() || fb_path.exists() {
            fb_path
        } else {
            backend_dir.join(fb_path)
        };

        let secret_key = load_or_create_key(&["SECRET_KEY"], &backend_dir.join(".secret_key"), "SECRET_KEY");
        let _encryption_key = load_or_create_key(
            &["FERNET_KEY", "ENCRYPTION_KEY"],
            &backend_dir.join(".fernet_key"),
            "ENCRYPTION_KEY",
        );

        let frontend_dir = resolve_frontend_dir(&repo_root, &backend_dir);
        let python_bin = resolve_python_bin(&repo_root);
        let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);

        Self {
            backend_dir,
            upload_dir,
            work_dir,
            frontend_dir,
            port: std::env::var("PORT").ok().and_then(|s| s.parse().ok()).unwrap_or(8080),
            redis_url: std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string()),
            secret_key,
            firebase_cred,
            environment: std::env::var("ENVIRONMENT").unwrap_or_else(|_| "development".to_string()),
            allowed_origin: std::env::var("ALLOWED_ORIGIN").unwrap_or_else(|_| "*".to_string()),
            admin_user_ids: std::env::var("ADMIN_USER_IDS")
                .unwrap_or_default()
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            debug: is_truthy(std::env::var("DEBUG").ok(), false),
            trust_proxy: is_truthy(std::env::var("TRUST_PROXY").ok(), false),
            access_token_lifetime_days: std::env::var("ACCESS_TOKEN_LIFETIME_DAYS")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(7),
            refresh_token_lifetime_days: std::env::var("REFRESH_TOKEN_LIFETIME_DAYS")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(90),
            max_file_size: 100 * 1024 * 1024,
            converter_v2_enabled: is_truthy(std::env::var("CONVERTER_V2").ok(), true),
            converter_max_concurrent: std::env::var("CONVERTER_MAX_CONCURRENT")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or_else(|| cpus.min(4)),
            converter_user_max_running: std::env::var("CONVERTER_USER_MAX_RUNNING")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(2),
            converter_user_hourly_cap: std::env::var("CONVERTER_USER_HOURLY_CAP")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(30),
            converter_limits_max_bytes: std::env::var("CONVERTER_LIMITS_MAX_BYTES")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(50 * 1024 * 1024),
            converter_job_ttl_secs: std::env::var("CONVERTER_JOB_TTL_SECONDS")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(900),
            converter_result_token_ttl_secs: std::env::var("CONVERTER_RESULT_TOKEN_TTL_SECONDS")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(600),
            converter_janitor_interval_secs: std::env::var("CONVERTER_JANITOR_INTERVAL_SECONDS")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(300),
            python_bin,
            twilio_account_sid: std::env::var("TWILIO_ACCOUNT_SID").ok().filter(|s| !s.is_empty()),
            twilio_auth_token: std::env::var("TWILIO_AUTH_TOKEN").ok().filter(|s| !s.is_empty()),
            twilio_phone_number: std::env::var("TWILIO_PHONE_NUMBER").ok().filter(|s| !s.is_empty()),
        }
    }
}
