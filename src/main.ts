import { getCurrentWindow } from '@tauri-apps/api/window';
import { api } from './api';
import {
  getCurrentEpisode,
  renderDetailMetaHtml,
  renderDetailShell,
  renderDetailSidePanelHtml,
  renderDetailTopActions,
  renderPlayerOverlayHtml,
  type DetailState,
} from './detail';
import { icons } from './icons';
import { formatTime, VideoPlayerController } from './player';
import { renderProfilePage, type ProfileTab } from './profile';
import './styles.css';
import type {
  AppSettings,
  BootstrapPayload,
  CalendarDay,
  DownloadTask,
  FavoriteItem,
  HistoryItem,
  HomeFeed,
  MediaCard,
  RuleSummary,
  SourceSearchResponse,
} from './types';
import {
  decodeData,
  esc,
  hashSeed,
  HOME_TABS,
  posterGradient,
  proxyImg,
  renderCard,
  renderEmpty,
  renderSkeletonGrid,
  renderSkeletonRow,
  todayWeekdayId,
} from './ui';

type ViewName = 'home' | 'calendar' | 'watchlist' | 'search' | 'detail' | 'profile';
type ModalState =
  | { kind: 'ranking'; title: string; items: MediaCard[] }
  | { kind: 'importRule' }
  | { kind: 'viewRule'; rule: RuleSummary }
  | null;

const player = new VideoPlayerController();

const defaultSettings: AppSettings = {
  autoNext: true,
  skipIntroSecs: 0,
  defaultSpeed: 1,
  volume: 0.85,
  proxyUrl: '',
  continueDismissedId: null,
  customRepoUrl: '',
  searchHistory: [],
};

const state = {
  booted: false,
  proxyPort: 0,
  proxyToken: '',
  rules: [] as RuleSummary[],
  defaultRepo: 'https://raw.githubusercontent.com/Predidit/KazumiRules/main/',
  lastSyncAt: null as number | null,
  favorites: [] as FavoriteItem[],
  history: [] as HistoryItem[],
  settings: { ...defaultSettings },
  downloads: [] as DownloadTask[],
  downloadDir: '',
  version: '0.1.0',

  view: 'home' as ViewName,
  prevView: 'home' as ViewName,

  homeTab: '推荐',
  homeCache: new Map<string, HomeFeed>(),
  homeLoading: false,
  homeError: null as string | null,
  bannerIndex: 0,

  calendarDays: [] as CalendarDay[],
  calendarDayId: todayWeekdayId(),
  calendarLoading: false,
  calendarError: null as string | null,

  searchKeyword: '',
  searchBgmItems: [] as MediaCard[],
  searchSourceResponses: [] as SourceSearchResponse[],
  searchBgmLoading: false,
  searchSourcesLoading: false,
  searchSeq: 0,

  detail: null as DetailState | null,

  profileTab: 'rules' as ProfileTab,
  syncing: false,
  probingRule: null as string | null,
  probingAll: false,

  modal: null as ModalState,
};

let bannerTimer: number | null = null;
let downloadPollTimer: number | null = null;
let controlsHideTimer: number | null = null;
let detailSeq = 0;

function $(id: string): HTMLElement | null {
  return document.getElementById(id);
}

function toast(msg: string, isError = false): void {
  const wrap = $('toast-wrap');
  if (!wrap) return;
  const el = document.createElement('div');
  el.className = `toast${isError ? ' error' : ''}`;
  el.textContent = msg;
  wrap.appendChild(el);
  window.setTimeout(() => {
    el.style.opacity = '0';
    el.style.transition = 'opacity 0.2s';
    window.setTimeout(() => el.remove(), 220);
  }, isError ? 3600 : 2400);
}

function stopBannerTimer(): void {
  if (bannerTimer !== null) {
    window.clearInterval(bannerTimer);
    bannerTimer = null;
  }
}

function startBannerTimer(count: number): void {
  stopBannerTimer();
  if (count <= 1) return;
  bannerTimer = window.setInterval(() => {
    if (state.view !== 'home') {
      stopBannerTimer();
      return;
    }
    state.bannerIndex = (state.bannerIndex + 1) % count;
    updateBannerDom();
  }, 3500);
}

function updateBannerDom(): void {
  document.querySelectorAll('#banner .slide').forEach((el, idx) => {
    el.classList.toggle('on', idx === state.bannerIndex);
  });
  document.querySelectorAll('#dots i').forEach((el, idx) => {
    el.classList.toggle('on', idx === state.bannerIndex);
  });
}

function syncDownloadPolling(): void {
  const hasActive = state.downloads.some(
    (d) => d.status === 'downloading' || d.status === 'queued',
  );
  if (hasActive && downloadPollTimer === null) {
    downloadPollTimer = window.setInterval(async () => {
      try {
        const list = await api.listDownloads();
        state.downloads = list;
        updateHeaderMeta();
        if (state.view === 'profile' && state.profileTab === 'downloads') {
          renderCurrentView();
        }
        if (
          !list.some((d) => d.status === 'downloading' || d.status === 'queued') &&
          downloadPollTimer !== null
        ) {
          window.clearInterval(downloadPollTimer);
          downloadPollTimer = null;
        }
      } catch {
        // ignore transient poll failure
      }
    }, 1400);
  } else if (!hasActive && downloadPollTimer !== null) {
    window.clearInterval(downloadPollTimer);
    downloadPollTimer = null;
  }
}

function mountShell(): void {
  const app = $('app');
  if (!app) return;
  app.innerHTML = `
    <header class="top-header" id="top-header" data-tauri-drag-region>
      <div class="win-controls">
        <button class="win-btn" type="button" data-action="win-min" title="最小化">${icons.winMin}</button>
        <button class="win-btn" type="button" id="btn-win-max" data-action="win-max" title="最大化">${icons.winMax}</button>
        <button class="win-btn win-close" type="button" data-action="win-close" title="关闭">${icons.winClose}</button>
      </div>
      <div class="header-inner" id="header-inner" data-tauri-drag-region>
        <div class="topbar" data-tauri-drag-region>
          <div class="brand" data-action="go-home" title="LiteTV 首页">
            ${icons.logo}
            <span class="brand-name">LiteTV</span>
          </div>
          <form class="search-bar" id="search-form">
            ${icons.search}
            <input id="search-input" type="search" placeholder="搜索番剧、国漫、剧场版或特摄…" autocomplete="off" />
            <button type="button" class="search-clear" id="search-clear" title="清空">✕</button>
          </form>
          <button class="icon-btn" id="hdr-downloads" data-action="open-downloads" title="离线下载">
            ${icons.download}
            <span class="dot-badge" id="dl-badge" style="display:none">0</span>
          </button>
          <button class="icon-btn" data-action="open-history" title="观看历史">
            ${icons.history}
          </button>
        </div>
        <nav class="tabs" id="home-tabs" data-tauri-drag-region>
          ${HOME_TABS.map(
            (tab) => `<button data-action="switch-home-tab" data-tab="${esc(tab)}" class="${tab === state.homeTab ? 'active' : ''}">${esc(tab)}</button>`,
          ).join('')}
          <button class="source-pill" data-action="open-rules" title="管理 Kazumi 源规则">
            <i></i><span id="source-pill-text">Kazumi 源</span>
          </button>
        </nav>
      </div>
    </header>

    <div class="app">
      <main id="view-root"></main>
    </div>

    <nav class="bottomnav" id="bottom-nav">
      <button data-action="nav" data-view="home" class="active">${icons.home}首页</button>
      <button data-action="nav" data-view="calendar">${icons.newRelease}新片</button>
      <button data-action="nav" data-view="watchlist">${icons.watchlist}追番</button>
      <button data-action="nav" data-view="profile">${icons.profile}我的</button>
    </nav>

    <div id="modal-root"></div>
    <div class="toast-wrap" id="toast-wrap"></div>
  `;

  bindGlobalEvents();
  syncMaxButtonIcon();
  updateHeaderMeta();
}

function syncMaxButtonIcon(): void {
  getCurrentWindow()
    .isMaximized()
    .then((max) => {
      const btn = $('btn-win-max');
      if (!btn) return;
      btn.innerHTML = max ? icons.winRestore : icons.winMax;
      btn.title = max ? '还原' : '最大化';
    })
    .catch(() => {});
}

