use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderValue, StatusCode},
    response::{Html, IntoResponse, Json, Response},
    routing::get,
    Router,
};
use backend::{
    recording::hls::{get_url_prefix, parse_playlist},
    streaming::stripchat::StripchatApi,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashMap, net::SocketAddr, sync::Arc};
use tower_http::cors::CorsLayer;

#[derive(Clone)]
struct AppState {
    api: StripchatApi,
}

#[derive(Deserialize)]
struct SegmentQuery {
    url: String,
}

#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .or_else(|| std::env::var("SERVER_PORT").ok().and_then(|value| value.parse().ok()))
        .unwrap_or(8080);

    let mut keys = HashMap::from([(
        "Ook7quaiNgiyuhai".to_string(),
        "EQueeGh2kaewa3ch".to_string(),
    )]);
    if let Ok(value) = std::env::var("MOUFLON_KEYS_JSON")
        && let Ok(configured) = serde_json::from_str::<HashMap<String, String>>(&value)
    {
        keys.extend(configured);
    }

    let api = StripchatApi::new_api_only(
        std::env::var("API_PROXY").ok().as_deref(),
        std::env::var("CDN_PROXY").ok().as_deref(),
        std::env::var("STRIPCHAT_MIRROR").ok().as_deref(),
    )
    .expect("failed to initialize HTTP client")
    .with_mouflon_keys(keys);

    let state = Arc::new(AppState { api });
    let app = Router::new()
        .route("/", get(index))
        .route("/health", get(health))
        .route("/api/stream/{username}", get(stream_info))
        .route("/stream/{username}", get(m3u8_playlist))
        .route("/segment", get(segment))
        .layer(CorsLayer::permissive())
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind failed");
    println!("Signal Room m3u8 service listening on http://0.0.0.0:{port}");
    axum::serve(listener, app).await.expect("server failed");
}

async fn index() -> Html<&'static str> {
    Html(include_str!("index.html"))
}

async fn health() -> Json<Value> {
    Json(json!({ "ok": true, "service": "signal-room-m3u8" }))
}

async fn stream_info(
    State(state): State<Arc<AppState>>,
    Path(username): Path<String>,
) -> impl IntoResponse {
    let username = clean_username(&username);
    if !valid_username(&username) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Enter a valid username" })),
        );
    }

    match state.api.get_stream_info(&username, true).await {
        Ok(info) => (
            StatusCode::OK,
            Json(json!({
                "username": username,
                "online": info.is_online,
                "status": info.status,
                "viewers": info.viewers,
                "thumbnail": info.thumbnail_url,
                "stream_url": info.playlist_url.as_ref().map(|_| format!("/stream/{username}")),
            })),
        ),
        Err(error) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": error.to_string() })),
        ),
    }
}

async fn m3u8_playlist(
    State(state): State<Arc<AppState>>,
    Path(username): Path<String>,
) -> Response {
    let username = clean_username(&username);
    if !valid_username(&username) {
        return (
            StatusCode::BAD_REQUEST,
            [(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))],
            serde_json::to_vec(&json!({ "error": "Enter a valid username" })).unwrap(),
        )
            .into_response();
    }

    let result = async {
        let info = state
            .api
            .get_stream_info(&username, true)
            .await
            .map_err(|error| error.to_string())?;
        let playlist_url = info
            .playlist_url
            .ok_or_else(|| format!("{username} is offline or has no public stream"))?;
        let source = state
            .api
            .fetch_playlist(&playlist_url)
            .await
            .map_err(|error| error.to_string())?;
        let prefix = get_url_prefix(&playlist_url);
        let (segments, init_url) = parse_playlist(&source, &prefix, state.api.mouflon_keys())
            .map_err(|error| error.to_string())?;
        if segments.is_empty() {
            return Err::<String, String>("Upstream playlist has no media segments".to_string());
        }

        let target_duration = source
            .lines()
            .find_map(|line| line.strip_prefix("#EXT-X-TARGETDURATION:"))
            .and_then(|value| value.trim().parse::<u32>().ok())
            .unwrap_or_else(|| {
                segments
                    .iter()
                    .map(|segment| segment.duration_secs.ceil() as u32)
                    .max()
                    .unwrap_or(6)
            });
        let media_sequence = source
            .lines()
            .find_map(|line| line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:"))
            .and_then(|value| value.trim().parse::<u64>().ok())
            .unwrap_or_else(|| segments.first().map(|segment| segment.sequence as u64).unwrap_or(0));

        let mut output = format!(
            "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{target_duration}\n#EXT-X-MEDIA-SEQUENCE:{media_sequence}\n"
        );
        if let Some(init) = init_url {
            output.push_str(&format!("#EXT-X-MAP:URI=\"{}\"\n", local_segment_url(&init)));
        }
        for segment in segments {
            output.push_str(&format!(
                "#EXTINF:{:.3},\n{}\n",
                segment.duration_secs,
                local_segment_url(&segment.url)
            ));
        }
        Ok(output)
    }
    .await;

    match result {
        Ok(body) => (
            StatusCode::OK,
            [
                (
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/vnd.apple.mpegurl"),
                ),
                (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            ],
            body,
        )
            .into_response(),
        Err(error) => (
            StatusCode::BAD_GATEWAY,
            [(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))],
            serde_json::to_vec(&json!({ "error": error })).unwrap(),
        )
            .into_response(),
    }
}

async fn segment(
    State(state): State<Arc<AppState>>,
    Query(query): Query<SegmentQuery>,
) -> Response {
    if !allowed_cdn_url(&query.url) {
        return (
            StatusCode::BAD_REQUEST,
            [(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))],
            serde_json::to_vec(&json!({ "error": "Invalid CDN URL" })).unwrap(),
        )
            .into_response();
    }
    match state.api.download_segment(&query.url).await {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, HeaderValue::from_static("video/mp4")),
                (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            ],
            bytes,
        )
            .into_response(),
        Err(error) => (
            StatusCode::BAD_GATEWAY,
            [(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))],
            serde_json::to_vec(&json!({ "error": error.to_string() })).unwrap(),
        )
            .into_response(),
    }
}

fn clean_username(value: &str) -> String {
    value.trim().trim_start_matches('@').to_string()
}

fn valid_username(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_-".contains(character))
}

fn allowed_cdn_url(value: &str) -> bool {
    let Ok(url) = url::Url::parse(value) else {
        return false;
    };
    if url.scheme() != "https" {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    host.ends_with(".doppiocdn.com")
        || host.ends_with(".doppiocdn.org")
        || host.ends_with(".doppiocdn.live")
        || host.ends_with(".doppiocdn.net")
}

fn local_segment_url(url: &str) -> String {
    format!("/segment?url={}", urlencoding::encode(url))
}

