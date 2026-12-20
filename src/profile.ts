import { formatBytes, formatTime } from './player';
import type {
  AppSettings,
  DownloadTask,
  FavoriteItem,
  HistoryItem,
  RuleSummary,
} from './types';
import {
  encodeData,
  esc,
  formatRelativeTime,
  formatSpeed,
  hashSeed,
  posterGradient,
  proxyImg,
  renderEmpty,
} from './ui';

export type ProfileTab = 'rules' | 'history' | 'downloads' | 'settings';

export interface ProfileRenderState {
  profileTab: ProfileTab;
  proxyPort: number;
  proxyToken: string;
  rules: RuleSummary[];
  defaultRepo: string;
  lastSyncAt: number | null;
  syncing: boolean;
  probingRule: string | null;
  probingAll: boolean;
  history: HistoryItem[];
  favorites: FavoriteItem[];
  downloads: DownloadTask[];
  downloadDir: string;
  settings: AppSettings;
  version: string;
}

export function renderProfilePage(st: ProfileRenderState): string {
  const activeCount = st.rules.filter((r) => r.enabled).length;
  const dlActive = st.downloads.filter(
    (d) => d.status === 'downloading' || d.status === 'queued',
  ).length;

  let body = '';
  if (st.profileTab === 'rules') body = renderRulesTab(st);
  else if (st.profileTab === 'history') body = renderHistoryTab(st);
  else if (st.profileTab === 'downloads') body = renderDownloadsTab(st);
  else body = renderSettingsTab(st);

  return `
    <div class="view-page">
      <div class="page-header">
        <div class="page-title">我的</div>
        <div style="display:flex;gap:8px;flex-wrap:wrap">
          <span class="pill blue">已启用源 ${activeCount}/${st.rules.length}</span>
          <span class="pill">追番 ${st.favorites.length}</span>
          <span class="pill">历史 ${st.history.length}</span>
          ${dlActive > 0 ? `<span class="pill green">下载中 ${dlActive}</span>` : ''}
        </div>
      </div>

      <div class="subnav">
        <button class="chip${st.profileTab === 'rules' ? ' active' : ''}" data-action="profile-tab" data-tab="rules">Kazumi 源规则 (${st.rules.length})</button>
        <button class="chip${st.profileTab === 'history' ? ' active' : ''}" data-action="profile-tab" data-tab="history">观看历史 (${st.history.length})</button>
        <button class="chip${st.profileTab === 'downloads' ? ' active' : ''}" data-action="profile-tab" data-tab="downloads">离线下载 (${st.downloads.length})</button>
        <button class="chip${st.profileTab === 'settings' ? ' active' : ''}" data-action="profile-tab" data-tab="settings">应用设置</button>
      </div>

      ${body}
    </div>
  `;
}

