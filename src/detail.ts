import { icons } from './icons';
import type {
  ChaptersResponse,
  PlayableStream,
  SourceSearchResponse,
} from './types';
import {
  esc,
  hashSeed,
  posterGradient,
  proxyImg,
} from './ui';

export interface DetailState {
  id: string;
  title: string;
  originalName: string;
  cover: string | null;
  bgmId: number | null;
  subtitle: string;
  summary: string;
  score: number | null;
  rank: number | null;
  date: string;
  totalEpisodes: number;
  tags: string[];
  sources: SourceSearchResponse[];
  sourcesLoading: boolean;
  activeSourceName: string;
  activeSourceUrl: string;
  chapters: ChaptersResponse | null;
  chaptersLoading: boolean;
  activeRoadIndex: number;
  activeEpisodeIndex: number;
  resumePosition: number;
  stream: PlayableStream | null;
  streamLoading: boolean;
  streamError: string | null;
  isLocal: boolean;
  localTaskId: string | null;
  sessionSeq: number;
  lastSavedAt: number;
}

export function renderDetailShell(
  defaultSpeed: number,
  defaultVolume: number,
): string {
  const speeds = [0.75, 1, 1.25, 1.5, 2];
  return `
    <div class="view-page" id="detail-page">
      <div class="detail-back-row">
        <button class="btn sm" data-action="detail-back">← 返回</button>
        <div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap" id="detail-top-actions"></div>
      </div>

      <div class="player-layout">
        <div>
          <div class="player-stage" id="player-stage">
            <video id="video-el" playsinline preload="auto"></video>
            <div class="player-overlay hidden" id="player-overlay"></div>
            <div class="player-controls" id="player-controls">
              <div class="seek-wrap" id="seek-wrap">
                <div class="seek-track">
                  <div class="seek-buffered" id="seek-buffered" style="width:0%"></div>
                  <div class="seek-played" id="seek-played" style="width:0%"></div>
                </div>
              </div>
              <div class="ctrl-row">
                <button class="ctrl-btn" id="btn-play" title="播放/暂停 (Space)">${icons.play}</button>
                <button class="ctrl-btn" id="btn-next" title="下一集">${icons.next}</button>
                <span class="ctrl-time" id="ctrl-time">00:00 / 00:00</span>
                <span class="ctrl-spacer"></span>
                <select class="ctrl-select" id="speed-select" title="倍速">
                  ${speeds.map((sp) => `<option value="${sp}" ${Math.abs(defaultSpeed - sp) < 0.01 ? 'selected' : ''}>${sp}x</option>`).join('')}
                </select>
                <button class="ctrl-btn" id="btn-mute" title="静音 (M)">${icons.volume}</button>
                <input class="vol-slider" id="vol-slider" type="range" min="0" max="1" step="0.05" value="${esc(defaultVolume)}" />
                <button class="ctrl-btn" id="btn-pip" title="画中画">${icons.pip}</button>
                <button class="ctrl-btn" id="btn-full" title="全屏 (F)">${icons.fullscreen}</button>
              </div>
            </div>
          </div>

          <div class="player-meta-bar" id="detail-meta-bar"></div>
        </div>

        <aside class="side-panel" id="detail-side-panel"></aside>
      </div>
    </div>
  `;
}

export function renderDetailTopActions(
  d: DetailState,
  isFav: boolean,
): string {
  if (d.isLocal) {
    return `
      <span class="pill green">本地离线播放</span>
      <button class="btn sm" data-action="open-downloads-dir">打开下载目录</button>
    `;
  }
  const canDl = Boolean(d.stream?.rawUrl);
  return `
    <button class="btn sm${isFav ? ' primary' : ''}" data-action="detail-toggle-fav">${isFav ? '★ 已追番' : '☆ 追番收藏'}</button>
    <button class="btn sm" data-action="detail-download-ep" ${canDl ? '' : 'disabled'}>缓存本集</button>
    <button class="btn sm" data-action="detail-force-sniff" ${d.activeSourceName && getCurrentEpisode(d) ? '' : 'disabled'}>WebView 嗅探</button>
    <button class="btn sm" data-action="detail-refresh-sources">重新搜源</button>
  `;
}

