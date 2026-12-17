use crate::config::AppConfig;
use crate::routes::{auth_uid, json_err, json_ok};
use crate::security::query_param;
use crate::state::{now_epoch, AppState, ConvJob, ProbeCache, RouteSpec};
use axum::{
    body::Body,
    extract::{Multipart, Path, Query, RawQuery, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::Arc;
use subtle::ConstantTimeEq;
use tokio::process::Command;
use tokio::time::Duration;
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const MAX_BATCH_FILES: usize = 20;

#[derive(Deserialize)]
pub struct FormatsQuery {
    pub ext: Option<String>,
}

#[derive(Deserialize)]
pub struct LegacyFormatsQuery {
    pub ext: Option<String>,
    pub extension: Option<String>,
}

fn rand_token() -> String {
    let mut buf = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

fn sanitize_filename(name: &str) -> String {
    let base = name
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or("upload.bin")
        .trim()
        .to_string();
    let cleaned: String = base
        .chars()
        .map(|c| if c.is_ascii_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "upload.bin".to_string()
    } else {
        cleaned
    }
}

fn error_status(code: &str) -> StatusCode {
    match code {
        "E_UNSUPPORTED" | "E_TYPE_MISMATCH" => StatusCode::BAD_REQUEST,
        "E_TOO_LARGE" => StatusCode::PAYLOAD_TOO_LARGE,
        "E_CORRUPT" | "E_PASSWORD_REQUIRED" => StatusCode::UNPROCESSABLE_ENTITY,
        "E_TIMEOUT" => StatusCode::GATEWAY_TIMEOUT,
        "E_ENGINE_UNAVAILABLE" => StatusCode::SERVICE_UNAVAILABLE,
        "E_LIMIT" => StatusCode::TOO_MANY_REQUESTS,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

fn error_default_msg(code: &str) -> &'static str {
    match code {
        "E_UNSUPPORTED" => "That conversion isn't available.",
        "E_TYPE_MISMATCH" => "The file content doesn't match its extension.",
        "E_TOO_LARGE" => "The file is larger than the limit for this type.",
        "E_CORRUPT" => "The file looks damaged and can't be read.",
        "E_PASSWORD_REQUIRED" => "The file is password-protected; remove the password and retry.",
        "E_TIMEOUT" => "The conversion took too long and was stopped.",
        "E_ENGINE_UNAVAILABLE" => "This conversion is temporarily unavailable.",
        "E_VERIFY_FAILED" => "The result failed a safety check and was discarded.",
        "E_LIMIT" => "Too many conversions in progress; try again shortly.",
        _ => "Conversion failed.",
    }
}

fn conv_error(code: &str, detail: &str) -> Response {
    let msg = if detail.is_empty() {
        error_default_msg(code).to_string()
    } else {
        detail.to_string()
    };
    (error_status(code), Json(json!({ "code": code, "error": msg }))).into_response()
}

pub async fn probe_converter_cli(cfg: &AppConfig) -> ProbeCache {
    let cli = cfg.backend_dir.join("converter_py").join("cli.py");
    if !cli.exists() {
        return ProbeCache::default();
    }
    let out = Command::new(&cfg.python_bin)
        .arg(&cli)
        .arg("probe")
        .env("CONVERTER_WORK_DIR", cfg.work_dir.to_string_lossy().as_ref())
        .output()
        .await;
    let Ok(output) = out else {
        return ProbeCache::default();
    };
    if !output.status.success() {
        return ProbeCache::default();
    }
    let Ok(val) = serde_json::from_slice::<Value>(&output.stdout) else {
        return ProbeCache::default();
    };
    let capabilities = val.get("capabilities").cloned().unwrap_or_else(|| json!({}));
    let engines = val.get("engines").cloned().unwrap_or_else(|| json!({}));
    let routes: Vec<RouteSpec> = capabilities
        .get("routes")
        .and_then(|r| serde_json::from_value(r.clone()).ok())
        .unwrap_or_default();
    ProbeCache {
        capabilities,
        engines,
        routes,
    }
}

fn supported_targets(routes: &[RouteSpec], src: &str) -> Vec<String> {
    let clean = src.trim().trim_start_matches('.').to_ascii_lowercase();
    let set: BTreeSet<String> = routes
        .iter()
        .filter(|r| r.src == clean && r.available)
        .map(|r| r.dst.clone())
        .collect();
    set.into_iter().collect()
}

fn lookup_route<'a>(routes: &'a [RouteSpec], src: &str, dst: &str) -> Option<&'a RouteSpec> {
    let s = src.trim().trim_start_matches('.').to_ascii_lowercase();
    let d = dst.trim().trim_start_matches('.').to_ascii_lowercase();
    routes.iter().find(|r| r.src == s && r.dst == d && r.available)
}

fn lookup_unavailable<'a>(routes: &'a [RouteSpec], src: &str, dst: &str) -> Option<&'a RouteSpec> {
    let s = src.trim().trim_start_matches('.').to_ascii_lowercase();
    let d = dst.trim().trim_start_matches('.').to_ascii_lowercase();
    routes.iter().find(|r| r.src == s && r.dst == d && !r.available)
}

