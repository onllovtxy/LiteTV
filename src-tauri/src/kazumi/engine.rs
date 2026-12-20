use crate::kazumi::jsonpath;
use crate::kazumi::model::{
    ApiRequestConfig, ChapterRoad, ChaptersResponse, EpisodeItem, KazumiRule,
    SourceSearchItem, SourceSearchResponse,
};
use crate::kazumi::xpath;
use encoding_rs::GB18030;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, REFERER, USER_AGENT};
use reqwest::{Client, Method};
use scraper::Html;
use serde_json::Value;
use std::collections::HashMap;
use std::time::Instant;
use url::Url;

pub const DEFAULT_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub fn decode_html_bytes(bytes: &[u8], content_type: Option<&str>) -> String {
    let ct_lower = content_type.unwrap_or("").to_ascii_lowercase();
    if ct_lower.contains("gbk") || ct_lower.contains("gb2312") || ct_lower.contains("gb18030") {
        let (cow, _, _) = GB18030.decode(bytes);
        return cow.into_owned();
    }
    let utf8 = String::from_utf8_lossy(bytes);
    if utf8.len() > 32 {
        let head = &utf8[..utf8.len().min(1024)].to_ascii_lowercase();
        if head.contains("charset=gbk")
            || head.contains("charset=gb2312")
            || head.contains("charset=\"gbk\"")
            || head.contains("charset=\"gb2312\"")
            || head.contains("charset=gb18030")
        {
            let (cow, _, _) = GB18030.decode(bytes);
            return cow.into_owned();
        }
    }
    utf8.into_owned()
}

pub fn is_direct_stream_url(u: &str) -> bool {
    let lower = u.to_ascii_lowercase();
    let base = lower.split('?').next().unwrap_or(&lower);
    base.ends_with(".m3u8")
        || base.ends_with(".mp4")
        || base.ends_with(".flv")
        || base.ends_with(".webm")
        || lower.contains(".m3u8?")
        || lower.contains(".mp4?")
}

pub async fn search_rule(client: &Client, rule: &KazumiRule, keyword: &str) -> SourceSearchResponse {
    let start = Instant::now();
    let kw = keyword.trim();
    if kw.is_empty() {
        return SourceSearchResponse {
            rule_name: rule.name.clone(),
            items: Vec::new(),
            elapsed_ms: 0,
            error: None,
            captcha_required: false,
        };
    }

    let res = match rule.effective_search_mode() {
        "api" => search_api(client, rule, kw).await,
        _ => search_xpath(client, rule, kw).await,
    };

    let elapsed_ms = start.elapsed().as_millis() as u64;
    match res {
        Ok((items, captcha)) => SourceSearchResponse {
            rule_name: rule.name.clone(),
            items,
            elapsed_ms,
            error: if captcha {
                Some("该源触发了站内人机验证，可切换其他源或在嗅探窗口中完成验证".to_string())
            } else {
                None
            },
            captcha_required: captcha,
        },
        Err(err) => SourceSearchResponse {
            rule_name: rule.name.clone(),
            items: Vec::new(),
            elapsed_ms,
            error: Some(err),
            captcha_required: false,
        },
    }
}

async fn search_xpath(
    client: &Client,
    rule: &KazumiRule,
    keyword: &str,
) -> Result<(Vec<SourceSearchItem>, bool), String> {
    if rule.search_url.trim().is_empty() {
        return Err("规则缺少 searchURL".to_string());
    }
    let encoded = utf8_percent_encode(keyword, NON_ALPHANUMERIC).to_string();
    let url = rule.search_url.replace("@keyword", &encoded);
    let headers = build_headers(rule, rule.effective_base_url(), None);

    let resp = if rule.use_post {
        if let Some((base, query)) = url.split_once('?') {
            client
                .post(base)
                .headers(headers)
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(query.to_string())
                .send()
                .await
        } else {
            client.post(&url).headers(headers).send().await
        }
    } else {
        client.get(&url).headers(headers).send().await
    }
    .map_err(|e| format!("请求失败: {e}"))?;

    let status = resp.status();
    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let bytes = resp.bytes().await.map_err(|e| format!("读取响应失败: {e}"))?;
    let body = decode_html_bytes(&bytes, ct.as_deref());

    if !status.is_success() {
        if status.as_u16() == 403 || status.as_u16() == 503 {
            return Ok((Vec::new(), true));
        }
        return Err(format!("HTTP {}", status.as_u16()));
    }

    let doc = Html::parse_document(&body);
    let captcha = detect_anti_crawler(rule, &doc, &body);

    let nodes = xpath::select_doc(&doc, &rule.search_list);
    let mut items = Vec::new();
    let base_url = if !rule.effective_base_url().is_empty() {
        rule.effective_base_url()
    } else {
        &url
    };

    for node_val in nodes {
        let Some(node_id) = xpath::node_id(&node_val) else {
            continue;
        };
        let name_vals = xpath::select_from_node(&doc, node_id, &rule.search_name);
        let title = name_vals
            .first()
            .map(|v| xpath::node_text(&doc, v))
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }

        let res_vals = xpath::select_from_node(&doc, node_id, &rule.search_result);
        let href = res_vals
            .first()
            .and_then(|v| match v {
                xpath::XPathValue::Text(s) => Some(s.clone()),
                _ => xpath::node_attr(&doc, v, "href"),
            })
            .unwrap_or_default();
        if href.is_empty() {
            continue;
        }

        let source_url = resolve_url(base_url, &href);
        let cover = find_poster_near_node(&doc, node_id, base_url);

        items.push(SourceSearchItem {
            rule_name: rule.name.clone(),
            title,
            source_url,
            cover,
        });
    }

    if items.is_empty() && captcha {
        return Ok((items, true));
    }

    Ok((items, false))
}

