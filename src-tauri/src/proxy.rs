use crate::kazumi::engine::DEFAULT_UA;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::RwLock;
use tower_http::cors::{Any, CorsLayer};
use url::Url;
use uuid::Uuid;

const MAX_IMAGE_CACHE_ENTRIES: usize = 160;
const MAX_IMAGE_CACHE_BYTES: usize = 24 * 1024 * 1024;

#[derive(Clone)]
struct CachedImage {
    bytes: Vec<u8>,
    content_type: String,
}

#[derive(Clone)]
pub struct ProxyState {
    pub port: u16,
    pub token: String,
    pub client: Client,
    image_cache: Arc<RwLock<HashMap<String, CachedImage>>>,
    image_cache_bytes: Arc<RwLock<usize>>,
    local_files: Arc<RwLock<HashMap<String, PathBuf>>>,
}

impl ProxyState {
    pub fn stream_url(&self, target_url: &str, referer: &str, user_agent: &str) -> String {
        let enc_u = utf8_percent_encode(target_url, NON_ALPHANUMERIC);
        let enc_r = utf8_percent_encode(referer, NON_ALPHANUMERIC);
        let enc_ua = utf8_percent_encode(user_agent, NON_ALPHANUMERIC);
        format!(
            "http://127.0.0.1:{}/stream?token={}&url={enc_u}&ref={enc_r}&ua={enc_ua}",
            self.port, self.token
        )
    }

    pub fn image_url(&self, target_url: &str, referer: &str) -> String {
        let enc_u = utf8_percent_encode(target_url, NON_ALPHANUMERIC);
        let enc_r = utf8_percent_encode(referer, NON_ALPHANUMERIC);
        format!(
            "http://127.0.0.1:{}/image?token={}&url={enc_u}&ref={enc_r}",
            self.port, self.token
        )
    }

    pub async fn register_local_file(&self, id: String, path: PathBuf) -> String {
        self.local_files.write().await.insert(id.clone(), path);
        let enc_id = utf8_percent_encode(&id, NON_ALPHANUMERIC);
        format!(
            "http://127.0.0.1:{}/local?token={}&id={enc_id}",
            self.port, self.token
        )
    }

    pub async fn clear_image_cache(&self) -> usize {
        let mut cache = self.image_cache.write().await;
        let freed = *self.image_cache_bytes.read().await;
        cache.clear();
        *self.image_cache_bytes.write().await = 0;
        freed
    }
}

pub async fn start_proxy(client: Client) -> Result<ProxyState, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("无法启动本地流代理: {e}"))?;
    let addr: SocketAddr = listener.local_addr().map_err(|e| e.to_string())?;
    let port = addr.port();
    let token = Uuid::new_v4().to_string();

    let state = ProxyState {
        port,
        token,
        client,
        image_cache: Arc::new(RwLock::new(HashMap::new())),
        image_cache_bytes: Arc::new(RwLock::new(0)),
        local_files: Arc::new(RwLock::new(HashMap::new())),
    };

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/stream", get(handle_stream))
        .route("/image", get(handle_image))
        .route("/local", get(handle_local))
        .layer(cors)
        .with_state(state.clone());

    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    Ok(state)
}

#[derive(Deserialize)]
struct StreamQuery {
    token: String,
    url: String,
    #[serde(default, rename = "ref")]
    referer: String,
    #[serde(default)]
    ua: String,
}

#[derive(Deserialize)]
struct ImageQuery {
    token: String,
    url: String,
    #[serde(default, rename = "ref")]
    referer: String,
}

#[derive(Deserialize)]
struct LocalQuery {
    token: String,
    id: String,
}

fn validate_remote_url(raw: &str, own_port: u16) -> Option<Url> {
    let parsed = Url::parse(raw.trim()).ok()?;
    match parsed.scheme() {
        "http" | "https" => {}
        _ => return None,
    }
    if matches!(parsed.host_str(), Some("127.0.0.1") | Some("localhost"))
        && parsed.port_or_known_default() == Some(own_port)
    {
        return None;
    }
    Some(parsed)
}

