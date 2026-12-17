use crate::routes::chats::is_chat_member;
use crate::routes::{auth_uid, json_err, json_ok};
use crate::security::{
    decode_token, is_truthy_header, normalise_media_name, query_param, resolve_safe_path,
    signed_media_url, user_id_from_headers, validate_file_magic, verify_media_token,
    MEDIA_TOKEN_QUERY_PARAM,
};
use crate::state::AppState;
use axum::{
    body::Body,
    extract::{Multipart, Path, RawQuery, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::Response,
    Json,
};
use chrono::Utc;
use image::ImageFormat;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use uuid::Uuid;

fn get_file_type(ext: &str) -> &'static str {
    let clean = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    match clean.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg" | "tiff" | "tif" | "ico"
        | "avif" | "heic" | "heif" => "image",
        "mp4" | "webm" | "mov" | "avi" | "mkv" | "flv" | "wmv" => "video",
        "mp3" | "wav" | "ogg" | "m4a" | "aac" | "flac" | "opus" | "wma" => "audio",
        _ => "document",
    }
}

async fn check_upload_rate_limit(state: &AppState, user_id: &str) -> bool {
    let key = format!("user_upload_count:{user_id}");
    match state.store.get(&key).await {
        None => {
            state.store.setex(&key, 3600, "1").await;
            false
        }
        Some(raw) => {
            let count = raw.parse::<i64>().unwrap_or(0);
            if count >= 50 {
                return true;
            }
            state.store.incr(&key).await;
            state.store.expire(&key, 3600).await;
            false
        }
    }
}

fn build_thumbnail_sync(src: PathBuf, thumb_path: PathBuf) -> bool {
    let Ok(img) = image::open(&src) else { return false; };
    let thumb = img.thumbnail(300, 300).to_rgb8();
    if let Some(parent) = thumb_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    image::DynamicImage::ImageRgb8(thumb)
        .save_with_format(&thumb_path, ImageFormat::Jpeg)
        .is_ok()
}

fn audio_duration_sync(path: &PathBuf, size: usize) -> String {
    if let Ok(out) = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(path)
        .output()
    {
        if out.status.success() {
            if let Ok(secs) = String::from_utf8_lossy(&out.stdout).trim().parse::<f64>() {
                let s = secs.max(0.0) as u64;
                return format!("{}:{:02}", s / 60, s % 60);
            }
        }
    }
    let est = if size > 0 { (size / 16000).max(1) } else { 0 };
    format!("{}:{:02}", est / 60, est % 60)
}

async fn serve_path(path: &std::path::Path, content_disp: Option<&str>) -> Response {
    let Ok(bytes) = tokio::fs::read(path).await else {
        return json_err(StatusCode::NOT_FOUND, "Not found");
    };
    let mime = mime_guess::from_path(path)
        .first_or_octet_stream()
        .as_ref()
        .to_string();
    let mut resp = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime);
    if let Some(cd) = content_disp {
        resp = resp.header(header::CONTENT_DISPOSITION, cd);
    }
    resp.body(Body::from(bytes))
        .unwrap_or_else(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "Response error"))
}

