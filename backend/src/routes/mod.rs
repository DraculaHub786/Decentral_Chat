pub mod auth;
pub mod calls;
pub mod chats;
pub mod contacts;
pub mod converter;
pub mod files;
pub mod messages;
pub mod static_admin;
pub mod users;
pub mod ws;

use crate::state::AppState;
use axum::{
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::Arc;

pub fn json_err(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "error": msg.into() }))).into_response()
}

pub fn json_ok(val: Value) -> Response {
    (StatusCode::OK, Json(val)).into_response()
}

pub fn auth_uid(state: &AppState, headers: &HeaderMap) -> Result<String, Response> {
    crate::security::user_id_from_headers(&state.config.secret_key, headers)
        .ok_or_else(|| json_err(StatusCode::UNAUTHORIZED, "Unauthorized"))
}

pub fn build_router(state: Arc<AppState>) -> Router {
    Router::new()
        // Static / API info / Health
        .route("/", get(static_admin::serve_frontend))
        .route("/index.html", get(static_admin::serve_frontend))
        .route("/favicon.ico", get(static_admin::serve_favicon))
        .route("/api", get(static_admin::api_index))
        .route("/health", get(static_admin::health_check))
        // Auth
        .route("/api/auth/register", post(auth::handle_register))
        .route("/api/auth/login", post(auth::handle_login))
        .route("/api/auth/google", post(auth::handle_google_auth))
        .route("/api/auth/logout", post(auth::handle_logout))
        .route("/api/auth/refresh", post(auth::refresh_token))
        .route("/api/auth/send-verification-code", post(auth::send_verification_code))
        .route("/api/auth/verify-phone", post(auth::verify_phone_code))
        // Users (exact static routes before {user_id})
        .route("/api/users/me", get(users::get_current_user).put(users::update_profile))
        .route("/api/users/avatar", post(users::upload_avatar))
        .route("/api/users/search", get(users::search_users))
        .route("/api/users/search-all", get(users::search_all_users))
        .route("/api/users/settings", get(users::get_user_settings).put(users::update_user_settings))
        .route("/api/users/profile", put(users::update_user_profile))
        .route("/api/users/email", put(users::update_email))
        .route("/api/users/phone", put(users::update_phone))
        .route("/api/users/block", post(contacts::block_user))
        .route("/api/users/unblock", post(contacts::unblock_user))
        .route("/api/users/blocked", get(contacts::get_blocked_users))
        .route("/api/users/:user_id/public_key", get(users::get_user_public_key))
        .route("/api/users/:user_id/blocked-status", get(contacts::check_blocked_status))
        .route("/api/users/:user_id", get(users::get_user_by_id))
        // Contacts
        .route("/api/contacts", get(contacts::get_contacts).post(contacts::add_contact))
        .route("/api/contacts/:contact_id", delete(contacts::remove_contact))
        // Chats
        .route("/api/chats", get(chats::get_chats).post(chats::create_chat))
        .route("/api/chats/:chat_id", get(chats::get_chat).delete(chats::delete_chat))
        .route("/api/chats/:chat_id/info", put(chats::update_group_chat))
        .route("/api/chats/:chat_id/members", post(chats::add_chat_member))
        .route("/api/chats/:chat_id/members/:user_id", delete(chats::remove_chat_member))
        .route("/api/chats/:chat_id/blocked", get(chats::list_blocked_chat_members).post(chats::block_chat_member))
        .route("/api/chats/:chat_id/blocked/:user_id", delete(chats::unblock_chat_member))
        .route("/api/chats/:chat_id/messages", get(messages::get_messages).post(messages::send_message_http))
        .route("/api/chats/:chat_id/messages/search", get(messages::search_messages_in_chat))
        // Messages
        .route("/api/messages/forward", post(messages::forward_message))
        .route("/api/messages/:message_id", delete(messages::delete_message).put(messages::edit_message))
        .route("/api/messages/:message_id/for-all", delete(messages::delete_message_for_all))
        .route("/api/messages/:message_id/for-me", delete(messages::delete_message_for_me))
        // Uploads & Media
        .route("/api/upload", post(files::upload_file))
        .route("/api/upload/file", post(files::upload_file))
        .route("/api/upload/voice", post(files::upload_voice))
        .route("/api/uploads/*filename", get(files::serve_upload))
        .route("/api/files/media-urls", post(files::hydrate_media_urls))
        // Converter v2 + Batch + v1 (registered before /api/files/:file_id)
        .route("/api/files/convert/health", get(converter::health_handler))
        .route("/api/files/capabilities", get(converter::capabilities_handler))
        .route("/api/files/formats", get(converter::formats_handler))
        .route("/api/files/jobs", post(converter::create_job_handler))
        .route("/api/files/jobs/:job_id", get(converter::job_status_handler).delete(converter::cancel_job_handler))
        .route("/api/files/jobs/:job_id/result", get(converter::job_result_handler))
        .route("/api/files/batch", post(converter::batch_convert_handler))
        .route("/api/files/batch/:batch_id", get(converter::batch_status_handler))
        .route("/api/files/batch/:batch_id/result", get(converter::batch_result_handler))
        .route("/api/files/convert", post(converter::legacy_convert_handler))
        .route("/api/files/conversion-formats", get(converter::legacy_formats_handler))
        .route("/api/files/conversion-progress/:conversion_id", get(converter::legacy_progress_handler))
        .route("/api/files/:file_id", get(files::get_file))
        .route("/api/files/:file_id/thumbnail", get(files::get_thumbnail))
        // Calls & Group Calls
        .route("/api/calls/initiate", post(calls::initiate_call))
        .route("/api/calls/history", get(calls::get_call_history))
        .route("/api/calls/group/initiate", post(calls::initiate_group_call))
        .route("/api/calls/group/:call_id/join", post(calls::join_group_call))
        .route("/api/calls/group/:call_id/leave", post(calls::leave_group_call))
        .route("/api/calls/group/:call_id/participants", get(calls::get_group_call_participants))
        .route("/api/calls/:call_id/signal", post(calls::handle_call_signal))
        .route("/api/calls/:call_id/signals", get(calls::get_call_signals))
        .route("/api/calls/:call_id/end", post(calls::end_call))
        // WebSocket
        .route("/api/ws", get(ws::websocket_handler))
        // Admin Debug
        .route("/api/debug/check-user/:username", get(static_admin::debug_check_user))
        .route("/api/debug/redis/:username", get(static_admin::debug_redis_state))
        .route("/api/debug/my-chats", get(static_admin::debug_user_chats))
        // Frontend SPA/assets catch-all (last)
        .route("/*filename", get(static_admin::serve_static_asset))
        .with_state(state)
}
