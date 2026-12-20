use crate::kazumi::model::{KazumiRule, ManagedRule, RepoIndexEntry, RuleSummary};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tokio::sync::RwLock;

pub const DEFAULT_KAZUMI_REPO: &str =
    "https://raw.githubusercontent.com/Predidit/KazumiRules/main/";

const BUILTIN_RULES: &[(&str, &str)] = &[
    ("lzizy", include_str!("../../resources/kazumi_rules/lzizy.json")),
    ("AGE", include_str!("../../resources/kazumi_rules/AGE.json")),
    ("DM84", include_str!("../../resources/kazumi_rules/DM84.json")),
    (
        "giriGiriLove",
        include_str!("../../resources/kazumi_rules/giriGiriLove.json"),
    ),
    (
        "Fantuan",
        include_str!("../../resources/kazumi_rules/Fantuan.json"),
    ),
    ("blbl", include_str!("../../resources/kazumi_rules/blbl.json")),
    ("cyfz", include_str!("../../resources/kazumi_rules/cyfz.json")),
    (
        "dalvdm",
        include_str!("../../resources/kazumi_rules/dalvdm.json"),
    ),
    (
        "mgnacg",
        include_str!("../../resources/kazumi_rules/mgnacg.json"),
    ),
    (
        "moonci",
        include_str!("../../resources/kazumi_rules/moonci.json"),
    ),
    (
        "zakoway",
        include_str!("../../resources/kazumi_rules/zakoway.json"),
    ),
    ("xzh", include_str!("../../resources/kazumi_rules/xzh.json")),
    (
        "7sefun",
        include_str!("../../resources/kazumi_rules/7sefun.json"),
    ),
    ("LMM", include_str!("../../resources/kazumi_rules/LMM.json")),
    (
        "mutefun",
        include_str!("../../resources/kazumi_rules/mutefun.json"),
    ),
];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RulesFile {
    rules: Vec<ManagedRule>,
    repos: Vec<String>,
    last_sync_at: Option<i64>,
}

pub struct RuleStore {
    file_path: PathBuf,
    state: RwLock<RulesFile>,
}

impl RuleStore {
    pub fn load_or_seed(data_dir: &Path) -> Self {
        let file_path = data_dir.join("kazumi_rules.json");
        let loaded = std::fs::read_to_string(&file_path)
            .ok()
            .and_then(|s| serde_json::from_str::<RulesFile>(&s).ok());

        let mut state = match loaded {
            Some(mut rf) if !rf.rules.is_empty() => {
                if rf.repos.is_empty() {
                    rf.repos.push(DEFAULT_KAZUMI_REPO.to_string());
                }
                // Ensure newly added builtin rules exist without overwriting user toggles.
                for (idx, (_, raw)) in BUILTIN_RULES.iter().enumerate() {
                    if let Ok(rule) = serde_json::from_str::<KazumiRule>(raw) {
                        if !rf.rules.iter().any(|r| r.rule.name == rule.name) {
                            rf.rules.push(ManagedRule {
                                enabled: !rule
                                    .anti_crawler_config
                                    .as_ref()
                                    .is_some_and(|c| c.enabled),
                                priority: idx as i32,
                                origin: "builtin".to_string(),
                                repo_url: Some(DEFAULT_KAZUMI_REPO.to_string()),
                                last_latency_ms: None,
                                last_status: None,
                                last_error: None,
                                updated_at: Some(chrono::Utc::now().timestamp_millis()),
                                rule,
                            });
                        }
                    }
                }
                rf
            }
            _ => {
                let mut rules = Vec::new();
                for (idx, (_, raw)) in BUILTIN_RULES.iter().enumerate() {
                    if let Ok(rule) = serde_json::from_str::<KazumiRule>(raw) {
                        let anti_enabled = rule
                            .anti_crawler_config
                            .as_ref()
                            .is_some_and(|c| c.enabled);
                        rules.push(ManagedRule {
                            enabled: !anti_enabled,
                            priority: idx as i32,
                            origin: "builtin".to_string(),
                            repo_url: Some(DEFAULT_KAZUMI_REPO.to_string()),
                            last_latency_ms: None,
                            last_status: None,
                            last_error: None,
                            updated_at: Some(chrono::Utc::now().timestamp_millis()),
                            rule,
                        });
                    }
                }
                RulesFile {
                    rules,
                    repos: vec![DEFAULT_KAZUMI_REPO.to_string()],
                    last_sync_at: None,
                }
            }
        };

        state.rules.sort_by_key(|r| (r.priority, r.rule.name.clone()));
        let store = Self {
            file_path,
            state: RwLock::new(state),
        };
        let _ = store.save_blocking();
        store
    }

