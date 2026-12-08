use axum::{extract::{Path, State}, http::StatusCode, response::{Html, IntoResponse, Json}, routing::{get, post}, Router};
use backend::streaming::stripchat::StripchatApi;
use serde::Serialize;
use serde_json::{json, Value};
use std::{collections::HashMap, net::SocketAddr, sync::Arc};
use tower_http::cors::CorsLayer;

#[derive(Clone)]
struct AppState { api: StripchatApi }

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
    let state = Arc::new(AppState { api });
    let app = Router::new()
        .route("/", get(index))
        .route("/health", get(health))
        .route("/api/stream/{username}", get(stream))
        .route("/api/stream", post(stream_from_body))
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
            "stream_url": info.playlist_url,
        }))),
        Err(error) => (StatusCode::BAD_GATEWAY, Json(json!(ErrorBody { error: error.to_string() }))),
    }
}