fn find_poster_near_node(doc: &Html, node_id: ego_tree::NodeId, base_url: &str) -> Option<String> {
    let imgs = xpath::select_from_node(doc, node_id, "//img");
    for img in imgs {
        for attr in ["data-original", "data-src", "src"] {
            if let Some(src) = xpath::node_attr(doc, &img, attr) {
                let trimmed = src.trim();
                if !trimmed.is_empty() && !trimmed.starts_with("data:") {
                    return Some(resolve_url(base_url, trimmed));
                }
            }
        }
    }
    None
}

async fn search_api(
    client: &Client,
    rule: &KazumiRule,
    keyword: &str,
) -> Result<(Vec<SourceSearchItem>, bool), String> {
    let cfg = rule
        .search_api_config
        .as_ref()
        .ok_or_else(|| "规则缺少 searchApiConfig".to_string())?;
    let vars = HashMap::from([("keyword".to_string(), keyword.to_string())]);
    let json = execute_api_request(client, rule, &cfg.request, &vars).await?;

    let rows = jsonpath::select(&json, &cfg.list_path);
    let mut items = Vec::new();
    let base = rule.effective_base_url();

    for row in rows {
        let title = jsonpath::select_first_string(row, &cfg.name_path)
            .unwrap_or_default()
            .trim()
            .to_string();
        let raw_source = jsonpath::select_first_string(row, &cfg.source_path)
            .unwrap_or_default()
            .trim()
            .to_string();
        if title.is_empty() || raw_source.is_empty() {
            continue;
        }

        let source_url = match cfg.source_template.as_deref() {
            Some(tpl) if !tpl.trim().is_empty() => tpl.replace("@source", &raw_source),
            _ => {
                if raw_source.starts_with("http://") || raw_source.starts_with("https://") {
                    raw_source
                } else if rule.effective_chapter_mode() == "api" {
                    // Preserve raw ID for API chapter calls (e.g., lzizy, giriGiriLove, cyfz, zakoway).
                    raw_source
                } else {
                    resolve_url(base, &raw_source)
                }
            }
        };

        let cover = cfg
            .cover_path
            .as_deref()
            .and_then(|p| jsonpath::select_first_string(row, p))
            .or_else(|| jsonpath::select_first_string(row, "$.vod_pic"))
            .or_else(|| jsonpath::select_first_string(row, "$.images.common"))
            .or_else(|| jsonpath::select_first_string(row, "$.pic"))
            .filter(|s| !s.is_empty())
            .map(|s| resolve_url(base, &s));

        items.push(SourceSearchItem {
            rule_name: rule.name.clone(),
            title,
            source_url,
            cover,
        });
    }

    Ok((items, false))
}