function renderRulesTab(st: ProfileRenderState): string {
  const repoVal = st.settings.customRepoUrl || st.defaultRepo;
  const rows = st.rules.length
    ? st.rules
        .map((r, idx) => {
          const statusPill =
            r.lastStatus === 'ok'
              ? `<span class="pill green">正常${r.lastLatencyMs != null ? ` ${r.lastLatencyMs}ms` : ''}</span>`
              : r.lastStatus === 'captcha'
                ? `<span class="pill yellow">需验证码</span>`
                : r.lastStatus === 'error'
                  ? `<span class="pill red" title="${esc(r.lastError || '')}">异常${r.lastLatencyMs != null ? ` ${r.lastLatencyMs}ms` : ''}</span>`
                  : `<span class="pill">未测速</span>`;
          const isProbing = st.probingRule === r.name || st.probingAll;

          return `
            <div class="rule-row">
              <div class="rule-main">
                <div class="rule-name">
                  <span>${esc(r.name)}</span>
                  <span class="pill blue">${esc(r.mode)}</span>
                  ${r.version ? `<span class="pill">v${esc(r.version)}</span>` : ''}
                  ${r.origin === 'custom' ? `<span class="pill yellow">自定义</span>` : r.origin === 'remote' ? `<span class="pill">同步</span>` : `<span class="pill">内置</span>`}
                  ${r.antiCrawlerEnabled ? `<span class="pill yellow">反爬</span>` : ''}
                  ${r.useWebview ? `<span class="pill">WebView</span>` : ''}
                  ${statusPill}
                </div>
                <div class="rule-url">${esc(r.baseUrl || '(无 baseURL)')}${r.lastError ? ` · ${esc(r.lastError)}` : ''}</div>
              </div>
              <div class="rule-actions">
                <button class="btn sm" data-action="probe-rule" data-name="${esc(r.name)}" ${isProbing ? 'disabled' : ''}>${st.probingRule === r.name ? '测速中…' : '测速'}</button>
                <button class="btn sm" data-action="move-rule" data-name="${esc(r.name)}" data-delta="-1" ${idx === 0 ? 'disabled' : ''} title="上移优先级">↑</button>
                <button class="btn sm" data-action="move-rule" data-name="${esc(r.name)}" data-delta="1" ${idx === st.rules.length - 1 ? 'disabled' : ''} title="下移优先级">↓</button>
                <button class="btn sm" data-action="view-rule" data-name="${esc(r.name)}">查看JSON</button>
                <button class="btn sm danger" data-action="delete-rule" data-name="${esc(r.name)}">删除</button>
                <label class="switch" title="${r.enabled ? '停用' : '启用'}">
                  <input type="checkbox" data-action="toggle-rule" data-name="${esc(r.name)}" ${r.enabled ? 'checked' : ''} />
                  <span></span>
                </label>
              </div>
            </div>
          `;
        })
        .join('')
    : renderEmpty('暂无源规则', '可点击“同步 Kazumi 规则”或“重置内置源”恢复。');

  return `
    <div class="panel-card">
      <div style="display:flex;gap:10px;align-items:center;flex-wrap:wrap;margin-bottom:10px">
        <input class="input" id="repo-url-input" style="flex:1;min-width:260px" value="${esc(repoVal)}" placeholder="Kazumi 规则仓库地址 (含 index.json)" />
        <button class="btn primary" data-action="sync-rules" ${st.syncing ? 'disabled' : ''}>${st.syncing ? '同步中…' : '同步仓库规则'}</button>
        <button class="btn" data-action="probe-all-rules" ${st.probingAll ? 'disabled' : ''}>${st.probingAll ? '检测中…' : '全部测速'}</button>
        <button class="btn" data-action="open-import-rule">导入规则</button>
        <button class="btn" data-action="reset-rules">重置内置</button>
      </div>
      <div style="color:var(--text-muted);font-size:12.5px">
        兼容 Kazumi JSON 规则与 <code>kazumi://</code> 链接 · 上次同步：${esc(formatRelativeTime(st.lastSyncAt))}
      </div>
    </div>
    <div>${rows}</div>
  `;
}

function renderHistoryTab(st: ProfileRenderState): string {
  const list = st.history.length
    ? st.history
        .map((h) => {
          const img = proxyImg(h.cover, st.proxyPort, st.proxyToken);
          const pct =
            h.durationSecs > 0
              ? Math.min(100, Math.max(0, (h.positionSecs / h.durationSecs) * 100))
              : 0;
          const payload = encodeData(h);
          return `
            <div class="list-item">
              <div class="list-thumb" style="background:${esc(posterGradient(hashSeed(h.title)))}">
                ${img ? `<img src="${esc(img)}" alt="${esc(h.title)}" loading="lazy" />` : esc(h.title.slice(0, 2))}
              </div>
              <div class="list-body">
                <b>${esc(h.title)}</b>
                <div class="sub">${esc(h.episodeName || `第 ${h.episodeIndex + 1} 集`)} · ${esc(h.sourceName || '未知源')} · ${esc(formatTime(h.positionSecs))}${h.durationSecs > 0 ? ` / ${esc(formatTime(h.durationSecs))}` : ''} · ${esc(formatRelativeTime(h.updatedAt))}</div>
                <div class="progress" style="max-width:340px"><i style="width:${pct.toFixed(1)}%"></i></div>
              </div>
              <button class="btn primary sm" data-action="resume-history" data-history="${esc(payload)}">继续观看</button>
              <button class="btn sm danger" data-action="remove-history" data-id="${esc(h.id)}">移除</button>
            </div>
          `;
        })
        .join('')
    : renderEmpty('暂无观看历史', '播放任意剧集后会自动记录进度。');

  return `
    <div style="display:flex;justify-content:flex-end;margin-bottom:12px">
      ${st.history.length ? `<button class="btn sm danger" data-action="clear-history">清空全部历史</button>` : ''}
    </div>
    ${list}
  `;
}

