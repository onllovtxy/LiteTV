pub mod catalog;
pub mod downloader;
pub mod kazumi;
pub mod persistence;
pub mod proxy;
pub mod resolver;

use catalog::{CalendarDay, CatalogService, HomeFeed, MediaCard, SubjectDetail};
use downloader::{DownloadManager, DownloadTask};
use kazumi::{
    fetch_chapters as kazumi_fetch_chapters, search_rule as kazumi_search_rule, ChaptersResponse,
    RuleProbeResult, RuleStore, RuleSummary, SourceSearchResponse, DEFAULT_KAZUMI_REPO,
};
use persistence::{AppSettings, FavoriteItem, HistoryItem, PersistenceStore};
use proxy::{start_proxy, ProxyState};
use reqwest::Client;
use resolver::{
    close_sniffer_window as close_sniffer, resolve_episode_http, show_sniffer_window as show_sniffer,
    sniff_episode_webview, ResolvedStream, SnifferCoordinator,
};
use serde::Serialize;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager, State};
use tokio::sync::RwLock;

pub struct AppState {
    client: RwLock<Client>,
    proxy: ProxyState,
    rules: Arc<RuleStore>,
    catalog: Arc<CatalogService>,
    persistence: Arc<PersistenceStore>,
    downloads: Arc<DownloadManager>,
    sniffer: Arc<SnifferCoordinator>,
}