async fn execute_conversion_job(state: Arc<AppState>, job_id: String, filename: String, payload: Vec<u8>, target_ext: String, options: Value) {
    let _permit = state.converter_semaphore.clone().acquire_owned().await;

    let stage_dir = state.config.work_dir.join(format!("stage_{job_id}"));
    let _ = tokio::fs::create_dir_all(&stage_dir).await;
    let in_path = stage_dir.join(&filename);
    if tokio::fs::write(&in_path, &payload).await.is_err() {
        let mut store = state.converter.write().await;
        if let Some(j) = store.jobs.get_mut(&job_id) {
            j.state = "failed".into();
            j.error_code = "E_CORRUPT".into();
            j.error_message = "Could not stage upload".into();
            j.updated_at = now_epoch();
        }
        return;
    }

    {
        let mut store = state.converter.write().await;
        if let Some(j) = store.jobs.get_mut(&job_id) {
            if j.cancelled {
                let _ = tokio::fs::remove_dir_all(&stage_dir).await;
                return;
            }
            j.state = "running".into();
            j.stage = "converting".into();
            j.percent = Some(30);
            j.updated_at = now_epoch();
        }
    }

    let cli = state.config.backend_dir.join("converter_py").join("cli.py");
    let opts_str = serde_json::to_string(&options).unwrap_or_else(|_| "{}".into());
    let output = Command::new(&state.config.python_bin)
        .arg(&cli)
        .arg("run-job")
        .arg(&job_id)
        .arg(&in_path)
        .arg(&filename)
        .arg(&target_ext)
        .arg(&opts_str)
        .env("CONVERTER_WORK_DIR", state.config.work_dir.to_string_lossy().as_ref())
        .output()
        .await;

    let _ = tokio::fs::remove_dir_all(&stage_dir).await;

    let mut store = state.converter.write().await;
    let Some(j) = store.jobs.get_mut(&job_id) else {
        let _ = tokio::fs::remove_dir_all(state.config.work_dir.join(&job_id)).await;
        return;
    };
    if j.cancelled {
        let _ = tokio::fs::remove_dir_all(state.config.work_dir.join(&job_id)).await;
        return;
    }

    match output {
        Ok(out) => {
            let parsed: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
                json!({ "ok": false, "code": "E_VERIFY_FAILED", "error": String::from_utf8_lossy(&out.stderr).to_string() })
            });
            if parsed.get("ok").and_then(|v| v.as_bool()) == Some(true) {
                j.state = "done".into();
                j.stage = "done".into();
                j.percent = Some(100);
                j.engine = parsed.get("engine").and_then(|v| v.as_str()).unwrap_or("").to_string();
                j.tier = parsed.get("tier").and_then(|v| v.as_str()).unwrap_or(&j.tier).to_string();
                j.warnings = parsed
                    .get("warnings")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(ToString::to_string)).collect())
                    .unwrap_or_default();
                j.result_files = parsed
                    .get("result_files")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(ToString::to_string)).collect())
                    .unwrap_or_default();
                j.result_name = parsed
                    .get("result_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                j.result_token_expires_at = now_epoch() + state.config.converter_result_token_ttl_secs as f64;
                j.updated_at = now_epoch();
            } else {
                j.state = "failed".into();
                j.stage = "failed".into();
                j.error_code = parsed.get("code").and_then(|v| v.as_str()).unwrap_or("E_VERIFY_FAILED").to_string();
                j.error_message = parsed.get("error").and_then(|v| v.as_str()).unwrap_or("Conversion failed").to_string();
                j.updated_at = now_epoch();
                let _ = std::fs::remove_dir_all(state.config.work_dir.join(&job_id));
            }
        }
        Err(err) => {
            j.state = "failed".into();
            j.stage = "failed".into();
            j.error_code = "E_ENGINE_UNAVAILABLE".into();
            j.error_message = err.to_string();
            j.updated_at = now_epoch();
        }
    }
}

