use crate::kazumi::engine::{decode_html_bytes, is_direct_stream_url, resolve_url, DEFAULT_UA};
use base64::{engine::general_purpose, Engine as _};
use percent_encoding::percent_decode_str;
use regex::Regex;
use reqwest::header::{REFERER, USER_AGENT};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, OnceLock};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::{oneshot, Mutex};

const SNIFFER_LABEL: &str = "litetv-sniffer";
const TITLE_PREFIX: &str = "__LITETV_STREAM__:";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedStream {
    pub url: String,
    pub referer: String,
    pub user_agent: String,
    pub is_hls: bool,
    pub method: String, // "direct" | "http_parse" | "webview_sniff"
}

pub struct SnifferCoordinator {
    pending: Mutex<Option<oneshot::Sender<(String, String)>>>,
}

impl SnifferCoordinator {
    pub fn new() -> Self {
        Self {
            pending: Mutex::new(None),
        }
    }

    async fn set_sender(&self, tx: oneshot::Sender<(String, String)>) {
        let mut guard = self.pending.lock().await;
        *guard = Some(tx);
    }

    async fn deliver(&self, url: String, referer: String) {
        if let Some(tx) = self.pending.lock().await.take() {
            let _ = tx.send((url, referer));
        }
    }

    async fn clear(&self) {
        let _ = self.pending.lock().await.take();
    }
}

pub async fn resolve_episode_http(
    client: &Client,
    episode_url: &str,
    referer: &str,
    user_agent: &str,
) -> Option<ResolvedStream> {
    let ua = if user_agent.trim().is_empty() {
        DEFAULT_UA
    } else {
        user_agent.trim()
    };

    if is_direct_stream_url(episode_url) {
        return Some(ResolvedStream {
            url: episode_url.to_string(),
            referer: referer.to_string(),
            user_agent: ua.to_string(),
            is_hls: episode_url.to_ascii_lowercase().contains(".m3u8"),
            method: "direct".to_string(),
        });
    }

    let mut visited = Vec::new();
    let found = parse_page_recursive(client, episode_url, referer, ua, 0, &mut visited).await?;
    Some(ResolvedStream {
        is_hls: found.0.to_ascii_lowercase().contains(".m3u8"),
        url: found.0,
        referer: found.1,
        user_agent: ua.to_string(),
        method: "http_parse".to_string(),
    })
}

async fn parse_page_recursive(
    client: &Client,
    url: &str,
    referer: &str,
    ua: &str,
    depth: usize,
    visited: &mut Vec<String>,
) -> Option<(String, String)> {
    if depth > 3 || visited.contains(&url.to_string()) {
        return None;
    }
    visited.push(url.to_string());

    let mut req = client.get(url).header(USER_AGENT, ua);
    if !referer.is_empty() {
        req = req.header(REFERER, referer);
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }

    let final_url = resp.url().to_string();
    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    if let Some(c) = ct.as_deref() {
        let lower = c.to_ascii_lowercase();
        if lower.contains("mpegurl") || lower.starts_with("video/") {
            return Some((final_url, referer.to_string()));
        }
    }

    let bytes = resp.bytes().await.ok()?;
    let html = decode_html_bytes(&bytes, ct.as_deref());

    if html.trim_start().starts_with("#EXTM3U") {
        return Some((final_url, referer.to_string()));
    }

    // 1. MacCMS `player_aaaa` JSON config
    if let Some(stream) = extract_player_aaaa(&html, &final_url) {
        if is_direct_stream_url(&stream) {
            return Some((stream, final_url));
        }
        if stream.starts_with("http://") || stream.starts_with("https://") {
            if let Some(found) =
                Box::pin(parse_page_recursive(client, &stream, &final_url, ua, depth + 1, visited))
                    .await
            {
                return Some(found);
            }
        }
    }

    // 2. Direct m3u8 / mp4 URLs inside scripts/attributes
    if let Some(direct) = extract_media_url_from_html(&html, &final_url) {
        return Some((direct, final_url));
    }

    // 3. Nested iframe recursion
    for iframe_url in extract_iframe_urls(&html, &final_url) {
        if let Some(found) = Box::pin(parse_page_recursive(
            client,
            &iframe_url,
            &final_url,
            ua,
            depth + 1,
            visited,
        ))
        .await
        {
            return Some(found);
        }
    }

    None
}

