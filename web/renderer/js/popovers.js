import {
  core, state, api, emit, on, icon, tr, countLabel, plural, activeTab, tabById, esc, $, $$,
  formatBytes, formatShortDate, formatTime, timeAgo, siteTileHtml, faviconImgHtml,
} from './state.js';
import {
  tabFaviconHtml, captureTab, activateTab, closeTab, createTab, updateReaderStyle, toggleReader, saveSessionSoon,
} from './tabs.js';
import { refreshChrome, refreshSidebar, setSidebarSection, sidebarSections, showToast } from './chrome.js';
import { runMenuAction } from './menus.js';

let popoverLayer = null;
let overviewLayer = null;
let overviewBlur = null;
let activePopover = null; // { id, el, anchor }
let overviewOpen = false;
let overviewToken = 0;

export function initPopovers() {
  popoverLayer = document.getElementById('popover-layer');
  overviewLayer = document.getElementById('tab-overview');
  overviewBlur = document.getElementById('tab-overview-blur');

  const markTrigger = (id, popId) => {
    const el = document.getElementById(id);
    if (el) el.dataset.popoverId = popId;
  };
  markTrigger('btn-downloads', 'downloads');
  markTrigger('btn-share', 'share');
  markTrigger('btn-reader', 'reader');
  markTrigger('btn-sidebar-chevron', 'sidebar-menu');

  document.addEventListener('mousedown', (event) => {
    if (!activePopover) return;
    if (activePopover.el && activePopover.el.contains(event.target)) return;
    const trigger = event.target.closest(`[data-popover-id="${activePopover.id}"]`);
    if (trigger) return;
    closePopover();
  }, true);

  popoverLayer.addEventListener('click', handlePopoverClick);
  overviewLayer.addEventListener('click', handleOverviewClick);
  window.addEventListener('resize', () => { if (activePopover) positionPopover(); });

  on('downloads:updated', () => {
    if (activePopover && activePopover.id === 'downloads') refreshDownloadsPopover();
  });
  on('tabs:updated', () => {
    if (activePopover && activePopover.id === 'reader') {
      const tab = activeTab();
      if (!tab || !tab.readerActive) closePopover();
      else refreshReaderPopover();
    }
    if (state.ui.tabOverviewOpen) {
      scheduleOverviewRender();
    }
  });
  on('state:refreshed', () => {
    if (activePopover && activePopover.id === 'share') refreshSharePopover();
  });
}

// ---------------------------------------------------------------------------
// Generic popover helpers
// ---------------------------------------------------------------------------

function layerRect(layer) {
  return layer.getBoundingClientRect();
}

function positionPopover() {
  if (!activePopover) return;
  const { el, anchor } = activePopover;
  if (!anchor || !el) return;
  positionFloating(el, anchor, activePopover.align || 'right');
}

function positionFloating(el, anchor, align = 'right') {
  const layer = el.parentElement;
  const lr = layerRect(layer);
  const ar = anchor.getBoundingClientRect();
  const w = el.offsetWidth;
  const h = el.offsetHeight;
  const layerW = layer.clientWidth;
  const layerH = layer.clientHeight;
  let x;
  if (align === 'left') x = ar.left - lr.left;
  else if (align === 'center') x = ar.left - lr.left + ar.width / 2 - w / 2;
  else x = ar.right - lr.left - w;
  let y = ar.bottom - lr.top + 7;
  if (y + h > layerH - 8) {
    // Try above the anchor when there is not enough room below.
    const above = ar.top - lr.top - h - 7;
    if (above > 8) y = above;
  }
  x = Math.max(8, Math.min(layerW - w - 8, x));
  y = Math.max(8, Math.min(layerH - h - 8, y));
  el.style.left = Math.round(x) + 'px';
  el.style.top = Math.round(y) + 'px';
}

function openPopover(id, options = {}) {
  if (!popoverLayer) return;
  closePopover();
  popoverLayer.hidden = false;
  popoverLayer.innerHTML = `<div class="popover ${options.className || ''}">${options.html || ''}</div>`;
  const el = popoverLayer.firstElementChild;
  if (options.width) el.style.width = Number(options.width) + 'px';
  activePopover = { id, el, anchor: options.anchor, align: options.align || 'right' };
  positionPopover();
  if (typeof options.onMount === 'function') options.onMount(el);
}

