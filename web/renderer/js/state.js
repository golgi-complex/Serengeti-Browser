import { icon } from './icons.js';
import { tr, countLabel, plural } from './i18n.js';

export const core = window.SerengetiCore;
export const api = (channel, ...args) => window.serengeti.invoke(channel, ...args);
export { icon, tr, countLabel, plural };

export const state = {
  bootstrap: null,
  settings: {},
  profiles: [],
  activeProfile: 'personal',
  profileId: 'personal',
  isPrivate: false,
  platform: 'linux',
  windowId: 0,
  partition: '',
  guestPreloadUrl: '',
  internalUrls: { start: '', error: '' },
  restoreSession: true,
  backgrounds: [],
  searchEngines: [],
  data: {
    favorites: [],
    bookmarks: [],
    history: [],
    readingList: [],
    closedTabs: [],
    downloads: [],
    groups: [],
    monitors: [],
    notes: [],
    privacy: { total: 0, byDomain: {}, byDay: {}, bySite: {} },
    siteSettings: {},
    session: null,
    recentTopics: [],
  },
  tabs: [],
  groups: [],
  activeTabId: null,
  closedLocal: [],
  systemDark: false,
  ui: {
    sidebarOpen: false,
    sidebarSection: 'tabs',
    tabStripFilter: 'all',
    find: { open: false, query: '', matches: 0, active: 0 },
    tabOverviewOpen: false,
    shellDevtoolsOpen: false,
    settingsPanel: null,
    menuBarPinned: false,
    menuBarHover: false,
    maximized: false,
    fullScreen: false,
    chromeHidden: false,
    chromeVisible: true,
    menuOpen: false,
    passwordsCache: null,
    addressFocused: false,
    addressDraft: '',
    suggestions: [],
    suggestionIndex: -1,
    suggestSeq: 0,
    dragTabId: null,
    quickNote: null,
    currentPopup: null,
    startupDone: false,
    hasBeenReady: false,
  },
};

export const bus = new EventTarget();

export function emit(type, detail = null) {
  bus.dispatchEvent(new CustomEvent(type, { detail }));
}

export function on(type, callback) {
  const listener = (event) => callback(event.detail);
  bus.addEventListener(type, listener);
  return () => bus.removeEventListener(type, listener);
}

export const $ = (selector, root = document) => root.querySelector(selector);
export const $$ = (selector, root = document) => Array.from(root.querySelectorAll(selector));

export function esc(value) {
  return core.escapeHtml(value == null ? '' : value);
}

export function activeTab() {
  return state.tabs.find((tab) => tab.id === state.activeTabId) || null;
}

export function tabById(id) {
  return state.tabs.find((tab) => tab.id === id) || null;
}

export function currentData() {
  return state.data;
}

export function isDark() {
  return document.documentElement.dataset.theme === 'dark';
}

export function themePrefersDark(theme) {
  if (theme === 'dark') return true;
  if (theme === 'light') return false;
  return window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;
}

// ------------------------------ formatting helpers ------------------------------

export function faviconServiceUrl(url, size = 64) {
  const host = core.hostOf(url);
  if (!host) return '';
  // Public favicon service has no icons for local hosts/IPs; use the letter tile instead.
  if (host === 'localhost' || !host.includes('.') || /^\d{1,3}(\.\d{1,3}){3}$/.test(host) || /^\[?[0-9a-f:]+\]?$/i.test(host)) return '';
  return `https://icons.duckduckgo.com/ip3/${encodeURIComponent(host)}.ico`;
}

export function siteInitials(title, host) {
  const source = (title || host || '?').replace(/^www\./, '').trim();
  const words = source.split(/[\s._-]+/).filter(Boolean);
  if (words.length >= 2) return (words[0][0] + words[1][0]).toUpperCase();
  return source.slice(0, 2).toUpperCase();
}

export function siteTileHtml(item, options = {}) {
  const url = item.url || '';
  const host = core.hostOf(url);
  const title = item.title || host || '';
  const color = item.color || colorForString(host || title);
  const textColor = item.textColor || (color.toLowerCase() === '#f5f5f7' || color.toLowerCase() === '#f7f6f3' ? '#1d1d1f' : '#ffffff');
  const glyph = item.glyph || siteInitials(title, host);
  const favUrl = faviconServiceUrl(url);
  const showFavicon = item.favicon !== false && !!favUrl && options.favicon !== false;
  const cls = 'site-tile' + (options.className ? ' ' + options.className : '');
  return `<span class="${cls}" style="--tile-color:${esc(color)};--tile-text:${esc(textColor)}">` +
    `<span class="tile-glyph">${esc(glyph)}</span>` +
    (showFavicon ? `<img class="tile-favicon" data-favicon src="${esc(favUrl)}" alt="" draggable="false">` : '') +
    '</span>';
}