pub async fn upload_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if check_upload_rate_limit(&state, &uid).await {
        return json_err(StatusCode::TOO_MANY_REQUESTS, "Upload rate limit exceeded (50/hour)");
    }

    let mut found: Option<(String, Vec<u8>)> = None;
    while let Ok(Some(field)) = multipart.next_field().await {
        if let Some(fname) = field.file_name().map(ToString::to_string) {
            if let Ok(bytes) = field.bytes().await {
                found = Some((fname, bytes.to_vec()));
            }
            break;
        }
    }
    let Some((filename, bytes)) = found else {
        return json_err(StatusCode::BAD_REQUEST, "No file provided");
    };
    if filename.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Invalid filename");
    }
    if bytes.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "File save failed");
    }
    if bytes.len() > state.config.max_file_size {
        return json_err(StatusCode::BAD_REQUEST, "File too large");
    }

    let ext = filename
        .rsplit('.')
        .next()
        .filter(|_| filename.contains('.'))
        .unwrap_or("bin")
        .to_ascii_lowercase();
    let file_type = get_file_type(&ext);
    let subdir = match file_type {
        "image" => "images",
        "video" => "videos",
        "audio" => "audio",
        "archive" => "archives",
        _ => "documents",
    };
    let file_id = Uuid::new_v4().to_string();
    let rel_path = format!("{subdir}/{file_id}.{ext}");
    let file_path = state.config.upload_dir.join(subdir).join(format!("{file_id}.{ext}"));

    if let Some(parent) = file_path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    if tokio::fs::write(&file_path, &bytes).await.is_err() {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "File save failed");
    }

    let is_encrypted = is_truthy_header(&headers, "x-file-encrypted");
    if !is_encrypted && !validate_file_magic(&file_path, &ext) {
        let _ = tokio::fs::remove_file(&file_path).await;
        return json_err(StatusCode::BAD_REQUEST, "File content does not match its extension");
    }

    let mut thumbnail_url: Option<String> = None;
    if file_type == "image" && !is_encrypted {
        let thumb_path = state
            .config
            .upload_dir
            .join("thumbnails")
            .join(format!("{file_id}_thumb.jpg"));
        let src_clone = file_path.clone();
        let dst_clone = thumb_path.clone();
        let ok = tokio::task::spawn_blocking(move || build_thumbnail_sync(src_clone, dst_clone))
            .await
            .unwrap_or(false);
        if ok {
            thumbnail_url = Some(format!("/api/uploads/thumbnails/{file_id}_thumb.jpg"));
        }
    }

    let size = bytes.len();
    let file_url = format!("/api/uploads/{rel_path}");
    let abs_path = std::fs::canonicalize(&file_path)
        .unwrap_or_else(|_| file_path.clone())
        .to_string_lossy()
        .to_string();
    let uploaded_at = Utc::now().to_rfc3339();

    let mut pairs = vec![
        ("id", file_id.clone()),
        ("user_id", uid.clone()),
        ("filename", filename.clone()),
        ("file_type", file_type.to_string()),
        ("extension", ext),
        ("size", size.to_string()),
        ("path", abs_path.clone()),
        ("url", file_url.clone()),
        ("encrypted", if is_encrypted { "true" } else { "false" }.to_string()),
        ("uploaded_at", uploaded_at.clone()),
    ];
    if let Some(ref tu) = thumbnail_url {
        pairs.push(("thumbnail_url", tu.clone()));
    }

    state.store.hset_map(&format!("file:{file_id}"), &pairs).await;
    state.store.sadd(&format!("user_files:{uid}"), &file_id).await;
    state.store.hset("file_rel_map", &rel_path, &file_id).await;
    state.store.hset("file_path_map", &abs_path, &file_id).await;

    if let Some(ref fb) = state.firestore {
        let mut fs_doc = json!({
            "id": file_id,
            "user_id": uid,
            "filename": filename,
            "file_type": file_type,
            "size": size,
            "path": abs_path,
            "url": file_url,
            "encrypted": is_encrypted.to_string(),
            "uploaded_at": uploaded_at,
        });
        if let Some(ref tu) = thumbnail_url {
            if let Some(obj) = fs_doc.as_object_mut() {
                obj.insert("thumbnail_url".into(), Value::String(tu.clone()));
            }
        }
        fb.set_doc(&format!("files/{file_id}"), fs_doc, false).await;
    }

    json_ok(json!({
        "success": true,
        "file": {
            "id": file_id,
            "filename": filename,
            "type": file_type,
            "size": size,
            "url": file_url,
            "encrypted": is_encrypted,
            "thumbnail_url": thumbnail_url
        }
    }))
}