export function closePopover() {
  if (!popoverLayer) return;
  popoverLayer.hidden = true;
  popoverLayer.innerHTML = '';
  activePopover = null;
}

export function isPopoverOpen(id) {
  return !!(activePopover && activePopover.id === id);
}

export function isAnyPopoverOpen() {
  return !!activePopover;
}

function handlePopoverClick(event) {
  const target = event.target.closest('[data-ov-action]');
  if (!target) return;
  const action = target.dataset.ovAction;
  switch (action) {
    case 'pop-clear-downloads':
      api('downloads:clear').then(() => { refreshDownloadsPopover(); }).catch(() => {});
      break;
    case 'download-open':
      api('downloads:open', target.dataset.id).catch(() => {});
      break;
    case 'download-show':
      api('downloads:show', target.dataset.id).catch(() => {});
      break;
    case 'download-cancel':
      api('downloads:cancel', target.dataset.id).catch(() => {});
      break;
    case 'share-copy-link':
      copyCurrentLink();
      break;
    case 'share-email':
      shareByEmail();
      break;
    case 'share-print':
      closePopover();
      runMenuAction('print-page');
      break;
    case 'share-save-pdf':
      closePopover();
      runMenuAction('save-pdf');
      break;
    case 'reader-theme':
      setReaderTheme(target.dataset.theme);
      break;
    case 'reader-font-dec':
      changeReaderFont(-1);
      break;
    case 'reader-font-inc':
      changeReaderFont(1);
      break;
    case 'reader-exit':
      closePopover();
      runMenuAction('toggle-reader');
      break;
    case 'pop-sidebar-section':
      setSidebarSection(target.dataset.section);
      closePopover();
      break;
    default:
      break;
  }
}

// ---------------------------------------------------------------------------
// Downloads popover
// ---------------------------------------------------------------------------

function downloadsPopoverHtml() {
  const downloads = state.data.downloads || [];
  const header = `<div class="popover-head"><div><div class="popover-title">${tr('Загрузки', 'Downloads')}</div>` +
    `<div class="popover-subtitle">${countLabel(downloads.length, ['файл', 'файла', 'файлов'], ['file', 'files'])}</div></div>` +
    (downloads.length ? `<button class="popover-link" type="button" data-ov-action="pop-clear-downloads">${tr('Очистить', 'Clear')}</button>` : '') +
    '</div>';
  if (!downloads.length) {
    return `${header}<div class="popover-empty">${icon('download', 26)}${tr('Загруженные файлы появятся здесь', 'Files you download will appear here')}</div>`;
  }
  const rows = downloads.slice(0, 40).map((d) => {
    const active = d.state === 'progressing' || d.state === 'paused';
    const completed = d.state === 'completed';
    const failed = d.state === 'cancelled' || d.state === 'interrupted';
    const cls = completed ? ' completed' : failed ? ' failed' : '';
    const total = Number(d.totalBytes) || 0;
    const received = Number(d.receivedBytes) || 0;
    const pct = total > 0 ? Math.max(0, Math.min(100, Math.round((received / total) * 100))) : 0;
    let meta = '';
    if (d.state === 'progressing') meta = total > 0 ? `${formatBytes(received)} ${tr('из', 'of')} ${formatBytes(total)}` : formatBytes(received);
    else if (d.state === 'paused') meta = tr('Приостановлено', 'Paused') + (total > 0 ? ` · ${formatBytes(received)} ${tr('из', 'of')} ${formatBytes(total)}` : '');
    else if (completed) meta = `${formatBytes(total || received)} · ${formatShortDate(d.finishedAt || d.startedAt)}`;
    else if (d.state === 'cancelled') meta = tr('Отменено', 'Cancelled');
    else meta = tr('Прервано', 'Interrupted');
    const progress = active
      ? `<div class="download-progress${total > 0 ? '' : ' indeterminate'}"><span style="width:${total > 0 ? pct : 35}%"></span></div>`
      : '';
    const actions = active
      ? `<button class="icon-button" type="button" data-ov-action="download-cancel" data-id="${esc(d.id)}" title="${tr('Отменить', 'Cancel')}" aria-label="${tr('Отменить', 'Cancel')}">${icon('close', 14)}</button>`
      : `${completed ? `<button class="icon-button" type="button" data-ov-action="download-open" data-id="${esc(d.id)}" title="${tr('Открыть', 'Open')}" aria-label="${tr('Открыть', 'Open')}">${icon('external', 14)}</button>` : ''}` +
        `<button class="icon-button" type="button" data-ov-action="download-show" data-id="${esc(d.id)}" title="${tr('Показать в папке', 'Show in Folder')}" aria-label="${tr('Показать в папке', 'Show in Folder')}">${icon('folder', 14)}</button>`;
    const rowIcon = completed ? 'circle-check' : failed ? 'warning' : 'download';
    return `<div class="download-row${cls}">` +
      `<span class="download-icon">${icon(rowIcon, completed ? 22 : 17)}</span>` +
      `<span class="download-info"><span class="download-name">${esc(d.filename || 'download')}</span><span class="download-meta">${esc(meta)}</span>${progress}</span>` +
      `<span class="download-actions">${actions}</span>` +
      '</div>';
  }).join('');
  return `${header}<div class="popover-list">${rows}</div>`;
}