pub async fn capabilities_handler(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let store = state.converter.read().await;
    let payload = store.probe.capabilities.clone();
    let version = payload.get("version").and_then(|v| v.as_str()).unwrap_or("2026-11-15");
    let count = payload.get("routes").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
    let etag = format!("W/\"{version}-{count}\"");
    if headers.get("if-none-match").and_then(|v| v.to_str().ok()) == Some(etag.as_str()) {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header(header::ETAG, etag)
            .body(Body::empty())
            .unwrap();
    }
    let mut resp = Json(payload).into_response();
    if let Ok(ev) = HeaderValue::from_str(&etag) {
        resp.headers_mut().insert(header::ETAG, ev);
    }
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp
}

pub async fn formats_handler(State(state): State<Arc<AppState>>, Query(q): Query<FormatsQuery>) -> Response {
    let store = state.converter.read().await;
    let ext = q.ext.unwrap_or_default().trim().trim_start_matches('.').to_ascii_lowercase();
    if ext.is_empty() {
        let srcs: BTreeSet<String> = store
            .probe
            .routes
            .iter()
            .filter(|r| r.available)
            .map(|r| r.src.clone())
            .collect();
        return json_ok(json!({ "sources": srcs.into_iter().collect::<Vec<_>>(), "formats": {} }));
    }
    let targets = supported_targets(&store.probe.routes, &ext);
    json_ok(json!({ "ext": ext, "formats": targets }))
}