function updateHeaderMeta(): void {
  const activeRules = state.rules.filter((r) => r.enabled).length;
  const pill = $('source-pill-text');
  if (pill) {
    pill.textContent = `${activeRules}/${state.rules.length} 源可用`;
  }

  const dlActive = state.downloads.filter(
    (d) => d.status === 'downloading' || d.status === 'queued',
  ).length;
  const badge = $('dl-badge');
  if (badge) {
    badge.style.display = dlActive > 0 ? 'grid' : 'none';
    badge.textContent = String(dlActive);
  }

  const tabsEl = $('home-tabs');
  const headerInner = $('header-inner');
  const isHome = state.view === 'home';
  if (tabsEl) {
    tabsEl.style.display = isHome ? 'flex' : 'none';
    tabsEl.querySelectorAll('button[data-action="switch-home-tab"]').forEach((btn) => {
      btn.classList.toggle('active', (btn as HTMLElement).dataset.tab === state.homeTab);
    });
  }
  if (headerInner) {
    headerInner.classList.toggle('compact', !isHome);
  }

  const navActive: ViewName = state.view === 'search' ? 'home' : state.view === 'detail' ? state.prevView : state.view;
  document.querySelectorAll('#bottom-nav button').forEach((btn) => {
    btn.classList.toggle('active', (btn as HTMLElement).dataset.view === navActive);
  });
}

function navigate(nextView: ViewName): void {
  if (state.view === 'detail' && nextView !== 'detail') {
    flushHistoryProgress(true);
    player.detach();
    if (controlsHideTimer !== null) {
      window.clearTimeout(controlsHideTimer);
      controlsHideTimer = null;
    }
    state.detail = null;
    api.closeSnifferWindow().catch(() => {});
  }
  if (state.view === 'home' && nextView !== 'home') {
    stopBannerTimer();
  }
  if (state.view !== 'detail' && nextView === 'detail') {
    state.prevView = state.view;
  }
  state.view = nextView;
  updateHeaderMeta();
  renderCurrentView();
  window.scrollTo({ top: 0, behavior: 'instant' });

  if (nextView === 'home' && !state.homeCache.has(state.homeTab) && !state.homeLoading) {
    void loadHomeFeed(state.homeTab);
  } else if (nextView === 'calendar' && state.calendarDays.length === 0 && !state.calendarLoading) {
    void loadCalendar();
  }
}

function renderCurrentView(): void {
  const root = $('view-root');
  if (!root) return;

  if (state.view === 'home') {
    renderHomeView(root);
  } else if (state.view === 'calendar') {
    renderCalendarView(root);
  } else if (state.view === 'watchlist') {
    renderWatchlistView(root);
  } else if (state.view === 'search') {
    renderSearchView(root);
  } else if (state.view === 'detail' && state.detail) {
    root.innerHTML = renderDetailShell(
      state.settings.defaultSpeed,
      state.settings.volume,
    );
    wireVideoPlayer();
    refreshDetailPanels();
  } else if (state.view === 'profile') {
    root.innerHTML = renderProfilePage({
      profileTab: state.profileTab,
      proxyPort: state.proxyPort,
      proxyToken: state.proxyToken,
      rules: state.rules,
      defaultRepo: state.defaultRepo,
      lastSyncAt: state.lastSyncAt,
      syncing: state.syncing,
      probingRule: state.probingRule,
      probingAll: state.probingAll,
      history: state.history,
      favorites: state.favorites,
      downloads: state.downloads,
      downloadDir: state.downloadDir,
      settings: state.settings,
      version: state.version,
    });
  }
}

function renderHomeView(root: HTMLElement): void {
  const feed = state.homeCache.get(state.homeTab);
  if (state.homeLoading && !feed) {
    root.innerHTML = `
      <section class="home-sec"><div class="banner skeleton"></div></section>
      <section class="home-sec">
        <div class="sec-head"><div class="sec-title">热播榜</div></div>
        <div class="row">${renderSkeletonRow(6)}</div>
      </section>
      <section class="home-sec">
        <div class="sec-head"><div class="sec-title">近期更新</div></div>
        <div class="row">${renderSkeletonRow(6)}</div>
      </section>
    `;
    return;
  }

  if (state.homeError && !feed) {
    root.innerHTML = `
      <div class="view-page">
        ${renderEmpty('加载首页失败', state.homeError)}
        <div style="text-align:center"><button class="btn primary" data-action="retry-home">重新加载</button></div>
      </div>
    `;
    return;
  }

  if (!feed) {
    root.innerHTML = renderEmpty('正在准备内容', '请稍候…');
    return;
  }

  const banners = feed.banners;
  if (state.bannerIndex >= banners.length) state.bannerIndex = 0;

  const bannerHtml = banners.length
    ? `
      <section class="home-sec">
        <div class="banner" id="banner">
          ${banners
            .map((b, idx) => {
              const img = proxyImg(b.cover, state.proxyPort, state.proxyToken);
              const cardPayload: MediaCard = {
                id: b.id,
                title: b.title,
                subtitle: b.slogan,
                cover: b.cover,
                score: null,
                bgmId: b.bgmId,
                sourceName: b.sourceName,
                sourceUrl: b.sourceUrl,
                airDate: null,
                weekday: null,
                tag: b.tag,
                summary: null,
                gradientSeed: idx,
              };
              const encoded = encodeURIComponent(JSON.stringify(cardPayload));
              return `
                <div class="slide${idx === state.bannerIndex ? ' on' : ''}" data-action="open-card" data-card="${esc(encoded)}" style="background:${esc(b.gradient)}">
                  ${img ? `<div class="slide-bg" style="background-image:url('${esc(img)}')"></div>` : ''}
                  <div class="slide-scrim"></div>
                  ${img ? `<div class="slide-art"><img src="${esc(img)}" alt="${esc(b.title)}" data-fallback-img="1" /></div>` : ''}
                  <div class="slide-content">
                    <span class="tag">${esc(b.tag)}</span>
                    <div class="slogan">${esc(b.title)}</div>
                    ${b.slogan && b.slogan !== b.title ? `<div class="banner-sub">${esc(b.slogan)}</div>` : ''}
                    <button class="banner-play-btn" type="button" data-action="open-card" data-card="${esc(encoded)}">▶ 立即观看</button>
                  </div>
                </div>
              `;
            })
            .join('')}
          <button class="banner-arrow left" type="button" data-action="banner-step" data-dir="-1" aria-label="上一张">‹</button>
          <button class="banner-arrow right" type="button" data-action="banner-step" data-dir="1" aria-label="下一张">›</button>
          <div class="dots" id="dots">
            ${banners.map((_, i) => `<i data-action="banner-dot" data-index="${i}" class="${i === state.bannerIndex ? 'on' : ''}"></i>`).join('')}
          </div>
        </div>
      </section>
    `
    : '';

  const latestHist = state.history[0];
  let continueHtml = '';
  if (latestHist && state.settings.continueDismissedId !== latestHist.id) {
    const img = proxyImg(latestHist.cover, state.proxyPort, state.proxyToken);
    const pct =
      latestHist.durationSecs > 0
        ? Math.min(100, Math.max(0, (latestHist.positionSecs / latestHist.durationSecs) * 100))
        : 0;
    const hEncoded = encodeURIComponent(JSON.stringify(latestHist));
    continueHtml = `
      <div class="continue">
        <button class="close-x" data-action="dismiss-continue" data-id="${esc(latestHist.id)}" title="不再提示">✕</button>
        <div class="thumb" style="background:${esc(posterGradient(hashSeed(latestHist.title)))}">
          ${img ? `<img src="${esc(img)}" alt="${esc(latestHist.title)}" data-fallback-img="1" />` : esc(latestHist.title.slice(0, 3))}
        </div>
        <div class="info">
          <b>继续观看《${esc(latestHist.title)}》</b>
          <div class="meta">${esc(latestHist.episodeName || `第 ${latestHist.episodeIndex + 1} 集`)} · 已看 ${esc(formatTime(latestHist.positionSecs))}${latestHist.durationSecs > 0 ? ` / ${esc(formatTime(latestHist.durationSecs))}` : ''}</div>
          <div class="progress"><i style="width:${pct.toFixed(1)}%"></i></div>
        </div>
        <button class="jump" data-action="resume-history" data-history="${esc(hEncoded)}">跳转播放</button>
      </div>
    `;
  }

  const rowBlock = (id: string, title: string, moreText: string, moreAction: string, cards: MediaCard[], ranked = false) => `
    <section class="home-sec">
      <div class="sec-head">
        <div class="sec-title">${esc(title)}</div>
        <button class="sec-more" data-action="${esc(moreAction)}">${esc(moreText)}</button>
      </div>
      <div class="row-wrap">
        <button class="row-arrow left" data-action="scroll-row" data-target="${id}" data-dir="-1" aria-label="向左滚动">‹</button>
        <div class="row" id="${id}">
          ${cards.length ? cards.map((c, i) => renderCard(c, { rank: ranked ? i + 1 : undefined, proxyPort: state.proxyPort, proxyToken: state.proxyToken })).join('') : renderEmpty('暂无内容', '稍后重试或切换分类')}
        </div>
        <button class="row-arrow right" data-action="scroll-row" data-target="${id}" data-dir="1" aria-label="向右滚动">›</button>
      </div>
    </section>
  `;

  root.innerHTML = `
    ${bannerHtml}
    ${rowBlock('row-hot', '热播榜', '完整榜单 ›', 'open-ranking', feed.hot, true)}
    ${continueHtml}
    ${rowBlock('row-recent', feed.recentTitle || '近期更新', '新番时间表 ›', 'open-calendar', feed.recent, false)}
    ${rowBlock('row-rec', '为你推荐', '换一批 ↻', 'shuffle-rec', feed.recommended, false)}
  `;

  startBannerTimer(banners.length);
}