function refreshDownloadsPopover() {
  if (!activePopover || activePopover.id !== 'downloads') return;
  const anchor = activePopover.anchor;
  const align = activePopover.align;
  openPopover('downloads', { html: downloadsPopoverHtml(), className: 'downloads-popover', anchor, align });
}

export function toggleDownloadsPopover(anchor = document.getElementById('btn-downloads')) {
  if (isPopoverOpen('downloads')) { closePopover(); return; }
  openPopover('downloads', { html: downloadsPopoverHtml(), className: 'downloads-popover', anchor, align: 'right' });
}

// ---------------------------------------------------------------------------
// Share popover
// ---------------------------------------------------------------------------

function sharePageInfo() {
  const tab = activeTab();
  const url = tab && /^https?:/i.test(tab.url) ? tab.url : '';
  const title = tab ? tab.title : 'Serengeti';
  return { url, title };
}

function sharePopoverHtml() {
  const info = sharePageInfo();
  const tile = (action, iconName, label) =>
    `<button class="share-tile" type="button" data-ov-action="${action}" ${action === 'share-copy-link' && !info.url ? 'disabled' : ''}>` +
    `<span class="share-tile-icon">${icon(iconName, 19)}</span><span>${esc(label)}</span></button>`;
  return `<div class="share-grid">` +
    tile('share-copy-link', 'link', tr('Скопировать ссылку', 'Copy Link')) +
    tile('share-email', 'mail', tr('Почта', 'Mail')) +
    tile('share-print', 'printer', tr('Печать', 'Print')) +
    tile('share-save-pdf', 'save', tr('PDF', 'PDF')) +
    `</div><div class="share-page-info">${esc(info.title)}${info.url ? ' — ' + esc(core.prettyUrl(info.url)) : ''}</div>`;
}

export function toggleSharePopover(anchor = document.getElementById('btn-share')) {
  if (isPopoverOpen('share')) { closePopover(); return; }
  openPopover('share', { html: sharePopoverHtml(), className: 'share-popover', anchor, align: 'right' });
}

function refreshSharePopover() {
  if (!activePopover || activePopover.id !== 'share') return;
  openPopover('share', { html: sharePopoverHtml(), className: 'share-popover', anchor: activePopover.anchor, align: 'right' });
}

async function copyCurrentLink() {
  const info = sharePageInfo();
  if (!info.url) return;
  try {
    await api('clipboard:write', info.url);
    showToast(tr('Ссылка скопирована', 'Link copied'), 'check');
  } catch (_) {
    showToast(tr('Не удалось скопировать ссылку', 'Could not copy link'));
  }
}

function shareByEmail() {
  const info = sharePageInfo();
  const subject = encodeURIComponent(info.title || 'Serengeti');
  const body = encodeURIComponent(info.url || '');
  api('app:open-url', { url: `mailto:?subject=${subject}&body=${body}` }).catch(() => {});
  closePopover();
}

// ---------------------------------------------------------------------------
// Reader popover
// ---------------------------------------------------------------------------