pub async fn fetch_chapters(
    client: &Client,
    rule: &KazumiRule,
    source_url: &str,
) -> ChaptersResponse {
    let referer = if !rule.referer.is_empty() {
        rule.referer.clone()
    } else {
        rule.effective_base_url().to_string()
    };

    let res = match rule.effective_chapter_mode() {
        "api" => fetch_chapters_api(client, rule, source_url).await,
        _ => fetch_chapters_xpath(client, rule, source_url).await,
    };

    match res {
        Ok(mut roads) => {
            // Prefer roads with direct m3u8/mp4 streams first (e.g. lzizy `lzm3u8` before `liangzi`).
            roads.sort_by_key(|r| {
                let direct_count = r.episodes.iter().filter(|e| e.is_direct).count();
                if direct_count > 0 {
                    0
                } else {
                    1
                }
            });
            ChaptersResponse {
                rule_name: rule.name.clone(),
                source_url: source_url.to_string(),
                roads,
                referer,
                use_webview: rule.use_webview,
                error: None,
            }
        }
        Err(err) => ChaptersResponse {
            rule_name: rule.name.clone(),
            source_url: source_url.to_string(),
            roads: Vec::new(),
            referer,
            use_webview: rule.use_webview,
            error: Some(err),
        },
    }
}