async fn handle_stream(
    State(state): State<ProxyState>,
    Query(q): Query<StreamQuery>,
    req_headers: HeaderMap,
) -> Response {
    if q.token != state.token {
        return (StatusCode::FORBIDDEN, "Invalid token").into_response();
    }
    let Some(target) = validate_remote_url(&q.url, state.port) else {
        return (StatusCode::BAD_REQUEST, "Invalid target URL").into_response();
    };

    let ua = if q.ua.trim().is_empty() {
        DEFAULT_UA
    } else {
        q.ua.trim()
    };

    let mut req = state.client.get(target.clone()).header(header::USER_AGENT, ua);
    if !q.referer.trim().is_empty() {
        req = req.header(header::REFERER, q.referer.trim());
        if let Ok(ref_url) = Url::parse(q.referer.trim()) {
            let origin = ref_url.origin().ascii_serialization();
            if origin != "null" {
                req = req.header(header::ORIGIN, origin);
            }
        }
    }
    if let Some(range) = req_headers.get(header::RANGE) {
        req = req.header(header::RANGE, range.clone());
    }

    let upstream = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            return (StatusCode::BAD_GATEWAY, format!("Upstream error: {e}")).into_response();
        }
    };

    let status =
        StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let final_url = upstream.url().clone();
    let ct = upstream
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let ct_lower = ct.to_ascii_lowercase();
    let path_lower = final_url.path().to_ascii_lowercase();

    let maybe_m3u8 = path_lower.ends_with(".m3u8")
        || path_lower.ends_with(".m3u")
        || ct_lower.contains("mpegurl");

    if maybe_m3u8 && status.is_success() {
        match upstream.text().await {
            Ok(body) => {
                if body.trim_start().starts_with("#EXTM3U") {
                    let rewritten = rewrite_m3u8(&body, &final_url, &state, &q.referer, ua);
                    let mut resp = Response::new(Body::from(rewritten));
                    *resp.status_mut() = StatusCode::OK;
                    resp.headers_mut().insert(
                        header::CONTENT_TYPE,
                        HeaderValue::from_static("application/vnd.apple.mpegurl; charset=utf-8"),
                    );
                    resp.headers_mut()
                        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
                    return resp;
                }
                // Not actually M3U8 text, return verbatim.
                let mut resp = Response::new(Body::from(body));
                *resp.status_mut() = status;
                return resp;
            }
            Err(e) => {
                return (StatusCode::BAD_GATEWAY, format!("Read m3u8 error: {e}")).into_response();
            }
        }
    }

    let mut headers = HeaderMap::new();
    for h in [
        header::CONTENT_TYPE,
        header::CONTENT_LENGTH,
        header::CONTENT_RANGE,
        header::ACCEPT_RANGES,
    ] {
        if let Some(val) = upstream.headers().get(&h) {
            headers.insert(h, val.clone());
        }
    }

    // Some CDNs disguise `.ts` HLS segments as `image/png` or `application/octet-stream`
    // — keep MIME truthful for `.ts` only if completely missing.
    if !headers.contains_key(header::CONTENT_TYPE) && path_lower.ends_with(".ts") {
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("video/mp2t"),
        );
    }

    let stream = upstream.bytes_stream();
    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = status;
    *resp.headers_mut() = headers;
    resp
}

pub fn rewrite_m3u8(
    playlist: &str,
    base_url: &Url,
    state: &ProxyState,
    referer: &str,
    ua: &str,
) -> String {
    let mut out = String::with_capacity(playlist.len() + 1024);
    for raw_line in playlist.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            out.push('\n');
            continue;
        }
        if line.starts_with('#') {
            if line.contains("URI=\"") {
                out.push_str(&rewrite_uri_attr(line, base_url, state, referer, ua));
            } else {
                out.push_str(line);
            }
            out.push('\n');
        } else {
            let resolved = resolve_playlist_url(base_url, line);
            out.push_str(&state.stream_url(&resolved, referer, ua));
            out.push('\n');
        }
    }
    out
}

fn rewrite_uri_attr(
    line: &str,
    base_url: &Url,
    state: &ProxyState,
    referer: &str,
    ua: &str,
) -> String {
    let mut result = String::with_capacity(line.len() + 128);
    let mut rest = line;
    while let Some(pos) = rest.find("URI=\"") {
        result.push_str(&rest[..pos + 5]);
        let after = &rest[pos + 5..];
        if let Some(end) = after.find('"') {
            let uri_val = &after[..end];
            let resolved = resolve_playlist_url(base_url, uri_val);
            result.push_str(&state.stream_url(&resolved, referer, ua));
            result.push('"');
            rest = &after[end + 1..];
        } else {
            result.push_str(after);
            rest = "";
        }
    }
    result.push_str(rest);
    result
}