function readerPopoverHtml() {
  const tab = activeTab();
  const theme = state.settings.readerTheme || 'auto';
  const size = Number(state.settings.readerFontSize) || 18;
  const themes = [
    ['auto', tr('Авто', 'Auto')],
    ['light', tr('Светлая', 'Light')],
    ['sepia', tr('Сепия', 'Sepia')],
    ['dark', tr('Тёмная', 'Dark')],
  ];
  const dots = themes.map(([id, label]) =>
    `<button class="theme-dot ${id}${theme === id ? ' active' : ''}" type="button" data-ov-action="reader-theme" data-theme="${id}" title="${esc(label)}" aria-label="${esc(label)}"></button>`).join('');
  return `<div class="popover-head"><div><div class="popover-title">${tr('Режим чтения', 'Reader')}</div><div class="popover-subtitle">${esc(tab ? tab.title : '')}</div></div></div>` +
    `<div class="reader-row"><span class="reader-row-label">${tr('Размер текста', 'Text Size')}</span>` +
    `<div class="stepper"><button type="button" data-ov-action="reader-font-dec" aria-label="${tr('Уменьшить', 'Decrease')}">−</button><span class="stepper-value">${size} px</span><button type="button" data-ov-action="reader-font-inc" aria-label="${tr('Увеличить', 'Increase')}">+</button></div></div>` +
    `<div class="reader-row"><span class="reader-row-label">${tr('Оформление', 'Theme')}</span><div class="theme-dots">${dots}</div></div>` +
    `<div class="divider"></div>` +
    `<button class="menu-item" type="button" data-ov-action="reader-exit"><span class="menu-check"></span><span class="menu-label">${tr('Закрыть режим чтения', 'Hide Reader')}</span></button>`;
}

export function openReaderPopover(anchor = document.getElementById('btn-reader')) {
  if (!activeTab() || !activeTab().readerActive) return;
  openPopover('reader', { html: readerPopoverHtml(), className: 'reader-popover', anchor, align: 'left' });
}

function refreshReaderPopover() {
  if (!activePopover || activePopover.id !== 'reader') return;
  openPopover('reader', { html: readerPopoverHtml(), className: 'reader-popover', anchor: activePopover.anchor, align: 'left' });
}

async function setReaderTheme(theme) {
  state.settings.readerTheme = theme;
  await api('settings:update', { readerTheme: theme }).catch(() => {});
  await updateReaderStyle(activeTab());
  refreshReaderPopover();
}

async function changeReaderFont(delta) {
  const current = Number(state.settings.readerFontSize) || 18;
  const next = Math.max(13, Math.min(34, current + delta));
  if (next === current) return;
  state.settings.readerFontSize = next;
  await api('settings:update', { readerFontSize: next }).catch(() => {});
  await updateReaderStyle(activeTab());
  refreshReaderPopover();
}

// ---------------------------------------------------------------------------
// Sidebar menu popover
// ---------------------------------------------------------------------------

function sidebarMenuHtml() {
  const sections = sidebarSections();
  const items = sections.map((section) => {
    const active = state.ui.sidebarOpen && state.ui.sidebarSection === section.id;
    return `<button class="menu-item${active ? ' checked' : ''}" type="button" data-ov-action="pop-sidebar-section" data-section="${section.id}">` +
      `<span class="menu-check">${active ? icon('check', 13) : ''}</span><span class="menu-label">${esc(section.label)}</span></button>`;
  }).join('');
  return `<div class="popover-head" style="padding-bottom:4px"><div class="popover-title">${tr('Боковая панель', 'Sidebar')}</div></div>${items}`;
}

export function toggleSidebarMenuPopover(anchor = document.getElementById('btn-sidebar-chevron')) {
  if (isPopoverOpen('sidebar-menu')) { closePopover(); return; }
  openPopover('sidebar-menu', { html: `<div style="padding:0 0 2px">${sidebarMenuHtml()}</div>`, className: 'sidebar-menu-popover', width: 232, anchor, align: 'left' });
}

// ---------------------------------------------------------------------------
// Tab overview
// ---------------------------------------------------------------------------

function overviewBuckets() {
  if (state.settings.autoTopics) {
    return core.groupTabs(state.tabs, state.groups || [], state.settings.language || 'ru');
  }
  const assigned = new Set();
  const buckets = [];
  for (const group of state.groups || []) {
    const tabs = state.tabs.filter((tab) => group.tabIds.includes(tab.id));
    tabs.forEach((tab) => assigned.add(tab.id));
    if (tabs.length) buckets.push({ id: 'group:' + group.id, kind: 'group', name: group.name, color: group.color, tabs });
  }
  const rest = state.tabs.filter((tab) => !assigned.has(tab.id));
  if (rest.length) buckets.push({ id: 'rest', kind: 'rest', name: tr('Вкладки', 'Tabs'), color: '#8e8e93', tabs: rest });
  return buckets;
}