pub async fn health_handler(State(state): State<Arc<AppState>>) -> Response {
    let store = state.converter.read().await;
    let total = store.probe.routes.len();
    let available = store.probe.routes.iter().filter(|r| r.available).count();
    let mut missing = Vec::new();
    if let Some(obj) = store.probe.engines.as_object() {
        for (name, info) in obj {
            if info.get("available").and_then(|v| v.as_bool()) != Some(true) {
                missing.push(name.clone());
            }
        }
    }
    let (status_str, code) = if !state.config.converter_v2_enabled {
        ("disabled", StatusCode::OK)
    } else if total > 0 && (available as f64 / total as f64) < 0.9 {
        ("degraded", StatusCode::SERVICE_UNAVAILABLE)
    } else {
        ("ok", StatusCode::OK)
    };
    let queued = store.jobs.values().filter(|j| j.state == "queued").count();
    let version = store
        .probe
        .capabilities
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("2026-11-15");

    let body = json!({
        "status": status_str,
        "version": version,
        "enabled": state.config.converter_v2_enabled,
        "routes": { "total": total, "available": available, "unavailable": total.saturating_sub(available) },
        "engines": store.probe.engines,
        "missing_engines": missing,
        "queue": { "backend": "rust-tokio", "depth": queued },
        "workers": { "inline": state.config.converter_max_concurrent, "max_concurrent": state.config.converter_max_concurrent },
        "limits": {
            "max_bytes": state.config.converter_limits_max_bytes,
            "user_hourly_cap": state.config.converter_user_hourly_cap,
            "user_max_running": state.config.converter_user_max_running
        }
    });
    let mut resp = (code, Json(body)).into_response();
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

pub async fn create_job_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    if !state.config.converter_v2_enabled {
        return conv_error("E_ENGINE_UNAVAILABLE", "The converter is disabled on this server.");
    }
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };

    {
        let mut store = state.converter.write().await;
        let running = store
            .jobs
            .values()
            .filter(|j| j.user_id == uid && matches!(j.state.as_str(), "queued" | "running"))
            .count();
        if running >= state.config.converter_user_max_running {
            return conv_error("E_LIMIT", "");
        }
        let cutoff = now_epoch() - 3600.0;
        let subs = store.user_submissions.entry(uid.clone()).or_default();
        subs.retain(|ts| *ts >= cutoff);
        if subs.len() >= state.config.converter_user_hourly_cap {
            return conv_error("E_LIMIT", "You've reached the hourly conversion limit. Try again later.");
        }
    }

    let mut target_ext = String::new();
    let mut options = json!({});
    let mut received: Option<Vec<u8>> = None;
    let mut filename = "upload.bin".to_string();

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "target" {
            if let Ok(t) = field.text().await {
                target_ext = t.trim().trim_start_matches('.').to_ascii_lowercase();
            }
        } else if name == "options" {
            if let Ok(raw) = field.text().await {
                if let Ok(v) = serde_json::from_str::<Value>(raw.trim()) {
                    options = v;
                }
            }
        } else if name == "engine" {
            if let Ok(e) = field.text().await {
                if let Some(obj) = options.as_object_mut() {
                    obj.insert("engine".into(), Value::String(e.trim().to_ascii_lowercase()));
                }
            }
        } else if let Some(fname) = field.file_name().map(ToString::to_string) {
            if received.is_some() {
                return conv_error("E_UNSUPPORTED", "Send exactly one file per job.");
            }
            filename = sanitize_filename(&fname);
            match field.bytes().await {
                Ok(b) => received = Some(b.to_vec()),
                Err(_) => return conv_error("E_CORRUPT", "The upload could not be read."),
            }
        }
    }

    let Some(payload) = received else {
        return json_err(StatusCode::BAD_REQUEST, "No file provided");
    };
    if payload.len() > state.config.converter_limits_max_bytes {
        return conv_error("E_TOO_LARGE", "");
    }

    let source_ext = filename
        .rsplit('.')
        .next()
        .filter(|_| filename.contains('.'))
        .unwrap_or("")
        .to_ascii_lowercase();

    let tier = {
        let store = state.converter.read().await;
        if target_ext.is_empty() || target_ext == "auto" {
            let targets = supported_targets(&store.probe.routes, &source_ext);
            if let Some(first) = targets.first() {
                target_ext = first.clone();
            } else {
                return conv_error(
                    "E_UNSUPPORTED",
                    &format!("No conversion is available for {}.", if source_ext.is_empty() { "this file".into() } else { source_ext.to_uppercase() }),
                );
            }
        }
        if let Some(r) = lookup_route(&store.probe.routes, &source_ext, &target_ext) {
            r.tier.clone()
        } else if let Some(unavail) = lookup_unavailable(&store.probe.routes, &source_ext, &target_ext) {
            let eng = unavail.engines.first().cloned().unwrap_or_else(|| "Engine".into());
            return conv_error("E_ENGINE_UNAVAILABLE", &format!("{eng} is not installed on this server."));
        } else {
            return conv_error(
                "E_UNSUPPORTED",
                &format!("{} to {} is not supported.", source_ext.to_uppercase(), target_ext.to_uppercase()),
            );
        }
    };

    let job_id = Uuid::new_v4().simple().to_string();
    let now = now_epoch();
    let job = ConvJob {
        job_id: job_id.clone(),
        user_id: uid.clone(),
        source_ext: source_ext.clone(),
        target_ext: target_ext.clone(),
        tier,
        state: "queued".into(),
        stage: "queued".into(),
        engine: String::new(),
        percent: None,
        warnings: Vec::new(),
        error_code: String::new(),
        error_message: String::new(),
        result_files: Vec::new(),
        result_name: String::new(),
        result_token: rand_token(),
        result_token_expires_at: 0.0,
        created_at: now,
        updated_at: now,
        cancelled: false,
        batch_id: String::new(),
        source_name: filename.clone(),
        batch_token: String::new(),
    };
    let status_val = job.as_status();
    {
        let mut store = state.converter.write().await;
        store.user_submissions.entry(uid).or_default().push(now);
        store.jobs.insert(job_id.clone(), job);
    }

    tokio::spawn(execute_conversion_job(state, job_id, filename, payload, target_ext, options));
    (StatusCode::ACCEPTED, Json(status_val)).into_response()
}

