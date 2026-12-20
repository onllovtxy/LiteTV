use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

const BGM_API: &str = "https://api.bgm.tv";
const BGM_UA: &str = "LiteTV/0.1.0 (https://github.com/onllovtxy/LiteTV)";
const LZIZY_API: &str = "https://lzizy.net/api.php/provide/vod/";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaCard {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub cover: Option<String>,
    pub score: Option<f64>,
    pub bgm_id: Option<u64>,
    pub source_name: Option<String>,
    pub source_url: Option<String>,
    pub air_date: Option<String>,
    pub weekday: Option<u8>,
    pub tag: Option<String>,
    pub summary: Option<String>,
    pub gradient_seed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BannerItem {
    pub id: String,
    pub tag: String,
    pub slogan: String,
    pub title: String,
    pub cover: Option<String>,
    pub bgm_id: Option<u64>,
    pub source_name: Option<String>,
    pub source_url: Option<String>,
    pub gradient: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeFeed {
    pub tab: String,
    pub banners: Vec<BannerItem>,
    pub hot: Vec<MediaCard>,
    pub recent: Vec<MediaCard>,
    pub recommended: Vec<MediaCard>,
    pub recent_title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarDay {
    pub weekday_id: u8,
    pub name_cn: String,
    pub name_en: String,
    pub items: Vec<MediaCard>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubjectDetail {
    pub id: String,
    pub title: String,
    pub original_name: String,
    pub summary: String,
    pub cover: Option<String>,
    pub score: Option<f64>,
    pub rank: Option<u32>,
    pub date: String,
    pub total_episodes: usize,
    pub tags: Vec<String>,
    pub bgm_id: Option<u64>,
}

struct CacheEntry<T> {
    data: T,
    expires_at: Instant,
}

pub struct CatalogService {
    home_cache: RwLock<HashMap<String, CacheEntry<HomeFeed>>>,
    calendar_cache: RwLock<Option<CacheEntry<Vec<CalendarDay>>>>,
}

impl CatalogService {
    pub fn new() -> Self {
        Self {
            home_cache: RwLock::new(HashMap::new()),
            calendar_cache: RwLock::new(None),
        }
    }

    pub async fn clear_cache(&self) {
        self.home_cache.write().await.clear();
        *self.calendar_cache.write().await = None;
    }

    pub async fn fetch_calendar(&self, client: &Client) -> Result<Vec<CalendarDay>, String> {
        if let Some(entry) = self.calendar_cache.read().await.as_ref() {
            if Instant::now() < entry.expires_at {
                return Ok(entry.data.clone());
            }
        }

        let resp = client
            .get(format!("{BGM_API}/calendar"))
            .header("User-Agent", BGM_UA)
            .send()
            .await
            .map_err(|e| format!("拉取新番时间表失败: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Bangumi HTTP {}", resp.status().as_u16()));
        }
        let val: Value = resp
            .json()
            .await
            .map_err(|e| format!("解析时间表失败: {e}"))?;

        let mut days = Vec::new();
        if let Some(arr) = val.as_array() {
            for day in arr {
                let wd = day.get("weekday");
                let weekday_id = wd
                    .and_then(|w| w.get("id"))
                    .and_then(|x| x.as_u64())
                    .unwrap_or(1) as u8;
                let name_cn = wd
                    .and_then(|w| w.get("cn"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let name_en = wd
                    .and_then(|w| w.get("en"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();

                let mut items = Vec::new();
                if let Some(list) = day.get("items").and_then(|x| x.as_array()) {
                    for (idx, item) in list.iter().enumerate() {
                        if let Some(card) = parse_bgm_calendar_item(item, weekday_id, idx) {
                            items.push(card);
                        }
                    }
                }
                items.sort_by(|a, b| {
                    b.score
                        .unwrap_or(0.0)
                        .partial_cmp(&a.score.unwrap_or(0.0))
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                days.push(CalendarDay {
                    weekday_id,
                    name_cn,
                    name_en,
                    items,
                });
            }
        }

        *self.calendar_cache.write().await = Some(CacheEntry {
            data: days.clone(),
            expires_at: Instant::now() + Duration::from_secs(1800),
        });
        Ok(days)
    }

    pub async fn fetch_home_feed(
        &self,
        client: &Client,
        tab: &str,
        shuffle: bool,
    ) -> Result<HomeFeed, String> {
        let key = tab.trim().to_string();
        if !shuffle {
            if let Some(entry) = self.home_cache.read().await.get(&key) {
                if Instant::now() < entry.expires_at {
                    return Ok(entry.data.clone());
                }
            }
        }

        let offset = if shuffle {
            ((chrono::Utc::now().timestamp_millis() / 7) % 80) as usize
        } else {
            0
        };

        let feed = match key.as_str() {
            "日漫" => self.build_tab_jp(client, offset).await,
            "国漫" => self.build_tab_cn(client, offset).await,
            "剧场" => self.build_tab_movie(client, offset).await,
            "美漫" => self.build_tab_west(client, offset).await,
            "特摄" => self.build_tab_toku(client, offset).await,
            _ => self.build_tab_recommend(client, offset).await,
        }?;

        if !shuffle {
            self.home_cache.write().await.insert(
                key,
                CacheEntry {
                    data: feed.clone(),
                    expires_at: Instant::now() + Duration::from_secs(600),
                },
            );
        }
        Ok(feed)
    }

    async fn build_tab_recommend(&self, client: &Client, offset: usize) -> Result<HomeFeed, String> {
        let (cn_hot, cal_res, rec_res) = tokio::join!(
            fetch_lzizy_category(client, 29, 1, 12),
            self.fetch_calendar(client),
            search_bgm(client, "", "rank", &["TV"], 18, offset)
        );

        let cn_cards = cn_hot.unwrap_or_default();
        let recent_cards = cal_res
            .map(|days| {
                let today_id = chrono::Local::now().format("%u").to_string().parse::<u8>().unwrap_or(1);
                let mut pool: Vec<MediaCard> = Vec::new();
                if let Some(today) = days.iter().find(|d| d.weekday_id == today_id) {
                    pool.extend(today.items.iter().cloned());
                }
                for d in &days {
                    if d.weekday_id != today_id {
                        pool.extend(d.items.iter().take(4).cloned());
                    }
                }
                pool.truncate(18);
                pool
            })
            .unwrap_or_default();
        let rec_cards = rec_res.unwrap_or_default();

        // Combine top CN donghua + trending calendar items for Hot list
        let mut hot = Vec::new();
        for item in cn_cards.iter().take(6) {
            hot.push(item.clone());
        }
        if hot.len() < 12 {
            for item in recent_cards.iter().take(12 - hot.len()) {
                hot.push(item.clone());
            }
        }

        let banners = build_banners(&hot, &recent_cards, "新番推荐");

        Ok(HomeFeed {
            tab: "推荐".to_string(),
            banners,
            hot,
            recent: recent_cards,
            recommended: rec_cards,
            recent_title: "近期更新日漫".to_string(),
        })
    }

    async fn build_tab_jp(&self, client: &Client, offset: usize) -> Result<HomeFeed, String> {
        let (hot_res, lz_res, rec_res) = tokio::join!(
            search_bgm(client, "", "heat", &["日本", "TV"], 12, 0),
            fetch_lzizy_category(client, 30, 1, 12),
            search_bgm(client, "", "rank", &["日本"], 12, offset)
        );
        let hot = hot_res.unwrap_or_default();
        let recent = lz_res.unwrap_or_default();
        let rec = rec_res.unwrap_or_default();
        let banners = build_banners(&hot, &recent, "日漫精选");
        Ok(HomeFeed {
            tab: "日漫".to_string(),
            banners,
            hot,
            recent,
            recommended: rec,
            recent_title: "最新更新日漫".to_string(),
        })
    }

    async fn build_tab_cn(&self, client: &Client, offset: usize) -> Result<HomeFeed, String> {
        let (lz_p1, lz_p2, bgm_cn) = tokio::join!(
            fetch_lzizy_category(client, 29, 1, 12),
            fetch_lzizy_category(client, 29, 2, 12),
            search_bgm(client, "", "heat", &["中国"], 12, offset)
        );
        let hot = lz_p1.unwrap_or_default();
        let recent = lz_p2.unwrap_or_default();
        let rec = bgm_cn.unwrap_or_default();
        let banners = build_banners(&hot, &rec, "国漫热播");
        Ok(HomeFeed {
            tab: "国漫".to_string(),
            banners,
            hot,
            recent,
            recommended: rec,
            recent_title: "国漫持续更新".to_string(),
        })
    }

    async fn build_tab_movie(&self, client: &Client, offset: usize) -> Result<HomeFeed, String> {
        let (bgm_hot, lz_movie, bgm_rec) = tokio::join!(
            search_bgm(client, "", "heat", &["剧场版"], 12, 0),
            fetch_lzizy_category(client, 49, 1, 12),
            search_bgm(client, "", "rank", &["剧场版"], 12, offset)
        );
        let hot = bgm_hot.unwrap_or_default();
        let recent = lz_movie.unwrap_or_default();
        let rec = bgm_rec.unwrap_or_default();
        let banners = build_banners(&hot, &recent, "剧场版");
        Ok(HomeFeed {
            tab: "剧场".to_string(),
            banners,
            hot,
            recent,
            recommended: rec,
            recent_title: "最新动画电影".to_string(),
        })
    }

    async fn build_tab_west(&self, client: &Client, offset: usize) -> Result<HomeFeed, String> {
        let (lz_p1, bgm_hot, bgm_rec) = tokio::join!(
            fetch_lzizy_category(client, 31, 1, 12),
            search_bgm(client, "", "heat", &["欧美"], 12, 0),
            search_bgm(client, "", "rank", &["欧美"], 12, offset)
        );
        let recent = lz_p1.unwrap_or_default();
        let hot = if !recent.is_empty() {
            recent.clone()
        } else {
            bgm_hot.unwrap_or_default()
        };
        let rec = bgm_rec.unwrap_or_default();
        let banners = build_banners(&hot, &rec, "欧美动画");
        Ok(HomeFeed {
            tab: "美漫".to_string(),
            banners,
            hot,
            recent,
            recommended: rec,
            recent_title: "近期更新美漫".to_string(),
        })
    }

    async fn build_tab_toku(&self, client: &Client, offset: usize) -> Result<HomeFeed, String> {
        let (bgm_toku, bgm_kr, lz_kr) = tokio::join!(
            search_bgm_type(client, "特摄", "heat", &[], &[6, 2], 12, 0),
            search_bgm_type(client, "假面骑士", "heat", &[], &[6, 2], 12, offset),
            fetch_lzizy_keyword(client, "假面骑士")
        );
        let hot = bgm_toku.unwrap_or_default();
        let recent = lz_kr.unwrap_or_default();
        let rec = bgm_kr.unwrap_or_default();
        let banners = build_banners(&hot, &rec, "特摄专区");
        Ok(HomeFeed {
            tab: "特摄".to_string(),
            banners,
            hot,
            recent,
            recommended: rec,
            recent_title: "特摄更新资源".to_string(),
        })
    }

    pub async fn search_bangumi(
        &self,
        client: &Client,
        keyword: &str,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<MediaCard>, String> {
        search_bgm(client, keyword, "match", &[], limit, offset).await
    }

    pub async fn fetch_subject_detail(
        &self,
        client: &Client,
        bgm_id: u64,
    ) -> Result<SubjectDetail, String> {
        let resp = client
            .get(format!("{BGM_API}/v0/subjects/{bgm_id}"))
            .header("User-Agent", BGM_UA)
            .send()
            .await
            .map_err(|e| format!("拉取番剧详情失败: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Bangumi HTTP {}", resp.status().as_u16()));
        }
        let v: Value = resp.json().await.map_err(|e| e.to_string())?;
        let name_cn = v
            .get("name_cn")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty());
        let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("");
        let title = name_cn.unwrap_or(name).to_string();
        let cover = extract_bgm_cover(&v);
        let score = v
            .get("rating")
            .and_then(|r| r.get("score"))
            .and_then(|s| s.as_f64())
            .filter(|s| *s > 0.0);
        let rank = v
            .get("rating")
            .and_then(|r| r.get("rank"))
            .and_then(|s| s.as_u64())
            .filter(|r| *r > 0)
            .map(|r| r as u32);
        let summary = v
            .get("summary")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let date = v
            .get("date")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let total_episodes = v
            .get("total_episodes")
            .or_else(|| v.get("eps"))
            .and_then(|x| x.as_u64())
            .unwrap_or(0) as usize;
        let tags = v
            .get("tags")
            .and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| t.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                    .take(8)
                    .collect()
            })
            .unwrap_or_default();

        Ok(SubjectDetail {
            id: format!("bgm:{bgm_id}"),
            title,
            original_name: name.to_string(),
            summary,
            cover,
            score,
            rank,
            date,
            total_episodes,
            tags,
            bgm_id: Some(bgm_id),
        })
    }
}

async fn search_bgm(
    client: &Client,
    keyword: &str,
    sort: &str,
    tags: &[&str],
    limit: usize,
    offset: usize,
) -> Result<Vec<MediaCard>, String> {
    search_bgm_type(client, keyword, sort, tags, &[2], limit, offset).await
}

async fn search_bgm_type(
    client: &Client,
    keyword: &str,
    sort: &str,
    tags: &[&str],
    types: &[u64],
    limit: usize,
    offset: usize,
) -> Result<Vec<MediaCard>, String> {
    let mut filter = serde_json::Map::new();
    filter.insert("type".to_string(), json!(types));
    if !tags.is_empty() {
        filter.insert("tag".to_string(), json!(tags));
    }
    if sort == "rank" {
        filter.insert("rank".to_string(), json!([">0"]));
    }
    let body = json!({
        "keyword": keyword,
        "sort": sort,
        "filter": filter
    });

    let url = format!("{BGM_API}/v0/search/subjects?limit={limit}&offset={offset}");
    let resp = client
        .post(&url)
        .header("User-Agent", BGM_UA)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Bangumi 搜索失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Bangumi HTTP {}", resp.status().as_u16()));
    }
    let json: Value = resp.json().await.map_err(|e| e.to_string())?;
    let mut cards = Vec::new();
    if let Some(arr) = json.get("data").and_then(|x| x.as_array()) {
        for (idx, item) in arr.iter().enumerate() {
            if let Some(card) = parse_bgm_search_item(item, idx) {
                cards.push(card);
            }
        }
    }
    Ok(cards)
}

async fn fetch_lzizy_category(
    client: &Client,
    type_id: u32,
    page: u32,
    limit: usize,
) -> Result<Vec<MediaCard>, String> {
    let url = format!("{LZIZY_API}?ac=detail&t={type_id}&pg={page}");
    fetch_lzizy_url(client, &url, limit).await
}

async fn fetch_lzizy_keyword(client: &Client, keyword: &str) -> Result<Vec<MediaCard>, String> {
    let enc = percent_encoding::utf8_percent_encode(keyword, percent_encoding::NON_ALPHANUMERIC);
    let url = format!("{LZIZY_API}?ac=detail&wd={enc}");
    fetch_lzizy_url(client, &url, 12).await
}

async fn fetch_lzizy_url(client: &Client, url: &str, limit: usize) -> Result<Vec<MediaCard>, String> {
    let resp = client
        .get(url)
        .header("Accept", "application/json")
        .header("Referer", "https://lzizy.net/")
        .send()
        .await
        .map_err(|e| format!("资源站拉取失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("lzizy HTTP {}", resp.status().as_u16()));
    }
    let text = resp.text().await.map_err(|e| e.to_string())?;
    let clean = text.trim_start_matches('\u{feff}').trim();
    let v: Value = serde_json::from_str(clean).map_err(|e| e.to_string())?;

    let mut cards = Vec::new();
    if let Some(list) = v.get("list").and_then(|x| x.as_array()) {
        for (idx, item) in list.iter().take(limit).enumerate() {
            let vod_id = item
                .get("vod_id")
                .map(|x| x.to_string().trim_matches('"').to_string())
                .unwrap_or_default();
            let title = item
                .get("vod_name")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if vod_id.is_empty() || title.is_empty() {
                continue;
            }
            let remarks = item
                .get("vod_remarks")
                .and_then(|x| x.as_str())
                .unwrap_or("连载中")
                .trim()
                .to_string();
            let cover = item
                .get("vod_pic")
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty())
                .map(upgrade_https);
            let score = item
                .get("vod_score")
                .and_then(|x| x.as_str())
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|s| *s > 0.0);
            let summary = item
                .get("vod_blurb")
                .and_then(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());

            cards.push(MediaCard {
                id: format!("lzizy:{vod_id}"),
                title,
                subtitle: if remarks.is_empty() {
                    "直连片源".to_string()
                } else {
                    remarks
                },
                cover,
                score,
                bgm_id: None,
                source_name: Some("lzizy".to_string()),
                source_url: Some(vod_id),
                air_date: item
                    .get("vod_year")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string()),
                weekday: None,
                tag: item
                    .get("type_name")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string()),
                summary,
                gradient_seed: idx,
            });
        }
    }
    Ok(cards)
}

fn parse_bgm_calendar_item(item: &Value, weekday_id: u8, idx: usize) -> Option<MediaCard> {
    let id = item.get("id")?.as_u64()?;
    let name_cn = item
        .get("name_cn")
        .and_then(|x| x.as_str())
        .filter(|s| !s.trim().is_empty());
    let name = item.get("name").and_then(|x| x.as_str()).unwrap_or("");
    let title = name_cn.unwrap_or(name).trim().to_string();
    if title.is_empty() {
        return None;
    }
    let score = item
        .get("rating")
        .and_then(|r| r.get("score"))
        .and_then(|s| s.as_f64())
        .filter(|s| *s > 0.0);
    let air_date = item
        .get("air_date")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());
    let subtitle = match (score, weekday_id) {
        (Some(s), _) => format!("{s:.1} 分 · {}", weekday_label(weekday_id)),
        (None, w) => format!("{} 更新", weekday_label(w)),
    };

    Some(MediaCard {
        id: format!("bgm:{id}"),
        title,
        subtitle,
        cover: extract_bgm_cover(item),
        score,
        bgm_id: Some(id),
        source_name: None,
        source_url: None,
        air_date,
        weekday: Some(weekday_id),
        tag: None,
        summary: item
            .get("summary")
            .and_then(|x| x.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.to_string()),
        gradient_seed: idx + weekday_id as usize,
    })
}

fn parse_bgm_search_item(item: &Value, idx: usize) -> Option<MediaCard> {
    let id = item.get("id")?.as_u64()?;
    let name_cn = item
        .get("name_cn")
        .and_then(|x| x.as_str())
        .filter(|s| !s.trim().is_empty());
    let name = item.get("name").and_then(|x| x.as_str()).unwrap_or("");
    let title = name_cn.unwrap_or(name).trim().to_string();
    if title.is_empty() {
        return None;
    }
    let score = item
        .get("rating")
        .and_then(|r| r.get("score"))
        .and_then(|s| s.as_f64())
        .filter(|s| *s > 0.0);
    let date = item
        .get("date")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());
    let subtitle = match score {
        Some(s) => format!("{s:.1} 分"),
        None => date.clone().unwrap_or_else(|| "动画".to_string()),
    };

    Some(MediaCard {
        id: format!("bgm:{id}"),
        title,
        subtitle,
        cover: extract_bgm_cover(item),
        score,
        bgm_id: Some(id),
        source_name: None,
        source_url: None,
        air_date: date,
        weekday: None,
        tag: item
            .get("platform")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string()),
        summary: item
            .get("summary")
            .and_then(|x| x.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.to_string()),
        gradient_seed: idx,
    })
}