export function renderPlayerOverlayHtml(d: DetailState): { hidden: boolean; html: string } {
  if (d.streamLoading) {
    return {
      hidden: false,
      html: `
        <div class="spinner"></div>
        <div style="font-size:14px;color:var(--text-soft)">正在解析播放地址…</div>
        <div style="font-size:12px;color:var(--text-muted)">${esc(d.activeSourceName || '本地文件')}</div>
      `,
    };
  }
  if (d.streamError) {
    const canSniff = !d.isLocal && Boolean(d.activeSourceName && getCurrentEpisode(d));
    return {
      hidden: false,
      html: `
        <div style="font-size:15px;font-weight:700;color:#ff8b96">播放解析失败</div>
        <div style="font-size:13px;color:var(--text-soft);max-width:460px">${esc(d.streamError)}</div>
        <div style="display:flex;gap:8px;flex-wrap:wrap;justify-content:center;margin-top:4px">
          ${d.isLocal ? `<button class="btn primary sm" data-action="open-downloads-dir">打开下载目录</button>` : `<button class="btn primary sm" data-action="detail-retry-stream">重试解析</button>`}
          ${canSniff ? `<button class="btn sm" data-action="detail-force-sniff">WebView 嗅探</button>` : ''}
          ${canSniff ? `<button class="btn sm" data-action="detail-show-sniffer">打开嗅探窗口</button>` : ''}
        </div>
      `,
    };
  }
  if (!d.stream && !d.isLocal) {
    return {
      hidden: false,
      html: `
        <div style="font-size:15px;font-weight:600;color:var(--text-soft)">${d.sourcesLoading || d.chaptersLoading ? '正在匹配 Kazumi 播放源…' : '请在右侧选择片源与剧集开始播放'}</div>
        ${d.sourcesLoading || d.chaptersLoading ? '<div class="spinner"></div>' : ''}
      `,
    };
  }
  return { hidden: true, html: '' };
}