pub async fn job_status_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(job_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let store = state.converter.read().await;
    let Some(job) = store.jobs.get(&job_id).filter(|j| j.user_id == uid) else {
        return json_err(StatusCode::NOT_FOUND, "Job not found");
    };
    let mut resp = json_ok(job.as_status());
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

pub async fn job_result_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    RawQuery(q): RawQuery,
    Path(job_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let token = query_param(q.as_deref(), "token").unwrap_or_default();

    let (tier, result_name) = {
        let store = state.converter.read().await;
        let Some(job) = store.jobs.get(&job_id).filter(|j| j.user_id == uid) else {
            return json_err(StatusCode::NOT_FOUND, "Job not found");
        };
        if job.state != "done" {
            return json_err(StatusCode::CONFLICT, "Result not ready");
        }
        let valid = !token.is_empty()
            && !job.result_token.is_empty()
            && token.as_bytes().ct_eq(job.result_token.as_bytes()).unwrap_u8() == 1
            && (job.result_token_expires_at == 0.0 || now_epoch() <= job.result_token_expires_at);
        if !valid {
            return json_err(StatusCode::FORBIDDEN, "Invalid or expired result token");
        }
        (job.tier.clone(), job.result_name.clone())
    };

    let out_dir = state.config.work_dir.join(&job_id).join("out");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&out_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    if files.is_empty() {
        return json_err(StatusCode::GONE, "Result already collected");
    }

    let (body, content_type, download_name) = if files.len() > 1 {
        let mut cur = Cursor::new(Vec::new());
        {
            let mut zw = ZipWriter::new(&mut cur);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            for p in &files {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    if let Ok(bytes) = std::fs::read(p) {
                        let _ = zw.start_file(name, opts);
                        let _ = zw.write_all(&bytes);
                    }
                }
            }
            let _ = zw.finish();
        }
        (cur.into_inner(), "application/zip".to_string(), "converted.zip".to_string())
    } else {
        let f = &files[0];
        let bytes = std::fs::read(f).unwrap_or_default();
        let mime = mime_guess::from_path(f).first_or_octet_stream().as_ref().to_string();
        let dname = if !result_name.is_empty() {
            result_name
        } else {
            f.file_name().and_then(|n| n.to_str()).unwrap_or("converted").to_string()
        };
        (bytes, mime, dname)
    };

    {
        let mut store = state.converter.write().await;
        store.jobs.remove(&job_id);
    }
    let _ = tokio::fs::remove_dir_all(state.config.work_dir.join(&job_id)).await;

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_DISPOSITION, format!("attachment; filename=\"{download_name}\""))
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Converted-Tier", tier)
        .body(Body::from(body))
        .unwrap()
}

pub async fn cancel_job_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(job_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    {
        let mut store = state.converter.write().await;
        let Some(job) = store.jobs.get_mut(&job_id).filter(|j| j.user_id == uid) else {
            return json_err(StatusCode::NOT_FOUND, "Job not found");
        };
        job.cancelled = true;
        store.jobs.remove(&job_id);
    }
    let _ = tokio::fs::remove_dir_all(state.config.work_dir.join(&job_id)).await;
    json_ok(json!({ "success": true, "state": "cancelled" }))
}