fn extract_player_aaaa(html: &str, base_url: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r#"(?s)player_aaaa\s*=\s*(\{.*?\})\s*(?:;|</script>)"#).unwrap()
    });
    let caps = re.captures(html)?;
    let raw_json = caps.get(1)?.as_str();
    let val: Value = serde_json::from_str(raw_json).ok()?;
    let url_str = val.get("url")?.as_str()?.trim();
    let encrypt = val.get("encrypt").and_then(|v| v.as_i64()).unwrap_or(0);

    let decoded = match encrypt {
        1 => percent_decode_str(url_str).decode_utf8_lossy().to_string(),
        2 => {
            let b64 = general_purpose::STANDARD.decode(url_str).ok()?;
            let s = String::from_utf8(b64).ok()?;
            percent_decode_str(&s).decode_utf8_lossy().to_string()
        }
        _ => url_str.replace(r"\/", "/"),
    };

    if decoded.is_empty() {
        None
    } else {
        Some(resolve_url(base_url, &decoded))
    }
}

fn extract_media_url_from_html(html: &str, base_url: &str) -> Option<String> {
    static RE_ESCAPED_M3U8: OnceLock<Regex> = OnceLock::new();
    static RE_QUOTED_MEDIA: OnceLock<Regex> = OnceLock::new();
    static RE_VAR_MAIN: OnceLock<Regex> = OnceLock::new();
    static RE_ATOB: OnceLock<Regex> = OnceLock::new();

    // Unescape JSON-escaped slashes first for a copy.
    let unescaped = html.replace(r"\/", "/");

    let re_var_main = RE_VAR_MAIN.get_or_init(|| {
        Regex::new(r#"(?:var|let|const)\s+(?:main|url|playUrl|videoUrl|v_url|source)\s*=\s*['"]([^'"]+\.(?:m3u8|mp4)(?:\?[^'"]*)?)['"]"#).unwrap()
    });
    if let Some(caps) = re_var_main.captures(&unescaped) {
        let candidate = caps.get(1)?.as_str();
        if !looks_like_ad(candidate) {
            return Some(resolve_url(base_url, candidate));
        }
    }

    let re_m3u8 = RE_ESCAPED_M3U8.get_or_init(|| {
        Regex::new(r#"https?://[^\s'"<>\\]+\.m3u8(?:\?[^\s'"<>\\]*)?"#).unwrap()
    });
    for mat in re_m3u8.find_iter(&unescaped) {
        let u = mat.as_str();
        if !looks_like_ad(u) {
            return Some(u.to_string());
        }
    }

    let re_mp4 = RE_QUOTED_MEDIA.get_or_init(|| {
        Regex::new(r#"['"]((?:https?:)?//[^'"\s<>]+\.mp4(?:\?[^'"\s<>]*)?)['"]"#).unwrap()
    });
    for caps in re_mp4.captures_iter(&unescaped) {
        let u = caps.get(1)?.as_str();
        if !looks_like_ad(u) {
            return Some(resolve_url(base_url, u));
        }
    }

    let re_atob = RE_ATOB.get_or_init(|| Regex::new(r#"atob\(\s*['"]([A-Za-z0-9+/=]{16,})['"]\s*\)"#).unwrap());
    for caps in re_atob.captures_iter(&unescaped) {
        if let Ok(bytes) = general_purpose::STANDARD.decode(caps.get(1)?.as_str()) {
            if let Ok(text) = String::from_utf8(bytes) {
                if is_direct_stream_url(&text) && !looks_like_ad(&text) {
                    return Some(resolve_url(base_url, &text));
                }
            }
        }
    }

    None
}

fn extract_iframe_urls(html: &str, base_url: &str) -> Vec<String> {
    static RE_IFRAME: OnceLock<Regex> = OnceLock::new();
    let re = RE_IFRAME.get_or_init(|| {
        Regex::new(r#"(?is)<iframe[^>]+src\s*=\s*['"]([^'"]+)['"]"#).unwrap()
    });
    let mut urls = Vec::new();
    for caps in re.captures_iter(html) {
        if let Some(m) = caps.get(1) {
            let src = m.as_str().trim();
            if src.is_empty()
                || src.starts_with("about:")
                || src.starts_with("javascript:")
                || looks_like_ad(src)
            {
                continue;
            }
            urls.push(resolve_url(base_url, src));
        }
    }
    urls
}

fn looks_like_ad(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    for kw in [
        "doubleclick",
        "googlesyndication",
        "google-analytics",
        "googletagmanager",
        "hm.baidu.com",
        "cnzz.com",
        "51.la",
        "adservice",
        "advert",
        "popads",
        "stripchat",
        "bongacams",
        "favicon",
        "preview.mp4",
        "poster",
        ".jpg",
        ".png",
        ".webp",
        ".gif",
    ] {
        if lower.contains(kw) {
            return true;
        }
    }
    false
}

/// Launch a secondary Tauri WebView2 window to sniff dynamically loaded `.m3u8`/`.mp4` streams.
/// Runs hidden by default; set `visible = true` when the user wants to inspect or solve a site check.
pub async fn sniff_episode_webview(
    app: &AppHandle,
    coordinator: Arc<SnifferCoordinator>,
    episode_url: &str,
    user_agent: &str,
    ad_blocker: bool,
    visible: bool,
    timeout_secs: u64,
) -> Result<ResolvedStream, String> {
    let parsed: tauri::Url = episode_url
        .parse()
        .map_err(|e| format!("嗅探 URL 无效: {e}"))?;

    // Clean up any previous sniffer window.
    if let Some(existing) = app.get_webview_window(SNIFFER_LABEL) {
        let _ = existing.close();
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    }

    let (tx, rx) = oneshot::channel::<(String, String)>();
    coordinator.set_sender(tx).await;

    let init_js = build_sniffer_script(ad_blocker);
    let ua = if user_agent.trim().is_empty() {
        DEFAULT_UA
    } else {
        user_agent.trim()
    };

    let coord_cb = coordinator.clone();
    let fallback_ref = episode_url.to_string();

    let mut builder = WebviewWindowBuilder::new(app, SNIFFER_LABEL, WebviewUrl::External(parsed))
        .title("LiteTV 嗅探窗口")
        .inner_size(960.0, 640.0)
        .visible(visible)
        .user_agent(ua)
        .initialization_script(&init_js)
        .on_document_title_changed(move |_win, title| {
            if let Some(payload) = title.strip_prefix(TITLE_PREFIX) {
                if let Ok(v) = serde_json::from_str::<Value>(payload) {
                    if let Some(url) = v.get("url").and_then(|x| x.as_str()) {
                        let referer = v
                            .get("referer")
                            .and_then(|x| x.as_str())
                            .unwrap_or(&fallback_ref)
                            .to_string();
                        let coord = coord_cb.clone();
                        let url_s = url.to_string();
                        tauri::async_runtime::spawn(async move {
                            coord.deliver(url_s, referer).await;
                        });
                    }
                }
            }
        });

    if !visible {
        builder = builder.focused(false);
    }

    let _win = builder
        .build()
        .map_err(|e| format!("创建 WebView2 嗅探窗口失败: {e}"))?;

    let result = tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), rx).await;
    coordinator.clear().await;

    if let Some(win) = app.get_webview_window(SNIFFER_LABEL) {
        let _ = win.close();
    }

    match result {
        Ok(Ok((url, referer))) => Ok(ResolvedStream {
            is_hls: url.to_ascii_lowercase().contains(".m3u8"),
            url,
            referer,
            user_agent: ua.to_string(),
            method: "webview_sniff".to_string(),
        }),
        Ok(Err(_)) => Err("嗅探窗口被关闭".to_string()),
        Err(_) => Err(format!("嗅探超时（{timeout_secs}s），未捕获到视频流；可尝试“显示嗅探窗口”或切换源")),
    }
}

pub fn close_sniffer_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(SNIFFER_LABEL) {
        let _ = win.close();
    }
}

pub fn show_sniffer_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(SNIFFER_LABEL) {
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn build_sniffer_script(ad_blocker: bool) -> String {
    let ad_block_js = if ad_blocker {
        r#"
        try {
          window.open = () => null;
          window.alert = () => {};
          window.confirm = () => false;
        } catch (_) {}
        "#
    } else {
        ""
    };

    format!(
        r#"
(function() {{
  {ad_block_js}
  const PREFIX = "{TITLE_PREFIX}";
  let reported = false;

  function isMediaUrl(u) {{
    if (!u || typeof u !== "string") return false;
    const low = u.toLowerCase();
    if (!/^https?:\/\//.test(low)) return false;
    if (/(doubleclick|googlesyndication|analytics|baidu\.com|cnzz|51\.la|favicon|\.jpg|\.png|\.webp|\.gif|\.css|\.js(\?|$))/.test(low)) return false;
    return /\.m3u8(\?|$|#)/.test(low) || /\.mp4(\?|$|#)/.test(low) || /\.flv(\?|$|#)/.test(low);
  }}

  function report(u) {{
    if (reported) return;
    if (!isMediaUrl(u)) return;
    reported = true;
    try {{
      document.title = PREFIX + JSON.stringify({{ url: u, referer: location.href }});
    }} catch (_) {{}}
  }}

  // Hook fetch
  const origFetch = window.fetch;
  if (origFetch) {{
    window.fetch = function(input, init) {{
      try {{
        const u = typeof input === "string" ? input : (input && input.url);
        if (isMediaUrl(u)) report(u);
      }} catch (_) {{}}
      return origFetch.apply(this, arguments);
    }};
  }}

  // Hook XMLHttpRequest
  const origOpen = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function(method, url) {{
    try {{
      if (isMediaUrl(url)) report(url);
    }} catch (_) {{}}
    return origOpen.apply(this, arguments);
  }};

  // Hook HTMLMediaElement.src
  try {{
    const desc = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, "src");
    if (desc && desc.set) {{
      Object.defineProperty(HTMLMediaElement.prototype, "src", {{
        get: desc.get,
        set: function(v) {{
          try {{ report(String(v)); }} catch (_) {{}}
          return desc.set.call(this, v);
        }},
        configurable: true
      }});
    }}
  }} catch (_) {{}}

  // Poll DOM + ResourceTiming (works across HLS.js / DPlayer / ArtPlayer / native video)
  const timer = setInterval(() => {{
    if (reported) {{ clearInterval(timer); return; }}
    try {{
      document.querySelectorAll("video, video source").forEach(el => {{
        const s = el.currentSrc || el.src || el.getAttribute("src");
        if (s && isMediaUrl(s)) report(s);
        if (s && !s.startsWith("blob:") && el.tagName === "VIDEO") {{
          if (/^https?:\/\//.test(s)) {{
            const abs = new URL(s, location.href).href;
            if (isMediaUrl(abs)) report(abs);
          }}
        }}
      }});
      if (performance && performance.getEntriesByType) {{
        const entries = performance.getEntriesByType("resource");
        for (let i = entries.length - 1; i >= 0; i--) {{
          if (isMediaUrl(entries[i].name)) {{
            report(entries[i].name);
            break;
          }}
        }}
      }}
    }} catch (_) {{}}
  }}, 450);
}})();
"#
    )
}