function renderDownloadsTab(st: ProfileRenderState): string {
  const statusMap: Record<string, { label: string; cls: string }> = {
    queued: { label: '排队中', cls: '' },
    downloading: { label: '下载中', cls: 'blue' },
    done: { label: '已完成', cls: 'green' },
    error: { label: '失败', cls: 'red' },
    canceled: { label: '已取消', cls: 'yellow' },
  };

  const list = st.downloads.length
    ? st.downloads
        .map((d) => {
          const stInfo = statusMap[d.status] ?? { label: d.status, cls: '' };
          const img = proxyImg(d.cover, st.proxyPort, st.proxyToken);
          const speed = d.status === 'downloading' ? formatSpeed(d.speedBps) : '';
          const segText =
            d.totalSegments > 0 ? ` · ${d.doneSegments}/${d.totalSegments} 分片` : '';
          return `
            <div class="list-item">
              <div class="list-thumb" style="background:${esc(posterGradient(hashSeed(d.animeTitle)))}">
                ${img ? `<img src="${esc(img)}" alt="${esc(d.animeTitle)}" loading="lazy" />` : esc(d.animeTitle.slice(0, 2))}
              </div>
              <div class="list-body">
                <b>${esc(d.animeTitle)} - ${esc(d.episodeName)}</b>
                <div class="sub">
                  <span class="pill ${stInfo.cls}">${esc(stInfo.label)}</span>
                  ${esc(d.sourceName)} · ${esc(formatBytes(d.downloadedBytes))}${segText}${speed ? ` · ${esc(speed)}` : ''}
                  ${d.error ? ` · <span style="color:var(--danger)">${esc(d.error)}</span>` : ''}
                </div>
                <div class="progress" style="max-width:420px"><i style="width:${Math.min(100, Math.max(0, d.progress)).toFixed(1)}%"></i></div>
              </div>
              ${d.status === 'done' ? `<button class="btn primary sm" data-action="play-download" data-id="${esc(d.id)}">播放</button>` : ''}
              ${d.status === 'downloading' || d.status === 'queued' ? `<button class="btn sm" data-action="cancel-download" data-id="${esc(d.id)}">取消</button>` : ''}
              <button class="btn sm danger" data-action="remove-download" data-id="${esc(d.id)}">删除</button>
            </div>
          `;
        })
        .join('')
    : renderEmpty('暂无下载任务', '在播放页点击“缓存本集”即可离线下载。');

  return `
    <div class="panel-card" style="display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap">
      <div style="font-size:13px;color:var(--text-soft);word-break:break-all">
        下载目录：<code>${esc(st.downloadDir)}</code>
      </div>
      <button class="btn sm" data-action="open-downloads-dir">打开目录</button>
    </div>
    ${list}
  `;
}

function renderSettingsTab(st: ProfileRenderState): string {
  const s = st.settings;
  const speeds = [0.75, 1, 1.25, 1.5, 2];

  return `
    <div class="panel-card">
      <div class="form-grid">
        <div class="form-row">
          <div>
            <label for="set-autonext">自动连播下一集</label>
            <small>当前剧集播放结束后自动切换至下一集</small>
          </div>
          <label class="switch">
            <input id="set-autonext" type="checkbox" ${s.autoNext ? 'checked' : ''} />
            <span></span>
          </label>
        </div>

        <div class="form-row">
          <div>
            <label for="set-skip">跳过片头（秒）</label>
            <small>新播放剧集且无历史进度时自动跳过片头</small>
          </div>
          <input id="set-skip" class="input" type="number" min="0" max="600" style="width:110px" value="${esc(s.skipIntroSecs)}" />
        </div>

        <div class="form-row">
          <div>
            <label for="set-speed">默认倍速</label>
            <small>播放视频时的初始播放速度</small>
          </div>
          <select id="set-speed" class="input" style="width:110px">
            ${speeds.map((sp) => `<option value="${sp}" ${Math.abs(s.defaultSpeed - sp) < 0.01 ? 'selected' : ''}>${sp}x</option>`).join('')}
          </select>
        </div>

        <div class="form-row">
          <div>
            <label for="set-volume">默认音量 (${Math.round(s.volume * 100)}%)</label>
            <small>新建播放器时的初始音量</small>
          </div>
          <input id="set-volume" type="range" min="0" max="1" step="0.05" value="${esc(s.volume)}" style="width:160px;accent-color:var(--primary)" />
        </div>

        <div class="form-row">
          <div style="flex:1">
            <label for="set-proxy">网络代理 URL</label>
            <small>可选，例如 http://127.0.0.1:7890 或 socks5://127.0.0.1:1080</small>
          </div>
          <input id="set-proxy" class="input" style="width:260px" value="${esc(s.proxyUrl)}" placeholder="留空直连" />
        </div>

        <div class="form-row">
          <div style="flex:1">
            <label for="set-repo">自定义 Kazumi 规则仓库</label>
            <small>默认使用 Predidit/KazumiRules 官方仓库</small>
          </div>
          <input id="set-repo" class="input" style="width:260px" value="${esc(s.customRepoUrl)}" placeholder="${esc(st.defaultRepo)}" />
        </div>

        <div style="display:flex;gap:10px;align-items:center;flex-wrap:wrap;padding-top:4px">
          <button class="btn primary" data-action="save-settings">保存设置</button>
          <button class="btn" data-action="clear-cache">清理缓存</button>
          <button class="btn" data-action="clear-search-history">清空搜索历史</button>
          <span style="margin-left:auto;color:var(--text-muted);font-size:12.5px">LiteTV v${esc(st.version)} · Tauri v2 + Rust</span>
        </div>
      </div>
    </div>
  `;
}