pub async fn batch_convert_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    if !state.config.converter_v2_enabled {
        return conv_error("E_ENGINE_UNAVAILABLE", "The converter is disabled on this server.");
    }
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };

    let mut target_ext = String::new();
    let mut options = json!({});
    let mut uploads: Vec<(String, Vec<u8>)> = Vec::new();

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "target" {
            if let Ok(t) = field.text().await {
                target_ext = t.trim().trim_start_matches('.').to_ascii_lowercase();
            }
        } else if name == "options" {
            if let Ok(raw) = field.text().await {
                if let Ok(v) = serde_json::from_str::<Value>(raw.trim()) {
                    options = v;
                }
            }
        } else if let Some(fname) = field.file_name().map(ToString::to_string) {
            if let Ok(b) = field.bytes().await {
                uploads.push((sanitize_filename(&fname), b.to_vec()));
            }
        }
    }

    if uploads.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "No files provided");
    }
    if target_ext.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "target is required");
    }
    if uploads.len() > MAX_BATCH_FILES {
        return conv_error("E_LIMIT", &format!("Send at most {MAX_BATCH_FILES} files per batch."));
    }
    let total_bytes: usize = uploads.iter().map(|(_, p)| p.len()).sum();
    if total_bytes > state.config.converter_limits_max_bytes {
        return conv_error("E_TOO_LARGE", "");
    }

    let mut tiers = Vec::new();
    {
        let mut store = state.converter.write().await;
        let cutoff = now_epoch() - 3600.0;
        let subs = store.user_submissions.entry(uid.clone()).or_default();
        subs.retain(|ts| *ts >= cutoff);
        if subs.len() >= state.config.converter_user_hourly_cap {
            return conv_error("E_LIMIT", "You've reached the hourly conversion limit. Try again later.");
        }
        for (fname, payload) in &uploads {
            let src = fname.rsplit('.').next().filter(|_| fname.contains('.')).unwrap_or("").to_ascii_lowercase();
            if payload.len() > state.config.converter_limits_max_bytes {
                return conv_error("E_TOO_LARGE", &format!("{fname} is larger than the limit."));
            }
            if let Some(r) = lookup_route(&store.probe.routes, &src, &target_ext) {
                tiers.push((src, r.tier.clone()));
            } else if let Some(un) = lookup_unavailable(&store.probe.routes, &src, &target_ext) {
                let eng = un.engines.first().cloned().unwrap_or_else(|| "Engine".into());
                return conv_error("E_ENGINE_UNAVAILABLE", &format!("{eng} is not installed, so {} to {} is unavailable.", src.to_uppercase(), target_ext.to_uppercase()));
            } else {
                return conv_error("E_UNSUPPORTED", &format!("{} to {} is not supported.", src.to_uppercase(), target_ext.to_uppercase()));
            }
        }
    }

    let batch_id = Uuid::new_v4().simple().to_string();
    let batch_token = rand_token();
    let mut job_ids = Vec::new();
    let now = now_epoch();

    for ((fname, payload), (src_ext, tier)) in uploads.into_iter().zip(tiers.into_iter()) {
        let job_id = Uuid::new_v4().simple().to_string();
        let job = ConvJob {
            job_id: job_id.clone(),
            user_id: uid.clone(),
            source_ext: src_ext,
            target_ext: target_ext.clone(),
            tier,
            state: "queued".into(),
            stage: "queued".into(),
            engine: String::new(),
            percent: None,
            warnings: Vec::new(),
            error_code: String::new(),
            error_message: String::new(),
            result_files: Vec::new(),
            result_name: String::new(),
            result_token: rand_token(),
            result_token_expires_at: 0.0,
            created_at: now,
            updated_at: now,
            cancelled: false,
            batch_id: batch_id.clone(),
            source_name: fname.clone(),
            batch_token: batch_token.clone(),
        };
        {
            let mut store = state.converter.write().await;
            store.user_submissions.entry(uid.clone()).or_default().push(now);
            store.jobs.insert(job_id.clone(), job);
        }
        tokio::spawn(execute_conversion_job(
            state.clone(),
            job_id.clone(),
            fname,
            payload,
            target_ext.clone(),
            options.clone(),
        ));
        job_ids.push(job_id);
    }

    (StatusCode::ACCEPTED, Json(json!({ "batch_id": batch_id, "job_ids": job_ids, "state": "queued" }))).into_response()
}

