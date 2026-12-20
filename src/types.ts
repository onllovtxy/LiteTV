export interface RuleSummary {
  name: string;
  version: string;
  api: string;
  mode: string;
  baseUrl: string;
  useWebview: boolean;
  useNativePlayer: boolean;
  adBlocker: boolean;
  antiCrawlerEnabled: boolean;
  enabled: boolean;
  priority: number;
  origin: string;
  lastLatencyMs: number | null;
  lastStatus: string | null;
  lastError: string | null;
  rawJson: string;
}

export interface MediaCard {
  id: string;
  title: string;
  subtitle: string;
  cover: string | null;
  score: number | null;
  bgmId: number | null;
  sourceName: string | null;
  sourceUrl: string | null;
  airDate: string | null;
  weekday: number | null;
  tag: string | null;
  summary: string | null;
  gradientSeed: number;
}

export interface BannerItem {
  id: string;
  tag: string;
  slogan: string;
  title: string;
  cover: string | null;
  bgmId: number | null;
  sourceName: string | null;
  sourceUrl: string | null;
  gradient: string;
}

export interface HomeFeed {
  tab: string;
  banners: BannerItem[];
  hot: MediaCard[];
  recent: MediaCard[];
  recommended: MediaCard[];
  recentTitle: string;
}

export interface CalendarDay {
  weekdayId: number;
  nameCn: string;
  nameEn: string;
  items: MediaCard[];
}

export interface SubjectDetail {
  id: string;
  title: string;
  originalName: string;
  summary: string;
  cover: string | null;
  score: number | null;
  rank: number | null;
  date: string;
  totalEpisodes: number;
  tags: string[];
  bgmId: number | null;
}

export interface SourceSearchItem {
  ruleName: string;
  title: string;
  sourceUrl: string;
  cover: string | null;
}

export interface SourceSearchResponse {
  ruleName: string;
  items: SourceSearchItem[];
  elapsedMs: number;
  error: string | null;
  captchaRequired: boolean;
}

export interface EpisodeItem {
  name: string;
  url: string;
  index: number;
  isDirect: boolean;
}

export interface ChapterRoad {
  name: string;
  episodes: EpisodeItem[];
}

export interface ChaptersResponse {
  ruleName: string;
  sourceUrl: string;
  roads: ChapterRoad[];
  referer: string;
  useWebview: boolean;
  error: string | null;
}

export interface PlayableStream {
  rawUrl: string;
  playUrl: string;
  referer: string;
  userAgent: string;
  isHls: boolean;
  method: string;
}

export interface RuleProbeResult {
  name: string;
  ok: boolean;
  latencyMs: number;
  resultCount: number;
  status: string;
  error: string | null;
}

export interface FavoriteItem {
  id: string;
  title: string;
  cover: string | null;
  subtitle: string;
  score: number | null;
  bgmId: number | null;
  sourceName: string | null;
  sourceUrl: string | null;
  addedAt: number;
}

export interface HistoryItem {
  id: string;
  title: string;
  cover: string | null;
  bgmId: number | null;
  sourceName: string;
  sourceUrl: string;
  roadIndex: number;
  episodeIndex: number;
  episodeName: string;
  episodeUrl: string;
  positionSecs: number;
  durationSecs: number;
  updatedAt: number;
}

export interface AppSettings {
  autoNext: boolean;
  skipIntroSecs: number;
  defaultSpeed: number;
  volume: number;
  proxyUrl: string;
  continueDismissedId: string | null;
  customRepoUrl: string;
  searchHistory: string[];
}

export interface DownloadTask {
  id: string;
  animeId: string;
  animeTitle: string;
  episodeName: string;
  sourceName: string;
  cover: string | null;
  streamUrl: string;
  referer: string;
  filePath: string;
  status: string;
  progress: number;
  downloadedBytes: number;
  totalSegments: number;
  doneSegments: number;
  speedBps: number;
  error: string | null;
  createdAt: number;
}

export interface BootstrapPayload {
  proxyPort: number;
  proxyToken: string;
  rules: RuleSummary[];
  repos: string[];
  defaultRepo: string;
  lastSyncAt: number | null;
  favorites: FavoriteItem[];
  history: HistoryItem[];
  settings: AppSettings;
  downloads: DownloadTask[];
  downloadDir: string;
  version: string;
}

export interface SyncResult {
  added: number;
  updated: number;
  errors: string[];
  rules: RuleSummary[];
  lastSyncAt: number | null;
}