pub async fn upload_voice(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if check_upload_rate_limit(&state, &uid).await {
        return json_err(StatusCode::TOO_MANY_REQUESTS, "Upload rate limit exceeded (50/hour)");
    }

    let mut found: Option<(String, Vec<u8>)> = None;
    if let Ok(Some(field)) = multipart.next_field().await {
        let fname = field.file_name().unwrap_or("voice.webm").to_string();
        if let Ok(bytes) = field.bytes().await {
            found = Some((fname, bytes.to_vec()));
        }
    }
    let Some((filename, bytes)) = found else {
        return json_err(StatusCode::BAD_REQUEST, "No audio provided");
    };
    if bytes.len() > 10 * 1024 * 1024 {
        return json_err(StatusCode::BAD_REQUEST, "Voice too large");
    }

    let voice_id = Uuid::new_v4().to_string();
    let ext = filename
        .rsplit('.')
        .next()
        .filter(|_| filename.contains('.'))
        .unwrap_or("webm")
        .to_ascii_lowercase();
    let rel_path = format!("audio/{voice_id}.{ext}");
    let voice_path = state.config.upload_dir.join("audio").join(format!("{voice_id}.{ext}"));
    if tokio::fs::write(&voice_path, &bytes).await.is_err() {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to save voice");
    }

    let size = bytes.len();
    let vp_clone = voice_path.clone();
    let duration_str = tokio::task::spawn_blocking(move || audio_duration_sync(&vp_clone, size))
        .await
        .unwrap_or_else(|_| "0:01".to_string());
    let voice_url = format!("/api/uploads/{rel_path}");
    let voice_name = format!("voice_{voice_id}.{ext}");
    let abs_path = std::fs::canonicalize(&voice_path)
        .unwrap_or_else(|_| voice_path.clone())
        .to_string_lossy()
        .to_string();
    let uploaded_at = Utc::now().to_rfc3339();

    state
        .store
        .hset_map(
            &format!("file:{voice_id}"),
            &[
                ("id", voice_id.clone()),
                ("user_id", uid.clone()),
                ("filename", voice_name.clone()),
                ("file_type", "audio".into()),
                ("extension", ext.clone()),
                ("size", size.to_string()),
                ("path", abs_path.clone()),
                ("url", voice_url.clone()),
                ("uploaded_at", uploaded_at.clone()),
                ("duration", duration_str.clone()),
            ],
        )
        .await;
    state.store.sadd(&format!("user_files:{uid}"), &voice_id).await;
    state.store.hset("file_rel_map", &rel_path, &voice_id).await;
    state.store.hset("file_path_map", &abs_path, &voice_id).await;

    if let Some(ref fb) = state.firestore {
        fb.set_doc(
            &format!("files/{voice_id}"),
            json!({
                "id": voice_id,
                "user_id": uid,
                "filename": voice_name,
                "file_type": "audio",
                "extension": ext,
                "size": size,
                "url": voice_url,
                "path": abs_path,
                "duration": duration_str,
                "uploaded_at": uploaded_at,
            }),
            false,
        )
        .await;
    }

    json_ok(json!({
        "success": true,
        "voice": {
            "id": voice_id,
            "filename": voice_name,
            "type": "audio",
            "size": size,
            "url": voice_url,
            "duration": duration_str
        }
    }))
}

fn auth_header_or_query_token(state: &AppState, headers: &HeaderMap, query: Option<&str>) -> Option<String> {
    if let Some(uid) = user_id_from_headers(&state.config.secret_key, headers) {
        return Some(uid);
    }
    let tok = query_param(query, "token")?;
    decode_token(&state.config.secret_key, &tok).ok().map(|c| c.user_id)
}

pub async fn get_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    RawQuery(q): RawQuery,
    Path(file_id): Path<String>,
) -> Response {
    if auth_header_or_query_token(&state, &headers, q.as_deref()).is_none() {
        return json_err(StatusCode::UNAUTHORIZED, "Unauthorized file access");
    }
    let meta = state.store.hgetall(&format!("file:{file_id}")).await;
    if meta.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "File not found");
    }
    let raw_path = meta.get("path").cloned().unwrap_or_default();
    if raw_path.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "File path missing");
    }
    let Ok(safe) = resolve_safe_path(&state.config.upload_dir, std::path::Path::new(&raw_path)) else {
        return json_err(StatusCode::BAD_REQUEST, "Invalid file path");
    };
    if !safe.exists() {
        return json_err(StatusCode::NOT_FOUND, "File not found");
    }
    let fname = meta.get("filename").cloned().unwrap_or_else(|| "file".into());
    serve_path(&safe, Some(&format!("inline; filename=\"{fname}\""))).await
}

pub async fn get_thumbnail(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    RawQuery(q): RawQuery,
    Path(file_id): Path<String>,
) -> Response {
    if auth_header_or_query_token(&state, &headers, q.as_deref()).is_none() {
        return json_err(StatusCode::UNAUTHORIZED, "Unauthorized thumbnail access");
    }
    let rel = PathBuf::from("thumbnails").join(format!("{file_id}_thumb.jpg"));
    let Ok(safe) = resolve_safe_path(&state.config.upload_dir, &rel) else {
        return json_err(StatusCode::BAD_REQUEST, "Invalid thumbnail path");
    };
    if !safe.exists() {
        return json_err(StatusCode::NOT_FOUND, "Thumbnail not found");
    }
    serve_path(&safe, None).await
}

