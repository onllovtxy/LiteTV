use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::sync::RwLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteItem {
    pub id: String,
    pub title: String,
    pub cover: Option<String>,
    pub subtitle: String,
    pub score: Option<f64>,
    pub bgm_id: Option<u64>,
    pub source_name: Option<String>,
    pub source_url: Option<String>,
    pub added_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: String,
    pub title: String,
    pub cover: Option<String>,
    pub bgm_id: Option<u64>,
    pub source_name: String,
    pub source_url: String,
    pub road_index: usize,
    pub episode_index: usize,
    pub episode_name: String,
    pub episode_url: String,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_true")]
    pub auto_next: bool,
    #[serde(default = "default_skip")]
    pub skip_intro_secs: u32,
    #[serde(default = "default_speed")]
    pub default_speed: f64,
    #[serde(default = "default_volume")]
    pub volume: f64,
    #[serde(default)]
    pub proxy_url: String,
    #[serde(default)]
    pub continue_dismissed_id: Option<String>,
    #[serde(default)]
    pub custom_repo_url: String,
    #[serde(default)]
    pub search_history: Vec<String>,
}

fn default_true() -> bool {
    true
}
fn default_skip() -> u32 {
    0
}
fn default_speed() -> f64 {
    1.0
}
fn default_volume() -> f64 {
    0.85
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            auto_next: true,
            skip_intro_secs: 0,
            default_speed: 1.0,
            volume: 0.85,
            proxy_url: String::new(),
            continue_dismissed_id: None,
            custom_repo_url: String::new(),
            search_history: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UserData {
    #[serde(default)]
    pub favorites: Vec<FavoriteItem>,
    #[serde(default)]
    pub history: Vec<HistoryItem>,
    #[serde(default)]
    pub settings: AppSettings,
}

pub struct PersistenceStore {
    file_path: PathBuf,
    data: RwLock<UserData>,
}

impl PersistenceStore {
    pub fn load(data_dir: &Path) -> Self {
        let file_path = data_dir.join("user_data.json");
        let data: UserData = std::fs::read_to_string(&file_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            file_path,
            data: RwLock::new(data),
        }
    }

    async fn persist(&self) -> Result<(), String> {
        let content = serde_json::to_string_pretty(&*self.data.read().await)
            .map_err(|e| e.to_string())?;
        let path = self.file_path.clone();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            if let Some(p) = path.parent() {
                std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            let tmp = path.with_extension("json.tmp");
            std::fs::write(&tmp, content).map_err(|e| e.to_string())?;
            std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn get_favorites(&self) -> Vec<FavoriteItem> {
        self.data.read().await.favorites.clone()
    }

    pub async fn toggle_favorite(&self, mut item: FavoriteItem) -> Result<bool, String> {
        let added = {
            let mut data = self.data.write().await;
            if let Some(pos) = data.favorites.iter().position(|f| f.id == item.id) {
                data.favorites.remove(pos);
                false
            } else {
                item.added_at = chrono::Utc::now().timestamp_millis();
                data.favorites.insert(0, item);
                true
            }
        };
        self.persist().await?;
        Ok(added)
    }

    pub async fn remove_favorite(&self, id: &str) -> Result<(), String> {
        self.data.write().await.favorites.retain(|f| f.id != id);
        self.persist().await
    }

    pub async fn get_history(&self) -> Vec<HistoryItem> {
        self.data.read().await.history.clone()
    }

    pub async fn upsert_history(&self, mut item: HistoryItem) -> Result<(), String> {
        item.updated_at = chrono::Utc::now().timestamp_millis();
        {
            let mut data = self.data.write().await;
            data.history.retain(|h| h.id != item.id);
            data.history.insert(0, item);
            data.history.truncate(200);
            if let Some(dismissed) = &data.settings.continue_dismissed_id {
                if dismissed == &data.history[0].id {
                    data.settings.continue_dismissed_id = None;
                }
            }
        }
        self.persist().await
    }

    pub async fn remove_history(&self, id: &str) -> Result<(), String> {
        self.data.write().await.history.retain(|h| h.id != id);
        self.persist().await
    }

    pub async fn clear_history(&self) -> Result<(), String> {
        self.data.write().await.history.clear();
        self.persist().await
    }

    pub async fn get_settings(&self) -> AppSettings {
        self.data.read().await.settings.clone()
    }

    pub async fn update_settings(&self, settings: AppSettings) -> Result<(), String> {
        self.data.write().await.settings = settings;
        self.persist().await
    }

    pub async fn push_search_history(&self, keyword: &str) -> Result<Vec<String>, String> {
        let kw = keyword.trim().to_string();
        let list = {
            let mut data = self.data.write().await;
            if !kw.is_empty() {
                data.settings.search_history.retain(|x| x != &kw);
                data.settings.search_history.insert(0, kw);
                data.settings.search_history.truncate(15);
            }
            data.settings.search_history.clone()
        };
        self.persist().await?;
        Ok(list)
    }

    pub async fn clear_search_history(&self) -> Result<(), String> {
        self.data.write().await.settings.search_history.clear();
        self.persist().await
    }
}