function renderCalendarView(root: HTMLElement): void {
  if (state.calendarLoading && state.calendarDays.length === 0) {
    root.innerHTML = `<div class="view-page"><div class="page-header"><div class="page-title">新番时间表</div></div>${renderSkeletonGrid(12)}</div>`;
    return;
  }
  if (state.calendarError && state.calendarDays.length === 0) {
    root.innerHTML = `<div class="view-page">${renderEmpty('时间表加载失败', state.calendarError)}<div style="text-align:center"><button class="btn primary" data-action="retry-calendar">重试</button></div></div>`;
    return;
  }
  const active =
    state.calendarDays.find((d) => d.weekdayId === state.calendarDayId) ??
    state.calendarDays[0];
  const todayId = todayWeekdayId();

  root.innerHTML = `
    <div class="view-page">
      <div class="page-header">
        <div class="page-title">新番时间表</div>
        <button class="btn sm" data-action="retry-calendar">刷新</button>
      </div>
      <div class="chip-row">
        ${state.calendarDays
          .map(
            (d) => `<button class="chip${d.weekdayId === active?.weekdayId ? ' active' : ''}" data-action="calendar-day" data-id="${d.weekdayId}">${esc(d.nameCn)}${d.weekdayId === todayId ? ' (今天)' : ''} · ${d.items.length}</button>`,
          )
          .join('')}
      </div>
      ${
        active && active.items.length
          ? `<div class="grid-cards">${active.items
              .map((c) => renderCard(c, { proxyPort: state.proxyPort, proxyToken: state.proxyToken }))
              .join('')}</div>`
          : renderEmpty('当天暂无排期', '可切换其他星期查看。')
      }
    </div>
  `;
}

function renderWatchlistView(root: HTMLElement): void {
  const cards: MediaCard[] = state.favorites.map((f, idx) => ({
    id: f.id,
    title: f.title,
    subtitle: f.subtitle || (f.sourceName ? `来源：${f.sourceName}` : '已追番'),
    cover: f.cover,
    score: f.score,
    bgmId: f.bgmId,
    sourceName: f.sourceName,
    sourceUrl: f.sourceUrl,
    airDate: null,
    weekday: null,
    tag: null,
    summary: null,
    gradientSeed: idx + hashSeed(f.title),
  }));

  root.innerHTML = `
    <div class="view-page">
      <div class="page-header">
        <div class="page-title">我的追番 (${cards.length})</div>
      </div>
      ${
        cards.length
          ? `<div class="grid-cards">${cards
              .map(
                (c) => `
                <div>
                  ${renderCard(c, { proxyPort: state.proxyPort, proxyToken: state.proxyToken })}
                  <button class="btn sm danger" style="width:100%;margin-top:6px" data-action="remove-fav" data-id="${esc(c.id)}">取消追番</button>
                </div>`,
              )
              .join('')}</div>`
          : renderEmpty('还没有追番', '在任意作品详情页点击“追番收藏”即可加入列表。')
      }
    </div>
  `;
}

function renderSearchView(root: HTMLElement): void {
  const kw = state.searchKeyword.trim();
  const histHtml =
    state.settings.searchHistory.length > 0
      ? `
        <div style="margin-bottom:18px">
          <div style="display:flex;align-items:center;justify-content:space-between;margin-bottom:8px">
            <span style="font-size:13px;color:var(--text-muted)">搜索历史</span>
            <button class="sec-more" data-action="clear-search-history">清空</button>
          </div>
          <div class="chip-row" style="margin-bottom:0">
            ${state.settings.searchHistory
              .map((h) => `<button class="chip" data-action="quick-search" data-kw="${esc(h)}">${esc(h)}</button>`)
              .join('')}
          </div>
        </div>
      `
      : '';

  if (!kw) {
    root.innerHTML = `
      <div class="view-page">
        <div class="page-header"><div class="page-title">搜索</div></div>
        ${histHtml}
        ${renderEmpty('输入关键词开始搜索', '将同时检索 Bangumi 番剧库与所有已启用的 Kazumi 片源。')}
      </div>
    `;
    return;
  }

  const bgmSection = state.searchBgmLoading
    ? renderSkeletonRow(6)
    : state.searchBgmItems.length
      ? `<div class="grid-cards">${state.searchBgmItems
          .map((c) => renderCard(c, { proxyPort: state.proxyPort, proxyToken: state.proxyToken }))
          .join('')}</div>`
      : renderEmpty('Bangumi 无匹配条目', '下方仍会展示 Kazumi 片源直接搜索结果。');

  const srcSection = state.searchSourcesLoading
    ? `<div class="panel-card" style="display:flex;align-items:center;gap:12px"><div class="spinner" style="width:22px;height:22px"></div><span style="font-size:13.5px;color:var(--text-soft)">正在并发检索已启用 Kazumi 片源…</span></div>`
    : state.searchSourceResponses.length
      ? state.searchSourceResponses
          .map((resp) => {
            const statusBadge = resp.captchaRequired
              ? `<span class="pill yellow">需验证码</span>`
              : resp.error
                ? `<span class="pill red">${esc(resp.error)}</span>`
                : `<span class="pill ${resp.items.length ? 'green' : ''}">${resp.items.length} 条 · ${resp.elapsedMs}ms</span>`;
            const chips = resp.items.length
              ? `<div class="source-results-list">${resp.items
                  .slice(0, 20)
                  .map((it) => {
                    const card: MediaCard = {
                      id: `src:${it.ruleName}:${it.sourceUrl}`,
                      title: it.title,
                      subtitle: `来自 ${it.ruleName}`,
                      cover: it.cover,
                      score: null,
                      bgmId: null,
                      sourceName: it.ruleName,
                      sourceUrl: it.sourceUrl,
                      airDate: null,
                      weekday: null,
                      tag: it.ruleName,
                      summary: null,
                      gradientSeed: hashSeed(it.title),
                    };
                    return `<button class="source-result-chip" data-action="open-card" data-card="${esc(encodeURIComponent(JSON.stringify(card)))}">${esc(it.title)}</button>`;
                  })
                  .join('')}</div>`
              : `<div style="font-size:12.5px;color:var(--text-muted)">无匹配结果</div>`;
            return `
              <div class="source-group-card">
                <div class="source-group-head">
                  <div class="name"><span>${esc(resp.ruleName)}</span></div>
                  ${statusBadge}
                </div>
                ${chips}
              </div>
            `;
          })
          .join('')
      : renderEmpty('无 Kazumi 源结果', '请在“我的 → 源规则”检查是否启用了可用源。');

  root.innerHTML = `
    <div class="view-page">
      <div class="page-header">
        <div class="page-title">搜索 “${esc(kw)}”</div>
        <button class="btn sm" data-action="quick-search" data-kw="${esc(kw)}">重新检索</button>
      </div>
      ${histHtml}
      <div class="search-group">
        <div class="sec-head"><div class="sec-title">Bangumi 作品库</div></div>
        ${bgmSection}
      </div>
      <div class="search-group">
        <div class="sec-head"><div class="sec-title">Kazumi 多源直搜</div></div>
        ${srcSection}
      </div>
    </div>
  `;
}