fn extract_bgm_cover(item: &Value) -> Option<String> {
    item.get("images")
        .and_then(|imgs| {
            imgs.get("large")
                .or_else(|| imgs.get("common"))
                .or_else(|| imgs.get("medium"))
        })
        .or_else(|| item.get("image"))
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(upgrade_https)
}

fn upgrade_https(u: &str) -> String {
    if let Some(rest) = u.strip_prefix("http://") {
        format!("https://{rest}")
    } else {
        u.to_string()
    }
}

fn weekday_label(id: u8) -> &'static str {
    match id {
        1 => "周一",
        2 => "周二",
        3 => "周三",
        4 => "周四",
        5 => "周五",
        6 => "周六",
        7 => "周日",
        _ => "每周",
    }
}

const BANNER_GRADIENTS: &[&str] = &[
    "linear-gradient(120deg,#3b2d6b,#8e44ad 55%,#e77fa2)",
    "linear-gradient(120deg,#0f2a4a,#1463a8 55%,#37b6ce)",
    "linear-gradient(120deg,#4a1408,#b03a12 55%,#e8873a)",
    "linear-gradient(120deg,#123a3a,#1b7a78 55%,#37c7a2)",
    "linear-gradient(120deg,#2c1e4a,#5a3fa0 55%,#7ca6f5)",
];