function tabTileHtml(tab) {
  const active = tab.id === state.activeTabId ? ' active' : '';
  const title = tab.title || core.titleFromUrl(tab.url) || core.hostOf(tab.url);
  const host = core.isStartUrl(tab.url) ? tr('Стартовая страница', 'Start Page') : (core.hostOf(tab.url) || tr('Внутренняя страница', 'Internal page'));
  const preview = tab.previewDataUrl
    ? `<img src="${esc(tab.previewDataUrl)}" alt="" loading="lazy" decoding="async"><div class="tile-shade"></div>`
    : `<div class="tab-tile-placeholder">${icon(core.isStartUrl(tab.url) ? 'compass' : 'globe', 24)}<span>${esc(title)}</span></div>`;
  return `<div class="tab-tile${active}" role="button" tabindex="0" data-ov-action="overview-select" data-tab-id="${tab.id}" title="${esc(title)}">` +
    `<div class="tab-tile-preview" data-preview-tab="${tab.id}">${preview}</div>` +
    `<button class="tab-tile-close" type="button" data-ov-action="overview-close-tab" data-tab-id="${tab.id}" title="${tr('Закрыть вкладку', 'Close Tab')}" aria-label="${tr('Закрыть вкладку', 'Close Tab')}">${icon('close', 10)}</button>` +
    `<div class="tab-tile-footer">${tabFaviconHtml(tab)}<div class="tab-tile-title-wrap"><div class="tab-tile-title">${esc(title)}</div><div class="tab-tile-host">${esc(host)}</div></div></div>` +
    '</div>';
}

function renderTabOverview() {
  if (!overviewLayer || !state.ui.tabOverviewOpen) return;
  const buckets = overviewBuckets();
  const n = state.tabs.length;
  const count = countLabel(n, ['вкладка', 'вкладки', 'вкладок'], ['tab', 'tabs']);
  const groupsHtml = buckets.map((bucket) => {
    const heading = buckets.length > 1
      ? `<div class="tab-overview-group-title"><span class="dot" style="--group-color:${esc(bucket.color || '#0a84ff')}"></span>${esc(bucket.name)}<span class="count">${bucket.tabs.length}</span></div>`
      : '';
    const tiles = bucket.tabs.map(tabTileHtml).join('');
    return `<section class="tab-overview-group">${heading}<div class="tab-overview-grid">${tiles}</div></section>`;
  }).join('');
  const addTile = `<button class="tab-tile-add" type="button" data-ov-action="overview-new-tab">${icon('plus', 24)}<span>${tr('Новая вкладка', 'New Tab')}</span></button>`;
  overviewLayer.innerHTML =
    `<div class="tab-overview-backdrop" aria-hidden="true"></div>` +
    `<div class="tab-overview-scroll">` +
      `<div class="tab-overview-head"><div><div class="tab-overview-kicker">${tr('Обзор вкладок', 'Tab Overview')}</div>` +
      `<div class="tab-overview-title">${count}</div><div class="tab-overview-sub">${tr('Выберите вкладку, чтобы продолжить работу', 'Choose a tab to pick up where you left off')}</div></div>` +
      `<button class="tab-overview-done" type="button" data-ov-action="overview-close">${tr('Готово', 'Done')}</button></div>` +
      `<div class="tab-overview-inner">${groupsHtml}<div class="tab-overview-group"><div class="tab-overview-grid">${addTile}</div></div></div>` +
    `</div>`;
}

let overviewRenderTimer = null;
let overviewCaptureTimer = null;
const previewCaptureInFlight = new Set();

function scheduleOverviewRender() {
  if (overviewRenderTimer) return;
  overviewRenderTimer = setTimeout(() => {
    overviewRenderTimer = null;
    if (!state.ui.tabOverviewOpen) return;
    renderTabOverview();
    queuePreviewsCapture(overviewToken);
  }, 40);
}

function queuePreviewsCapture(token) {
  if (overviewCaptureTimer) clearTimeout(overviewCaptureTimer);
  overviewCaptureTimer = setTimeout(() => {
    overviewCaptureTimer = null;
    capturePreviews(token);
  }, 80);
}

function previewVisible(tabId) {
  if (!overviewLayer) return false;
  const holder = overviewLayer.querySelector(`[data-preview-tab="${tabId}"]`);
  if (!holder) return false;
  const r = holder.getBoundingClientRect();
  return r.bottom > 0 && r.top < window.innerHeight && r.right > 0 && r.left < window.innerWidth;
}