function renderModal(): void {
  const root = $('modal-root');
  if (!root) return;
  const m = state.modal;
  if (!m) {
    root.innerHTML = '';
    return;
  }
  if (m.kind === 'ranking') {
    root.innerHTML = `
      <div class="modal-backdrop" data-action="close-modal-bg">
        <div class="modal-card" style="width:min(920px,100%)">
          <div class="modal-head">
            <h3>${esc(m.title)}</h3>
            <button class="close-x" data-action="close-modal">✕</button>
          </div>
          <div class="grid-cards">
            ${m.items
              .map((c, i) =>
                renderCard(c, {
                  rank: i + 1,
                  proxyPort: state.proxyPort,
                  proxyToken: state.proxyToken,
                }),
              )
              .join('')}
          </div>
        </div>
      </div>
    `;
  } else if (m.kind === 'importRule') {
    root.innerHTML = `
      <div class="modal-backdrop" data-action="close-modal-bg">
        <div class="modal-card">
          <div class="modal-head">
            <h3>导入 Kazumi 源规则</h3>
            <button class="close-x" data-action="close-modal">✕</button>
          </div>
          <p style="font-size:13px;color:var(--text-muted);margin-bottom:10px">
            支持粘贴标准 Kazumi JSON 规则或 <code>kazumi://...</code> 分享链接。
          </p>
          <textarea id="import-rule-text" class="input" placeholder='{"api":"4","name":"示例源","baseURL":"https://...","searchURL":"..."}'></textarea>
          <div style="display:flex;justify-content:flex-end;gap:8px;margin-top:12px">
            <button class="btn" data-action="close-modal">取消</button>
            <button class="btn primary" data-action="submit-import-rule">确认导入</button>
          </div>
        </div>
      </div>
    `;
  } else if (m.kind === 'viewRule') {
    root.innerHTML = `
      <div class="modal-backdrop" data-action="close-modal-bg">
        <div class="modal-card">
          <div class="modal-head">
            <h3>规则 JSON · ${esc(m.rule.name)}</h3>
            <button class="close-x" data-action="close-modal">✕</button>
          </div>
          <textarea class="input" readonly>${esc(m.rule.rawJson)}</textarea>
          <div style="display:flex;justify-content:flex-end;gap:8px;margin-top:12px">
            <button class="btn primary" data-action="close-modal">关闭</button>
          </div>
        </div>
      </div>
    `;
  }
}

async function loadHomeFeed(tab: string, shuffle = false): Promise<void> {
  state.homeLoading = true;
  state.homeError = null;
  if (state.view === 'home') renderCurrentView();
  try {
    const feed = await api.homeFeed(tab, shuffle);
    state.homeCache.set(tab, feed);
    state.bannerIndex = 0;
  } catch (err) {
    state.homeError = String(err);
    toast(`加载${tab}失败: ${err}`, true);
  } finally {
    state.homeLoading = false;
    if (state.view === 'home') renderCurrentView();
  }
}

async function loadCalendar(force = false): Promise<void> {
  if (force) state.calendarDays = [];
  state.calendarLoading = true;
  state.calendarError = null;
  if (state.view === 'calendar') renderCurrentView();
  try {
    state.calendarDays = await api.calendar();
  } catch (err) {
    state.calendarError = String(err);
    toast(`加载时间表失败: ${err}`, true);
  } finally {
    state.calendarLoading = false;
    if (state.view === 'calendar') renderCurrentView();
  }
}

async function runSearch(keyword: string): Promise<void> {
  const kw = keyword.trim();
  const input = $('search-input') as HTMLInputElement | null;
  const clearBtn = $('search-clear');
  if (input) input.value = kw;
  if (clearBtn) clearBtn.classList.toggle('show', kw.length > 0);

  state.searchKeyword = kw;
  if (!kw) {
    navigate('search');
    return;
  }

  state.searchSeq += 1;
  const seq = state.searchSeq;
  state.searchBgmLoading = true;
  state.searchSourcesLoading = true;
  state.searchBgmItems = [];
  state.searchSourceResponses = [];
  navigate('search');

  api
    .pushSearchHistory(kw)
    .then((list) => {
      state.settings.searchHistory = list;
    })
    .catch(() => {});

  const bgmP = api
    .searchBangumi(kw, 18, 0)
    .then((items) => {
      if (state.searchSeq !== seq) return;
      state.searchBgmItems = items;
    })
    .catch((err) => {
      if (state.searchSeq !== seq) return;
      toast(`Bangumi 搜索失败: ${err}`, true);
    })
    .finally(() => {
      if (state.searchSeq !== seq) return;
      state.searchBgmLoading = false;
      if (state.view === 'search') renderCurrentView();
    });

  const srcP = api
    .searchAllRules(kw)
    .then((resps) => {
      if (state.searchSeq !== seq) return;
      state.searchSourceResponses = resps;
    })
    .catch((err) => {
      if (state.searchSeq !== seq) return;
      toast(`片源搜索失败: ${err}`, true);
    })
    .finally(() => {
      if (state.searchSeq !== seq) return;
      state.searchSourcesLoading = false;
      if (state.view === 'search') renderCurrentView();
    });

  await Promise.all([bgmP, srcP]);
}

function isDetailFavorited(d: DetailState): boolean {
  return state.favorites.some((f) => f.id === d.id);
}

function refreshDetailPanels(): void {
  const d = state.detail;
  if (!d || state.view !== 'detail') return;
  const topEl = $('detail-top-actions');
  if (topEl) topEl.innerHTML = renderDetailTopActions(d, isDetailFavorited(d));

  const overlayEl = $('player-overlay');
  if (overlayEl) {
    const ov = renderPlayerOverlayHtml(d);
    overlayEl.classList.toggle('hidden', ov.hidden);
    overlayEl.innerHTML = ov.html;
  }

  const metaEl = $('detail-meta-bar');
  if (metaEl) metaEl.innerHTML = renderDetailMetaHtml(d, state.proxyPort, state.proxyToken);

  const sideEl = $('detail-side-panel');
  if (sideEl) sideEl.innerHTML = renderDetailSidePanelHtml(d);
}

async function openCardDetail(
  card: MediaCard,
  resume?: {
    sourceName?: string;
    sourceUrl?: string;
    roadIndex?: number;
    episodeIndex?: number;
    positionSecs?: number;
  },
): Promise<void> {
  detailSeq += 1;
  const seq = detailSeq;
  state.modal = null;
  renderModal();

  const d: DetailState = {
    id: card.id,
    title: card.title,
    originalName: '',
    cover: card.cover,
    bgmId: card.bgmId,
    subtitle: card.subtitle,
    summary: card.summary ?? '',
    score: card.score,
    rank: null,
    date: card.airDate ?? '',
    totalEpisodes: 0,
    tags: card.tag ? [card.tag] : [],
    sources: [],
    sourcesLoading: true,
    activeSourceName: resume?.sourceName ?? card.sourceName ?? '',
    activeSourceUrl: resume?.sourceUrl ?? card.sourceUrl ?? '',
    chapters: null,
    chaptersLoading: false,
    activeRoadIndex: resume?.roadIndex ?? 0,
    activeEpisodeIndex: resume?.episodeIndex ?? 0,
    resumePosition: resume?.positionSecs ?? 0,
    stream: null,
    streamLoading: false,
    streamError: null,
    isLocal: false,
    localTaskId: null,
    sessionSeq: seq,
    lastSavedAt: 0,
  };
  state.detail = d;
  navigate('detail');

  // 1) Fetch Bangumi metadata if available.
  if (d.bgmId) {
    api
      .subjectDetail(d.bgmId)
      .then((info) => {
        if (state.detail?.sessionSeq !== seq) return;
        d.originalName = info.originalName;
        d.summary = info.summary || d.summary;
        d.cover = info.cover || d.cover;
        d.score = info.score ?? d.score;
        d.rank = info.rank;
        d.date = info.date || d.date;
        d.totalEpisodes = info.totalEpisodes;
        d.tags = info.tags.length ? info.tags : d.tags;
        refreshDetailPanels();
      })
      .catch(() => {});
  }

  // 2) If we already have a concrete Kazumi source+url, load chapters right away.
  if (d.activeSourceName && d.activeSourceUrl) {
    void loadChaptersForDetail(d.activeSourceName, d.activeSourceUrl, seq, true);
  }

  // 3) Concurrently search all enabled Kazumi rules for switching / matching.
  void searchSourcesForDetail(d.title, seq, !d.activeSourceUrl);
}

