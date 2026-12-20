use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct KazumiRule {
    #[serde(default)]
    pub api: String,
    #[serde(default = "default_type")]
    pub r#type: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub muli_sources: bool,
    #[serde(default)]
    pub use_webview: bool,
    #[serde(default = "default_true")]
    pub use_native_player: bool,
    #[serde(default)]
    pub use_post: bool,
    #[serde(default)]
    pub use_legacy_parser: bool,
    #[serde(default)]
    pub ad_blocker: bool,
    #[serde(default)]
    pub user_agent: String,
    #[serde(default, rename = "baseURL", alias = "baseUrl")]
    pub base_url: String,
    #[serde(default, rename = "searchURL", alias = "searchUrl")]
    pub search_url: String,
    #[serde(default)]
    pub search_list: String,
    #[serde(default)]
    pub search_name: String,
    #[serde(default)]
    pub search_result: String,
    #[serde(default)]
    pub chapter_roads: String,
    #[serde(default)]
    pub chapter_result: String,
    #[serde(default)]
    pub referer: String,
    #[serde(default)]
    pub search_mode: Option<String>,
    #[serde(default)]
    pub chapter_mode: Option<String>,
    #[serde(default)]
    pub search_api_config: Option<SearchApiConfig>,
    #[serde(default)]
    pub chapter_api_config: Option<ChapterApiConfig>,
    #[serde(default)]
    pub anti_crawler_config: Option<AntiCrawlerConfig>,
}

fn default_type() -> String {
    "anime".to_string()
}

fn default_true() -> bool {
    true
}

impl KazumiRule {
    pub fn effective_base_url(&self) -> &str {
        &self.base_url
    }

    pub fn effective_search_mode(&self) -> &str {
        match self.search_mode.as_deref() {
            Some("api") => "api",
            Some("xpath") => "xpath",
            _ if self.search_api_config.is_some() && self.search_url.is_empty() => "api",
            _ => "xpath",
        }
    }

    pub fn effective_chapter_mode(&self) -> &str {
        match self.chapter_mode.as_deref() {
            Some("api") => "api",
            Some("xpath") => "xpath",
            _ if self.chapter_api_config.is_some() && self.chapter_roads.is_empty() => "api",
            _ => "xpath",
        }
    }

    pub fn mode_label(&self) -> String {
        let sm = self.effective_search_mode();
        let cm = self.effective_chapter_mode();
        match (sm, cm) {
            ("api", "api") => "API".to_string(),
            ("xpath", "xpath") => "XPath".to_string(),
            _ => format!("混合 ({}/{})", sm.to_uppercase(), cm.to_uppercase()),
        }
    }

    /// Re-serialize into Kazumi-compatible JSON format.
    pub fn to_kazumi_json_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ApiRequestConfig {
    #[serde(default = "default_get")]
    pub method: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub headers: HashMap<String, serde_json::Value>,
    #[serde(default)]
    pub query: HashMap<String, serde_json::Value>,
    #[serde(default)]
    pub body_type: Option<String>,
    #[serde(default)]
    pub body: Option<serde_json::Value>,
}

fn default_get() -> String {
    "GET".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchApiConfig {
    pub request: ApiRequestConfig,
    #[serde(default)]
    pub list_path: String,
    #[serde(default)]
    pub name_path: String,
    #[serde(default)]
    pub source_path: String,
    #[serde(default)]
    pub source_template: Option<String>,
    #[serde(default)]
    pub cover_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EpisodePageConfig {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub query: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChapterApiConfig {
    pub request: ApiRequestConfig,
    #[serde(default)]
    pub format: String, // "delimited" or "nested"
    #[serde(default)]
    pub road_names_path: Option<String>,
    #[serde(default)]
    pub road_episodes_path: Option<String>,
    #[serde(default)]
    pub road_separator: Option<String>,
    #[serde(default)]
    pub episode_separator: Option<String>,
    #[serde(default)]
    pub field_separator: Option<String>,
    #[serde(default)]
    pub roads_path: Option<String>,
    #[serde(default)]
    pub road_name_path: Option<String>,
    #[serde(default)]
    pub episodes_path: Option<String>,
    #[serde(default)]
    pub episode_name_path: Option<String>,
    #[serde(default)]
    pub episode_url_path: Option<String>,
    #[serde(default)]
    pub episode_page: Option<EpisodePageConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AntiCrawlerConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub captcha_type: i32,
    #[serde(default)]
    pub captcha_image: String,
    #[serde(default)]
    pub captcha_input: String,
    #[serde(default)]
    pub captcha_button: String,
    #[serde(default)]
    pub captcha_detect_type: i32,
    #[serde(default)]
    pub captcha_detect_value: String,
    #[serde(default)]
    pub captcha_script: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoIndexEntry {
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default = "default_true")]
    pub use_native_player: bool,
    #[serde(default)]
    pub anti_crawler_enabled: bool,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub last_update: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedRule {
    pub rule: KazumiRule,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub origin: String, // "builtin" | "remote" | "custom"
    #[serde(default)]
    pub repo_url: Option<String>,
    #[serde(default)]
    pub last_latency_ms: Option<u64>,
    #[serde(default)]
    pub last_status: Option<String>, // "ok" | "error" | "captcha"
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub updated_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleSummary {
    pub name: String,
    pub version: String,
    pub api: String,
    pub mode: String,
    pub base_url: String,
    pub use_webview: bool,
    pub use_native_player: bool,
    pub ad_blocker: bool,
    pub anti_crawler_enabled: bool,
    pub enabled: bool,
    pub priority: i32,
    pub origin: String,
    pub last_latency_ms: Option<u64>,
    pub last_status: Option<String>,
    pub last_error: Option<String>,
    pub raw_json: String,
}

impl From<&ManagedRule> for RuleSummary {
    fn from(m: &ManagedRule) -> Self {
        Self {
            name: m.rule.name.clone(),
            version: m.rule.version.clone(),
            api: m.rule.api.clone(),
            mode: m.rule.mode_label(),
            base_url: m.rule.effective_base_url().to_string(),
            use_webview: m.rule.use_webview,
            use_native_player: m.rule.use_native_player,
            ad_blocker: m.rule.ad_blocker,
            anti_crawler_enabled: m
                .rule
                .anti_crawler_config
                .as_ref()
                .map(|c| c.enabled)
                .unwrap_or(false),
            enabled: m.enabled,
            priority: m.priority,
            origin: m.origin.clone(),
            last_latency_ms: m.last_latency_ms,
            last_status: m.last_status.clone(),
            last_error: m.last_error.clone(),
            raw_json: serde_json::to_string_pretty(&m.rule.to_kazumi_json_value())
                .unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSearchItem {
    pub rule_name: String,
    pub title: String,
    pub source_url: String,
    pub cover: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSearchResponse {
    pub rule_name: String,
    pub items: Vec<SourceSearchItem>,
    pub elapsed_ms: u64,
    pub error: Option<String>,
    pub captcha_required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeItem {
    pub name: String,
    pub url: String,
    pub index: usize,
    pub is_direct: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterRoad {
    pub name: String,
    pub episodes: Vec<EpisodeItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChaptersResponse {
    pub rule_name: String,
    pub source_url: String,
    pub roads: Vec<ChapterRoad>,
    pub referer: String,
    pub use_webview: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleProbeResult {
    pub name: String,
    pub ok: bool,
    pub latency_ms: u64,
    pub result_count: usize,
    pub status: String,
    pub error: Option<String>,
}