pub async fn batch_status_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(batch_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let store = state.converter.read().await;
    let members: Vec<&ConvJob> = store
        .jobs
        .values()
        .filter(|j| j.user_id == uid && j.batch_id == batch_id)
        .collect();
    if members.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "Batch not found");
    }
    let failed = members.iter().filter(|j| j.state == "failed").count();
    let done = members.iter().filter(|j| j.state == "done").count();
    let all_term = members
        .iter()
        .all(|j| matches!(j.state.as_str(), "done" | "failed" | "cancelled" | "expired"));
    let overall = if all_term {
        if failed == members.len() { "failed" } else { "done" }
    } else if members.iter().any(|j| j.state == "running") {
        "running"
    } else {
        "queued"
    };
    let files: Vec<Value> = members
        .iter()
        .map(|j| {
            json!({
                "job_id": j.job_id,
                "name": j.source_name,
                "state": j.state,
                "code": j.error_code,
                "result_token": if j.state == "done" { j.result_token.clone() } else { String::new() }
            })
        })
        .collect();
    let res_tok = if overall == "done" { members[0].batch_token.clone() } else { String::new() };
    let mut resp = json_ok(json!({
        "batch_id": batch_id,
        "state": overall,
        "result_token": res_tok,
        "total": members.len(),
        "done": done,
        "failed": failed,
        "files": files
    }));
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

pub async fn batch_result_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    RawQuery(q): RawQuery,
    Path(batch_id): Path<String>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let token = query_param(q.as_deref(), "token").unwrap_or_default();

    let members: Vec<ConvJob> = {
        let store = state.converter.read().await;
        let list: Vec<ConvJob> = store
            .jobs
            .values()
            .filter(|j| j.user_id == uid && j.batch_id == batch_id)
            .cloned()
            .collect();
        if list.is_empty() {
            return json_err(StatusCode::NOT_FOUND, "Batch not found");
        }
        if list
            .iter()
            .any(|j| !matches!(j.state.as_str(), "done" | "failed" | "cancelled" | "expired"))
        {
            return json_err(StatusCode::CONFLICT, "Batch not ready");
        }
        if list.iter().any(|j| j.state == "done") {
            let expected = &list[0].batch_token;
            if token.is_empty()
                || expected.is_empty()
                || token.as_bytes().ct_eq(expected.as_bytes()).unwrap_u8() != 1
            {
                return json_err(StatusCode::FORBIDDEN, "Invalid or expired result token");
            }
        }
        list
    };

    let mut manifest_entries = Vec::new();
    let mut cur = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut cur);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for job in &members {
            let mut entry = Map::new();
            entry.insert("job_id".into(), Value::String(job.job_id.clone()));
            entry.insert("name".into(), Value::String(job.source_name.clone()));
            entry.insert("state".into(), Value::String(job.state.clone()));
            if job.state != "done" {
                entry.insert("code".into(), Value::String(job.error_code.clone()));
                entry.insert("error".into(), Value::String(job.error_message.clone()));
                manifest_entries.push(Value::Object(entry));
                continue;
            }
            let out_dir = state.config.work_dir.join(&job.job_id).join("out");
            let mut rfiles = Vec::new();
            if let Ok(rd) = std::fs::read_dir(&out_dir) {
                for ent in rd.flatten() {
                    let p = ent.path();
                    if p.is_file() {
                        if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                            if let Ok(bytes) = std::fs::read(&p) {
                                let _ = zw.start_file(name, opts);
                                let _ = zw.write_all(&bytes);
                                rfiles.push(Value::String(name.to_string()));
                            }
                        }
                    }
                }
            }
            entry.insert("result_files".into(), Value::Array(rfiles));
            manifest_entries.push(Value::Object(entry));
            let _ = std::fs::remove_dir_all(state.config.work_dir.join(&job.job_id));
        }
        let manifest = serde_json::to_string_pretty(&json!({
            "batch_id": batch_id,
            "files": manifest_entries
        }))
        .unwrap_or_default();
        let _ = zw.start_file("manifest.json", opts);
        let _ = zw.write_all(manifest.as_bytes());
        let _ = zw.finish();
    }

    {
        let mut store = state.converter.write().await;
        for job in &members {
            store.jobs.remove(&job.job_id);
        }
    }

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/zip")
        .header(header::CONTENT_DISPOSITION, "attachment; filename=\"batch.zip\"")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(cur.into_inner()))
        .unwrap()
}