async function searchSourcesForDetail(
  keyword: string,
  seq: number,
  autoSelectFirst: boolean,
): Promise<void> {
  const d = state.detail;
  if (!d || d.sessionSeq !== seq) return;
  d.sourcesLoading = true;
  refreshDetailPanels();
  try {
    const resps = await api.searchAllRules(keyword);
    if (state.detail?.sessionSeq !== seq) return;
    d.sources = resps;
    d.sourcesLoading = false;
    // Update rule statuses summary in background.
    api.listRules().then((list) => {
      state.rules = list;
      updateHeaderMeta();
    }).catch(() => {});

    if (autoSelectFirst && !d.activeSourceUrl) {
      const firstHit = resps.find((r) => r.items.length > 0);
      if (firstHit) {
        const best = pickBestMatch(keyword, firstHit.items);
        d.activeSourceName = best.ruleName;
        d.activeSourceUrl = best.sourceUrl;
        void loadChaptersForDetail(best.ruleName, best.sourceUrl, seq, true);
      } else {
        d.streamError = '未在已启用的 Kazumi 片源中匹配到资源，可尝试缩短标题重新搜索或在“我的 → 源规则”启用更多源。';
      }
    }
    refreshDetailPanels();
  } catch (err) {
    if (state.detail?.sessionSeq !== seq) return;
    d.sourcesLoading = false;
    toast(`搜源失败: ${err}`, true);
    refreshDetailPanels();
  }
}

function pickBestMatch<T extends { title: string }>(keyword: string, items: T[]): T {
  const norm = (s: string) => s.toLowerCase().replace(/\s+/g, '');
  const kw = norm(keyword);
  return (
    items.find((i) => norm(i.title) === kw) ??
    items.find((i) => norm(i.title).includes(kw)) ??
    items[0]
  );
}

async function loadChaptersForDetail(
  ruleName: string,
  sourceUrl: string,
  seq: number,
  autoPlay: boolean,
): Promise<void> {
  const d = state.detail;
  if (!d || d.sessionSeq !== seq) return;
  d.activeSourceName = ruleName;
  d.activeSourceUrl = sourceUrl;
  d.chaptersLoading = true;
  d.streamError = null;
  refreshDetailPanels();

  try {
    const ch = await api.fetchChapters(ruleName, sourceUrl);
    if (state.detail?.sessionSeq !== seq) return;
    d.chapters = ch;
    d.chaptersLoading = false;
    if (ch.roads.length === 0) {
      d.streamError = ch.error || '该片源未返回可用剧集，请尝试切换其他 Kazumi 片源。';
      refreshDetailPanels();
      return;
    }
    d.activeRoadIndex = Math.min(d.activeRoadIndex, ch.roads.length - 1);
    const eps = ch.roads[d.activeRoadIndex].episodes;
    if (eps.length > 0) {
      d.activeEpisodeIndex = Math.min(d.activeEpisodeIndex, eps.length - 1);
      if (autoPlay) {
        await playEpisode(d.activeEpisodeIndex, false, false);
        return;
      }
    }
    refreshDetailPanels();
  } catch (err) {
    if (state.detail?.sessionSeq !== seq) return;
    d.chaptersLoading = false;
    d.streamError = String(err);
    refreshDetailPanels();
  }
}

async function playEpisode(
  epIndex: number,
  forceWebview = false,
  showWindow = false,
): Promise<void> {
  const d = state.detail;
  if (!d || !d.chapters) return;
  const road = d.chapters.roads[d.activeRoadIndex];
  const ep = road?.episodes[epIndex];
  if (!ep) return;

  const seq = d.sessionSeq;
  const prevEpIdx = d.activeEpisodeIndex;
  d.activeEpisodeIndex = epIndex;
  const startAt =
    d.resumePosition > 2 && prevEpIdx === epIndex
      ? d.resumePosition
      : state.settings.skipIntroSecs > 0
        ? state.settings.skipIntroSecs
        : 0;
  d.resumePosition = 0;
  d.streamLoading = true;
  d.streamError = null;
  d.stream = null;
  refreshDetailPanels();

  try {
    const stream = await api.resolveStream({
      ruleName: d.activeSourceName,
      episodeUrl: ep.url,
      referer: d.chapters.referer,
      forceWebview,
      showWindow,
    });
    if (state.detail?.sessionSeq !== seq || d.activeEpisodeIndex !== epIndex) return;
    d.stream = stream;
    d.streamLoading = false;
    d.streamError = null;
    refreshDetailPanels();

    player.loadSource(stream.playUrl, stream.isHls, {
      startAt,
      speed: state.settings.defaultSpeed,
      volume: state.settings.volume,
      onReady: () => {
        flushHistoryProgress(true);
      },
      onError: (msg) => {
        if (state.detail?.sessionSeq !== seq) return;
        d.streamError = msg;
        refreshDetailPanels();
      },
    });
  } catch (err) {
    if (state.detail?.sessionSeq !== seq) return;
    d.streamLoading = false;
    d.streamError = String(err);
    refreshDetailPanels();
  }
}

async function playLocalDownload(taskId: string): Promise<void> {
  const task = state.downloads.find((t) => t.id === taskId);
  if (!task) return;
  try {
    const localUrl = await api.registerLocalDownloadUrl(taskId);
    detailSeq += 1;
    const seq = detailSeq;
    state.detail = {
      id: `local:${task.id}`,
      title: task.animeTitle,
      originalName: '',
      cover: task.cover,
      bgmId: null,
      subtitle: task.episodeName,
      summary: `离线文件：${task.filePath}`,
      score: null,
      rank: null,
      date: '',
      totalEpisodes: 0,
      tags: ['本地下载', task.sourceName],
      sources: [],
      sourcesLoading: false,
      activeSourceName: task.sourceName,
      activeSourceUrl: '',
      chapters: {
        ruleName: task.sourceName,
        sourceUrl: '',
        roads: [
          {
            name: '本地',
            episodes: [{ name: task.episodeName, url: localUrl, index: 0, isDirect: true }],
          },
        ],
        referer: '',
        useWebview: false,
        error: null,
      },
      chaptersLoading: false,
      activeRoadIndex: 0,
      activeEpisodeIndex: 0,
      resumePosition: 0,
      stream: {
        rawUrl: localUrl,
        playUrl: localUrl,
        referer: '',
        userAgent: '',
        isHls: false,
        method: 'local',
      },
      streamLoading: false,
      streamError: null,
      isLocal: true,
      localTaskId: task.id,
      sessionSeq: seq,
      lastSavedAt: 0,
    };
    navigate('detail');
    player.loadSource(localUrl, false, {
      speed: state.settings.defaultSpeed,
      volume: state.settings.volume,
      onError: (msg) => {
        if (state.detail?.sessionSeq !== seq) return;
        state.detail.streamError = `${msg}（若是 HLS 合并的 .ts 文件，请点击“打开下载目录”使用 PotPlayer / VLC 播放）`;
        refreshDetailPanels();
      },
    });
  } catch (err) {
    toast(`打开本地视频失败: ${err}`, true);
  }
}

