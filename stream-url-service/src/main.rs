use axum::{extract::{Path, Query, State}, http::{header, HeaderValue, StatusCode}, response::{Html, IntoResponse, Json}, routing::{get, post}, Router};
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
        .route("/stream/{username}", get(relay_playlist))
        .route("/stream/segment", get(relay_segment))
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

async fn relay_playlist(State(state): State<Arc<AppState>>, Path(username): Path<String>) -> impl IntoResponse {
    let username = username.trim().trim_start_matches('@');
    match state.api.get_stream_info(username, true).await {
        Ok(info) => match info.playlist_url {
            Some(url) => match state.api.fetch_playlist(&url).await {
                Ok(playlist) => {
                    let body = playlist.lines().map(|line| {
                        if line.is_empty() || line.starts_with('#') { line.to_string() }
                        else { format!("/stream/segment?url={}", urlencoding::encode(line)) }
                    }).collect::<Vec<_>>().join("\n");
                    (StatusCode::OK, [(header::CONTENT_TYPE, HeaderValue::from_static("application/vnd.apple.mpegurl")), (header::CACHE_CONTROL, HeaderValue::from_static("no-store"))], body).into_response()
                }
                Err(error) => relay_error(StatusCode::BAD_GATEWAY, error.to_string()),
            },
            None => relay_error(StatusCode::NOT_FOUND, "The model is offline or has no playable public stream".into()),
        },
        Err(error) => relay_error(StatusCode::BAD_GATEWAY, error.to_string()),
    }
}

#[derive(serde::Deserialize)]
struct SegmentQuery { url: String }

async fn relay_segment(State(state): State<Arc<AppState>>, Query(query): Query<SegmentQuery>) -> impl IntoResponse {
    match state.api.download_segment(&query.url).await {
        Ok(bytes) => (StatusCode::OK, [(header::CONTENT_TYPE, HeaderValue::from_static("video/mp2t")), (header::CACHE_CONTROL, HeaderValue::from_static("no-store"))], bytes).into_response(),
        Err(error) => relay_error(StatusCode::BAD_GATEWAY, error.to_string()),
    }
}

fn relay_error(status: StatusCode, message: String) -> axum::response::Response {
    (status, Json(json!({"error": message}))).into_response()
}