async fn fetch_chapters_xpath(
    client: &Client,
    rule: &KazumiRule,
    source_url: &str,
) -> Result<Vec<ChapterRoad>, String> {
    let full_url = resolve_url(rule.effective_base_url(), source_url);
    let headers = build_headers(rule, rule.effective_base_url(), None);
    let resp = client
        .get(&full_url)
        .headers(headers)
        .send()
        .await
        .map_err(|e| format!("获取剧集页面失败: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let bytes = resp.bytes().await.map_err(|e| format!("读取页面失败: {e}"))?;
    let body = decode_html_bytes(&bytes, ct.as_deref());

    let doc = Html::parse_document(&body);
    let road_nodes = xpath::select_doc(&doc, &rule.chapter_roads);
    let mut roads = Vec::new();

    for (r_idx, road_val) in road_nodes.iter().enumerate() {
        let Some(rid) = xpath::node_id(road_val) else {
            continue;
        };
        let ep_vals = xpath::select_from_node(&doc, rid, &rule.chapter_result);
        let mut episodes = Vec::new();
        let mut canonical_url: Option<String> = None;

        for (e_idx, ev) in ep_vals.iter().enumerate() {
            let Some(href) = xpath::node_attr(&doc, ev, "href") else {
                continue;
            };
            // `xzh` rule pulls `<link rel="canonical">` alongside `<a>`
            if let Some(id) = xpath::node_id(ev) {
                if doc
                    .tree
                    .get(id)
                    .and_then(|n| n.value().as_element())
                    .is_some_and(|el| el.name().eq_ignore_ascii_case("link"))
                {
                    canonical_url = Some(resolve_url(&full_url, &href));
                    continue;
                }
            }
            let name = {
                let t = xpath::node_text(&doc, ev);
                if t.is_empty() {
                    format!("第{}集", e_idx + 1)
                } else {
                    t
                }
            };
            let ep_url = resolve_url(canonical_url.as_deref().unwrap_or(&full_url), &href);
            episodes.push(EpisodeItem {
                is_direct: is_direct_stream_url(&ep_url),
                name,
                url: ep_url,
                index: e_idx + 1,
            });
        }

        if !episodes.is_empty() {
            roads.push(ChapterRoad {
                name: format!("线路 {}", r_idx + 1),
                episodes,
            });
        }
    }

    Ok(roads)
}

async fn fetch_chapters_api(
    client: &Client,
    rule: &KazumiRule,
    source_id: &str,
) -> Result<Vec<ChapterRoad>, String> {
    let cfg = rule
        .chapter_api_config
        .as_ref()
        .ok_or_else(|| "规则缺少 chapterApiConfig".to_string())?;
    let vars = HashMap::from([("source".to_string(), source_id.to_string())]);
    let json = execute_api_request(client, rule, &cfg.request, &vars).await?;

    let mut roads = Vec::new();
    match cfg.format.as_str() {
        "nested" => {
            let road_nodes = if let Some(rp) = cfg.roads_path.as_deref().filter(|s| !s.is_empty()) {
                jsonpath::select(&json, rp)
            } else {
                vec![&json]
            };

            for (r_idx, rnode) in road_nodes.iter().enumerate() {
                let road_name = cfg
                    .road_name_path
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .and_then(|p| jsonpath::select_first_string(rnode, p))
                    .unwrap_or_else(|| format!("线路 {}", r_idx + 1));

                let ep_path = cfg.episodes_path.as_deref().unwrap_or("$.episodes[*]");
                let ep_nodes = jsonpath::select(rnode, ep_path);
                let mut episodes = Vec::new();

                for (e_idx, enode) in ep_nodes.iter().enumerate() {
                    let raw_name = cfg
                        .episode_name_path
                        .as_deref()
                        .and_then(|p| jsonpath::select_first_string(enode, p))
                        .unwrap_or_else(|| format!("{}", e_idx + 1));
                    let name = if raw_name.chars().all(|c| c.is_ascii_digit() || c == '.') {
                        format!("第{raw_name}集")
                    } else {
                        raw_name
                    };
                    let raw_ep_url = cfg
                        .episode_url_path
                        .as_deref()
                        .and_then(|p| jsonpath::select_first_string(enode, p))
                        .unwrap_or_default();
                    let final_url = build_episode_page_url(
                        cfg.episode_page.as_ref(),
                        source_id,
                        r_idx + 1,
                        e_idx + 1,
                        &raw_ep_url,
                        rule.effective_base_url(),
                    );
                    if !final_url.is_empty() {
                        episodes.push(EpisodeItem {
                            is_direct: is_direct_stream_url(&final_url),
                            name,
                            url: final_url,
                            index: e_idx + 1,
                        });
                    }
                }

                if !episodes.is_empty() {
                    roads.push(ChapterRoad {
                        name: road_name,
                        episodes,
                    });
                }
            }
        }
        _ => {
            // "delimited" format (MacCMS / giriGiriLove / lzizy / cyfz)
            let road_sep = cfg.road_separator.as_deref().unwrap_or("$$$");
            let ep_sep = cfg.episode_separator.as_deref().unwrap_or("#");
            let field_sep = cfg.field_separator.as_deref().unwrap_or("$");

            let raw_names = cfg
                .road_names_path
                .as_deref()
                .and_then(|p| jsonpath::select_first_string(&json, p))
                .unwrap_or_default();
            let raw_eps = cfg
                .road_episodes_path
                .as_deref()
                .and_then(|p| jsonpath::select_first_string(&json, p))
                .unwrap_or_default();

            let names: Vec<&str> = if raw_names.is_empty() {
                Vec::new()
            } else {
                raw_names.split(road_sep).collect()
            };
            let groups: Vec<&str> = if raw_eps.is_empty() {
                Vec::new()
            } else {
                raw_eps.split(road_sep).collect()
            };

            for (r_idx, group) in groups.iter().enumerate() {
                let road_name = names
                    .get(r_idx)
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("线路 {}", r_idx + 1));
                let mut episodes = Vec::new();

                for (e_idx, chunk) in group.split(ep_sep).enumerate() {
                    let c = chunk.trim();
                    if c.is_empty() {
                        continue;
                    }
                    let (ep_name, ep_val) = if let Some((n, u)) = c.split_once(field_sep) {
                        (n.trim().to_string(), u.trim().to_string())
                    } else {
                        (format!("第{}集", e_idx + 1), c.to_string())
                    };
                    if ep_val.is_empty() {
                        continue;
                    }
                    let final_url = if is_direct_stream_url(&ep_val) && cfg.episode_page.is_none() {
                        ep_val
                    } else {
                        build_episode_page_url(
                            cfg.episode_page.as_ref(),
                            source_id,
                            r_idx + 1,
                            e_idx + 1,
                            &ep_val,
                            rule.effective_base_url(),
                        )
                    };
                    episodes.push(EpisodeItem {
                        is_direct: is_direct_stream_url(&final_url),
                        name: if ep_name.is_empty() {
                            format!("第{}集", e_idx + 1)
                        } else {
                            ep_name
                        },
                        url: final_url,
                        index: e_idx + 1,
                    });
                }

                if !episodes.is_empty() {
                    roads.push(ChapterRoad {
                        name: road_name,
                        episodes,
                    });
                }
            }
        }
    }

    Ok(roads)
}

fn build_episode_page_url(
    episode_page: Option<&crate::kazumi::model::EpisodePageConfig>,
    source_id: &str,
    road_num: usize,
    ep_num: usize,
    ep_url: &str,
    base_url: &str,
) -> String {
    let Some(page) = episode_page else {
        return resolve_url(base_url, ep_url);
    };
    let mut template = page
        .url
        .replace("@source", source_id)
        .replace("@roadNumber", &road_num.to_string())
        .replace("@episodeNumber", &ep_num.to_string())
        .replace("@episodeUrl", ep_url);

    if !page.query.is_empty() {
        let mut parsed = match Url::parse(&template) {
            Ok(u) => u,
            Err(_) => return template,
        };
        {
            let mut pairs = parsed.query_pairs_mut();
            for (k, v) in &page.query {
                let raw = value_to_string(v)
                    .replace("@source", source_id)
                    .replace("@roadNumber", &road_num.to_string())
                    .replace("@episodeNumber", &ep_num.to_string())
                    .replace("@episodeUrl", ep_url);
                pairs.append_pair(k, &raw);
            }
        }
        template = parsed.to_string();
    }
    template
}

async fn execute_api_request(
    client: &Client,
    rule: &KazumiRule,
    req_cfg: &ApiRequestConfig,
    vars: &HashMap<String, String>,
) -> Result<Value, String> {
    let url_str = replace_vars(&req_cfg.url, vars);
    let mut parsed = Url::parse(&url_str).map_err(|e| format!("API URL 无效 ({url_str}): {e}"))?;

    if !req_cfg.query.is_empty() {
        let mut pairs = parsed.query_pairs_mut();
        for (k, v) in &req_cfg.query {
            let val = replace_vars(&value_to_string(v), vars);
            pairs.append_pair(k, &val);
        }
    }

    let method = Method::from_bytes(req_cfg.method.trim().to_ascii_uppercase().as_bytes())
        .unwrap_or(Method::GET);
    let headers = build_headers(rule, rule.effective_base_url(), Some(&req_cfg.headers));

    let mut builder = client.request(method.clone(), parsed).headers(headers);
    if method == Method::POST || method == Method::PUT {
        if let Some(body) = &req_cfg.body {
            let replaced = replace_vars_json(body, vars);
            if req_cfg.body_type.as_deref() == Some("form") {
                if let Value::Object(map) = replaced {
                    let form: Vec<(String, String)> = map
                        .into_iter()
                        .map(|(k, v)| (k, value_to_string(&v)))
                        .collect();
                    builder = builder.form(&form);
                }
            } else {
                builder = builder.json(&replaced);
            }
        }
    }

    let resp = builder
        .send()
        .await
        .map_err(|e| format!("API 请求失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("API HTTP {}", resp.status().as_u16()));
    }
    let text = resp.text().await.map_err(|e| format!("读取 API 响应失败: {e}"))?;
    // Some MacCMS endpoints return JSON with a BOM or leading whitespace.
    let clean = text.trim_start_matches('\u{feff}').trim();
    serde_json::from_str::<Value>(clean).map_err(|e| format!("JSON 解析失败: {e}"))
}

fn replace_vars(input: &str, vars: &HashMap<String, String>) -> String {
    let mut out = input.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("@{k}"), v);
    }
    out
}