function flushHistoryProgress(force = false): void {
  const d = state.detail;
  if (!d || d.isLocal || !d.activeSourceName || !d.activeSourceUrl) return;
  const ep = getCurrentEpisode(d);
  if (!ep) return;
  const now = Date.now();
  if (!force && now - d.lastSavedAt < 5000) return;

  const video = $('video-el') as HTMLVideoElement | null;
  const positionSecs = video && Number.isFinite(video.currentTime) ? video.currentTime : 0;
  const durationSecs = video && Number.isFinite(video.duration) ? video.duration : 0;
  d.lastSavedAt = now;

  const item: HistoryItem = {
    id: d.id,
    title: d.title,
    cover: d.cover,
    bgmId: d.bgmId,
    sourceName: d.activeSourceName,
    sourceUrl: d.activeSourceUrl,
    roadIndex: d.activeRoadIndex,
    episodeIndex: d.activeEpisodeIndex,
    episodeName: ep.name,
    episodeUrl: ep.url,
    positionSecs,
    durationSecs,
    updatedAt: now,
  };

  state.history = [item, ...state.history.filter((h) => h.id !== item.id)].slice(0, 200);
  api.upsertHistory(item).catch(() => {});
}

function wireVideoPlayer(): void {
  const video = $('video-el') as HTMLVideoElement | null;
  const stage = $('player-stage');
  const btnPlay = $('btn-play');
  const btnNext = $('btn-next');
  const btnMute = $('btn-mute');
  const btnPip = $('btn-pip');
  const btnFull = $('btn-full');
  const seekWrap = $('seek-wrap');
  const seekPlayed = $('seek-played');
  const seekBuffered = $('seek-buffered');
  const ctrlTime = $('ctrl-time');
  const speedSel = $('speed-select') as HTMLSelectElement | null;
  const volSlider = $('vol-slider') as HTMLInputElement | null;

  if (!video || !stage) return;

  const togglePlay = () => {
    if (video.paused) video.play().catch(() => {});
    else video.pause();
  };

  const toggleMute = () => {
    video.muted = !video.muted;
    if (btnMute) btnMute.innerHTML = video.muted || video.volume === 0 ? icons.mute : icons.volume;
  };

  const toggleFullscreen = async () => {
    const win = getCurrentWindow();
    if (document.fullscreenElement) {
      await document.exitFullscreen().catch(() => {});
      await win.setFullscreen(false).catch(() => {});
    } else {
      await stage.requestFullscreen().catch(async () => {
        const cur = await win.isFullscreen().catch(() => false);
        await win.setFullscreen(!cur).catch(() => {});
      });
    }
  };

  const nextEpisode = () => {
    const d = state.detail;
    if (!d || d.isLocal || !d.chapters) return;
    const road = d.chapters.roads[d.activeRoadIndex];
    if (road && d.activeEpisodeIndex + 1 < road.episodes.length) {
      void playEpisode(d.activeEpisodeIndex + 1);
    } else {
      toast('已是最后一集');
    }
  };

  const bumpControls = () => {
    stage.classList.remove('controls-hidden');
    if (controlsHideTimer !== null) window.clearTimeout(controlsHideTimer);
    if (!video.paused) {
      controlsHideTimer = window.setTimeout(() => {
        stage.classList.add('controls-hidden');
      }, 2800);
    }
  };

  player.attach(video, (key) => {
    if (key === ' ') togglePlay();
    else if (key === 'ArrowLeft') video.currentTime = Math.max(0, video.currentTime - 5);
    else if (key === 'ArrowRight') video.currentTime = Math.min(video.duration || Infinity, video.currentTime + 5);
    else if (key === 'ArrowUp') {
      video.volume = Math.min(1, video.volume + 0.05);
      if (volSlider) volSlider.value = String(video.volume);
    } else if (key === 'ArrowDown') {
      video.volume = Math.max(0, video.volume - 0.05);
      if (volSlider) volSlider.value = String(video.volume);
    } else if (key === 'f' || key === 'F') void toggleFullscreen();
    else if (key === 'm' || key === 'M') toggleMute();
    bumpControls();
  });

  video.addEventListener('play', () => {
    if (btnPlay) btnPlay.innerHTML = icons.pause;
    bumpControls();
  });
  video.addEventListener('pause', () => {
    if (btnPlay) btnPlay.innerHTML = icons.play;
    stage.classList.remove('controls-hidden');
    flushHistoryProgress(true);
  });
  video.addEventListener('ended', () => {
    flushHistoryProgress(true);
    if (state.settings.autoNext && state.detail && !state.detail.isLocal) {
      nextEpisode();
    }
  });
  video.addEventListener('timeupdate', () => {
    const cur = video.currentTime || 0;
    const dur = video.duration || 0;
    if (seekPlayed) seekPlayed.style.width = dur > 0 ? `${(cur / dur) * 100}%` : '0%';
    if (ctrlTime) ctrlTime.textContent = `${formatTime(cur)} / ${formatTime(dur)}`;
    if (seekBuffered && video.buffered.length > 0 && dur > 0) {
      const end = video.buffered.end(video.buffered.length - 1);
      seekBuffered.style.width = `${Math.min(100, (end / dur) * 100)}%`;
    }
    flushHistoryProgress(false);
  });
  video.addEventListener('click', togglePlay);
  video.addEventListener('dblclick', () => void toggleFullscreen());

  stage.addEventListener('mousemove', bumpControls);
  stage.addEventListener('mouseleave', () => {
    if (!video.paused) stage.classList.add('controls-hidden');
  });

  btnPlay?.addEventListener('click', togglePlay);
  btnNext?.addEventListener('click', nextEpisode);
  btnMute?.addEventListener('click', toggleMute);
  btnFull?.addEventListener('click', () => void toggleFullscreen());
  btnPip?.addEventListener('click', async () => {
    try {
      if (document.pictureInPictureElement) await document.exitPictureInPicture();
      else if (video.requestPictureInPicture) await video.requestPictureInPicture();
    } catch {
      toast('当前环境暂不支持画中画', true);
    }
  });

  seekWrap?.addEventListener('click', (e) => {
    const rect = seekWrap.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    if (Number.isFinite(video.duration) && video.duration > 0) {
      video.currentTime = ratio * video.duration;
    }
  });

  speedSel?.addEventListener('change', () => {
    const sp = Number(speedSel.value) || 1;
    video.playbackRate = sp;
    state.settings.defaultSpeed = sp;
  });

  volSlider?.addEventListener('input', () => {
    const v = Number(volSlider.value);
    video.volume = v;
    video.muted = v === 0;
    state.settings.volume = v;
    if (btnMute) btnMute.innerHTML = video.muted ? icons.mute : icons.volume;
  });
}

function bindGlobalEvents(): void {
  // Capture-phase fallback for broken poster images (no inline onerror handlers).
  document.addEventListener(
    'error',
    (e) => {
      const target = e.target;
      if (!(target instanceof HTMLImageElement)) return;
      if (target.dataset.fallbackImg !== '1') return;
      target.style.display = 'none';
      const poster = target.closest('.poster');
      if (poster) {
        poster.classList.remove('has-cover');
        const pt = poster.querySelector('.pt') as HTMLElement | null;
        if (pt) pt.style.display = '';
      }
      const art = target.closest('.slide-art') as HTMLElement | null;
      if (art) art.style.display = 'none';
    },
    true,
  );

  // Search form
  const form = $('search-form');
  const input = $('search-input') as HTMLInputElement | null;
  const clearBtn = $('search-clear');
  form?.addEventListener('submit', (e) => {
    e.preventDefault();
    void runSearch(input?.value ?? '');
  });
  input?.addEventListener('input', () => {
    clearBtn?.classList.toggle('show', (input.value ?? '').length > 0);
  });
  clearBtn?.addEventListener('click', () => {
    if (input) {
      input.value = '';
      input.focus();
    }
    clearBtn.classList.remove('show');
    state.searchKeyword = '';
    if (state.view === 'search') renderCurrentView();
  });

  // Delegated clicks
  document.addEventListener('click', (e) => {
    const target = e.target as HTMLElement | null;
    if (!target) return;

    const actionEl = target.closest('[data-action]') as HTMLElement | null;
    if (!actionEl) return;
    const action = actionEl.dataset.action;
    if (!action) return;

    // Ignore checkbox clicks here; handled by change event.
    if (actionEl.tagName === 'INPUT' && (actionEl as HTMLInputElement).type === 'checkbox') {
      return;
    }

    if (action === 'close-modal-bg') {
      if (target === actionEl) {
        state.modal = null;
        renderModal();
      }
      return;
    }

    void handleAction(action, actionEl);
  });

  document.addEventListener('change', (e) => {
    const target = e.target as HTMLElement | null;
    if (!(target instanceof HTMLInputElement)) return;
    if (target.dataset.action === 'toggle-rule') {
      const name = target.dataset.name;
      if (!name) return;
      api
        .toggleRule(name, target.checked)
        .then((list) => {
          state.rules = list;
          updateHeaderMeta();
          renderCurrentView();
        })
        .catch((err) => toast(`切换源失败: ${err}`, true));
    }
  });

  window.addEventListener('resize', () => {
    syncMaxButtonIcon();
  });

  window.addEventListener('beforeunload', () => {
    flushHistoryProgress(true);
  });
}