pub async fn legacy_convert_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    if let Err(r) = auth_uid(&state, &headers) {
        return r;
    }
    let mut target_ext = String::new();
    let mut received: Option<Vec<u8>> = None;
    let mut filename = "upload.bin".to_string();
    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "target" || name == "target_format" {
            if let Ok(t) = field.text().await {
                target_ext = t.trim().trim_start_matches('.').to_ascii_lowercase();
            }
        } else if let Some(fname) = field.file_name().map(ToString::to_string) {
            filename = sanitize_filename(&fname);
            if let Ok(b) = field.bytes().await {
                received = Some(b.to_vec());
            }
        }
    }
    let Some(payload) = received else {
        return json_err(StatusCode::BAD_REQUEST, "No file provided");
    };
    if target_ext.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Target format required");
    }

    let job_id = Uuid::new_v4().simple().to_string();
    let stage_dir = state.config.work_dir.join(format!("v1_{job_id}"));
    let _ = tokio::fs::create_dir_all(&stage_dir).await;
    let in_path = stage_dir.join(&filename);
    let _ = tokio::fs::write(&in_path, &payload).await;
    let cli = state.config.backend_dir.join("converter_py").join("cli.py");
    let out = Command::new(&state.config.python_bin)
        .args([cli.to_str().unwrap_or(""), "run-job", &job_id, in_path.to_str().unwrap_or(""), &filename, &target_ext, "{}"])
        .env("CONVERTER_WORK_DIR", state.config.work_dir.to_string_lossy().as_ref())
        .output()
        .await;
    let _ = tokio::fs::remove_dir_all(&stage_dir).await;

    let Ok(out) = out else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Conversion failed");
    };
    let parsed: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    if parsed.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        let _ = tokio::fs::remove_dir_all(state.config.work_dir.join(&job_id)).await;
        let msg = parsed.get("error").and_then(|v| v.as_str()).unwrap_or("Conversion failed");
        return json_err(StatusCode::BAD_REQUEST, msg);
    }

    let out_dir = state.config.work_dir.join(&job_id).join("out");
    let first = std::fs::read_dir(&out_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|x| x.path()))
        .find(|p| p.is_file());
    let Some(res_path) = first else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "No output generated");
    };
    let bytes = std::fs::read(&res_path).unwrap_or_default();
    let dname = res_path.file_name().and_then(|n| n.to_str()).unwrap_or("converted").to_string();
    let mime = mime_guess::from_path(&res_path).first_or_octet_stream().as_ref().to_string();
    let _ = tokio::fs::remove_dir_all(state.config.work_dir.join(&job_id)).await;

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_DISPOSITION, format!("attachment; filename=\"{dname}\""))
        .body(Body::from(bytes))
        .unwrap()
}

pub async fn legacy_formats_handler(
    State(state): State<Arc<AppState>>,
    Query(q): Query<LegacyFormatsQuery>,
) -> Response {
    let ext = q.ext.or(q.extension).unwrap_or_default().trim().trim_start_matches('.').to_ascii_lowercase();
    let store = state.converter.read().await;
    let targets = supported_targets(&store.probe.routes, &ext);
    json_ok(json!({ "ext": ext, "formats": targets, "supported_formats": targets }))
}

pub async fn legacy_progress_handler(
    State(state): State<Arc<AppState>>,
    Path(conv_id): Path<String>,
) -> Response {
    let store = state.converter.read().await;
    if let Some(val) = store.v1_progress.get(&conv_id) {
        return json_ok(val.clone());
    }
    json_ok(json!({ "id": conv_id, "progress": 100, "status": "completed" }))
}

pub async fn janitor_loop(state: Arc<AppState>) {
    let interval_secs = state.config.converter_janitor_interval_secs.max(30);
    let ttl = state.config.converter_job_ttl_secs as f64;
    loop {
        tokio::time::sleep(Duration::from_secs(interval_secs)).await;
        let now = now_epoch();
        let expired: Vec<String> = {
            let mut store = state.converter.write().await;
            let ids: Vec<String> = store
                .jobs
                .iter()
                .filter_map(|(id, j)| if now - j.updated_at > ttl { Some(id.clone()) } else { None })
                .collect();
            for id in &ids {
                store.jobs.remove(id);
            }
            ids
        };
        for id in expired {
            let _ = tokio::fs::remove_dir_all(state.config.work_dir.join(&id)).await;
        }
    }
}