fn resolve_playlist_url(base_url: &Url, line: &str) -> String {
    if line.starts_with("http://") || line.starts_with("https://") {
        return line.to_string();
    }
    base_url
        .join(line)
        .map(|u| u.to_string())
        .unwrap_or_else(|_| line.to_string())
}

async fn handle_image(
    State(state): State<ProxyState>,
    Query(q): Query<ImageQuery>,
) -> Response {
    if q.token != state.token {
        return (StatusCode::FORBIDDEN, "Invalid token").into_response();
    }
    let Some(target) = validate_remote_url(&q.url, state.port) else {
        return (StatusCode::BAD_REQUEST, "Invalid image URL").into_response();
    };
    let key = target.to_string();

    if let Some(cached) = state.image_cache.read().await.get(&key).cloned() {
        let mut resp = Response::new(Body::from(cached.bytes));
        if let Ok(v) = HeaderValue::from_str(&cached.content_type) {
            resp.headers_mut().insert(header::CONTENT_TYPE, v);
        }
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=86400"),
        );
        return resp;
    }

    let mut req = state
        .client
        .get(target)
        .header(header::USER_AGENT, DEFAULT_UA);
    if !q.referer.trim().is_empty() {
        req = req.header(header::REFERER, q.referer.trim());
    }
    let upstream = match req.send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            return (
                StatusCode::from_u16(r.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY),
                "Image upstream error",
            )
                .into_response();
        }
        Err(e) => return (StatusCode::BAD_GATEWAY, format!("{e}")).into_response(),
    };

    let ct = upstream
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_string();
    let bytes = match upstream.bytes().await {
        Ok(b) => b.to_vec(),
        Err(e) => return (StatusCode::BAD_GATEWAY, format!("{e}")).into_response(),
    };

    // Store in bounded memory cache.
    if bytes.len() <= 2 * 1024 * 1024 {
        let mut cache = state.image_cache.write().await;
        let mut total = state.image_cache_bytes.write().await;
        if cache.len() >= MAX_IMAGE_CACHE_ENTRIES || *total + bytes.len() > MAX_IMAGE_CACHE_BYTES {
            cache.clear();
            *total = 0;
        }
        *total += bytes.len();
        cache.insert(
            key,
            CachedImage {
                bytes: bytes.clone(),
                content_type: ct.clone(),
            },
        );
    }

    let mut resp = Response::new(Body::from(bytes));
    if let Ok(v) = HeaderValue::from_str(&ct) {
        resp.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=86400"),
    );
    resp
}

async fn handle_local(
    State(state): State<ProxyState>,
    Query(q): Query<LocalQuery>,
    req_headers: HeaderMap,
) -> Response {
    if q.token != state.token {
        return (StatusCode::FORBIDDEN, "Invalid token").into_response();
    }
    let Some(path) = state.local_files.read().await.get(&q.id).cloned() else {
        return (StatusCode::NOT_FOUND, "Local file not found").into_response();
    };
    let data = match tokio::fs::read(&path).await {
        Ok(d) => d,
        Err(e) => return (StatusCode::NOT_FOUND, format!("Read error: {e}")).into_response(),
    };
    let total = data.len();
    let mime = match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp4") => "video/mp4",
        Some("ts") => "video/mp2t",
        Some("mkv") => "video/x-matroska",
        Some("webm") => "video/webm",
        _ => "application/octet-stream",
    };

    if let Some(range_val) = req_headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(spec) = range_val.strip_prefix("bytes=") {
            let mut parts = spec.split('-');
            let start = parts
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            let end = parts
                .next()
                .and_then(|s| {
                    if s.is_empty() {
                        None
                    } else {
                        s.parse::<usize>().ok()
                    }
                })
                .unwrap_or(total.saturating_sub(1))
                .min(total.saturating_sub(1));
            if start <= end && start < total {
                let slice = data[start..=end].to_vec();
                let mut resp = Response::new(Body::from(slice));
                *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
                let h = resp.headers_mut();
                h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
                h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
                h.insert(
                    header::CONTENT_RANGE,
                    HeaderValue::from_str(&format!("bytes {start}-{end}/{total}")).unwrap(),
                );
                return resp;
            }
        }
    }

    let mut resp = Response::new(Body::from(data));
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    resp.headers_mut()
        .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    resp
}