export function renderDetailMetaHtml(
  d: DetailState,
  proxyPort: number,
  proxyToken: string,
): string {
  const img = proxyImg(d.cover, proxyPort, proxyToken);
  const methodMap: Record<string, string> = {
    direct: '直连流',
    http_parse: 'HTTP 解析',
    webview_sniff: 'WebView 嗅探',
    local: '本地文件',
  };
  const ep = getCurrentEpisode(d);

  return `
    <div class="detail-poster" style="background:${esc(posterGradient(hashSeed(d.title)))}">
      ${img ? `<img src="${esc(img)}" alt="${esc(d.title)}" loading="lazy" data-fallback-img="1" />` : ''}
    </div>
    <div class="detail-info">
      <h2>${esc(d.title)}${ep ? ` <span style="font-size:15px;font-weight:600;color:var(--accent)">· ${esc(ep.name)}</span>` : ''}</h2>
      <div class="detail-badges">
        ${d.score ? `<span class="pill yellow">★ ${d.score.toFixed(1)}</span>` : ''}
        ${d.rank ? `<span class="pill">排名 #${d.rank}</span>` : ''}
        ${d.date ? `<span class="pill">${esc(d.date)}</span>` : ''}
        ${d.totalEpisodes > 0 ? `<span class="pill">共 ${d.totalEpisodes} 集</span>` : ''}
        ${d.activeSourceName ? `<span class="pill blue">源：${esc(d.activeSourceName)}</span>` : ''}
        ${d.stream ? `<span class="pill green">${esc(methodMap[d.stream.method] ?? d.stream.method)}${d.stream.isHls ? ' · HLS' : ''}</span>` : ''}
        ${d.tags.slice(0, 5).map((t) => `<span class="pill">${esc(t)}</span>`).join('')}
      </div>
      ${d.originalName && d.originalName !== d.title ? `<div style="margin-top:5px;font-size:12px;color:var(--text-muted)">原名：${esc(d.originalName)}</div>` : ''}
      ${d.summary ? `<div class="detail-summary">${esc(d.summary)}</div>` : d.subtitle ? `<div class="detail-summary">${esc(d.subtitle)}</div>` : ''}
    </div>
  `;
}

export function renderDetailSidePanelHtml(d: DetailState): string {
  if (d.isLocal) {
    return `
      <div class="side-sec-title"><span>本地离线视频</span></div>
      <div style="font-size:13px;color:var(--text-soft);line-height:1.6">
        正在通过本地回环代理播放已下载的剧集。若 <code>.ts</code> 分片合集无法被内置 WebView 解码，可点击上方“打开下载目录”使用 PotPlayer / MPV / VLC 播放。
      </div>
    `;
  }

  const sourcesHtml = d.sourcesLoading
    ? `<div style="font-size:12.5px;color:var(--text-muted)">并发搜索已启用 Kazumi 源…</div>`
    : d.sources.length
      ? d.sources
          .map((s) => {
            const hasHit = s.items.length > 0;
            const active = s.ruleName === d.activeSourceName;
            const cls = `src-btn${active ? ' active' : ''}${!hasHit ? ' empty' : ''}`;
            const tip = s.error ? `${s.ruleName}: ${s.error}` : `${s.ruleName} (${s.elapsedMs}ms, ${s.items.length} 条)`;
            return `<button class="${cls}" data-action="detail-select-source" data-rule="${esc(s.ruleName)}" title="${esc(tip)}" ${hasHit ? '' : 'disabled'}>${esc(s.ruleName)}${hasHit ? ` (${s.items.length})` : s.captchaRequired ? ' (验证)' : ' (0)'}</button>`;
          })
          .join('')
      : d.activeSourceName
        ? `<button class="src-btn active" disabled>${esc(d.activeSourceName)}</button>`
        : `<div style="font-size:12.5px;color:var(--text-muted)">未匹配到可用源，可尝试“重新搜源”或在“我的 → 源规则”中启用更多源。</div>`;

  const currentSourceResp = d.sources.find((s) => s.ruleName === d.activeSourceName);
  const altItemsHtml =
    currentSourceResp && currentSourceResp.items.length > 1
      ? `
        <div class="side-sec-title"><span>同源匹配条目</span></div>
        <div class="source-tabs">
          ${currentSourceResp.items
            .slice(0, 8)
            .map(
              (item) => `<button class="src-btn${item.sourceUrl === d.activeSourceUrl ? ' active' : ''}" data-action="detail-select-source-item" data-rule="${esc(item.ruleName)}" data-url="${esc(item.sourceUrl)}" data-title="${esc(item.title)}">${esc(item.title.length > 16 ? `${item.title.slice(0, 16)}…` : item.title)}</button>`,
            )
            .join('')}
        </div>
      `
      : '';

  let roadsHtml = '';
  let epsHtml = '';
  if (d.chaptersLoading) {
    epsHtml = `<div style="font-size:12.5px;color:var(--text-muted)">正在拉取剧集列表…</div>`;
  } else if (d.chapters?.error) {
    epsHtml = `<div style="font-size:12.5px;color:var(--danger)">${esc(d.chapters.error)}</div>`;
  } else if (d.chapters && d.chapters.roads.length > 0) {
    const roads = d.chapters.roads;
    const roadIdx = Math.min(d.activeRoadIndex, roads.length - 1);
    if (roads.length > 1) {
      roadsHtml = `
        <div class="side-sec-title"><span>播放线路</span></div>
        <div class="source-tabs">
          ${roads
            .map(
              (r, i) => `<button class="src-btn${i === roadIdx ? ' active' : ''}" data-action="detail-select-road" data-index="${i}">${esc(r.name || `线路 ${i + 1}`)}</button>`,
            )
            .join('')}
        </div>
      `;
    }
    const eps = roads[roadIdx].episodes;
    epsHtml = eps.length
      ? `<div class="ep-grid">${eps
          .map(
            (ep, idx) => `<button class="ep-btn${idx === d.activeEpisodeIndex ? ' active' : ''}" data-action="detail-select-ep" data-index="${idx}" title="${esc(ep.name)}">${esc(ep.name)}</button>`,
          )
          .join('')}</div>`
      : `<div style="font-size:12.5px;color:var(--text-muted)">该线路暂无剧集。</div>`;
  } else {
    epsHtml = `<div style="font-size:12.5px;color:var(--text-muted)">暂无剧集数据。</div>`;
  }

  return `
    <div class="side-sec-title">
      <span>Kazumi 片源</span>
      ${d.sourcesLoading ? '<span style="font-size:11.5px;color:var(--accent)">搜索中…</span>' : ''}
    </div>
    <div class="source-tabs">${sourcesHtml}</div>
    ${altItemsHtml}
    ${roadsHtml}
    <div class="side-sec-title">
      <span>选集</span>
      ${d.chapters?.roads[d.activeRoadIndex] ? `<span style="font-size:11.5px;color:var(--text-muted)">共 ${d.chapters.roads[d.activeRoadIndex].episodes.length} 集</span>` : ''}
    </div>
    ${epsHtml}
  `;
}

export function getCurrentEpisode(d: DetailState) {
  const road = d.chapters?.roads[d.activeRoadIndex];
  if (!road) return null;
  return road.episodes[d.activeEpisodeIndex] ?? null;
}