async function handleAction(action: string, el: HTMLElement): Promise<void> {
  switch (action) {
    case 'win-min':
      await getCurrentWindow().minimize().catch(() => {});
      break;
    case 'win-max':
      await getCurrentWindow().toggleMaximize().catch(() => {});
      syncMaxButtonIcon();
      break;
    case 'win-close':
      flushHistoryProgress(true);
      await getCurrentWindow().close().catch(() => {});
      break;
    case 'go-home':
      navigate('home');
      break;
    case 'nav': {
      const view = el.dataset.view as ViewName | undefined;
      if (view) navigate(view);
      break;
    }
    case 'open-downloads':
      state.profileTab = 'downloads';
      navigate('profile');
      break;
    case 'open-history':
      state.profileTab = 'history';
      navigate('profile');
      break;
    case 'open-rules':
      state.profileTab = 'rules';
      navigate('profile');
      break;
    case 'open-calendar':
      navigate('calendar');
      break;
    case 'switch-home-tab': {
      const tab = el.dataset.tab ?? '推荐';
      if (tab === state.homeTab && state.homeCache.has(tab)) return;
      state.homeTab = tab;
      state.bannerIndex = 0;
      updateHeaderMeta();
      if (state.homeCache.has(tab)) renderCurrentView();
      else void loadHomeFeed(tab);
      break;
    }
    case 'retry-home':
      void loadHomeFeed(state.homeTab, true);
      break;
    case 'shuffle-rec':
      void loadHomeFeed(state.homeTab, true);
      break;
    case 'banner-dot': {
      const idx = Number(el.dataset.index ?? 0);
      state.bannerIndex = idx;
      updateBannerDom();
      const feed = state.homeCache.get(state.homeTab);
      if (feed) startBannerTimer(feed.banners.length);
      break;
    }
    case 'banner-step': {
      const feed = state.homeCache.get(state.homeTab);
      if (!feed || feed.banners.length <= 1) break;
      const dir = Number(el.dataset.dir ?? 1);
      state.bannerIndex = (state.bannerIndex + dir + feed.banners.length) % feed.banners.length;
      updateBannerDom();
      startBannerTimer(feed.banners.length);
      break;
    }
    case 'scroll-row': {
      const targetId = el.dataset.target;
      const dir = Number(el.dataset.dir ?? 1);
      const row = targetId ? $(targetId) : null;
      if (row) row.scrollBy({ left: dir * Math.max(360, row.clientWidth * 0.78), behavior: 'smooth' });
      break;
    }
    case 'open-ranking': {
      const feed = state.homeCache.get(state.homeTab);
      if (feed?.hot.length) {
        state.modal = { kind: 'ranking', title: `${state.homeTab} · 完整热播榜`, items: feed.hot };
        renderModal();
      }
      break;
    }
    case 'open-card': {
      const card = decodeData<MediaCard>(el.dataset.card);
      if (card) void openCardDetail(card);
      break;
    }
    case 'dismiss-continue': {
      const id = el.dataset.id ?? null;
      state.settings.continueDismissedId = id;
      renderCurrentView();
      api.updateSettings({ ...state.settings }).catch(() => {});
      break;
    }
    case 'resume-history': {
      const h = decodeData<HistoryItem>(el.dataset.history);
      if (!h) break;
      const card: MediaCard = {
        id: h.id,
        title: h.title,
        subtitle: h.episodeName,
        cover: h.cover,
        score: null,
        bgmId: h.bgmId,
        sourceName: h.sourceName,
        sourceUrl: h.sourceUrl,
        airDate: null,
        weekday: null,
        tag: null,
        summary: null,
        gradientSeed: hashSeed(h.title),
      };
      void openCardDetail(card, {
        sourceName: h.sourceName,
        sourceUrl: h.sourceUrl,
        roadIndex: h.roadIndex,
        episodeIndex: h.episodeIndex,
        positionSecs: h.positionSecs,
      });
      break;
    }
    case 'calendar-day': {
      state.calendarDayId = Number(el.dataset.id ?? todayWeekdayId());
      renderCurrentView();
      break;
    }
    case 'retry-calendar':
      void loadCalendar(true);
      break;
    case 'remove-fav': {
      const id = el.dataset.id;
      if (!id) break;
      await api.removeFavorite(id);
      state.favorites = state.favorites.filter((f) => f.id !== id);
      toast('已取消追番');
      renderCurrentView();
      break;
    }
    case 'quick-search': {
      void runSearch(el.dataset.kw ?? '');
      break;
    }
    case 'clear-search-history': {
      await api.clearSearchHistory();
      state.settings.searchHistory = [];
      toast('已清空搜索历史');
      renderCurrentView();
      break;
    }
    case 'detail-back':
      navigate(state.prevView === 'detail' ? 'home' : state.prevView);
      break;
    case 'detail-toggle-fav': {
      const d = state.detail;
      if (!d || d.isLocal) break;
      const item: FavoriteItem = {
        id: d.id,
        title: d.title,
        cover: d.cover,
        subtitle: d.subtitle || (d.activeSourceName ? `来源：${d.activeSourceName}` : ''),
        score: d.score,
        bgmId: d.bgmId,
        sourceName: d.activeSourceName || null,
        sourceUrl: d.activeSourceUrl || null,
        addedAt: Date.now(),
      };
      try {
        const added = await api.toggleFavorite(item);
        if (added) {
          state.favorites = [item, ...state.favorites.filter((f) => f.id !== item.id)];
          toast('已加入追番');
        } else {
          state.favorites = state.favorites.filter((f) => f.id !== item.id);
          toast('已取消追番');
        }
        refreshDetailPanels();
      } catch (err) {
        toast(`操作失败: ${err}`, true);
      }
      break;
    }
    case 'detail-download-ep': {
      const d = state.detail;
      const ep = d ? getCurrentEpisode(d) : null;
      if (!d || !ep || !d.stream?.rawUrl) break;
      try {
        const task = await api.enqueueDownload({
          animeId: d.id,
          animeTitle: d.title,
          episodeName: ep.name,
          sourceName: d.activeSourceName,
          cover: d.cover,
          streamUrl: d.stream.rawUrl,
          referer: d.stream.referer,
        });
        state.downloads = [task, ...state.downloads];
        updateHeaderMeta();
        syncDownloadPolling();
        toast(`已加入下载：${ep.name}`);
      } catch (err) {
        toast(`下载失败: ${err}`, true);
      }
      break;
    }
    case 'detail-retry-stream':
      if (state.detail) void playEpisode(state.detail.activeEpisodeIndex, false, false);
      break;
    case 'detail-force-sniff':
      if (state.detail) void playEpisode(state.detail.activeEpisodeIndex, true, false);
      break;
    case 'detail-show-sniffer':
      await api.showSnifferWindow().catch(() => {});
      if (state.detail) void playEpisode(state.detail.activeEpisodeIndex, true, true);
      break;
    case 'detail-refresh-sources':
      if (state.detail && !state.detail.isLocal) {
        void searchSourcesForDetail(state.detail.title, state.detail.sessionSeq, true);
      }
      break;
    case 'detail-select-source': {
      const d = state.detail;
      const rule = el.dataset.rule;
      if (!d || !rule) break;
      const hit = d.sources.find((s) => s.ruleName === rule);
      if (hit && hit.items.length > 0) {
        const best = pickBestMatch(d.title, hit.items);
        d.activeRoadIndex = 0;
        d.activeEpisodeIndex = 0;
        void loadChaptersForDetail(best.ruleName, best.sourceUrl, d.sessionSeq, true);
      }
      break;
    }
    case 'detail-select-source-item': {
      const d = state.detail;
      const rule = el.dataset.rule;
      const url = el.dataset.url;
      if (!d || !rule || !url) break;
      d.activeRoadIndex = 0;
      d.activeEpisodeIndex = 0;
      void loadChaptersForDetail(rule, url, d.sessionSeq, true);
      break;
    }
    case 'detail-select-road': {
      const d = state.detail;
      if (!d) break;
      d.activeRoadIndex = Number(el.dataset.index ?? 0);
      d.activeEpisodeIndex = 0;
      refreshDetailPanels();
      break;
    }
    case 'detail-select-ep': {
      const idx = Number(el.dataset.index ?? 0);
      void playEpisode(idx);
      break;
    }
    case 'profile-tab': {
      state.profileTab = (el.dataset.tab as ProfileTab) ?? 'rules';
      renderCurrentView();
      break;
    }
    case 'sync-rules': {
      if (state.syncing) break;
      const repoInput = $('repo-url-input') as HTMLInputElement | null;
      const repoUrl = repoInput?.value.trim() || undefined;
      state.syncing = true;
      renderCurrentView();
      try {
        const res = await api.syncKazumiRules(repoUrl);
        state.rules = res.rules;
        state.lastSyncAt = res.lastSyncAt;
        updateHeaderMeta();
        toast(`同步完成：新增 ${res.added}，更新 ${res.updated}${res.errors.length ? `，失败 ${res.errors.length}` : ''}`);
      } catch (err) {
        toast(`同步失败: ${err}`, true);
      } finally {
        state.syncing = false;
        renderCurrentView();
      }
      break;
    }
    case 'probe-rule': {
      const name = el.dataset.name;
      if (!name) break;
      state.probingRule = name;
      renderCurrentView();
      try {
        const r = await api.probeRule(name);
        state.rules = await api.listRules();
        toast(r.ok ? `${name} 正常 (${r.latencyMs}ms, ${r.resultCount}条)` : `${name} 异常: ${r.error ?? r.status}`, !r.ok);
      } catch (err) {
        toast(`测速失败: ${err}`, true);
      } finally {
        state.probingRule = null;
        renderCurrentView();
      }
      break;
    }
    case 'probe-all-rules': {
      if (state.probingAll) break;
      state.probingAll = true;
      renderCurrentView();
      let okCount = 0;
      const targets = state.rules.filter((r) => r.enabled);
      await Promise.all(
        targets.map(async (r) => {
          try {
            const res = await api.probeRule(r.name);
            if (res.ok) okCount += 1;
          } catch {
            // continue
          }
        }),
      );
      state.rules = await api.listRules();
      state.probingAll = false;
      updateHeaderMeta();
      toast(`测速完成：${okCount}/${targets.length} 个已启用源正常`);
      renderCurrentView();
      break;
    }
    case 'move-rule': {
      const name = el.dataset.name;
      const delta = Number(el.dataset.delta ?? 0);
      if (!name || !delta) break;
      state.rules = await api.moveRulePriority(name, delta);
      renderCurrentView();
      break;
    }
    case 'view-rule': {
      const rule = state.rules.find((r) => r.name === el.dataset.name);
      if (rule) {
        state.modal = { kind: 'viewRule', rule };
        renderModal();
      }
      break;
    }
    case 'delete-rule': {
      const name = el.dataset.name;
      if (!name) break;
      state.rules = await api.deleteRule(name);
      updateHeaderMeta();
      toast(`已删除源规则：${name}`);
      renderCurrentView();
      break;
    }
    case 'reset-rules': {
      state.rules = await api.resetBuiltinRules();
      updateHeaderMeta();
      toast('已重置内置 Kazumi 源规则');
      renderCurrentView();
      break;
    }
    case 'open-import-rule':
      state.modal = { kind: 'importRule' };
      renderModal();
      break;
    case 'submit-import-rule': {
      const ta = $('import-rule-text') as HTMLTextAreaElement | null;
      const raw = ta?.value.trim() ?? '';
      if (!raw) {
        toast('请输入规则 JSON 或 kazumi:// 链接', true);
        return;
      }
      try {
        const added = await api.importRuleJson(raw);
        state.rules = await api.listRules();
        state.modal = null;
        renderModal();
        updateHeaderMeta();
        toast(`已导入源规则：${added.name}`);
        renderCurrentView();
      } catch (err) {
        toast(`导入失败: ${err}`, true);
      }
      break;
    }
    case 'remove-history': {
      const id = el.dataset.id;
      if (!id) break;
      await api.removeHistory(id);
      state.history = state.history.filter((h) => h.id !== id);
      renderCurrentView();
      break;
    }
    case 'clear-history': {
      await api.clearHistory();
      state.history = [];
      toast('已清空观看历史');
      renderCurrentView();
      break;
    }
    case 'play-download':
      if (el.dataset.id) void playLocalDownload(el.dataset.id);
      break;
    case 'cancel-download':
      if (el.dataset.id) {
        await api.cancelDownload(el.dataset.id);
        state.downloads = await api.listDownloads();
        updateHeaderMeta();
        renderCurrentView();
      }
      break;
    case 'remove-download':
      if (el.dataset.id) {
        await api.removeDownload(el.dataset.id, true);
        state.downloads = await api.listDownloads();
        updateHeaderMeta();
        syncDownloadPolling();
        renderCurrentView();
      }
      break;
    case 'open-downloads-dir':
      await api.openDownloadsFolder().catch((err) => toast(`无法打开目录: ${err}`, true));
      break;
    case 'save-settings': {
      const next: AppSettings = {
        ...state.settings,
        autoNext: ($('set-autonext') as HTMLInputElement | null)?.checked ?? true,
        skipIntroSecs: Math.max(0, Number(($('set-skip') as HTMLInputElement | null)?.value ?? 0) || 0),
        defaultSpeed: Number(($('set-speed') as HTMLSelectElement | null)?.value ?? 1) || 1,
        volume: Number(($('set-volume') as HTMLInputElement | null)?.value ?? 0.85),
        proxyUrl: ($('set-proxy') as HTMLInputElement | null)?.value.trim() ?? '',
        customRepoUrl: ($('set-repo') as HTMLInputElement | null)?.value.trim() ?? '',
      };
      try {
        state.settings = await api.updateSettings(next);
        toast('设置已保存');
        renderCurrentView();
      } catch (err) {
        toast(`保存失败: ${err}`, true);
      }
      break;
    }
    case 'clear-cache': {
      try {
        const freed = await api.clearCache();
        state.homeCache.clear();
        state.calendarDays = [];
        toast(`已清理缓存（释放 ${(freed / 1024 / 1024).toFixed(1)} MB 图片缓存）`);
      } catch (err) {
        toast(`清理失败: ${err}`, true);
      }
      break;
    }
    case 'close-modal':
      state.modal = null;
      renderModal();
      break;
  }
}

async function bootstrap(): Promise<void> {
  mountShell();
  try {
    const data: BootstrapPayload = await api.bootstrap();
    state.proxyPort = data.proxyPort;
    state.proxyToken = data.proxyToken;
    state.rules = data.rules;
    state.defaultRepo = data.defaultRepo;
    state.lastSyncAt = data.lastSyncAt;
    state.favorites = data.favorites;
    state.history = data.history;
    state.settings = { ...defaultSettings, ...data.settings };
    state.downloads = data.downloads;
    state.downloadDir = data.downloadDir;
    state.version = data.version;
    state.booted = true;
    updateHeaderMeta();
    syncDownloadPolling();
  } catch (err) {
    toast(`初始化失败: ${err}`, true);
  }
  await loadHomeFeed(state.homeTab);
}

void bootstrap();
