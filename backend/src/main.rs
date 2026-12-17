mod config;
mod firestore;
mod routes;
mod security;
mod state;
mod store;

use crate::config::AppConfig;
use crate::firestore::FirestoreClient;
use crate::routes::converter::{janitor_loop, probe_converter_cli};
use crate::security::csrf_and_security_headers;
use crate::state::AppState;
use crate::store::Store;
use axum::extract::DefaultBodyLimit;
use axum::middleware;
use reqwest::Client;
use std::net::SocketAddr;
use std::time::Duration;
use tower_http::cors::{Any, CorsLayer};
use tracing::info;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cfg = AppConfig::load();
    info!("DecentralChat Rust server starting on port {}", cfg.port);
    info!("Frontend directory: {}", cfg.frontend_dir.display());
    info!("Python converter binary: {}", cfg.python_bin);

    let store = match Store::connect(&cfg.redis_url, &cfg.environment).await {
        Ok(s) => s,
        Err(err) => {
            eprintln!("Fatal Redis error: {err}");
            std::process::exit(1);
        }
    };

    let http = Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("reqwest client");

    let firestore = FirestoreClient::from_file(&cfg.firebase_cred, http.clone());
    if let Some(ref fb) = firestore {
        fb.preload_to_store(&store).await;
    }

    let probe = probe_converter_cli(&cfg).await;
    info!(
        "Converter probe loaded: {} routes",
        probe.routes.len()
    );

    let state = AppState::new(cfg.clone(), store, firestore, http, probe);

    tokio::spawn(janitor_loop(state.clone()));

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = routes::build_router(state.clone())
        .layer(DefaultBodyLimit::max(cfg.max_file_size))
        .layer(middleware::from_fn_with_state(state, csrf_and_security_headers))
        .layer(cors);

    let addr = SocketAddr::from(([0, 0, 0, 0], cfg.port));
    info!("Listening on http://{}", addr);
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("bind port");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("serve failed");
}