export function faviconImgHtml(url, title, cls = '') {
  const host = core.hostOf(url);
  const initials = siteInitials(title, host);
  const color = colorForString(host || title || '');
  const favUrl = faviconServiceUrl(url);
  return `<span class="favicon ${cls}" style="--fav-color:${color}"><span class="favicon-fallback">${esc(initials)}</span>` +
    (favUrl ? `<img data-favicon src="${esc(favUrl)}" alt="" draggable="false">` : '') + '</span>';
}

const TILE_PALETTE = ['#0a84ff', '#5e5ce6', '#ff375f', '#ff9f0a', '#30b0c7', '#bf5af2', '#32d74b', '#ff6b35', '#3b82f6', '#14b8a6', '#e11d48', '#7c3aed'];

export function colorForString(seed) {
  let hash = 0;
  for (const ch of String(seed || '')) hash = (hash * 33 + ch.charCodeAt(0)) >>> 0;
  return TILE_PALETTE[hash % TILE_PALETTE.length];
}

export function formatBytes(bytes) {
  return core.formatBytes(bytes);
}

const MONTHS_RU = ['янв.', 'февр.', 'мар.', 'апр.', 'мая', 'июн.', 'июл.', 'авг.', 'сент.', 'окт.', 'нояб.', 'дек.'];
const MONTHS_EN = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const MONTHS_FULL_RU = ['января', 'февраля', 'марта', 'апреля', 'мая', 'июня', 'июля', 'августа', 'сентября', 'октября', 'ноября', 'декабря'];
const MONTHS_FULL_EN = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];

export function formatTime(ts) {
  const d = new Date(ts);
  return d.toLocaleTimeString(tr('ru-RU', 'en-US'), { hour: '2-digit', minute: '2-digit' });
}

export function formatShortDate(ts) {
  const d = new Date(ts);
  const now = new Date();
  const sameDay = d.toDateString() === now.toDateString();
  if (sameDay) return formatTime(ts);
  const months = tr('ru', 'en') === 'en' ? MONTHS_EN : MONTHS_RU;
  if (d.getFullYear() === now.getFullYear()) return `${d.getDate()} ${months[d.getMonth()]}`;
  return `${d.getDate()} ${months[d.getMonth()]} ${d.getFullYear()}`;
}

export function formatDayHeading(ts) {
  const d = new Date(ts);
  const now = new Date();
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const day = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  if (day === today) return tr('Сегодня', 'Today');
  if (day === today - 86400000) return tr('Вчера', 'Yesterday');
  const months = tr('ru', 'en') === 'en' ? MONTHS_FULL_EN : MONTHS_FULL_RU;
  if (d.getFullYear() === now.getFullYear()) return `${d.getDate()} ${months[d.getMonth()]}`;
  return `${d.getDate()} ${months[d.getMonth()]} ${d.getFullYear()}`;
}

export function timeAgo(ts) {
  const diff = Date.now() - (ts || Date.now());
  const min = Math.floor(diff / 60000);
  if (min < 1) return tr('только что', 'just now');
  if (min < 60) return tr(`${min} мин назад`, `${min} min ago`);
  const hours = Math.floor(min / 60);
  if (hours < 24) return tr(`${hours} ч назад`, `${hours} h ago`);
  const days = Math.floor(hours / 24);
  if (days < 30) return tr(`${days} дн назад`, `${days} d ago`);
  return formatShortDate(ts);
}

export function debounce(fn, wait) {
  let timer = null;
  return function debounced(...args) {
    clearTimeout(timer);
    timer = setTimeout(() => fn.apply(this, args), wait);
  };
}

export function uid(prefix = 'id') {
  return core.uid(prefix);
}

export function isInternalPage(url) {
  return core.isInternalUrl(url);
}

export function startPageUrl(profileId = state.profileId, isPrivate = state.isPrivate) {
  return `serengeti://start/?p=${encodeURIComponent(profileId)}&private=${isPrivate ? '1' : '0'}`;
}

export function startFileUrl(profileId = state.profileId, isPrivate = state.isPrivate) {
  const base = (state.internalUrls && state.internalUrls.start) || '';
  if (!base) return '';
  const q = new URLSearchParams({ sg: 'start', p: String(profileId || 'anonymous'), private: isPrivate ? '1' : '0' });
  return base + '?' + q.toString();
}

export function isStartFileUrl(url) {
  return typeof url === 'string' && url.startsWith('file:') && /[?&]sg=start(?:&|$)/.test(url);
}

export function isErrorFileUrl(url) {
  return typeof url === 'string' && url.startsWith('file:') && /[?&]sg=error(?:&|$)/.test(url);
}

export function errorFileUrl(targetUrl, code, description) {
  const base = (state.internalUrls && state.internalUrls.error) || '';
  if (!base) return '';
  const q = new URLSearchParams({
    sg: 'error',
    url: targetUrl || '',
    code: String(code || ''),
    description: description || '',
    lang: tr('ru', 'en'),
    dark: currentThemeDark() ? '1' : '0',
  });
  return base + '?' + q.toString();
}

export function currentThemeDark() {
  return document.documentElement.dataset.theme === 'dark';
}
