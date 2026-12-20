import type { MediaCard } from './types';

export const HOME_TABS = ['推荐', '日漫', '国漫', '剧场', '美漫', '特摄'] as const;

const GRADIENTS = [
  'linear-gradient(160deg,#1c2f5e,#4a7dd4)',
  'linear-gradient(160deg,#5e1c1c,#d44a4a)',
  'linear-gradient(160deg,#123a5e,#2fa3c7)',
  'linear-gradient(160deg,#1e4d3a,#3fae7c)',
  'linear-gradient(160deg,#5e3a12,#e08a2e)',
  'linear-gradient(160deg,#3a1c5e,#8a4ad4)',
  'linear-gradient(160deg,#2e5e4a,#7cc7a3)',
  'linear-gradient(160deg,#5e2e4a,#c74a8a)',
  'linear-gradient(160deg,#4a5e1c,#9ac74a)',
  'linear-gradient(160deg,#1c4a5e,#4a9ac7)',
  'linear-gradient(160deg,#5e4a1c,#c79a4a)',
  'linear-gradient(160deg,#1c3a5e,#5e9ae0)',
  'linear-gradient(160deg,#5e2e3a,#d47a9a)',
  'linear-gradient(160deg,#123a3a,#2ec7b6)',
];

export function esc(raw: unknown): string {
  const s = raw == null ? '' : String(raw);
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

export function safeHttpUrl(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const t = raw.trim();
  if (t.startsWith('http://') || t.startsWith('https://')) return t;
  if (t.startsWith('//')) return `https:${t}`;
  return null;
}

export function posterGradient(seed: number): string {
  const idx = Math.abs(Math.floor(seed)) % GRADIENTS.length;
  return GRADIENTS[idx];
}

export function hashSeed(text: string): number {
  let h = 0;
  for (let i = 0; i < text.length; i += 1) {
    h = (h * 31 + text.charCodeAt(i)) | 0;
  }
  return Math.abs(h);
}

export function proxyImg(
  rawUrl: string | null | undefined,
  proxyPort: number,
  proxyToken: string,
  referer = '',
): string | null {
  const safe = safeHttpUrl(rawUrl);
  if (!safe || !proxyPort || !proxyToken) return null;
  const ref = referer || (safe.includes('bgm.tv') ? 'https://bgm.tv/' : '');
  return `http://127.0.0.1:${proxyPort}/image?token=${encodeURIComponent(proxyToken)}&url=${encodeURIComponent(safe)}&ref=${encodeURIComponent(ref)}`;
}

export interface CardRenderOpts {
  rank?: number;
  proxyPort: number;
  proxyToken: string;
  action?: string;
  extraAttr?: string;
  badgeText?: string;
  badgeDirect?: boolean;
}

export function renderCard(card: MediaCard, opts: CardRenderOpts): string {
  const imgUrl = proxyImg(card.cover, opts.proxyPort, opts.proxyToken);
  const rankHtml =
    typeof opts.rank === 'number' && opts.rank >= 1 && opts.rank <= 3
      ? `<span class="rank r${opts.rank}">${opts.rank}</span>`
      : '';
  const badge = opts.badgeText ?? (card.sourceName ? '直连' : card.score ? `${card.score.toFixed(1)}` : card.tag ?? '');
  const isDirect = opts.badgeDirect ?? Boolean(card.sourceName);
  const badgeHtml = badge
    ? `<span class="badge${isDirect ? ' direct' : ''}">${esc(badge)}</span>`
    : '';
  const bg = posterGradient(card.gradientSeed || hashSeed(card.title));
  const action = opts.action ?? 'open-card';
  const payload = encodeURIComponent(JSON.stringify(card));
  const shortTitle = card.title.length > 10 ? `${card.title.slice(0, 10)}` : card.title;

  return `
    <div class="card" data-action="${esc(action)}" data-card="${esc(payload)}" ${opts.extraAttr ?? ''}>
      <div class="poster${imgUrl ? ' has-cover' : ''}" style="background:${esc(bg)}">
        ${imgUrl ? `<img src="${esc(imgUrl)}" alt="${esc(card.title)}" loading="lazy" data-fallback-img="1" />` : ''}
        ${rankHtml}
        <span class="pt" style="${imgUrl ? 'display:none' : ''}">${esc(shortTitle)}</span>
        ${badgeHtml}
      </div>
      <h4 title="${esc(card.title)}">${esc(card.title)}</h4>
      <p title="${esc(card.subtitle)}">${esc(card.subtitle || '点击查看详情与选集')}</p>
    </div>
  `;
}

export function renderSkeletonRow(count = 6): string {
  return Array.from({ length: count })
    .map(
      () => `
      <div class="card">
        <div class="poster skeleton"></div>
        <div class="skeleton" style="height:14px;width:78%;margin-top:8px;border-radius:4px"></div>
        <div class="skeleton" style="height:12px;width:54%;margin-top:5px;border-radius:4px"></div>
      </div>`,
    )
    .join('');
}

export function renderSkeletonGrid(count = 12): string {
  return `<div class="grid-cards">${renderSkeletonRow(count)}</div>`;
}

export function renderEmpty(title: string, desc: string): string {
  return `<div class="empty-state"><b>${esc(title)}</b><span>${esc(desc)}</span></div>`;
}

export function formatRelativeTime(ms: number | null | undefined): string {
  if (!ms) return '从未';
  const diff = Date.now() - ms;
  if (diff < 60_000) return '刚刚';
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)} 分钟前`;
  if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)} 小时前`;
  const d = new Date(ms);
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  const hh = String(d.getHours()).padStart(2, '0');
  const mm = String(d.getMinutes()).padStart(2, '0');
  return `${d.getFullYear()}-${m}-${day} ${hh}:${mm}`;
}

export function formatSpeed(bps: number): string {
  if (!Number.isFinite(bps) || bps <= 0) return '';
  if (bps < 1024) return `${bps} B/s`;
  if (bps < 1024 * 1024) return `${(bps / 1024).toFixed(1)} KB/s`;
  return `${(bps / 1024 / 1024).toFixed(2)} MB/s`;
}

export function todayWeekdayId(): number {
  const d = new Date().getDay();
  return d === 0 ? 7 : d;
}

export function encodeData(obj: unknown): string {
  return encodeURIComponent(JSON.stringify(obj));
}

export function decodeData<T>(raw: string | undefined): T | null {
  if (!raw) return null;
  try {
    return JSON.parse(decodeURIComponent(raw)) as T;
  } catch {
    return null;
  }
}