fn build_banners(primary: &[MediaCard], secondary: &[MediaCard], default_tag: &str) -> Vec<BannerItem> {
    let mut picked: Vec<&MediaCard> = Vec::new();
    for c in primary.iter().take(3) {
        if !picked.iter().any(|x| x.title == c.title) {
            picked.push(c);
        }
    }
    for c in secondary {
        if picked.len() >= 5 {
            break;
        }
        if !picked.iter().any(|x| x.title == c.title) {
            picked.push(c);
        }
    }
    if picked.len() < 5 {
        for c in primary {
            if picked.len() >= 5 {
                break;
            }
            if !picked.iter().any(|x| x.title == c.title) {
                picked.push(c);
            }
        }
    }

    picked
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let slogan = match c.summary.as_deref() {
                Some(s) if !s.trim().is_empty() => {
                    let clean: String = s
                        .replace('\n', " ")
                        .replace('\r', " ")
                        .trim()
                        .chars()
                        .take(36)
                        .collect();
                    format!("{} · {}", c.title, clean)
                }
                _ => format!("{} · {}", c.title, c.subtitle),
            };
            BannerItem {
                id: c.id.clone(),
                tag: c.tag.clone().unwrap_or_else(|| default_tag.to_string()),
                slogan,
                title: c.title.clone(),
                cover: c.cover.clone(),
                bgm_id: c.bgm_id,
                source_name: c.source_name.clone(),
                source_url: c.source_url.clone(),
                gradient: BANNER_GRADIENTS[i % BANNER_GRADIENTS.len()].to_string(),
            }
        })
        .collect()
}
