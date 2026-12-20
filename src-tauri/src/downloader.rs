use crate::kazumi::engine::DEFAULT_UA;
use reqwest::header::{REFERER, USER_AGENT};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::sync::{watch, RwLock};
use url::Url;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTask {
    pub id: String,
    pub anime_id: String,
    pub anime_title: String,
    pub episode_name: String,
    pub source_name: String,
    pub cover: Option<String>,
    pub stream_url: String,
    pub referer: String,
    pub file_path: String,
    pub status: String, // "queued" | "downloading" | "done" | "error" | "canceled"
    pub progress: f64,  // 0.0 - 100.0
    pub downloaded_bytes: u64,
    pub total_segments: usize,
    pub done_segments: usize,
    pub speed_bps: u64,
    pub error: Option<String>,
    pub created_at: i64,
}

pub struct DownloadManager {
    file_path: PathBuf,
    output_dir: PathBuf,
    tasks: Arc<RwLock<Vec<DownloadTask>>>,
    cancels: Arc<RwLock<HashMap<String, watch::Sender<bool>>>>,
}

impl DownloadManager {
    pub fn load(data_dir: &Path) -> Self {
        let file_path = data_dir.join("downloads.json");
        let output_dir = data_dir.join("downloads");
        let _ = std::fs::create_dir_all(&output_dir);

        let mut tasks: Vec<DownloadTask> = std::fs::read_to_string(&file_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        // Any previously in-flight task after restart is marked canceled/incomplete.
        for t in &mut tasks {
            if t.status == "downloading" || t.status == "queued" {
                t.status = "canceled".to_string();
                t.speed_bps = 0;
            }
        }

        Self {
            file_path,
            output_dir,
            tasks: Arc::new(RwLock::new(tasks)),
            cancels: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn output_dir(&self) -> &Path {
        &self.output_dir
    }

    pub async fn list(&self) -> Vec<DownloadTask> {
        self.tasks.read().await.clone()
    }

    pub async fn get(&self, id: &str) -> Option<DownloadTask> {
        self.tasks.read().await.iter().find(|t| t.id == id).cloned()
    }

    async fn persist(&self) {
        let data = serde_json::to_string_pretty(&*self.tasks.read().await).unwrap_or_default();
        let path = self.file_path.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Some(p) = path.parent() {
                let _ = std::fs::create_dir_all(p);
            }
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, data).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        })
        .await;
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn enqueue(
        self: &Arc<Self>,
        client: Client,
        anime_id: String,
        anime_title: String,
        episode_name: String,
        source_name: String,
        cover: Option<String>,
        stream_url: String,
        referer: String,
    ) -> Result<DownloadTask, String> {
        let id = Uuid::new_v4().to_string();
        let is_hls = stream_url.to_ascii_lowercase().contains(".m3u8");
        let ext = if is_hls { "ts" } else { "mp4" };
        let safe_title = sanitize_filename(&anime_title);
        let safe_ep = sanitize_filename(&episode_name);
        let filename = format!("{safe_title}_{safe_ep}_{}.{}", &id[..6], ext);
        let file_path = self.output_dir.join(filename);

        let task = DownloadTask {
            id: id.clone(),
            anime_id,
            anime_title,
            episode_name,
            source_name,
            cover,
            stream_url: stream_url.clone(),
            referer: referer.clone(),
            file_path: file_path.to_string_lossy().to_string(),
            status: "downloading".to_string(),
            progress: 0.0,
            downloaded_bytes: 0,
            total_segments: 0,
            done_segments: 0,
            speed_bps: 0,
            error: None,
            created_at: chrono::Utc::now().timestamp_millis(),
        };

        self.tasks.write().await.insert(0, task.clone());
        let (cancel_tx, cancel_rx) = watch::channel(false);
        self.cancels.write().await.insert(id.clone(), cancel_tx);
        self.persist().await;

        let manager = self.clone();
        tokio::spawn(async move {
            let res = if is_hls {
                download_hls(&manager, &id, &client, &stream_url, &referer, &file_path, cancel_rx).await
            } else {
                download_direct(&manager, &id, &client, &stream_url, &referer, &file_path, cancel_rx)
                    .await
            };

            manager.cancels.write().await.remove(&id);
            {
                let mut tasks = manager.tasks.write().await;
                if let Some(t) = tasks.iter_mut().find(|x| x.id == id) {
                    t.speed_bps = 0;
                    match res {
                        Ok(()) => {
                            t.status = "done".to_string();
                            t.progress = 100.0;
                        }
                        Err(err) if err == "canceled" => {
                            t.status = "canceled".to_string();
                        }
                        Err(err) => {
                            t.status = "error".to_string();
                            t.error = Some(err);
                        }
                    }
                }
            }
            manager.persist().await;
        });

        Ok(task)
    }

    pub async fn cancel(&self, id: &str) {
        if let Some(tx) = self.cancels.read().await.get(id) {
            let _ = tx.send(true);
        }
    }

    pub async fn remove(&self, id: &str, delete_file: bool) {
        self.cancel(id).await;
        let removed = {
            let mut tasks = self.tasks.write().await;
            let idx = tasks.iter().position(|t| t.id == id);
            idx.map(|i| tasks.remove(i))
        };
        if delete_file {
            if let Some(t) = removed {
                let _ = tokio::fs::remove_file(&t.file_path).await;
            }
        }
        self.persist().await;
    }
}

async fn download_direct(
    manager: &DownloadManager,
    id: &str,
    client: &Client,
    url: &str,
    referer: &str,
    file_path: &Path,
    mut cancel: watch::Receiver<bool>,
) -> Result<(), String> {
    use futures_util::StreamExt;

    let mut req = client.get(url).header(USER_AGENT, DEFAULT_UA);
    if !referer.is_empty() {
        req = req.header(REFERER, referer);
    }
    let resp = req.send().await.map_err(|e| format!("下载请求失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let total = resp.content_length().unwrap_or(0);
    let mut file = tokio::fs::File::create(file_path)
        .await
        .map_err(|e| format!("创建文件失败: {e}"))?;

    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;
    let started = std::time::Instant::now();
    let mut last_tick = std::time::Instant::now();

    loop {
        tokio::select! {
            _ = cancel.changed() => {
                if *cancel.borrow() {
                    drop(file);
                    let _ = tokio::fs::remove_file(file_path).await;
                    return Err("canceled".to_string());
                }
            }
            chunk = stream.next() => {
                match chunk {
                    Some(Ok(bytes)) => {
                        file.write_all(&bytes).await.map_err(|e| e.to_string())?;
                        downloaded += bytes.len() as u64;
                        if last_tick.elapsed().as_millis() >= 250 {
                            last_tick = std::time::Instant::now();
                            let elapsed = started.elapsed().as_secs_f64().max(0.1);
                            let speed = (downloaded as f64 / elapsed) as u64;
                            let progress = if total > 0 {
                                (downloaded as f64 / total as f64 * 100.0).min(99.9)
                            } else {
                                0.0
                            };
                            let mut tasks = manager.tasks.write().await;
                            if let Some(t) = tasks.iter_mut().find(|x| x.id == id) {
                                t.downloaded_bytes = downloaded;
                                t.speed_bps = speed;
                                t.progress = progress;
                            }
                        }
                    }
                    Some(Err(e)) => return Err(format!("下载中断: {e}")),
                    None => break,
                }
            }
        }
    }

    file.flush().await.map_err(|e| e.to_string())?;
    let mut tasks = manager.tasks.write().await;
    if let Some(t) = tasks.iter_mut().find(|x| x.id == id) {
        t.downloaded_bytes = downloaded;
        t.progress = 100.0;
    }
    Ok(())
}

async fn download_hls(
    manager: &DownloadManager,
    id: &str,
    client: &Client,
    playlist_url: &str,
    referer: &str,
    file_path: &Path,
    cancel: watch::Receiver<bool>,
) -> Result<(), String> {
    let segments = fetch_hls_segments(client, playlist_url, referer, 0).await?;
    if segments.is_empty() {
        return Err("m3u8 播放列表中未找到分片".to_string());
    }
    let total = segments.len();
    {
        let mut tasks = manager.tasks.write().await;
        if let Some(t) = tasks.iter_mut().find(|x| x.id == id) {
            t.total_segments = total;
        }
    }

    let mut file = tokio::fs::File::create(file_path)
        .await
        .map_err(|e| format!("创建输出文件失败: {e}"))?;
    let mut downloaded: u64 = 0;
    let started = std::time::Instant::now();

    for (idx, seg_url) in segments.iter().enumerate() {
        if *cancel.borrow() {
            drop(file);
            let _ = tokio::fs::remove_file(file_path).await;
            return Err("canceled".to_string());
        }

        let mut req = client.get(seg_url).header(USER_AGENT, DEFAULT_UA);
        if !referer.is_empty() {
            req = req.header(REFERER, referer);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("分片 {} 下载失败: {e}", idx + 1))?;
        if !resp.status().is_success() {
            return Err(format!("分片 {} HTTP {}", idx + 1, resp.status().as_u16()));
        }
        let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
        file.write_all(&bytes).await.map_err(|e| e.to_string())?;
        downloaded += bytes.len() as u64;

        let elapsed = started.elapsed().as_secs_f64().max(0.1);
        let speed = (downloaded as f64 / elapsed) as u64;
        let progress = ((idx + 1) as f64 / total as f64 * 100.0).min(99.9);
        let mut tasks = manager.tasks.write().await;
        if let Some(t) = tasks.iter_mut().find(|x| x.id == id) {
            t.done_segments = idx + 1;
            t.downloaded_bytes = downloaded;
            t.speed_bps = speed;
            t.progress = progress;
        }
    }

    file.flush().await.map_err(|e| e.to_string())?;
    Ok(())
}

async fn fetch_hls_segments(
    client: &Client,
    url: &str,
    referer: &str,
    depth: usize,
) -> Result<Vec<String>, String> {
    if depth > 2 {
        return Err("m3u8 嵌套过深".to_string());
    }
    let mut req = client.get(url).header(USER_AGENT, DEFAULT_UA);
    if !referer.is_empty() {
        req = req.header(REFERER, referer);
    }
    let resp = req.send().await.map_err(|e| format!("拉取 m3u8 失败: {e}"))?;
    let final_url = resp.url().clone();
    let body = resp.text().await.map_err(|e| e.to_string())?;

    let lines: Vec<&str> = body.lines().map(|l| l.trim()).collect();
    if lines.iter().any(|l| l.starts_with("#EXT-X-KEY") && !l.contains("METHOD=NONE")) {
        return Err("当前剧集为 AES 加密流，暂不支持内置离线下载（可在线流畅播放）".to_string());
    }

    // Master playlist: follow the first/highest variant
    if lines.iter().any(|l| l.starts_with("#EXT-X-STREAM-INF")) {
        let mut next_variant: Option<String> = None;
        for i in 0..lines.len() {
            if lines[i].starts_with("#EXT-X-STREAM-INF") {
                if let Some(candidate) = lines.get(i + 1) {
                    if !candidate.is_empty() && !candidate.starts_with('#') {
                        next_variant = Some(join_url(&final_url, candidate));
                    }
                }
            }
        }
        if let Some(variant) = next_variant {
            return Box::pin(fetch_hls_segments(client, &variant, referer, depth + 1)).await;
        }
    }

    let segs = lines
        .into_iter()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| join_url(&final_url, l))
        .collect();
    Ok(segs)
}

fn join_url(base: &Url, target: &str) -> String {
    if target.starts_with("http://") || target.starts_with("https://") {
        target.to_string()
    } else {
        base.join(target)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| target.to_string())
    }
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "episode".to_string()
    } else {
        trimmed.chars().take(60).collect()
    }
}