async fn lookup_file_meta_for_rel(state: &AppState, rel: &str, file_path: &std::path::Path) -> Option<std::collections::HashMap<String, String>> {
    let norm = normalise_media_name(rel);
    if let Some(fid) = state.store.hget("file_rel_map", &norm).await {
        let meta = state.store.hgetall(&format!("file:{fid}")).await;
        if !meta.is_empty() {
            return Some(meta);
        }
    }
    let abs = file_path.to_string_lossy().to_string();
    if let Some(fid) = state.store.hget("file_path_map", &abs).await {
        let meta = state.store.hgetall(&format!("file:{fid}")).await;
        if !meta.is_empty() {
            return Some(meta);
        }
    }
    if let Some(ref fb) = state.firestore {
        let docs = fb.query_equal("files", "path", &abs, 1).await;
        if let Some((doc_id, m)) = docs.into_iter().next() {
            let mut out = std::collections::HashMap::new();
            out.insert("id".into(), doc_id);
            for (k, v) in m {
                if let Some(s) = v.as_str() {
                    out.insert(k, s.to_string());
                }
            }
            return Some(out);
        }
    }
    None
}

async fn can_read_upload(state: &AppState, rel: &str, file_path: &std::path::Path, user_id: &str) -> bool {
    let Some(meta) = lookup_file_meta_for_rel(state, rel, file_path).await else {
        return false;
    };
    if meta.get("user_id").map(String::as_str) == Some(user_id) {
        return true;
    }
    if let Some(cid) = meta.get("chat_id").filter(|s| !s.is_empty()) {
        if is_chat_member(state, cid, user_id).await {
            return true;
        }
    }
    false
}

pub async fn hydrate_media_urls(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let Some(names) = body.get("paths").and_then(|v| v.as_array()) else {
        return json_err(StatusCode::BAD_REQUEST, "'paths' must be a list");
    };
    if names.len() > 200 {
        return json_err(StatusCode::BAD_REQUEST, "Too many paths (max 200)");
    }
    let mut urls = Map::new();
    for item in names {
        let Some(raw) = item.as_str() else { continue; };
        let name = normalise_media_name(raw);
        if name.is_empty() {
            continue;
        }
        let Ok(file_path) = resolve_safe_path(&state.config.upload_dir, std::path::Path::new(&name)) else {
            continue;
        };
        if !file_path.exists() {
            continue;
        }
        if can_read_upload(&state, &name, &file_path, &uid).await {
            urls.insert(
                raw.to_string(),
                Value::String(signed_media_url(&state.config.secret_key, &name, &uid)),
            );
        }
    }
    json_ok(json!({ "urls": urls }))
}

pub async fn serve_upload(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    RawQuery(q): RawQuery,
    Path(filename): Path<String>,
) -> Response {
    let filename = filename.trim_start_matches('/');
    if filename.is_empty() {
        return json_err(StatusCode::NOT_FOUND, "Not found");
    }
    let Ok(file_path) = resolve_safe_path(&state.config.upload_dir, std::path::Path::new(filename)) else {
        return json_err(StatusCode::NOT_FOUND, "Not found");
    };
    if !file_path.exists() || !file_path.is_file() {
        return json_err(StatusCode::NOT_FOUND, "Not found");
    }
    let norm = filename.replace('\\', "/");
    if norm.starts_with("avatars/") {
        return serve_path(&file_path, None).await;
    }

    if let Some(mt) = query_param(q.as_deref(), MEDIA_TOKEN_QUERY_PARAM) {
        if let Some(token_uid) = verify_media_token(&state.config.secret_key, &mt, filename) {
            if let Some(header_uid) = user_id_from_headers(&state.config.secret_key, &headers) {
                if header_uid != token_uid {
                    return json_err(StatusCode::FORBIDDEN, "Forbidden");
                }
            }
            if can_read_upload(&state, filename, &file_path, &token_uid).await {
                return serve_path(&file_path, None).await;
            }
        }
        return json_err(StatusCode::FORBIDDEN, "Forbidden");
    }

    let uid = match auth_uid(&state, &headers) {
        Ok(u) => u,
        Err(_) => return json_err(StatusCode::UNAUTHORIZED, "Unauthorized file access"),
    };
    if can_read_upload(&state, filename, &file_path, &uid).await {
        return serve_path(&file_path, None).await;
    }
    let _ = HeaderValue::from_static("private");
    json_err(StatusCode::FORBIDDEN, "Forbidden")
}
