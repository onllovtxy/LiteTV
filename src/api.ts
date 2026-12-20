import { invoke } from '@tauri-apps/api/core';
import type {
  AppSettings,
  BootstrapPayload,
  CalendarDay,
  ChaptersResponse,
  DownloadTask,
  FavoriteItem,
  HistoryItem,
  HomeFeed,
  MediaCard,
  PlayableStream,
  RuleProbeResult,
  RuleSummary,
  SourceSearchResponse,
  SubjectDetail,
  SyncResult,
} from './types';

export const api = {
  bootstrap: () => invoke<BootstrapPayload>('get_bootstrap'),
  homeFeed: (tab: string, shuffle = false) =>
    invoke<HomeFeed>('get_home_feed', { tab, shuffle }),
  calendar: () => invoke<CalendarDay[]>('get_calendar'),
  searchBangumi: (keyword: string, limit = 24, offset = 0) =>
    invoke<MediaCard[]>('search_bangumi', { keyword, limit, offset }),
  subjectDetail: (bgmId: number) =>
    invoke<SubjectDetail>('get_subject_detail', { bgmId }),

  listRules: () => invoke<RuleSummary[]>('list_rules'),
  toggleRule: (name: string, enabled: boolean) =>
    invoke<RuleSummary[]>('toggle_rule', { name, enabled }),
  moveRulePriority: (name: string, delta: number) =>
    invoke<RuleSummary[]>('move_rule_priority', { name, delta }),
  importRuleJson: (rawJson: string) =>
    invoke<RuleSummary>('import_rule_json', { rawJson }),
  deleteRule: (name: string) => invoke<RuleSummary[]>('delete_rule', { name }),
  resetBuiltinRules: () => invoke<RuleSummary[]>('reset_builtin_rules'),
  syncKazumiRules: (repoUrl?: string) =>
    invoke<SyncResult>('sync_kazumi_rules', { repoUrl: repoUrl ?? null }),
  probeRule: (name: string, keyword?: string) =>
    invoke<RuleProbeResult>('probe_rule', { name, keyword: keyword ?? null }),
  searchRule: (ruleName: string, keyword: string) =>
    invoke<SourceSearchResponse>('search_rule', { ruleName, keyword }),
  searchAllRules: (keyword: string) =>
    invoke<SourceSearchResponse[]>('search_all_rules', { keyword }),
  fetchChapters: (ruleName: string, sourceUrl: string) =>
    invoke<ChaptersResponse>('fetch_chapters', { ruleName, sourceUrl }),
  resolveStream: (opts: {
    ruleName: string;
    episodeUrl: string;
    referer?: string;
    forceWebview?: boolean;
    showWindow?: boolean;
  }) =>
    invoke<PlayableStream>('resolve_stream', {
      ruleName: opts.ruleName,
      episodeUrl: opts.episodeUrl,
      referer: opts.referer ?? null,
      forceWebview: opts.forceWebview ?? false,
      showWindow: opts.showWindow ?? false,
    }),
  showSnifferWindow: () => invoke<void>('show_sniffer_window'),
  closeSnifferWindow: () => invoke<void>('close_sniffer_window'),
  registerLocalDownloadUrl: (taskId: string) =>
    invoke<string>('register_local_download_url', { taskId }),

  toggleFavorite: (item: FavoriteItem) =>
    invoke<boolean>('toggle_favorite', { item }),
  removeFavorite: (id: string) => invoke<void>('remove_favorite', { id }),
  getHistory: () => invoke<HistoryItem[]>('get_history'),
  upsertHistory: (item: HistoryItem) =>
    invoke<void>('upsert_history', { item }),
  removeHistory: (id: string) => invoke<void>('remove_history', { id }),
  clearHistory: () => invoke<void>('clear_history'),

  getSettings: () => invoke<AppSettings>('get_settings'),
  updateSettings: (settings: AppSettings) =>
    invoke<AppSettings>('update_settings', { settings }),
  pushSearchHistory: (keyword: string) =>
    invoke<string[]>('push_search_history', { keyword }),
  clearSearchHistory: () => invoke<void>('clear_search_history'),
  clearCache: () => invoke<number>('clear_cache'),

  listDownloads: () => invoke<DownloadTask[]>('list_downloads'),
  enqueueDownload: (opts: {
    animeId: string;
    animeTitle: string;
    episodeName: string;
    sourceName: string;
    cover: string | null;
    streamUrl: string;
    referer: string;
  }) => invoke<DownloadTask>('enqueue_download', opts),
  cancelDownload: (id: string) => invoke<void>('cancel_download', { id }),
  removeDownload: (id: string, deleteFile: boolean) =>
    invoke<void>('remove_download', { id, deleteFile }),
  openDownloadsFolder: () => invoke<void>('open_downloads_folder'),
};
