use axum::{extract::{Path, State}, http::StatusCode, response::{Html, IntoResponse, Json}, routing::{get, post}, Router};
use backend::streaming::stripchat::StripchatApi;
use serde::Serialize;
use serde_json::{json, Value};
use std::{collections::HashMap, net::SocketAddr, sync::Arc};
use tower_http::cors::CorsLayer;

#[derive(Clone)]
struct AppState { api: StripchatApi, relay: backend::relay::handler::RelayState }

#[derive(Serialize)]
struct ErrorBody { error: String }

#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("PORT").ok().and_then(|v| v.parse().ok()).unwrap_or(8080);
    let api_proxy = std::env::var("API_PROXY").ok();
    let cdn_proxy = std::env::var("CDN_PROXY").ok();
    let mirror = std::env::var("STRIPCHAT_MIRROR").ok();
    let keys: HashMap<String, String> = std::env::var("MOUFLON_KEYS_JSON")
        .ok().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
    let api = StripchatApi::new_api_only(api_proxy.as_deref(), cdn_proxy.as_deref(), mirror.as_deref())
        .expect("failed to initialize HTTP client")
        .with_mouflon_keys(keys);
    // The relay worker reads keys from AppState's persisted store. Seed it from the
    // environment (or the known backup key) before creating AppState.
    let key_json = std::env::var("MOUFLON_KEYS_JSON").unwrap_or_else(|_| r#"{"Ook7quaiNgiyuhai":"EQueeGh2kaewa3ch"}"#.into());
    let key_dir = backend::config::settings::AppState::config_dir();
    std::fs::create_dir_all(&key_dir).expect("failed to create config directory");
    let keys: HashMap<String, String> = serde_json::from_str(&key_json).unwrap_or_default();
    let _ = std::fs::write(key_dir.join("mouflon_keys.json"), serde_json::json!({"keys": keys}).to_string());
    let app_state = backend::config::settings::AppState::new().expect("failed to initialize relay state");
    let relay = backend::relay::handler::RelayState { app_state, relay_manager: backend::relay::state::RelayManager::new() };
    let state = Arc::new(AppState { api, relay });
    let app = Router::new()
        .route("/", get(index))
        .route("/health", get(health))
        .route("/api/stream/{username}", get(stream))
        .route("/api/stream", post(stream_from_body))
        .route("/stream/{username}", get(relay_stream))
        .layer(CorsLayer::permissive())
        .with_state(state);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind failed");
    println!("stream URL service listening on http://0.0.0.0:{port}");
    axum::serve(listener, app).await.expect("server failed");
}

async fn index() -> Html<&'static str> { Html(include_str!("index.html")) }
async fn health() -> Json<Value> { Json(json!({"ok": true, "service": "stream-url"})) }

async fn stream(State(state): State<Arc<AppState>>, Path(username): Path<String>) -> impl IntoResponse {
    lookup(&state, username).await
}

async fn relay_stream(State(state): State<Arc<AppState>>, Path(username): Path<String>) -> axum::response::Response {
    backend::relay::handler::stream_handler(State(state.relay.clone()), Path(username)).await
}

async fn stream_from_body(State(state): State<Arc<AppState>>, Json(body): Json<Value>) -> impl IntoResponse {
    let username = body.get("username").and_then(Value::as_str).unwrap_or_default().to_string();
    lookup(&state, username).await
}

async fn lookup(state: &AppState, username: String) -> (StatusCode, Json<Value>) {
    let username = username.trim().trim_start_matches('@');
    if username.is_empty() || username.len() > 80 || !username.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c)) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "Enter a valid username"})));
    }
    match state.api.get_stream_info(username, true).await {
        Ok(info) => (StatusCode::OK, Json(json!({
            "username": username,
            "online": info.is_online,
            "status": info.status,
            "viewers": info.viewers,
            "thumbnail": info.thumbnail_url,
            // Never expose the short-lived CDN URL to players. The playable URL is
            // the local MPEG-TS relay, which handles Mouflon and FFmpeg conversion.
            "stream_url": if info.playlist_url.is_some() { Some(format!("/stream/{username}")) } else { None::<String> },
        }))),
        Err(error) => (StatusCode::BAD_GATEWAY, Json(json!(ErrorBody { error: error.to_string() }))),
    }
}