fn replace_vars_json(val: &Value, vars: &HashMap<String, String>) -> Value {
    match val {
        Value::String(s) => Value::String(replace_vars(s, vars)),
        Value::Array(arr) => Value::Array(arr.iter().map(|v| replace_vars_json(v, vars)).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), replace_vars_json(v, vars)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub fn build_headers(
    rule: &KazumiRule,
    default_referer: &str,
    extra: Option<&HashMap<String, Value>>,
) -> HeaderMap {
    let mut headers = HeaderMap::new();
    let ua = if !rule.user_agent.trim().is_empty() {
        rule.user_agent.trim()
    } else {
        DEFAULT_UA
    };
    if let Ok(v) = HeaderValue::from_str(ua) {
        headers.insert(USER_AGENT, v);
    }
    let referer = if !rule.referer.trim().is_empty() {
        rule.referer.trim()
    } else {
        default_referer.trim()
    };
    if !referer.is_empty() {
        if let Ok(v) = HeaderValue::from_str(referer) {
            headers.insert(REFERER, v);
        }
    }
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("text/html,application/xhtml+xml,application/json,*/*;q=0.9"),
    );
    if let Some(map) = extra {
        for (k, v) in map {
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(&value_to_string(v)),
            ) {
                headers.insert(name, val);
            }
        }
    }
    headers
}

pub fn resolve_url(base: &str, href: &str) -> String {
    let h = href.trim();
    if h.is_empty() {
        return String::new();
    }
    if h.starts_with("http://") || h.starts_with("https://") {
        return h.to_string();
    }
    if h.starts_with("//") {
        return format!("https:{h}");
    }
    if let Ok(base_url) = Url::parse(base) {
        if let Ok(joined) = base_url.join(h) {
            return joined.to_string();
        }
    }
    h.to_string()
}

fn detect_anti_crawler(rule: &KazumiRule, doc: &Html, body: &str) -> bool {
    let Some(cfg) = rule.anti_crawler_config.as_ref() else {
        return false;
    };
    if !cfg.enabled || cfg.captcha_detect_value.trim().is_empty() {
        return false;
    }
    match cfg.captcha_detect_type {
        1 => !xpath::select_doc(doc, &cfg.captcha_detect_value).is_empty(),
        2 => body.contains(&cfg.captcha_detect_value),
        _ => false,
    }
}