fn build_http_client(proxy_url: &str) -> Client {
    let mut builder = Client::builder()
        .timeout(Duration::from_secs(18))
        .connect_timeout(Duration::from_secs(8))
        .cookie_store(true)
        .user_agent(kazumi::DEFAULT_UA);
    let trimmed = proxy_url.trim();
    if !trimmed.is_empty() {
        if let Ok(p) = reqwest::Proxy::all(trimmed) {
            builder = builder.proxy(p);
        }
    }
    builder.build().unwrap_or_else(|_| Client::new())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPayload {
    proxy_port: u16,
    proxy_token: String,
    rules: Vec<RuleSummary>,
    repos: Vec<String>,
    default_repo: String,
    last_sync_at: Option<i64>,
    favorites: Vec<FavoriteItem>,
    history: Vec<HistoryItem>,
    settings: AppSettings,
    downloads: Vec<DownloadTask>,
    download_dir: String,
    version: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncResult {
    added: usize,
    updated: usize,
    errors: Vec<String>,
    rules: Vec<RuleSummary>,
    last_sync_at: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayableStream {
    pub raw_url: String,
    pub play_url: String,
    pub referer: String,
    pub user_agent: String,
    pub is_hls: bool,
    pub method: String,
}

#[tauri::command]
async fn get_bootstrap(state: State<'_, AppState>) -> Result<BootstrapPayload, String> {
    let (repos, last_sync_at) = state.rules.get_repos().await;
    Ok(BootstrapPayload {
        proxy_port: state.proxy.port,
        proxy_token: state.proxy.token.clone(),
        rules: state.rules.list_summaries().await,
        repos,
        default_repo: DEFAULT_KAZUMI_REPO.to_string(),
        last_sync_at,
        favorites: state.persistence.get_favorites().await,
        history: state.persistence.get_history().await,
        settings: state.persistence.get_settings().await,
        downloads: state.downloads.list().await,
        download_dir: state.downloads.output_dir().to_string_lossy().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

#[tauri::command]
async fn get_home_feed(
    state: State<'_, AppState>,
    tab: String,
    shuffle: bool,
) -> Result<HomeFeed, String> {
    let client = state.client.read().await.clone();
    state.catalog.fetch_home_feed(&client, &tab, shuffle).await
}

#[tauri::command]
async fn get_calendar(state: State<'_, AppState>) -> Result<Vec<CalendarDay>, String> {
    let client = state.client.read().await.clone();
    state.catalog.fetch_calendar(&client).await
}

#[tauri::command]
async fn search_bangumi(
    state: State<'_, AppState>,
    keyword: String,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Result<Vec<MediaCard>, String> {
    let client = state.client.read().await.clone();
    state
        .catalog
        .search_bangumi(&client, &keyword, limit.unwrap_or(24), offset.unwrap_or(0))
        .await
}

#[tauri::command]
async fn get_subject_detail(
    state: State<'_, AppState>,
    bgm_id: u64,
) -> Result<SubjectDetail, String> {
    let client = state.client.read().await.clone();
    state.catalog.fetch_subject_detail(&client, bgm_id).await
}

#[tauri::command]
async fn list_rules(state: State<'_, AppState>) -> Result<Vec<RuleSummary>, String> {
    Ok(state.rules.list_summaries().await)
}

#[tauri::command]
async fn toggle_rule(
    state: State<'_, AppState>,
    name: String,
    enabled: bool,
) -> Result<Vec<RuleSummary>, String> {
    state.rules.set_enabled(&name, enabled).await?;
    Ok(state.rules.list_summaries().await)
}

#[tauri::command]
async fn move_rule_priority(
    state: State<'_, AppState>,
    name: String,
    delta: i32,
) -> Result<Vec<RuleSummary>, String> {
    state.rules.move_priority(&name, delta).await?;
    Ok(state.rules.list_summaries().await)
}

#[tauri::command]
async fn import_rule_json(
    state: State<'_, AppState>,
    raw_json: String,
) -> Result<RuleSummary, String> {
    state.rules.import_json(&raw_json).await
}

#[tauri::command]
async fn delete_rule(state: State<'_, AppState>, name: String) -> Result<Vec<RuleSummary>, String> {
    state.rules.delete_rule(&name).await?;
    Ok(state.rules.list_summaries().await)
}

#[tauri::command]
async fn reset_builtin_rules(state: State<'_, AppState>) -> Result<Vec<RuleSummary>, String> {
    state.rules.reset_builtins().await?;
    Ok(state.rules.list_summaries().await)
}

#[tauri::command]
async fn sync_kazumi_rules(
    state: State<'_, AppState>,
    repo_url: Option<String>,
) -> Result<SyncResult, String> {
    let client = state.client.read().await.clone();
    let clean = repo_url.filter(|s| !s.trim().is_empty());
    let (added, updated, errors) = state.rules.sync_repo(&client, clean).await?;
    let (_, last_sync_at) = state.rules.get_repos().await;
    Ok(SyncResult {
        added,
        updated,
        errors,
        rules: state.rules.list_summaries().await,
        last_sync_at,
    })
}

#[tauri::command]
async fn probe_rule(
    state: State<'_, AppState>,
    name: String,
    keyword: Option<String>,
) -> Result<RuleProbeResult, String> {
    let managed = state
        .rules
        .get_rule(&name)
        .await
        .ok_or_else(|| format!("未找到源规则: {name}"))?;
    let client = state.client.read().await.clone();
    let kw = keyword.unwrap_or_else(|| "芙莉莲".to_string());
    let resp = kazumi_search_rule(&client, &managed.rule, &kw).await;
    let status = if resp.captcha_required {
        "captcha"
    } else if resp.error.is_some() {
        "error"
    } else {
        "ok"
    };
    state
        .rules
        .record_status(&name, resp.elapsed_ms, status, resp.error.clone())
        .await;
    Ok(RuleProbeResult {
        name,
        ok: resp.error.is_none(),
        latency_ms: resp.elapsed_ms,
        result_count: resp.items.len(),
        status: status.to_string(),
        error: resp.error,
    })
}

#[tauri::command]
async fn search_rule(
    state: State<'_, AppState>,
    rule_name: String,
    keyword: String,
) -> Result<SourceSearchResponse, String> {
    let managed = state
        .rules
        .get_rule(&rule_name)
        .await
        .ok_or_else(|| format!("未找到源规则: {rule_name}"))?;
    let client = state.client.read().await.clone();
    let resp = kazumi_search_rule(&client, &managed.rule, &keyword).await;
    let status = if resp.captcha_required {
        "captcha"
    } else if resp.error.is_some() {
        "error"
    } else {
        "ok"
    };
    state
        .rules
        .record_status(&rule_name, resp.elapsed_ms, status, resp.error.clone())
        .await;
    Ok(resp)
}

#[tauri::command]
async fn search_all_rules(
    state: State<'_, AppState>,
    keyword: String,
) -> Result<Vec<SourceSearchResponse>, String> {
    let enabled = state.rules.list_enabled().await;
    let client = state.client.read().await.clone();

    let futs = enabled.into_iter().map(|m| {
        let client = client.clone();
        let kw = keyword.clone();
        let rules = state.rules.clone();
        async move {
            let res = tokio::time::timeout(
                Duration::from_secs(12),
                kazumi_search_rule(&client, &m.rule, &kw),
            )
            .await;
            let resp = match res {
                Ok(r) => r,
                Err(_) => SourceSearchResponse {
                    rule_name: m.rule.name.clone(),
                    items: Vec::new(),
                    elapsed_ms: 12000,
                    error: Some("搜索超时 (12s)".to_string()),
                    captcha_required: false,
                },
            };
            let status = if resp.captcha_required {
                "captcha"
            } else if resp.error.is_some() {
                "error"
            } else {
                "ok"
            };
            rules
                .record_status(&m.rule.name, resp.elapsed_ms, status, resp.error.clone())
                .await;
            resp
        }
    });

    let mut responses = futures_util::future::join_all(futs).await;
    responses.sort_by_key(|r| {
        let has_items = !r.items.is_empty();
        (!has_items, r.error.is_some(), r.elapsed_ms)
    });
    Ok(responses)
}

#[tauri::command]
async fn fetch_chapters(
    state: State<'_, AppState>,
    rule_name: String,
    source_url: String,
) -> Result<ChaptersResponse, String> {
    let managed = state
        .rules
        .get_rule(&rule_name)
        .await
        .ok_or_else(|| format!("未找到源规则: {rule_name}"))?;
    let client = state.client.read().await.clone();
    Ok(kazumi_fetch_chapters(&client, &managed.rule, &source_url).await)
}

#[tauri::command]
async fn resolve_stream(
    app: AppHandle,
    state: State<'_, AppState>,
    rule_name: String,
    episode_url: String,
    referer: Option<String>,
    force_webview: Option<bool>,
    show_window: Option<bool>,
) -> Result<PlayableStream, String> {
    let managed = state.rules.get_rule(&rule_name).await;
    let ua = managed
        .as_ref()
        .map(|m| m.rule.user_agent.clone())
        .unwrap_or_default();
    let ad_blocker = managed
        .as_ref()
        .map(|m| m.rule.ad_blocker)
        .unwrap_or(true);
    let rule_ref = referer
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            managed.as_ref().map(|m| {
                if !m.rule.referer.is_empty() {
                    m.rule.referer.clone()
                } else {
                    m.rule.effective_base_url().to_string()
                }
            })
        })
        .unwrap_or_default();

    let resolved: ResolvedStream = if !force_webview.unwrap_or(false) {
        let client = state.client.read().await.clone();
        if let Some(hit) = resolve_episode_http(&client, &episode_url, &rule_ref, &ua).await {
            hit
        } else {
            sniff_episode_webview(
                &app,
                state.sniffer.clone(),
                &episode_url,
                &ua,
                ad_blocker,
                show_window.unwrap_or(false),
                25,
            )
            .await?
        }
    } else {
        sniff_episode_webview(
            &app,
            state.sniffer.clone(),
            &episode_url,
            &ua,
            ad_blocker,
            show_window.unwrap_or(false),
            35,
        )
        .await?
    };

    let play_url = state
        .proxy
        .stream_url(&resolved.url, &resolved.referer, &resolved.user_agent);

    Ok(PlayableStream {
        raw_url: resolved.url,
        play_url,
        referer: resolved.referer,
        user_agent: resolved.user_agent,
        is_hls: resolved.is_hls,
        method: resolved.method,
    })
}

#[tauri::command]
fn show_sniffer_window(app: AppHandle) {
    show_sniffer(&app);
}

#[tauri::command]
fn close_sniffer_window(app: AppHandle) {
    close_sniffer(&app);
}

#[tauri::command]
async fn register_local_download_url(
    state: State<'_, AppState>,
    task_id: String,
) -> Result<String, String> {
    let task = state
        .downloads
        .get(&task_id)
        .await
        .ok_or_else(|| "未找到下载任务".to_string())?;
    if task.status != "done" {
        return Err("下载尚未完成".to_string());
    }
    let path = std::path::PathBuf::from(&task.file_path);
    if !path.exists() {
        return Err("本地视频文件已不存在".to_string());
    }
    Ok(state.proxy.register_local_file(task.id, path).await)
}

#[tauri::command]
async fn toggle_favorite(
    state: State<'_, AppState>,
    item: FavoriteItem,
) -> Result<bool, String> {
    state.persistence.toggle_favorite(item).await
}

#[tauri::command]
async fn remove_favorite(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.persistence.remove_favorite(&id).await
}

#[tauri::command]
async fn get_history(state: State<'_, AppState>) -> Result<Vec<HistoryItem>, String> {
    Ok(state.persistence.get_history().await)
}

#[tauri::command]
async fn upsert_history(state: State<'_, AppState>, item: HistoryItem) -> Result<(), String> {
    state.persistence.upsert_history(item).await
}

#[tauri::command]
async fn remove_history(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.persistence.remove_history(&id).await
}

#[tauri::command]
async fn clear_history(state: State<'_, AppState>) -> Result<(), String> {
    state.persistence.clear_history().await
}

#[tauri::command]
async fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    Ok(state.persistence.get_settings().await)
}

#[tauri::command]
async fn update_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let old = state.persistence.get_settings().await;
    if old.proxy_url != settings.proxy_url {
        let new_client = build_http_client(&settings.proxy_url);
        *state.client.write().await = new_client;
    }
    state.persistence.update_settings(settings.clone()).await?;
    Ok(settings)
}

#[tauri::command]
async fn push_search_history(
    state: State<'_, AppState>,
    keyword: String,
) -> Result<Vec<String>, String> {
    state.persistence.push_search_history(&keyword).await
}

#[tauri::command]
async fn clear_search_history(state: State<'_, AppState>) -> Result<(), String> {
    state.persistence.clear_search_history().await
}

#[tauri::command]
async fn clear_cache(state: State<'_, AppState>) -> Result<usize, String> {
    state.catalog.clear_cache().await;
    Ok(state.proxy.clear_image_cache().await)
}

#[tauri::command]
async fn list_downloads(state: State<'_, AppState>) -> Result<Vec<DownloadTask>, String> {
    Ok(state.downloads.list().await)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn enqueue_download(
    state: State<'_, AppState>,
    anime_id: String,
    anime_title: String,
    episode_name: String,
    source_name: String,
    cover: Option<String>,
    stream_url: String,
    referer: String,
) -> Result<DownloadTask, String> {
    let client = state.client.read().await.clone();
    state
        .downloads
        .enqueue(
            client,
            anime_id,
            anime_title,
            episode_name,
            source_name,
            cover,
            stream_url,
            referer,
        )
        .await
}

#[tauri::command]
async fn cancel_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.downloads.cancel(&id).await;
    Ok(())
}

#[tauri::command]
async fn remove_download(
    state: State<'_, AppState>,
    id: String,
    delete_file: bool,
) -> Result<(), String> {
    state.downloads.remove(&id, delete_file).await;
    Ok(())
}

#[tauri::command]
fn open_downloads_folder(state: State<'_, AppState>) -> Result<(), String> {
    let dir = state.downloads.output_dir().to_path_buf();
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn apply_windows_titlebar_color(window: &tauri::WebviewWindow) {
    use std::ffi::c_void;
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut c_void,
            dw_attribute: u32,
            pv_attribute: *const c_void,
            cb_attribute: u32,
        ) -> i32;
    }
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWA_TEXT_COLOR: u32 = 36;

    if let Ok(hwnd) = window.hwnd() {
        let raw_hwnd = hwnd.0 as *mut c_void;
        let dark_mode: i32 = 0; // Light caption chrome & buttons
        // COLORREF uses 0x00BBGGRR: #e8f1ff (top header gradient stop)
        let caption_color: u32 = 0x00FFF1E8;
        let border_color: u32 = 0x00FFF1E8;
        // #141923 text
        let text_color: u32 = 0x00231914;
        unsafe {
            let _ = DwmSetWindowAttribute(
                raw_hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_mode as *const _ as *const c_void,
                std::mem::size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                raw_hwnd,
                DWMWA_CAPTION_COLOR,
                &caption_color as *const _ as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                raw_hwnd,
                DWMWA_BORDER_COLOR,
                &border_color as *const _ as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                raw_hwnd,
                DWMWA_TEXT_COLOR,
                &text_color as *const _ as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("litetv"));
            std::fs::create_dir_all(&data_dir)?;

            let persistence = Arc::new(PersistenceStore::load(&data_dir));
            let settings = tauri::async_runtime::block_on(persistence.get_settings());
            let initial_client = build_http_client(&settings.proxy_url);
            let proxy = tauri::async_runtime::block_on(start_proxy(initial_client.clone()))
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;

            let state = AppState {
                client: RwLock::new(initial_client),
                proxy,
                rules: Arc::new(RuleStore::load_or_seed(&data_dir)),
                catalog: Arc::new(CatalogService::new()),
                persistence,
                downloads: Arc::new(DownloadManager::load(&data_dir)),
                sniffer: Arc::new(SnifferCoordinator::new()),
            };

            app.manage(state);

            #[cfg(target_os = "windows")]
            if let Some(win) = app.get_webview_window("main") {
                apply_windows_titlebar_color(&win);
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { .. } = event {
                    close_sniffer(window.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap,
            get_home_feed,
            get_calendar,
            search_bangumi,
            get_subject_detail,
            list_rules,
            toggle_rule,
            move_rule_priority,
            import_rule_json,
            delete_rule,
            reset_builtin_rules,
            sync_kazumi_rules,
            probe_rule,
            search_rule,
            search_all_rules,
            fetch_chapters,
            resolve_stream,
            show_sniffer_window,
            close_sniffer_window,
            register_local_download_url,
            toggle_favorite,
            remove_favorite,
            get_history,
            upsert_history,
            remove_history,
            clear_history,
            get_settings,
            update_settings,
            push_search_history,
            clear_search_history,
            clear_cache,
            list_downloads,
            enqueue_download,
            cancel_download,
            remove_download,
            open_downloads_folder,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LiteTV");
}