function pendingIdle(callback) {
  if (typeof window.requestIdleCallback === 'function') {
    const id = window.requestIdleCallback(() => callback(), { timeout: 350 });
    return () => { try { window.cancelIdleCallback(id); } catch (_) { /* ignore */ } };
  }
  const id = setTimeout(callback, 50);
  return () => clearTimeout(id);
}

async function capturePreview(tab, token) {
  if (!tab || !tab.webview || !state.ui.tabOverviewOpen || token !== overviewToken) return;
  if (tab.previewDataUrl || previewCaptureInFlight.has(tab.id)) return;
  previewCaptureInFlight.add(tab.id);
  const view = tab.viewEl;
  const show = view && !view.classList.contains('active');
  if (show) view.classList.add('capturing');
  try {
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    if (!state.ui.tabOverviewOpen || token !== overviewToken) return;
    let dataUrl = null;
    try { dataUrl = await captureTab(tab); } catch (_) { dataUrl = null; }
    if (token !== overviewToken || !state.ui.tabOverviewOpen) return;
    if (dataUrl) {
      const holder = overviewLayer.querySelector(`[data-preview-tab="${tab.id}"]`);
      if (holder) holder.innerHTML = `<img src="${dataUrl}" alt="" loading="lazy" decoding="async"><div class="tile-shade"></div>`;
    }
  } finally {
    if (show) view.classList.remove('capturing');
    previewCaptureInFlight.delete(tab.id);
  }
}

async function capturePreviews(token) {
  if (!state.ui.tabOverviewOpen || token !== overviewToken) return;
  const pending = state.tabs.slice().filter((tab) => tab && !tab.previewDataUrl);
  const visible = pending.filter((tab) => previewVisible(tab.id));
  const rest = pending.filter((tab) => !visible.includes(tab));
  for (const tab of visible) {
    if (!state.ui.tabOverviewOpen || token !== overviewToken) return;
    await capturePreview(tab, token);
  }
  for (const tab of rest) {
    if (!state.ui.tabOverviewOpen || token !== overviewToken) return;
    await new Promise((resolve) => pendingIdle(resolve));
    if (!state.ui.tabOverviewOpen || token !== overviewToken) return;
    await capturePreview(tab, token);
  }
}

export function openTabOverview() {
  if (!overviewLayer) return;
  closePopover();
  overviewToken += 1;
  state.ui.tabOverviewOpen = true;
  overviewOpen = true;
  if (overviewBlur) overviewBlur.hidden = false;
  overviewLayer.hidden = false;
  renderTabOverview();
  queuePreviewsCapture(overviewToken);
  refreshChrome();
}

export function closeTabOverview() {
  if (!overviewLayer) return;
  overviewToken += 1;
  if (overviewCaptureTimer) { clearTimeout(overviewCaptureTimer); overviewCaptureTimer = null; }
  state.ui.tabOverviewOpen = false;
  overviewOpen = false;
  if (overviewBlur) overviewBlur.hidden = true;
  overviewLayer.hidden = true;
  overviewLayer.innerHTML = '';
  refreshChrome();
  const tab = activeTab();
  if (tab && tab.webview) {
    try { tab.webview.focus(); } catch (_) { /* ignore */ }
  }
}

export function toggleTabOverview() {
  if (state.ui.tabOverviewOpen) closeTabOverview();
  else openTabOverview();
}

export function isTabOverviewOpen() {
  return !!state.ui.tabOverviewOpen;
}

function handleOverviewClick(event) {
  const target = event.target.closest('[data-ov-action]');
  if (!target) return;
  const action = target.dataset.ovAction;
  if (action === 'overview-close') {
    closeTabOverview();
  } else if (action === 'overview-new-tab') {
    closeTabOverview();
    createTab({ url: '', activate: true });
  } else if (action === 'overview-select') {
    const id = target.dataset.tabId;
    if (tabById(id)) {
      closeTabOverview();
      activateTab(id);
    }
  } else if (action === 'overview-close-tab') {
    event.stopPropagation();
    const id = target.dataset.tabId;
    closeTab(id);
    if (state.ui.tabOverviewOpen) {
      renderTabOverview();
      capturePreviews(overviewToken);
    }
  }
}