    fn save_blocking(&self) -> Result<(), String> {
        let state = self
            .state
            .try_read()
            .map_err(|e| format!("rule lock error: {e}"))?;
        if let Some(parent) = self.file_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let tmp = self.file_path.with_extension("json.tmp");
        let content = serde_json::to_string_pretty(&*state).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, content).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.file_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    async fn persist(&self) -> Result<(), String> {
        let state = self.state.read().await;
        let content = serde_json::to_string_pretty(&*state).map_err(|e| e.to_string())?;
        drop(state);

        let path = self.file_path.clone();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let tmp = path.with_extension("json.tmp");
            std::fs::write(&tmp, content).map_err(|e| e.to_string())?;
            std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn list_summaries(&self) -> Vec<RuleSummary> {
        let state = self.state.read().await;
        let mut items: Vec<_> = state.rules.iter().collect();
        items.sort_by_key(|r| (r.priority, r.rule.name.clone()));
        items.into_iter().map(RuleSummary::from).collect()
    }

    pub async fn list_enabled(&self) -> Vec<ManagedRule> {
        let state = self.state.read().await;
        let mut items: Vec<_> = state.rules.iter().filter(|r| r.enabled).cloned().collect();
        items.sort_by_key(|r| (r.priority, r.rule.name.clone()));
        items
    }

    pub async fn get_rule(&self, name: &str) -> Option<ManagedRule> {
        let state = self.state.read().await;
        state.rules.iter().find(|r| r.rule.name == name).cloned()
    }

    pub async fn get_repos(&self) -> (Vec<String>, Option<i64>) {
        let state = self.state.read().await;
        (state.repos.clone(), state.last_sync_at)
    }

    pub async fn set_enabled(&self, name: &str, enabled: bool) -> Result<(), String> {
        {
            let mut state = self.state.write().await;
            let rule = state
                .rules
                .iter_mut()
                .find(|r| r.rule.name == name)
                .ok_or_else(|| format!("未找到源规则: {name}"))?;
            rule.enabled = enabled;
        }
        self.persist().await
    }

    pub async fn record_status(
        &self,
        name: &str,
        latency_ms: u64,
        status: &str,
        error: Option<String>,
    ) {
        {
            let mut state = self.state.write().await;
            if let Some(rule) = state.rules.iter_mut().find(|r| r.rule.name == name) {
                rule.last_latency_ms = Some(latency_ms);
                rule.last_status = Some(status.to_string());
                rule.last_error = error;
            }
        }
        let _ = self.persist().await;
    }

    pub async fn move_priority(&self, name: &str, delta: i32) -> Result<(), String> {
        {
            let mut state = self.state.write().await;
            state.rules.sort_by_key(|r| (r.priority, r.rule.name.clone()));
            let Some(pos) = state.rules.iter().position(|r| r.rule.name == name) else {
                return Err(format!("未找到源规则: {name}"));
            };
            let new_pos = (pos as i32 + delta).clamp(0, state.rules.len() as i32 - 1) as usize;
            let item = state.rules.remove(pos);
            state.rules.insert(new_pos, item);
            for (idx, r) in state.rules.iter_mut().enumerate() {
                r.priority = idx as i32;
            }
        }
        self.persist().await
    }

    pub async fn import_json(&self, raw_json: &str) -> Result<RuleSummary, String> {
        let trimmed = raw_json.trim();
        let decoded = if let Some(b64) = trimmed.strip_prefix("kazumi://") {
            use base64::{engine::general_purpose, Engine as _};
            let bytes = general_purpose::STANDARD
                .decode(b64.trim())
                .or_else(|_| general_purpose::URL_SAFE_NO_PAD.decode(b64.trim()))
                .map_err(|e| format!("无法解码 kazumi:// 链接: {e}"))?;
            String::from_utf8(bytes).map_err(|e| format!("规则编码无效: {e}"))?
        } else {
            trimmed.to_string()
        };

        let rule: KazumiRule =
            serde_json::from_str(&decoded).map_err(|e| format!("JSON 格式不符合 Kazumi 规范: {e}"))?;
        if rule.name.trim().is_empty() {
            return Err("规则缺少 name 字段".to_string());
        }

        let summary = {
            let mut state = self.state.write().await;
            if let Some(existing) = state.rules.iter_mut().find(|r| r.rule.name == rule.name) {
                existing.rule = rule;
                existing.origin = "custom".to_string();
                existing.updated_at = Some(chrono::Utc::now().timestamp_millis());
                existing.enabled = true;
                RuleSummary::from(&*existing)
            } else {
                let prio = state.rules.len() as i32;
                let managed = ManagedRule {
                    rule,
                    enabled: true,
                    priority: prio,
                    origin: "custom".to_string(),
                    repo_url: None,
                    last_latency_ms: None,
                    last_status: None,
                    last_error: None,
                    updated_at: Some(chrono::Utc::now().timestamp_millis()),
                };
                let s = RuleSummary::from(&managed);
                state.rules.push(managed);
                s
            }
        };
        self.persist().await?;
        Ok(summary)
    }

    pub async fn delete_rule(&self, name: &str) -> Result<(), String> {
        {
            let mut state = self.state.write().await;
            let before = state.rules.len();
            state.rules.retain(|r| r.rule.name != name);
            if state.rules.len() == before {
                return Err(format!("未找到源规则: {name}"));
            }
            for (idx, r) in state.rules.iter_mut().enumerate() {
                r.priority = idx as i32;
            }
        }
        self.persist().await
    }

    pub async fn reset_builtins(&self) -> Result<usize, String> {
        let mut count = 0;
        {
            let mut state = self.state.write().await;
            for (idx, (_, raw)) in BUILTIN_RULES.iter().enumerate() {
                if let Ok(rule) = serde_json::from_str::<KazumiRule>(raw) {
                    count += 1;
                    if let Some(existing) =
                        state.rules.iter_mut().find(|r| r.rule.name == rule.name)
                    {
                        existing.rule = rule;
                        existing.origin = "builtin".to_string();
                        existing.updated_at = Some(chrono::Utc::now().timestamp_millis());
                    } else {
                        state.rules.push(ManagedRule {
                            enabled: !rule
                                .anti_crawler_config
                                .as_ref()
                                .is_some_and(|c| c.enabled),
                            priority: idx as i32,
                            origin: "builtin".to_string(),
                            repo_url: Some(DEFAULT_KAZUMI_REPO.to_string()),
                            last_latency_ms: None,
                            last_status: None,
                            last_error: None,
                            updated_at: Some(chrono::Utc::now().timestamp_millis()),
                            rule,
                        });
                    }
                }
            }
        }
        self.persist().await?;
        Ok(count)
    }

    pub async fn sync_repo(
        &self,
        client: &Client,
        repo_url: Option<String>,
    ) -> Result<(usize, usize, Vec<String>), String> {
        let base_input = repo_url.unwrap_or_else(|| DEFAULT_KAZUMI_REPO.to_string());
        let normalized = normalize_repo_base(&base_input);
        let index_url = format!("{normalized}index.json");

        let index_resp = client
            .get(&index_url)
            .send()
            .await
            .map_err(|e| format!("拉取规则索引失败 ({index_url}): {e}"))?;
        if !index_resp.status().is_success() {
            return Err(format!(
                "规则索引响应异常: HTTP {}",
                index_resp.status().as_u16()
            ));
        }

        let entries: Vec<RepoIndexEntry> = index_resp
            .json()
            .await
            .map_err(|e| format!("解析 index.json 失败: {e}"))?;

        let mut added = 0usize;
        let mut updated = 0usize;
        let mut errors = Vec::new();

        // Fetch individual rules concurrently with limited parallelism.
        let fetches = futures_util::future::join_all(entries.iter().map(|entry| {
            let client = client.clone();
            let url = format!("{normalized}{}.json", entry.name);
            let name = entry.name.clone();
            async move {
                match client.get(&url).send().await {
                    Ok(resp) if resp.status().is_success() => match resp.text().await {
                        Ok(txt) => match serde_json::from_str::<KazumiRule>(&txt) {
                            Ok(rule) => Ok((name, rule)),
                            Err(e) => Err(format!("{name}: JSON 解析失败 ({e})")),
                        },
                        Err(e) => Err(format!("{name}: 读取失败 ({e})")),
                    },
                    Ok(resp) => Err(format!("{name}: HTTP {}", resp.status().as_u16())),
                    Err(e) => Err(format!("{name}: 请求失败 ({e})")),
                }
            }
        }))
        .await;

        let mut fetched_map: HashMap<String, KazumiRule> = HashMap::new();
        for res in fetches {
            match res {
                Ok((name, rule)) => {
                    fetched_map.insert(name, rule);
                }
                Err(e) => errors.push(e),
            }
        }

        if fetched_map.is_empty() {
            return Err(format!(
                "未成功同步到任何规则: {}",
                errors.join("; ")
            ));
        }

        {
            let mut state = self.state.write().await;
            if !state.repos.contains(&normalized) {
                state.repos.push(normalized.clone());
            }
            let now = chrono::Utc::now().timestamp_millis();
            for (name, rule) in fetched_map {
                if let Some(existing) = state.rules.iter_mut().find(|r| r.rule.name == name) {
                    if existing.origin != "custom" {
                        existing.rule = rule;
                        existing.origin = "remote".to_string();
                        existing.repo_url = Some(normalized.clone());
                        existing.updated_at = Some(now);
                        updated += 1;
                    }
                } else {
                    let prio = state.rules.len() as i32;
                    let anti_enabled = rule
                        .anti_crawler_config
                        .as_ref()
                        .is_some_and(|c| c.enabled);
                    state.rules.push(ManagedRule {
                        enabled: !anti_enabled,
                        priority: prio,
                        origin: "remote".to_string(),
                        repo_url: Some(normalized.clone()),
                        last_latency_ms: None,
                        last_status: None,
                        last_error: None,
                        updated_at: Some(now),
                        rule,
                    });
                    added += 1;
                }
            }
            state.last_sync_at = Some(now);
        }

        self.persist().await?;
        Ok((added, updated, errors))
    }
}

fn normalize_repo_base(input: &str) -> String {
    let trimmed = input.trim();
    if let Some(stripped) = trimmed.strip_suffix("index.json") {
        if stripped.ends_with('/') {
            stripped.to_string()
        } else {
            format!("{stripped}/")
        }
    } else if trimmed.ends_with('/') {
        trimmed.to_string()
    } else {
        format!("{trimmed}/")
    }
}
