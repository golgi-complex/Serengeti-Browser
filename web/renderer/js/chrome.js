import {
  core, state, api, emit, on, icon, tr, countLabel, plural, activeTab, tabById, esc, $, $$,
  formatShortDate, formatDayHeading, formatTime, timeAgo, siteTileHtml, faviconImgHtml,
  colorForString, siteInitials, debounce, startPageUrl, formatBytes,
} from './state.js';
import {
  tabFaviconHtml, saveSessionSoon, moveTab, activateTab, submitAddress, findInPage, stopFind, sendToGuest,
} from './tabs.js';

let addressInput;
let addressShell;
let suggestionsEl;
let findBar;
let findInput;
let findCount;
let statusPill;
let zoomHud;
let tabstripWrap;
let tabstripEl;
let favoritesBar;
let sidebarEl;
let menubarEl;

let suggestionItems = [];
let suggestionIndex = -1;
let suggestSeq = 0;
let findQuery = '';
let zoomTimer = null;
let statusTimer = null;
let renderedMenubarLanguage = null;
let menubarAnimTimer = null;
let lastTabstripHtml = null;
let lastFavoritesHtml = null;
let lastSidebarHtml = null;

const SIDEBAR_SECTIONS = [
  { id: 'tabs', icon: 'tabs', label: ['Вкладки', 'Tabs'] },
  { id: 'reading', icon: 'reader', label: ['Список для чтения', 'Reading List'] },
  { id: 'bookmarks', icon: 'bookmark', label: ['Закладки', 'Bookmarks'] },
  { id: 'history', icon: 'clock', label: ['История', 'History'] },
  { id: 'notes', icon: 'note', label: ['Заметки', 'Notes'] },
  { id: 'privacy', icon: 'shield', label: ['Конфиденциальность', 'Privacy'] },
];

// ---------------------------------------------------------------------------
// Initialization
// ---------------------------------------------------------------------------

export function initChrome() {
  addressInput = document.getElementById('address-input');
  addressShell = document.getElementById('address-shell');
  suggestionsEl = document.getElementById('suggestions');
  findBar = document.getElementById('find-bar');
  findInput = document.getElementById('find-input');
  findCount = document.getElementById('find-count');
  statusPill = document.getElementById('status-pill');
  zoomHud = document.getElementById('zoom-hud');
  tabstripWrap = document.getElementById('tabstrip-wrap');
  tabstripEl = document.getElementById('tabstrip');
  favoritesBar = document.getElementById('favorites-bar');
  sidebarEl = document.getElementById('sidebar');
  menubarEl = document.getElementById('menubar');

  const setIcon = (id, name, size = 17) => {
    const el = document.getElementById(id);
    if (el) el.innerHTML = icon(name, size);
  };
  setIcon('btn-sidebar', 'sidebar', 18);
  setIcon('btn-sidebar-chevron', 'chevron-down', 12);
  setIcon('btn-back', 'back', 18);
  setIcon('btn-forward', 'forward', 18);
  setIcon('btn-page-menu', 'sliders', 16);
  setIcon('btn-reader', 'reader', 15);
  setIcon('btn-reload', 'reload', 15);
  setIcon('btn-downloads', 'download', 18);
  setIcon('btn-share', 'share', 17);
  setIcon('btn-new-tab', 'plus', 18);
  setIcon('btn-tabs', 'tabs', 18);
  setIcon('btn-sidebar-chevron', 'chevron-down', 12);

  paintTrafficGlyphs();

  const findPrev = document.querySelector('[data-action="find-prev"]');
  const findNext = document.querySelector('[data-action="find-next"]');
  const findClose = document.querySelector('[data-action="find-close"]');
  if (findPrev) findPrev.innerHTML = icon('chevron-up', 14);
  if (findNext) findNext.innerHTML = icon('chevron-down', 14);
  if (findClose) findClose.innerHTML = icon('close', 12);
  const dropIcon = document.querySelector('.drop-icon');
  if (dropIcon) dropIcon.innerHTML = icon('download', 26);
  $$('[data-tip]').forEach((el) => el.setAttribute('title', el.getAttribute('data-tip')));

  addressInput.addEventListener('focus', onAddressFocus);
  addressInput.addEventListener('input', onAddressInput);
  addressInput.addEventListener('keydown', onAddressKeyDown);
  addressInput.addEventListener('blur', onAddressBlur);
  addressInput.addEventListener('mousedown', (event) => {
    if (document.activeElement === addressInput && state.ui.addressFocused) {
      // Keep default caret placement after the initial select-all.
      if (event.detail === 1 && state.ui.addressJustFocused) {
        event.preventDefault();
        state.ui.addressJustFocused = false;
      }
    }
  });

  suggestionsEl.addEventListener('mousedown', (event) => event.preventDefault());
  suggestionsEl.addEventListener('mousemove', (event) => {
    const row = event.target.closest('.suggestion');
    if (!row) return;
    const idx = Number(row.dataset.index);
    if (Number.isFinite(idx) && idx !== suggestionIndex) {
      suggestionIndex = idx;
      paintSuggestionSelection();
    }
  });
  suggestionsEl.addEventListener('click', (event) => {
    const row = event.target.closest('.suggestion');
    if (!row || row.classList.contains.disabled) return;
    pickSuggestion(Number(row.dataset.index), event);
  });

  findInput.addEventListener('input', () => {
    findQuery = findInput.value;
    if (!findQuery) {
      findCount.textContent = '';
      stopFind('clearSelection');
      return;
    }
    findCount.textContent = '…';
    findInPage(findQuery, { findNext: false });
  });
  findInput.addEventListener('keydown', (event) => {
    if (event.key === 'Enter') {
      event.preventDefault();
      event.stopPropagation();
      if (!findQuery) return;
      findInPage(findQuery, { findNext: true, forward: !event.shiftKey });
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      emit('ui:close-find');
    }
  });

  document.addEventListener('input', (event) => {
    if (event.target && event.target.id === 'history-search') {
      state.ui.sidebarQuery = event.target.value;
      refreshSidebar();
    }
  });

  window.addEventListener('resize', debounce(() => {
    recalcAddressWidth();
    updateContentLayout();
  }, 60));

  initTabDragAndDrop();
  installImageErrorFallback();

  on('tabs:updated', () => refreshChrome());
  on('tab:activated', (detail) => {
    if (detail && detail.focusAddress) {
      // Wait for the freshly attached webview to settle so it cannot steal focus.
      setTimeout(() => focusAddressBar(), 90);
    }
  });
  on('find:result', (detail) => updateFindResult(detail));
  on('zoom:hud', (detail) => showZoomHud(detail.zoom));
  on('toast', (detail) => showToast(detail.message, detail.iconName));
  on('status:link', (detail) => showStatusPill(detail && detail.href));
  on('chrome:refresh', () => refreshChrome());
  on('sidebar:refresh', () => refreshSidebar());
  on('settings:applied', () => {
    applyDocumentSettings();
    refreshChrome();
  });
  on('window:state-changed', () => {
    updateShellClasses();
    setTimeout(recalcAddressWidth, 60);
  });

  menubarEl.addEventListener('mouseleave', () => {
    if (state.settings.showMenuBar || state.ui.menuOpen) return;
    if (state.ui.menuBarHover) scheduleMenubarHide();
  });
  menubarEl.addEventListener('mouseenter', () => {
    if (state.ui.menuBarHover && !state.settings.showMenuBar) cancelMenubarHide();
  });
  menubarEl.addEventListener('mousemove', () => {
    if (state.ui.menuBarHover && !state.settings.showMenuBar) cancelMenubarHide();
  });

  renderMenubar();
  refreshChrome();
}

function installImageErrorFallback() {
  document.addEventListener('error', (event) => {
    const img = event.target;
    if (img && img.matches && img.matches('img[data-favicon]')) {
      img.classList.add('favicon-failed');
      const tile = img.closest('.site-tile');
      if (tile) tile.classList.remove('loading');
    }
  }, true);
}

export function refreshChrome() {
  updateToolbar();
  updateAddressBar();
  updateTabStrip();
  updateFavoritesBar();
  updateSidebarVisibility();
  updateMenubar();
  updateStaticStrings();
  updateContentLayout();
  recalcAddressWidth();
}

/**
 * Full-bleed glass layout:
 *  - every page extends underneath the floating frosted chrome, so scrolled content
 *    is blurred by the matte glass panel behind the toolbar, tab strip and bars;
 *  - the glass is tinted from the page's theme-color/background so it feels connected
 *    to the website;
 *  - Start Page also receives the measured chrome height so its first section stays
 *    below the visible bars instead of being covered at rest.
 */
export function updateContentLayout() {
  const content = document.getElementById('content');
  const chrome = document.getElementById('chrome');
  const ambient = document.getElementById('ambient');
  if (!content) return;
  const root = document.documentElement;
  const tab = activeTab();
  const fullscreenIdle = !!state.ui.fullScreen && !state.ui.chromeVisible;

  // Compute the target bottom of the chrome from intrinsic (unshifted) bar heights
  // plus the target menu bar offset. Using live bounding rects here would read
  // in-between values while the menu bar animates and break the smooth transition.
  const bodyStyle = getComputedStyle(document.body);
  const menubarShift = parseFloat(bodyStyle.getPropertyValue('--top-shift')) || 0;
  let baseBottom = 0;
  const toolbarEl = document.getElementById('toolbar');
  if (toolbarEl) {
    const cs = getComputedStyle(toolbarEl);
    baseBottom += (parseFloat(cs.marginTop) || 0) + toolbarEl.offsetHeight + (parseFloat(cs.marginBottom) || 0);
  }
  for (const id of ['tabstrip-wrap', 'favorites-bar']) {
    const el = document.getElementById(id);
    if (!el || el.hidden) continue;
    const h = el.offsetHeight;
    if (h <= 0) continue;
    const cs = getComputedStyle(el);
    baseBottom += (parseFloat(cs.marginTop) || 0) + h + (parseFloat(cs.marginBottom) || 0);
  }
  const actualBottom = baseBottom + menubarShift;
  // Overlays such as Find and the zoom HUD should sit below the lowest chrome bar.
  const overlayTop = fullscreenIdle ? 6 : actualBottom + 4;
  root.style.setProperty('--chrome-bottom', Math.max(overlayTop, 0) + 'px');

  // Full-bleed internal pages (Start Page, Reader) keep their wallpaper under the
  // floating chrome, so tell them how tall the chrome currently is. They use it to
  // keep their first heading below the toolbar, tab strip, Favorites Bar and menu bar.
  // Regular websites also receive the same layout: the guest preload reserves the
  // top inset at scroll=0 (so their fixed headers stay visible), while scrolled
  // content moves underneath the frosted panels and gets blurred by the Rust host.
  const glassEnabled = state.settings.liquidGlass !== false;
  const chromeLayoutPayload = {
    chromeBottom: fullscreenIdle ? 0 : Math.max(actualBottom, 0),
    overlayTop: Math.max(overlayTop, 0),
    fullscreenIdle,
    glass: glassEnabled,
  };
  for (const tl of state.tabs) {
    if (!tl || !tl.webview) continue;
    const tlPayload = Object.assign({}, chromeLayoutPayload, {
      zoom: tl.zoom && Number(tl.zoom) > 0.05 ? Number(tl.zoom) : 1,
    });
    const tlKey = JSON.stringify(tlPayload);
    if (tl._sgChromeLayoutKey === tlKey) continue;
    tl._sgChromeLayoutKey = tlKey;
    sendToGuest(tl, 'sg:chrome-layout', tlPayload);
  }

  // Every page extends underneath the floating frosted chrome so scrolled content
  // is blurred by the matte glass panel. Internal pages and the guest preload's top
  // inset keep headers and first sections visible at rest.
  const neutralPage = !tab || tab.internalStart || tab.onErrorPage || tab.internalError || tab.readerActive ||
    !tab.url || core.isStartUrl(tab.url);
  const tint = !state.isPrivate && !neutralPage && Array.isArray(tab.pageTint) && tab.pageTint.length === 3 ? tab.pageTint : null;

  content.style.top = '0px';
  content.classList.remove('below-chrome');

  // WebKitGTK host: native content WebViews live under the transparent shell.
  // The Rust process positions them using this layout telemetry.
  if (window.serengetiNative && window.serengetiNative.updateLayout) {
    window.serengetiNative.updateLayout({
      chromeBottom: Math.max(actualBottom, 0),
      sidebarOpen: !!state.ui.sidebarOpen,
      fullBleed: true,
      // Every page (websites, Start, Reader, Error) gets native real-time
      // in-page glass blur for the top strip and shell overlays, unless the
      // user turned Liquid Glass transparency off.
      nativeBlur: glassEnabled,
      pageTint: tint ? tint.slice() : null,
      activeTabId: tab ? tab.id : null,
      zoom: tab && Number(tab.zoom) > 0.05 ? Number(tab.zoom) : 1,
      fullScreen: !!state.ui.fullScreen,
      maximized: !!state.ui.maximized,
      fullscreenIdle,
    });
  }
  if (!tint) {
    if (chrome) chrome.style.removeProperty('--glass-rgb');
    if (ambient) {
      ambient.classList.remove('page-tinted');
      ambient.style.removeProperty('--page-tint-rgb');
    }
    return;
  }
  const dark = document.documentElement.dataset.theme === 'dark';
  const mixed = tintedGlassRgb(tint, dark);
  if (chrome) chrome.style.setProperty('--glass-rgb', mixed.join(', '));
  if (ambient) {
    ambient.style.setProperty('--page-tint-rgb', tint.join(', '));
    ambient.classList.add('page-tinted');
  }
}

function tintedGlassRgb(tint, dark) {
  const base = dark ? [42, 42, 46] : [250, 250, 252];
  const r = tint[0], g = tint[1], b = tint[2];
  const lum = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
  const sat = (Math.max(r, g, b) - Math.min(r, g, b)) / 255;
  // Hybrid layout: panels sit above the page rather than over it, so the site's
  // theme color only gives a subtle tint (10–15% light / ~20% dark) instead of
  // painting the whole glass a saturated color (e.g. blue theme-color sites).
  let strength = dark ? 0.20 : 0.12;
  if (dark && lum > 0.5) strength = 0.10;
  if (!dark && lum < 0.35) strength = 0.10;
  if (sat > 0.24) strength = Math.min(dark ? 0.24 : 0.16, strength + 0.02);
  return base.map((channel, idx) => Math.round(channel * (1 - strength) + tint[idx] * strength));
}

function updateStaticStrings() {
  if (findInput) findInput.placeholder = tr('Найти на странице', 'Find on page');
  const dropTitle = document.querySelector('.drop-title');
  if (dropTitle) dropTitle.textContent = tr('Отпустите, чтобы открыть в новом окне или вкладке', 'Drop to open in a new tab');
  const findBarEl = document.getElementById('find-bar');
  if (findBarEl) {
    const prev = findBarEl.querySelector('[data-action="find-prev"]');
    const next = findBarEl.querySelector('[data-action="find-next"]');
    const close = findBarEl.querySelector('[data-action="find-close"]');
    if (prev) prev.title = tr('Предыдущее (Shift+Enter)', 'Previous (Shift+Enter)');
    if (next) next.title = tr('Следующее (Enter)', 'Next (Enter)');
    if (close) close.title = tr('Закрыть (Esc)', 'Close (Esc)');
  }
}

// ---------------------------------------------------------------------------
// Theme and document settings
// ---------------------------------------------------------------------------

export function applyDocumentSettings() {
  const settings = state.settings;
  const theme = settings.theme || 'auto';
  const dark = theme === 'dark' || (theme === 'auto' && state.ui.systemDark);
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
  const glass = settings.liquidGlass !== false;
  document.documentElement.classList.toggle('sg-glass-off', !glass);
  document.documentElement.style.setProperty('--glass-alpha', glass ? '0.648' : '1');
  document.documentElement.lang = settings.language === 'en' ? 'en' : 'ru';
  const appEl = document.getElementById('app');
  if (appEl) {
    appEl.dataset.platform = state.platform;
    appEl.classList.toggle('is-private', !!state.isPrivate);
  }
}

function paintTrafficGlyphs(root = document) {
  $$('.traffic-light', root).forEach((btn) => {
    const which = btn.classList.contains('traffic-close') ? 'traffic-close' : btn.classList.contains('traffic-min') ? 'traffic-min' : 'traffic-zoom';
    const span = btn.querySelector('.traffic-glyph');
    if (span) span.innerHTML = icon(which, 8);
  });
}

function updateMaxButtonLabel() {
  const maxButton = document.getElementById('btn-win-max');
  if (!maxButton) return;
  const tip = state.ui.maximized ? tr('Восстановить', 'Restore') : tr('Развернуть', 'Maximize');
  maxButton.setAttribute('data-tip', tip);
  maxButton.title = tip;
  maxButton.setAttribute('aria-label', state.ui.maximized ? tr('Восстановить окно', 'Restore window') : tr('Развернуть окно', 'Maximize window'));
}

export function updateShellClasses() {
  const appEl = document.getElementById('app');
  if (!appEl) return;
  appEl.classList.toggle('is-maximized', !!state.ui.maximized);
  appEl.classList.toggle('is-fullscreen', !!state.ui.fullScreen);
  appEl.classList.toggle('fullscreen-idle', !!state.ui.fullScreen && !state.ui.chromeVisible);
  document.body.classList.toggle('menubar-shown', menubarShown());
  updateMaxButtonLabel();
  updateContentLayout();
}

// ---------------------------------------------------------------------------
// Menubar
// ---------------------------------------------------------------------------

export function renderMenubar() {
  if (!menubarEl) return;
  const menus = [
    ['file', tr('Файл', 'File')],
    ['edit', tr('Правка', 'Edit')],
    ['view', tr('Вид', 'View')],
    ['history', tr('История', 'History')],
    ['bookmarks', tr('Закладки', 'Bookmarks')],
    ['develop', tr('Разработка', 'Develop')],
    ['window', tr('Окно', 'Window')],
    ['help', tr('Справка', 'Help')],
  ];
  const closeTip = tr('Закрыть', 'Close');
  const minTip = tr('Свернуть', 'Minimize');
  const maxTip = state.ui.maximized ? tr('Восстановить', 'Restore') : tr('Развернуть', 'Maximize');
  // Window controls replace the old profile pill in the top-right
  // corner of the auto-hiding menu bar panel.
  // Left to right in the top-right corner: minimize (yellow), maximize/restore
  // (green), close (red) — the red button is the rightmost one.
  const controls =
    `<div class="traffic-lights window-controls" role="group" aria-label="${tr('Управление окном', 'Window controls')}">` +
      `<button id="btn-win-min" class="traffic-light traffic-min" type="button" data-action="window-minimize" data-tip="${minTip}" title="${minTip}" aria-label="${tr('Свернуть окно', 'Minimize window')}"><span class="traffic-glyph"></span></button>` +
      `<button id="btn-win-max" class="traffic-light traffic-max" type="button" data-action="window-maximize" data-tip="${maxTip}" title="${maxTip}" aria-label="${state.ui.maximized ? tr('Восстановить окно', 'Restore window') : tr('Развернуть окно', 'Maximize window')}"><span class="traffic-glyph"></span></button>` +
      `<button id="btn-win-close" class="traffic-light traffic-close" type="button" data-action="window-close" data-tip="${closeTip}" title="${closeTip}" aria-label="${tr('Закрыть окно', 'Close window')}"><span class="traffic-glyph"></span></button>` +
    '</div>';
  const status = [
    state.isPrivate ? `<span class="private-badge">${icon('eye-off', 12)} ${tr('Частный доступ', 'Private Browsing')}</span>` : '',
    controls,
  ].join('');
  menubarEl.innerHTML =
    `<button class="menubar-app" type="button" data-action="open-menubar" data-menu="app" aria-label="Serengeti"><img class="menubar-logo" src="serengeti://assets/brand/logo.svg" alt=""><span>Serengeti</span></button>` +
    menus.map(([id, label]) => `<button class="menubar-item" type="button" data-action="open-menubar" data-menu="${id}">${esc(label)}</button>`).join('') +
    `<div class="menubar-spacer"></div><div class="menubar-status">${status}</div>`;
  paintTrafficGlyphs(menubarEl);
  updateMaxButtonLabel();
}

export function menubarShown() {
  return !!(state.settings.showMenuBar || state.ui.menuBarPinned || state.ui.menuBarHover);
}

const MENUBAR_HIDE_DELAY = 5000;
let menubarHideTimer = null;

export function cancelMenubarHide() {
  if (menubarHideTimer) {
    clearTimeout(menubarHideTimer);
    menubarHideTimer = null;
  }
}

export function scheduleMenubarHide(delay = MENUBAR_HIDE_DELAY) {
  if (state.settings.showMenuBar || state.ui.menuBarPinned || state.ui.menuOpen) return;
  if (menubarHideTimer) return;
  menubarHideTimer = setTimeout(() => {
    menubarHideTimer = null;
    if (state.settings.showMenuBar || state.ui.menuBarPinned || state.ui.menuOpen) return;
    if (!state.ui.menuBarHover) return;
    state.ui.menuBarHover = false;
    updateMenubar();
    updateShellClasses();
  }, delay);
}

export function setMenubarHover(show) {
  const next = !!show;
  if (next) {
    cancelMenubarHide();
    if (state.ui.menuBarHover) return;
    state.ui.menuBarHover = true;
    updateMenubar();
    updateShellClasses();
    return;
  }
  if (!state.ui.menuBarHover) return;
  scheduleMenubarHide();
}

export function updateMenubar() {
  if (!menubarEl) return;
  const language = state.settings.language || 'ru';
  if (renderedMenubarLanguage !== language) {
    renderedMenubarLanguage = language;
    renderMenubar();
  }
  const show = menubarShown();
  const wasVisible = menubarEl.classList.contains('visible');
  const instant = document.body.classList.contains('menubar-instant');
  const changed = wasVisible !== show;
  if (changed) {
    clearTimeout(menubarAnimTimer);
    if (instant) {
      // Opening a menu programmatically while the panel is hidden must not delay
      // anchor measurements until the slide-in animation finishes.
      document.body.classList.remove('menubar-animating');
    } else {
      document.body.classList.add('menubar-animating');
      menubarAnimTimer = setTimeout(() => {
        menubarAnimTimer = null;
        document.body.classList.remove('menubar-animating');
      }, 480);
    }
  }
  menubarEl.classList.toggle('visible', show);
  menubarEl.setAttribute('aria-hidden', show ? 'false' : 'true');
  document.body.classList.toggle('menubar-shown', show);
  updateContentLayout();
}

export function markMenubarOpen(menuId) {
  if (!menubarEl) return;
  $$('.menubar-app, .menubar-item', menubarEl).forEach((btn) => {
    btn.classList.toggle('open', btn.dataset.menu === menuId);
  });
}

export function anchorForMenu(menuId) {
  if (!menubarEl) return null;
  return menubarEl.querySelector(`[data-menu="${menuId}"]`);
}

// ---------------------------------------------------------------------------
// Toolbar / address bar
// ---------------------------------------------------------------------------

function updateToolbar() {
  const tab = activeTab();
  const back = document.getElementById('btn-back');
  const fwd = document.getElementById('btn-forward');
  const reload = document.getElementById('btn-reload');
  const reader = document.getElementById('btn-reader');
  const sidebarBtn = document.getElementById('btn-sidebar');
  const downloads = document.getElementById('btn-downloads');
  const tabsBtn = document.getElementById('btn-tabs');
  const pageMenu = document.getElementById('btn-page-menu');
  const security = document.getElementById('address-security');
  const progress = document.getElementById('address-progress');

  if (back) back.disabled = !(tab && tab.canGoBack);
  if (fwd) fwd.disabled = !(tab && tab.canGoForward);
  if (reload) {
    const loading = !!(tab && tab.loading);
    reload.innerHTML = icon(loading ? 'stop' : 'reload', 15);
    reload.setAttribute('data-tip', loading ? tr('Остановить загрузку (Esc)', 'Stop Loading (Esc)') : tr('Обновить страницу (Ctrl+R)', 'Reload Page (Ctrl+R)'));
    reload.title = reload.getAttribute('data-tip');
    reload.setAttribute('aria-label', loading ? tr('Остановить загрузку', 'Stop loading') : tr('Обновить страницу', 'Reload page'));
  }
  if (reader) {
    const show = !!(tab && (tab.readerAvailable || tab.readerActive));
    reader.hidden = !show;
    reader.classList.toggle('on', !!(tab && tab.readerActive));
    reader.setAttribute('data-tip', tab && tab.readerActive ? tr('Настройки режима чтения', 'Reader Settings') : tr('Показать режим чтения', 'Show Reader'));
    reader.title = reader.getAttribute('data-tip');
  }
  if (pageMenu) {
    const readerOn = !!(tab && tab.readerActive);
    pageMenu.innerHTML = icon(readerOn ? 'reader' : 'sliders', 16);
  }
  if (sidebarBtn) {
    sidebarBtn.innerHTML = icon(state.ui.sidebarOpen ? 'sidebar-filled' : 'sidebar', 18);
    sidebarBtn.classList.toggle('toggled', state.ui.sidebarOpen);
  }
  const dls = state.data.downloads || [];
  const activeDownloads = dls.filter((d) => d.state === 'progressing' || d.state === 'paused').length;
  if (downloads) {
    downloads.hidden = dls.length === 0;
    downloads.classList.toggle('in-progress', activeDownloads > 0);
    downloads.innerHTML = icon('download', 18) + (activeDownloads > 0 ? `<span class="badge">${activeDownloads}</span>` : '');
  }
  if (tabsBtn) tabsBtn.classList.toggle('toggled', !!state.ui.tabOverviewOpen);
  if (security) {
    if (tab && /^https:\/\//i.test(tab.url) && !tab.onErrorPage) security.innerHTML = icon('lock', 12);
    else if (tab && /^http:\/\//i.test(tab.url)) security.innerHTML = icon('warning', 13);
    else if (tab && tab.onErrorPage) security.innerHTML = icon('warning', 13);
    else security.innerHTML = '';
  }
  if (progress) progress.classList.toggle('active', !!(tab && tab.loading));
  if (addressShell) {
    addressShell.classList.toggle('insecure', !!(tab && /^http:\/\//i.test(tab.url)));
    addressShell.classList.toggle('reader-active', !!(tab && tab.readerActive));
  }
}

function addressDisplay(tab) {
  if (!tab) return '';
  if (core.isStartUrl(tab.url) && !tab.onErrorPage) return '';
  if (state.settings.showFullUrl) return tab.url;
  return core.prettyUrl(tab.url);
}

function fullAddress(tab) {
  if (!tab) return '';
  if (core.isStartUrl(tab.url) && !tab.onErrorPage) return '';
  return core.fullUrlForEditing(tab.url);
}

function updateAddressBar() {
  if (!addressInput) return;
  addressInput.placeholder = tr('Поиск или введите адрес сайта', 'Search or enter website name');
  const tab = activeTab();
  if (!state.ui.addressFocused) {
    const value = addressDisplay(tab);
    if (addressInput.value !== value) addressInput.value = value;
  }
  document.title = tab ? `${tab.title} — Serengeti` : 'Serengeti';
}

export function focusAddressBar(selectAll = true) {
  if (!addressInput) return;
  if (window.serengetiNative && window.serengetiNative.focusShell) window.serengetiNative.focusShell();
  addressInput.focus();
  if (selectAll) addressInput.select();
}

function onAddressFocus() {
  state.ui.addressFocused = true;
  state.ui.addressJustFocused = true;
  state.ui.addressDraft = fullAddress(activeTab());
  addressShell.classList.add('focused');
  if (addressInput.value !== state.ui.addressDraft) addressInput.value = state.ui.addressDraft;
  requestAnimationFrame(() => {
    if (document.activeElement === addressInput) addressInput.select();
  });
  updateSuggestions(state.ui.addressDraft);
}

function onAddressInput() {
  if (!state.ui.addressFocused) return;
  state.ui.addressDraft = addressInput.value;
  updateSuggestions(addressInput.value);
}

function onAddressBlur() {
  // A suggestion click prevents blur via mousedown preventDefault, so a real blur
  // always means the user left the field.
  state.ui.addressFocused = false;
  state.ui.addressJustFocused = false;
  addressShell.classList.remove('focused');
  closeSuggestions();
  updateAddressBar();
}

function closeAddressAndCommit(value, options = {}) {
  closeSuggestions();
  state.ui.addressFocused = false;
  state.ui.addressJustFocused = false;
  addressShell.classList.remove('focused');
  if (addressInput) addressInput.blur();
  if (value != null) submitAddress(value, options);
}

function onAddressKeyDown(event) {
  if (event.key === 'ArrowDown') {
    event.preventDefault();
    if (suggestionsEl.hidden) updateSuggestions(addressInput.value);
    if (!suggestionItems.length) return;
    suggestionIndex = suggestionIndex < 0 ? 0 : (suggestionIndex + 1) % suggestionItems.length;
    paintSuggestionSelection();
  } else if (event.key === 'ArrowUp') {
    event.preventDefault();
    if (!suggestionItems.length) return;
    suggestionIndex = suggestionIndex <= 0 ? suggestionItems.length - 1 : suggestionIndex - 1;
    paintSuggestionSelection();
  } else if (event.key === 'Enter') {
    event.preventDefault();
    event.stopPropagation();
    const newTab = event.altKey || event.ctrlKey;
    if (suggestionIndex >= 0 && suggestionItems[suggestionIndex]) {
      pickSuggestion(suggestionIndex, event);
    } else {
      const value = addressInput.value;
      closeAddressAndCommit(value, { newTab });
    }
  } else if (event.key === 'Escape') {
    event.preventDefault();
    event.stopPropagation();
    closeSuggestions();
    state.ui.addressFocused = false;
    state.ui.addressJustFocused = false;
    addressShell.classList.remove('focused');
    addressInput.blur();
    updateAddressBar();
  } else if (event.key === 'Tab') {
    if (suggestionIndex >= 0 && suggestionItems[suggestionIndex]) {
      event.preventDefault();
      pickSuggestion(suggestionIndex, event);
    }
  }
}

// ---------------------------------------------------------------------------
// Suggestions
// ---------------------------------------------------------------------------

function typeLabel(type) {
  switch (type) {
    case 'history': return tr('История', 'History');
    case 'bookmark': return tr('Закладка', 'Bookmark');
    case 'favorite': return tr('Избранное', 'Favorite');
    case 'reading': return tr('Чтение', 'Reading List');
    case 'search': return tr('Поиск', 'Search');
    case 'url': return tr('Адрес', 'Address');
    default: return '';
  }
}

function localSuggestions(query) {
  const q = String(query || '').trim();
  const lower = q.toLowerCase();
  const engineId = state.settings.searchEngine || 'google';
  const engine = core.SEARCH_ENGINES[engineId] || core.SEARCH_ENGINES.google;
  const items = [];
  const seen = new Set();
  const add = (item, limit = 8) => {
    if (items.length >= limit) return;
    const key = item.url ? 'u:' + item.url : 'q:' + (item.query || item.title);
    if (seen.has(key)) return;
    seen.add(key);
    items.push(item);
  };

  if (!q) {
    for (const h of (state.data.history || []).slice(0, 4)) {
      add({ type: 'history', title: h.title || core.hostOf(h.url), sub: core.prettyUrl(h.url), url: h.url, iconHtml: faviconImgHtml(h.url, h.title), meta: typeLabel('history') });
    }
    for (const f of (state.data.favorites || []).slice(0, 4)) {
      add({ type: 'favorite', title: f.title, sub: core.prettyUrl(f.url), url: f.url, iconHtml: faviconImgHtml(f.url, f.title), meta: typeLabel('favorite') });
    }
    for (const b of (state.data.bookmarks || []).slice(0, 3)) {
      add({ type: 'bookmark', title: b.title, sub: core.prettyUrl(b.url), url: b.url, iconHtml: faviconImgHtml(b.url, b.title), meta: typeLabel('bookmark') });
    }
    return items;
  }

  if (core.looksLikeUrl(q)) {
    add({ type: 'url', title: q, sub: tr('Открыть адрес', 'Open address'), url: core.normalizeInput(q, engineId), query: q, iconHtml: icon('globe', 17), meta: typeLabel('url') });
  } else {
    add({ type: 'search', title: `${tr('Искать', 'Search for')} «${q}»`, sub: engine.name, query: q, url: core.buildSearchUrl(q, engineId), iconHtml: icon('search', 17), meta: engine.name });
  }

  const pool = [
    ...(state.data.history || []).map((h) => ({ type: 'history', title: h.title || core.hostOf(h.url), url: h.url })),
    ...(state.data.bookmarks || []).map((b) => ({ type: 'bookmark', title: b.title, url: b.url })),
    ...(state.data.favorites || []).map((f) => ({ type: 'favorite', title: f.title, url: f.url })),
    ...(state.data.readingList || []).map((r) => ({ type: 'reading', title: r.title, url: r.url })),
  ];
  for (const entry of pool) {
    if (items.length >= 8) break;
    if (!entry.url) continue;
    if ((entry.title || '').toLowerCase().includes(lower) || entry.url.toLowerCase().includes(lower)) {
      add({ type: entry.type, title: entry.title, sub: core.prettyUrl(entry.url), url: entry.url, iconHtml: faviconImgHtml(entry.url, entry.title), meta: typeLabel(entry.type) }, 8);
    }
  }
  return items;
}

function updateSuggestions(query) {
  const seq = ++suggestSeq;
  const local = localSuggestions(query);
  const q = String(query || '').trim();
  suggestionItems = local;
  suggestionIndex = -1;
  renderSuggestions();
  if (!q) return;
  api('search:suggest', { query: q, engine: state.settings.searchEngine }).then((list) => {
    if (seq !== suggestSeq || !state.ui.addressFocused) return;
    if (!Array.isArray(list) || !list.length) return;
    const merged = local.slice();
    const seenTitles = new Set(merged.map((item) => item.title.toLowerCase()));
    for (const suggestion of list) {
      if (merged.length >= 9) break;
      const text = String(suggestion || '').trim();
      if (!text || seenTitles.has(text.toLowerCase())) continue;
      seenTitles.add(text.toLowerCase());
      merged.push({
        type: 'search',
        title: text,
        sub: core.SEARCH_ENGINES[state.settings.searchEngine]?.name || 'Google',
        query: text,
        url: core.buildSearchUrl(text, state.settings.searchEngine),
        iconHtml: icon('search', 16),
        meta: typeLabel('search'),
      });
    }
    suggestionItems = merged;
    if (suggestionIndex >= suggestionItems.length) suggestionIndex = suggestionItems.length - 1;
    renderSuggestions();
  }).catch(() => {});
}

function renderSuggestions() {
  if (!suggestionsEl) return;
  if (!suggestionItems.length) {
    if (state.ui.addressFocused) {
      suggestionsEl.hidden = false;
      suggestionsEl.innerHTML = `<div class="suggestion-footer" style="border-top:0;margin-top:0;padding:10px 10px 8px">${tr('Введите запрос или адрес сайта, чтобы начать.', 'Type a search term or website address to begin.')}</div>`;
    } else {
      suggestionsEl.hidden = true;
    }
    return;
  }
  suggestionsEl.hidden = false;
  const rows = suggestionItems.map((item, idx) => {
    const selected = idx === suggestionIndex ? ' selected' : '';
    return `<div class="suggestion${selected}" data-index="${idx}" role="option" aria-selected="${idx === suggestionIndex}">` +
      `<span class="suggestion-icon">${item.iconHtml || icon('search', 16)}</span>` +
      `<span class="suggestion-main"><span class="suggestion-title">${esc(item.title)}</span>${item.sub ? `<span class="suggestion-sub">${esc(item.sub)}</span>` : ''}</span>` +
      `<span class="suggestion-meta">${esc(item.meta || '')}</span>` +
      `</div>`;
  }).join('');
  suggestionsEl.innerHTML = rows +
    `<div class="suggestion-footer"><span><kbd>↑</kbd><kbd>↓</kbd> ${tr('выбрать', 'navigate')}</span><span><kbd>Enter</kbd> ${tr('открыть', 'open')}</span><span><kbd>Esc</kbd> ${tr('закрыть', 'close')}</span></div>`;
}

function paintSuggestionSelection() {
  if (!suggestionsEl) return;
  $$('.suggestion', suggestionsEl).forEach((row) => {
    const selected = Number(row.dataset.index) === suggestionIndex;
    row.classList.toggle('selected', selected);
    row.setAttribute('aria-selected', selected ? 'true' : 'false');
    if (selected) row.scrollIntoView({ block: 'nearest' });
  });
}

function pickSuggestion(index, event) {
  const item = suggestionItems[index];
  if (!item) return;
  const newTab = !!(event && (event.ctrlKey || event.metaKey));
  closeSuggestions();
  state.ui.addressFocused = false;
  state.ui.addressJustFocused = false;
  addressShell.classList.remove('focused');
  if (addressInput) addressInput.blur();
  if (item.type === 'search' && item.query) {
    submitAddress(core.buildSearchUrl(item.query, state.settings.searchEngine), { newTab });
  } else if (item.url) {
    submitAddress(item.url, { newTab });
  } else if (item.query) {
    submitAddress(item.query, { newTab });
  }
}

function closeSuggestions() {
  if (!suggestionsEl) return;
  suggestionsEl.hidden = true;
  suggestionsEl.innerHTML = '';
  suggestionItems = [];
  suggestionIndex = -1;
  suggestSeq += 1;
}

export function isSuggestionsOpen() {
  return suggestionsEl && !suggestionsEl.hidden;
}

export function closeSuggestionsExternal() {
  closeSuggestions();
}

function recalcAddressWidth() {
  if (!addressShell) return;
  const left = document.querySelector('.toolbar-left');
  const right = document.querySelector('.toolbar-right');
  if (!left || !right) return;
  const leftW = left.getBoundingClientRect().width;
  const rightW = right.getBoundingClientRect().width;
  const available = window.innerWidth - leftW - rightW - 58;
  const width = Math.max(230, Math.min(560, available));
  addressShell.style.width = width + 'px';
}

// ---------------------------------------------------------------------------
// Tab strip and favorites bar
// ---------------------------------------------------------------------------

export function tabBuckets(options = {}) {
  const includeAuto = options.includeAuto !== false && !!state.settings.autoTopics;
  if (includeAuto) {
    return core.groupTabs(state.tabs, state.groups || [], state.settings.language || 'ru');
  }
  // Manual groups + ungrouped tabs combined into a single bucket.
  const assigned = new Set();
  const buckets = [];
  for (const group of state.groups || []) {
    const tabs = state.tabs.filter((tab) => group.tabIds.includes(tab.id));
    tabs.forEach((t) => assigned.add(t.id));
    if (tabs.length) buckets.push({ id: 'group:' + group.id, kind: 'group', name: group.name, color: group.color, tabs, order: group.order || 0 });
  }
  const rest = state.tabs.filter((tab) => !assigned.has(tab.id));
  if (rest.length) buckets.push({ id: 'rest', kind: 'rest', name: tr('Вкладки', 'Tabs'), color: '#8e8e93', tabs: rest, order: 999 });
  return buckets;
}

function updateTabStrip() {
  if (!tabstripWrap || !tabstripEl) return;
  const layout = state.settings.tabLayout || 'compact';
  const forceShow = !!state.settings.alwaysShowTabBar;
  const shouldShow = !state.ui.sidebarOpen && layout !== 'vertical' && (state.tabs.length > 1 || forceShow);
  tabstripWrap.hidden = !shouldShow;
  tabstripWrap.dataset.layout = layout;
  if (!shouldShow) {
    // Keep DOM fresh for when it becomes visible again.
    return;
  }

  const manualGroups = (state.groups || []).filter((g) => g.tabIds && g.tabIds.some((id) => state.tabs.some((t) => t.id === id)));
  const buckets = tabBuckets();
  const bucketIds = new Set(buckets.map((b) => b.id));
  if (state.ui.tabStripFilter !== 'all' && !bucketIds.has(state.ui.tabStripFilter)) {
    state.ui.tabStripFilter = 'all';
  }
  const filter = state.ui.tabStripFilter;
  const activeBucket = filter !== 'all' ? buckets.find((b) => b.id === filter) : null;
  let visibleTabs = activeBucket ? activeBucket.tabs : state.tabs;
  if (activeBucket && state.activeTabId && !visibleTabs.some((t) => t.id === state.activeTabId)) {
    const act = tabById(state.activeTabId);
    if (act) visibleTabs = [act, ...visibleTabs];
  }
  // Topic chips are a hallmark of the compact layout; the separate tab bar keeps
  // a classic full-width row of tabs instead.
  const showChips = layout === 'compact' && state.tabs.length >= 2 && (buckets.length > 1 || manualGroups.length > 0);
  let leadingHtml = '';
  if (showChips) {
    leadingHtml += buckets.map((bucket) => {
      const active = filter === bucket.id ? ' active' : '';
      const tip = `${bucket.name} — ${countLabel(bucket.tabs.length, ['вкладка', 'вкладки', 'вкладок'], ['tab', 'tabs'])}`;
      return `<button class="topic-chip${active}" type="button" data-action="topic-filter" data-filter="${esc(bucket.id)}" style="--chip-color:${esc(bucket.color || '#0a84ff')}" title="${esc(tip)}">` +
        `<span class="topic-dot"></span><span>${esc(bucket.name)}</span><span class="topic-count">${bucket.tabs.length}</span>${icon('chevron-right', 10)}</button>`;
    }).join('');
    leadingHtml += '<span class="topic-chip-separator" aria-hidden="true"></span>';
  }
  const tabsHtml = visibleTabs.map((tab) => {
    const active = tab.id === state.activeTabId ? ' active' : '';
    const pinned = tab.pinned ? ' pinned' : '';
    const dragging = state.ui.dragTabId === tab.id ? ' dragging' : '';
    const title = tab.title || core.titleFromUrl(tab.url);
    const tip = title + (tab.url && !core.isStartUrl(tab.url) ? '\n' + core.prettyUrl(tab.url) : '');
    const audio = tab.muted ? `<span class="tab-audio" title="${tr('Звук выключен', 'Muted')}">${icon('volume-x', 13)}</span>` : '';
    return `<div class="tab-pill${active}${pinned}${dragging}" role="tab" aria-selected="${active ? 'true' : 'false'}" tabindex="0" data-action="activate-tab" data-tab-id="${tab.id}" title="${esc(tip)}">` +
      tabFaviconHtml(tab) +
      `<span class="tab-title">${esc(title)}</span>` +
      audio +
      `<button class="tab-close" type="button" data-action="close-tab" data-tab-id="${tab.id}" aria-label="${tr('Закрыть вкладку', 'Close tab')}" title="${tr('Закрыть вкладку', 'Close tab')}">${icon('close', 9)}</button>` +
      '</div>';
  }).join('');
  const addButton = `<button class="tab-add-button" type="button" data-action="new-tab" aria-label="${tr('Новая вкладка', 'New Tab')}" title="${tr('Новая вкладка (Ctrl+T)', 'New Tab (Ctrl+T)')}">${icon('plus', 13)}</button>`;
  const nextTabstripHtml =
    `<div class="tabstrip-leading">${leadingHtml}</div>` +
    `<div class="tabstrip-tabs">${tabsHtml}</div>` +
    addButton;
  if (lastTabstripHtml !== nextTabstripHtml) {
    lastTabstripHtml = nextTabstripHtml;
    tabstripEl.innerHTML = nextTabstripHtml;
  }
  const activeEl = tabstripEl.querySelector('.tab-pill.active');
  if (activeEl && activeEl.scrollIntoView) {
    // Only scroll if it is clipped horizontally.
    const stripRect = tabstripEl.getBoundingClientRect();
    const rect = activeEl.getBoundingClientRect();
    if (rect.left < stripRect.left + 12 || rect.right > stripRect.right - 12) {
      activeEl.scrollIntoView({ inline: 'nearest', block: 'nearest', behavior: 'smooth' });
    }
  }
}

function updateFavoritesBar() {
  if (!favoritesBar) return;
  const show = !!state.settings.showFavoritesBar;
  favoritesBar.hidden = !show;
  favoritesBar.classList.toggle('with-sidebar', state.ui.sidebarOpen);
  if (!show) return;
  const favorites = (state.data.favorites || []).slice(0, 16);
  let nextFavoritesHtml;
  if (!favorites.length) {
    nextFavoritesHtml = `<span class="favorites-empty">${tr('Нет избранных сайтов', 'No favorites yet')}</span>`;
  } else {
    nextFavoritesHtml = favorites.map((fav) =>
      `<button class="favorite-pill" type="button" data-action="open-favorite-bar" data-favorite-id="${esc(fav.id || '')}" data-url="${esc(fav.url)}" title="${esc(fav.title + ' — ' + fav.url)}">` +
      `${faviconImgHtml(fav.url, fav.title)}<span>${esc(fav.title || core.hostOf(fav.url))}</span></button>`).join('');
  }
  if (lastFavoritesHtml !== nextFavoritesHtml) {
    lastFavoritesHtml = nextFavoritesHtml;
    favoritesBar.innerHTML = nextFavoritesHtml;
  }
}

function initTabDragAndDrop() {
  if (!tabstripEl && !sidebarEl) return;
  let drag = null;
  let suppressClick = false;

  const tabSelector = (kind) => kind === 'sidebar' ? '.sidebar-row[data-tab-id]' : '.tab-pill[data-tab-id]';
  const containerFor = (kind) => kind === 'sidebar' ? sidebarEl : tabstripEl;
  const clearDropMarks = () => {
    $$('.tab-pill.drop-before, .tab-pill.drop-after, .sidebar-row.drop-before, .sidebar-row.drop-after')
      .forEach((el) => el.classList.remove('drop-before', 'drop-after'));
  };

  const updateDropTarget = (clientX, clientY) => {
    if (!drag || !drag.active) return;
    const container = containerFor(drag.kind);
    if (!container) return;
    const bounds = container.getBoundingClientRect();
    const inside = clientX >= bounds.left - 14 && clientX <= bounds.right + 14 &&
      clientY >= bounds.top - 10 && clientY <= bounds.bottom + 10;
    const horizontal = drag.kind !== 'sidebar';
    let best = null;
    if (inside) {
      for (const el of $$(tabSelector(drag.kind), container)) {
        const tabId = el.dataset.tabId;
        if (!tabId || tabId === drag.tabId) continue;
        const rect = el.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) continue;
        const mid = horizontal ? rect.left + rect.width / 2 : rect.top + rect.height / 2;
        const pos = horizontal ? clientX : clientY;
        const dist = Math.abs(pos - mid);
        if (!best || dist < best.dist) best = { el, tabId, before: pos < mid, dist };
      }
    }
    clearDropMarks();
    if (best) best.el.classList.add(best.before ? 'drop-before' : 'drop-after');
    drag.targetTabId = best ? best.tabId : null;
    drag.dropBefore = best ? best.before : false;
  };

  const finishDrag = (commit) => {
    const current = drag;
    if (!current) return;
    drag = null;
    state.ui.dragTabId = null;
    document.body.classList.remove('tab-dragging');
    clearDropMarks();
    if (tabstripEl) $$('.tab-pill.dragging', tabstripEl).forEach((el) => el.classList.remove('dragging'));
    if (sidebarEl) $$('.sidebar-row.dragging', sidebarEl).forEach((el) => el.classList.remove('dragging'));
    if (current.active) {
      suppressClick = true;
      setTimeout(() => { suppressClick = false; }, 0);
    }
    if (!current.active || !commit || !current.targetTabId || current.targetTabId === current.tabId) return;
    const overIdx = state.tabs.findIndex((t) => t.id === current.targetTabId);
    if (overIdx === -1) return;
    moveTab(current.tabId, current.dropBefore ? overIdx : overIdx + 1);
  };

  document.addEventListener('click', (event) => {
    if (!suppressClick) return;
    suppressClick = false;
    event.preventDefault();
    event.stopPropagation();
  }, true);

  document.addEventListener('mousedown', (event) => {
    if (event.button !== 0 || drag) return;
    const target = event.target;
    if (!target || !target.closest) return;
    if (target.closest('button, input, textarea, select, a, [contenteditable="true"]')) return;
    let el = null;
    let kind = null;
    const pill = target.closest('.tab-pill[data-tab-id]');
    if (pill && tabstripEl && tabstripEl.contains(pill)) {
      el = pill;
      kind = 'strip';
    } else {
      const row = target.closest('.sidebar-row[data-tab-id]');
      if (row && sidebarEl && sidebarEl.contains(row)) {
        el = row;
        kind = 'sidebar';
      }
    }
    if (!el || !tabById(el.dataset.tabId)) return;
    drag = {
      tabId: el.dataset.tabId,
      kind,
      startX: event.clientX,
      startY: event.clientY,
      active: false,
      targetTabId: null,
      dropBefore: false,
    };
  });

  document.addEventListener('mousemove', (event) => {
    if (!drag) return;
    if (!drag.active) {
      if (Math.abs(event.clientX - drag.startX) < 5 && Math.abs(event.clientY - drag.startY) < 5) return;
      drag.active = true;
      state.ui.dragTabId = drag.tabId;
      const source = $$(tabSelector(drag.kind), containerFor(drag.kind)).find((el) => el.dataset.tabId === drag.tabId);
      if (source) source.classList.add('dragging');
      document.body.classList.add('tab-dragging');
    }
    event.preventDefault();
    updateDropTarget(event.clientX, event.clientY);
  });

  document.addEventListener('mouseup', () => finishDrag(true));
  document.documentElement.addEventListener('mouseleave', () => finishDrag(false));
  window.addEventListener('blur', () => finishDrag(false));
}

// ---------------------------------------------------------------------------
// Sidebar
// ---------------------------------------------------------------------------

function updateSidebarVisibility() {
  if (!sidebarEl) return;
  const open = !!state.ui.sidebarOpen;
  sidebarEl.hidden = !open;
  const content = document.getElementById('content');
  if (content) content.classList.toggle('with-sidebar', open);
  if (favoritesBar) favoritesBar.classList.toggle('with-sidebar', open);
  if (open) {
    refreshSidebar();
  }
}

export function refreshSidebar() {
  if (!sidebarEl || !state.ui.sidebarOpen) return;
  const activeEl = document.activeElement;
  const wasSearchFocused = activeEl && activeEl.id === 'history-search';
  const selectionStart = wasSearchFocused ? activeEl.selectionStart : null;
  const section = state.ui.sidebarSection || 'tabs';
  const segments = SIDEBAR_SECTIONS.map((item) => {
    const label = tr(item.label[0], item.label[1]);
    return `<button class="sidebar-segment${item.id === section ? ' active' : ''}" type="button" data-action="sidebar-section" data-section="${item.id}" title="${esc(label)}" aria-label="${esc(label)}">${icon(item.icon, 15)}</button>`;
  }).join('');
  let content = '';
  switch (section) {
    case 'reading': content = sidebarReading(); break;
    case 'bookmarks': content = sidebarBookmarks(); break;
    case 'history': content = sidebarHistory(); break;
    case 'notes': content = sidebarNotes(); break;
    case 'privacy': content = sidebarPrivacy(); break;
    default: content = sidebarTabs(); break;
  }
  const nextSidebarHtml = `<div class="sidebar-top"><div class="sidebar-segments" role="tablist">${segments}</div></div><div class="sidebar-content">${content}</div>${sidebarFooter(section)}`;
  if (lastSidebarHtml !== nextSidebarHtml) {
    lastSidebarHtml = nextSidebarHtml;
    sidebarEl.innerHTML = nextSidebarHtml;
  }
  if (wasSearchFocused && section === 'history') {
    const input = document.getElementById('history-search');
    if (input) {
      input.focus();
      const pos = Math.min(input.value.length, Number(selectionStart) || input.value.length);
      try { input.setSelectionRange(pos, pos); } catch (_) { /* ignore */ }
    }
  }
}

function sidebarFooter(section) {
  if (section === 'tabs') {
    return `<div class="sidebar-footer"><button class="sidebar-footer-button" type="button" data-action="new-tab">${icon('plus', 14)}<span>${tr('Новая вкладка', 'New Tab')}</span></button></div>`;
  }
  if (section === 'reading') {
    return `<div class="sidebar-footer"><button class="sidebar-footer-button" type="button" data-action="add-current-reading">${icon('plus', 14)}<span>${tr('Добавить текущую страницу', 'Add Current Page')}</span></button></div>`;
  }
  if (section === 'bookmarks') {
    return `<div class="sidebar-footer"><button class="sidebar-footer-button" type="button" data-action="add-current-bookmark">${icon('plus', 14)}<span>${tr('Добавить закладку', 'Add Bookmark')}</span></button></div>`;
  }
  if (section === 'history') {
    return `<div class="sidebar-footer"><button class="sidebar-footer-button" type="button" data-action="open-clear-history">${icon('trash', 14)}<span>${tr('Очистить историю…', 'Clear History…')}</span></button></div>`;
  }
  if (section === 'notes') {
    return `<div class="sidebar-footer"><button class="sidebar-footer-button" type="button" data-action="quick-note">${icon('plus', 14)}<span>${tr('Быстрая заметка', 'Quick Note')}</span></button><button class="sidebar-footer-button" type="button" data-action="monitor-current">${icon('bell', 14)}<span>${tr('Отслеживать', 'Notify Me')}</span></button></div>`;
  }
  return '';
}

function sidebarTabs() {
  const buckets = tabBuckets({ includeAuto: !!state.settings.autoTopics });
  let rows = '';
  for (const bucket of buckets) {
    if (!bucket.tabs.length) continue;
    if (buckets.length > 1 || bucket.kind === 'group') {
      rows += `<div class="sidebar-subheading" style="display:flex;align-items:center;gap:6px"><span style="width:7px;height:7px;border-radius:50%;background:${esc(bucket.color || '#8a8a8e')};display:inline-block"></span>${esc(bucket.name)} <span style="margin-left:auto;font-weight:600;opacity:.7">${bucket.tabs.length}</span></div>`;
    }
    for (const tab of bucket.tabs) {
      const active = tab.id === state.activeTabId ? ' active' : '';
      const dragging = state.ui.dragTabId === tab.id ? ' dragging' : '';
      const title = tab.title || core.titleFromUrl(tab.url);
      rows += `<div class="sidebar-row${active}${dragging}" role="button" tabindex="0" data-action="activate-tab" data-tab-id="${tab.id}" title="${esc(title)}">` +
        tabFaviconHtml(tab) +
        `<span class="sidebar-row-main"><span class="sidebar-row-title">${esc(title)}</span></span>` +
        (tab.muted ? `<span class="sidebar-row-meta">${icon('volume-x', 12)}</span>` : '') +
        `<button class="sidebar-row-action" type="button" data-action="close-tab" data-tab-id="${tab.id}" title="${tr('Закрыть вкладку', 'Close Tab')}" aria-label="${tr('Закрыть вкладку', 'Close Tab')}">${icon('close', 12)}</button>` +
        '</div>';
    }
  }
  if (!rows) rows = `<div class="sidebar-empty">${icon('tabs', 26)}${tr('Открытых вкладок пока нет', 'No open tabs yet')}</div>`;
  return rows;
}

function sidebarReading() {
  const items = state.data.readingList || [];
  let rows = `<div class="sidebar-heading"><span>${tr('Список для чтения', 'Reading List')}</span><span class="count">${items.length}</span></div>`;
  if (!items.length) return rows + `<div class="sidebar-empty">${icon('reader', 26)}${tr('Сохраняйте статьи, чтобы прочитать их позже', 'Save articles to read them later')}</div>`;
  for (const item of items) {
    rows += `<div class="sidebar-row" role="button" tabindex="0" data-action="open-reading" data-id="${esc(item.id)}" data-url="${esc(item.url)}" title="${esc(item.title)}">` +
      siteTileHtml(Object.assign({}, item, { favicon: false }), { className: 'sidebar-tile' }) +
      `<span class="sidebar-row-main"><span class="sidebar-row-title">${esc(item.title)}</span><span class="sidebar-row-sub">${esc(item.domain || core.hostOf(item.url))}${item.read ? ' · ' + tr('прочитано', 'read') : ''}</span></span>` +
      (!item.read ? '<span class="sidebar-row-unread"></span>' : '') +
      `<button class="sidebar-row-action" type="button" data-action="remove-reading" data-id="${esc(item.id)}" title="${tr('Удалить', 'Remove')}" aria-label="${tr('Удалить', 'Remove')}">${icon('trash', 12)}</button>` +
      '</div>';
  }
  return rows;
}

function sidebarBookmarks() {
  const items = state.data.bookmarks || [];
  let rows = `<div class="sidebar-heading"><span>${tr('Закладки', 'Bookmarks')}</span><span class="count">${items.length}</span></div>`;
  if (!items.length) return rows + `<div class="sidebar-empty">${icon('bookmark', 26)}${tr('Добавьте закладки, чтобы быстро возвращаться к нужным страницам', 'Bookmark pages to come back to them quickly')}</div>`;
  const folders = [];
  const map = new Map();
  for (const bm of items) {
    const key = bm.folder || '';
    if (!map.has(key)) { map.set(key, []); folders.push(key); }
    map.get(key).push(bm);
  }
  for (const folder of folders) {
    if (folder) rows += `<div class="sidebar-subheading">${esc(folder)}</div>`;
    for (const bm of map.get(folder)) {
      rows += `<div class="sidebar-row" role="button" tabindex="0" data-action="open-bookmark-at" data-url="${esc(bm.url)}" title="${esc(bm.title + ' — ' + bm.url)}">` +
        faviconImgHtml(bm.url, bm.title) +
        `<span class="sidebar-row-main"><span class="sidebar-row-title">${esc(bm.title)}</span><span class="sidebar-row-sub">${esc(core.hostOf(bm.url))}</span></span>` +
        `<button class="sidebar-row-action" type="button" data-action="remove-bookmark" data-id="${esc(bm.id)}" title="${tr('Удалить', 'Remove')}" aria-label="${tr('Удалить', 'Remove')}">${icon('trash', 12)}</button>` +
        '</div>';
    }
  }
  return rows;
}

function sidebarHistory() {
  const query = String(state.ui.sidebarQuery || '').trim().toLowerCase();
  const all = state.data.history || [];
  const items = query ? all.filter((h) => (h.title || '').toLowerCase().includes(query) || (h.url || '').toLowerCase().includes(query)) : all;
  let rows = `<div class="sidebar-search">${icon('search', 14)}<input id="history-search" type="text" placeholder="${tr('Поиск в истории', 'Search history')}" value="${esc(state.ui.sidebarQuery || '')}" spellcheck="false" autocomplete="off"></div>`;
  rows += `<div class="sidebar-heading" style="padding-top:2px"><span>${tr('История', 'History')}</span><span class="count">${items.length}</span></div>`;
  if (!items.length) return rows + `<div class="sidebar-empty">${icon('clock', 26)}${query ? tr('Ничего не найдено', 'No matches') : tr('История просмотров пуста', 'Your history is empty')}</div>`;
  let currentDay = '';
  let count = 0;
  for (const item of items.slice(0, 300)) {
    const day = formatDayHeading(item.visitedAt);
    if (day !== currentDay) {
      currentDay = day;
      rows += `<div class="sidebar-subheading">${esc(day)}</div>`;
    }
    rows += `<div class="sidebar-row" role="button" tabindex="0" data-action="open-history" data-url="${esc(item.url)}" title="${esc(item.title + ' — ' + item.url)}">` +
      faviconImgHtml(item.url, item.title) +
      `<span class="sidebar-row-main"><span class="sidebar-row-title">${esc(item.title || core.hostOf(item.url))}</span><span class="sidebar-row-sub">${esc(core.hostOf(item.url))} · ${esc(formatTime(item.visitedAt))}</span></span>` +
      `<button class="sidebar-row-action" type="button" data-action="remove-history" data-id="${esc(item.id)}" title="${tr('Удалить', 'Remove')}" aria-label="${tr('Удалить', 'Remove')}">${icon('close', 12)}</button>` +
      '</div>';
    count += 1;
  }
  return rows;
}

function sidebarNotes() {
  const notes = state.data.notes || [];
  const monitors = state.data.monitors || [];
  let rows = `<div class="sidebar-heading"><span>${tr('Быстрые заметки', 'Quick Notes')}</span><button class="sidebar-link-button" style="margin:0" type="button" data-action="quick-note">${icon('plus', 12)} ${tr('Добавить', 'Add')}</button></div>`;
  if (!notes.length) {
    rows += `<div class="sidebar-empty" style="padding:14px 16px 18px">${icon('note', 24)}${tr('Записывайте мысли, не покидая браузер', 'Capture thoughts without leaving the browser')}</div>`;
  } else {
    for (const note of notes.slice(0, 30)) {
      rows += `<button class="note-card" type="button" style="display:block;width:calc(100% - 8px);text-align:left" data-action="edit-note" data-id="${esc(note.id)}">` +
        `<div class="note-card-title">${esc(note.title || tr('Быстрая заметка', 'Quick Note'))}</div>` +
        `<div class="note-card-text">${esc(note.text || '')}</div>` +
        `<div class="note-card-meta"><span>${esc(core.hostOf(note.url) || tr('Без ссылки', 'No link'))}</span><span>${esc(timeAgo(note.updatedAt))}</span></div>` +
        '</button>';
    }
  }
  rows += `<div class="sidebar-heading" style="margin-top:6px"><span>${tr('Отслеживание изменений', 'Notify Me')}</span><button class="sidebar-link-button" style="margin:0" type="button" data-action="monitor-current">${icon('plus', 12)} ${tr('Добавить', 'Add')}</button></div>`;
  if (!monitors.length) {
    rows += `<div class="sidebar-empty" style="padding:12px 16px 18px">${icon('bell', 24)}${tr('Serengeti сообщит, когда на странице появятся изменения', 'Serengeti will let you know when a page changes')}</div>`;
  } else {
    for (const monitor of monitors.slice(0, 20)) {
      const cls = !monitor.enabled ? ' paused' : monitor.lastError ? ' error' : '';
      let sub;
      if (monitor.lastError) sub = tr('Ошибка: ', 'Error: ') + monitor.lastError;
      else if (monitor.lastChanged) sub = tr('Изменено ', 'Changed ') + timeAgo(monitor.lastChanged);
      else if (monitor.lastChecked) sub = tr('Проверено ', 'Checked ') + timeAgo(monitor.lastChecked);
      else sub = tr('Ожидает проверки', 'Waiting for check');
      if (monitor.query) sub += ' · «' + monitor.query + '»';
      rows += `<div class="sidebar-row monitor-row${cls}" data-action="open-monitor-url" data-url="${esc(monitor.url)}" title="${esc(monitor.url)}">` +
        '<span class="status-dot"></span>' +
        `<span class="sidebar-row-main"><span class="sidebar-row-title">${esc(monitor.label || monitor.pageTitle || core.hostOf(monitor.url))}</span><span class="sidebar-row-sub">${esc(sub)}</span></span>` +
        `<button class="sidebar-row-action" type="button" data-action="check-monitor" data-id="${esc(monitor.id)}" title="${tr('Проверить сейчас', 'Check Now')}" aria-label="${tr('Проверить сейчас', 'Check Now')}">${icon('reload', 12)}</button>` +
        `<button class="sidebar-row-action" type="button" data-action="remove-monitor" data-id="${esc(monitor.id)}" title="${tr('Удалить', 'Remove')}" aria-label="${tr('Удалить', 'Remove')}">${icon('trash', 12)}</button>` +
        '</div>';
    }
  }
  return rows;
}

function sidebarPrivacy() {
  const privacy = state.data.privacy || { total: 0, byDomain: {}, byDay: {}, bySite: {} };
  const days = core.lastNDays(7);
  const counts = days.map((day) => Number((privacy.byDay || {})[day] || 0));
  const weekTotal = counts.reduce((sum, n) => sum + n, 0);
  const max = Math.max(1, ...counts);
  const bars = counts.map((n, i) => `<span style="height:${n === 0 ? 8 : Math.max(18, Math.round((n / max) * 100))}%" title="${esc(days[i] + ': ' + n)}"></span>`).join('');
  const topTrackers = Object.entries(privacy.byDomain || {}).sort((a, b) => b[1] - a[1]).slice(0, 5);
  let rows = `<div class="sidebar-stat-card">` +
    `<div class="big">${weekTotal}<small>${tr('за 7 дней', 'in 7 days')}</small></div>` +
    `<div class="caption">${tr('Трекеров заблокировано. Serengeti не даёт им собирать данные о вас.', 'Trackers blocked. Serengeti keeps them from collecting data about you.')}</div>` +
    `<div class="sidebar-mini-bars">${bars}</div>` +
    `</div>`;
  rows += `<button class="sidebar-link-button" type="button" data-action="privacy-report">${tr('Открыть отчёт о конфиденциальности', 'Open Privacy Report')} ${icon('chevron-right', 11)}</button>`;
  if (topTrackers.length) {
    rows += `<div class="sidebar-subheading">${tr('Частые трекеры', 'Most contacted trackers')}</div>`;
    for (const [domain, count] of topTrackers) {
      rows += `<div class="sidebar-row"><span class="sidebar-row-main"><span class="sidebar-row-title">${esc(domain)}</span></span><span class="sidebar-row-meta">${count}</span></div>`;
    }
  } else {
    rows += `<div class="sidebar-empty" style="padding:18px 14px">${icon('shield-check', 26)}${tr('Заблокированных трекеров пока нет. Откройте сайты, и отчёт появится здесь.', 'No blocked trackers yet. Browse the web and your report will appear here.')}</div>`;
  }
  rows += `<div class="sidebar-heading" style="margin-top:8px"><span>${tr('Данные сайтов', 'Website Data')}</span></div>`;
  rows += `<button class="sidebar-link-button" type="button" data-action="clear-data-modal">${icon('trash', 12)} ${tr('Очистить историю и данные…', 'Clear History and Data…')}</button>`;
  rows += `<div class="sidebar-heading" style="margin-top:8px"><span>${tr('Защита', 'Protection')}</span></div>`;
  rows += `<div class="sidebar-row"><span class="sidebar-row-main"><span class="sidebar-row-title">${tr('Защита от отслеживания', 'Tracking prevention')}</span><span class="sidebar-row-sub">${state.settings.blockTrackers ? tr('Включена', 'On') : tr('Выключена', 'Off')}</span></span><span class="sidebar-row-meta">${state.settings.blockTrackers ? '✓' : '—'}</span></div>`;
  return rows;
}

// ---------------------------------------------------------------------------
// Find bar, status pill, zoom HUD, toasts
// ---------------------------------------------------------------------------

export function openFindBar(prefill = '') {
  if (!findBar) return;
  if (window.serengetiNative && window.serengetiNative.focusShell) window.serengetiNative.focusShell();
  if (prefill) {
    findQuery = prefill;
    findInput.value = prefill;
  }
  findBar.hidden = false;
  findInput.focus();
  findInput.select();
  if (findQuery) {
    findCount.textContent = '…';
    findInPage(findQuery, { findNext: false });
  } else {
    findCount.textContent = '';
  }
}

export function closeFindBar() {
  if (!findBar) return;
  findBar.hidden = true;
  findQuery = '';
  findInput.value = '';
  findCount.textContent = '';
  stopFind('clearSelection');
  emit('find:closed');
}

export function isFindOpen() {
  return findBar && !findBar.hidden;
}

export function findNextMatch(forward = true) {
  if (!findQuery) return;
  findInPage(findQuery, { findNext: true, forward });
}

function updateFindResult(detail) {
  if (!detail || !findCount) return;
  const tab = activeTab();
  if (tab && detail.tabId && detail.tabId !== tab.id) return;
  const r = detail.result || {};
  if (!findQuery) {
    findCount.textContent = '';
    return;
  }
  if (Number(r.matches) > 0) {
    findCount.textContent = `${r.activeMatchOrdinal || 1} ${tr('из', 'of')} ${r.matches}`;
  } else if (r.finalUpdate) {
    findCount.textContent = tr('Нет совпадений', 'No matches');
  } else {
    findCount.textContent = '0';
  }
}

function showStatusPill(href) {
  if (!statusPill) return;
  clearTimeout(statusTimer);
  if (!href || !state.settings.showStatusBar) {
    statusPill.hidden = true;
    return;
  }
  let text = href;
  try {
    const url = new URL(href);
    text = decodeURI(url.hostname.replace(/^www\./, '') + url.pathname + url.search);
  } catch (_) { /* keep raw */ }
  statusPill.textContent = text;
  statusPill.hidden = false;
}

function showZoomHud(zoom) {
  if (!zoomHud) return;
  clearTimeout(zoomTimer);
  const pct = Math.round((Number(zoom) || 1) * 100);
  zoomHud.innerHTML = `${pct}%<div class="zoom-bar"><span style="width:${Math.max(4, Math.min(100, Math.round(((Number(zoom) || 1) - 0.25) / 2.75 * 100)))}%"></span></div>`;
  zoomHud.hidden = false;
  zoomTimer = setTimeout(() => { zoomHud.hidden = true; }, 1300);
}

export function showToast(message, iconName) {
  const layer = document.getElementById('toast-layer');
  if (!layer || !message) return;
  while (layer.children.length >= 2) layer.firstElementChild.remove();
  const toast = document.createElement('div');
  toast.className = 'toast';
  toast.innerHTML = (iconName ? icon(iconName, 15) : '') + `<span>${esc(message)}</span>`;
  layer.appendChild(toast);
  setTimeout(() => {
    toast.classList.add('leaving');
    setTimeout(() => toast.remove(), 240);
  }, 2700);
}

// ---------------------------------------------------------------------------
// Small exported helpers used by overlays/app
// ---------------------------------------------------------------------------

export function setSidebarOpen(open) {
  const next = !!open;
  if (state.ui.sidebarOpen === next) return;
  state.ui.sidebarOpen = next;
  if (next && state.settings.tabLayout === 'vertical') state.ui.sidebarSection = 'tabs';
  refreshChrome();
  saveSessionSoon();
}

export function setSidebarSection(section) {
  const valid = SIDEBAR_SECTIONS.some((s) => s.id === section);
  if (!valid) return;
  state.ui.sidebarSection = section;
  if (!state.ui.sidebarOpen) setSidebarOpen(true);
  refreshSidebar();
  emit('chrome:refresh');
}

export function sidebarSections() {
  return SIDEBAR_SECTIONS.map((s) => ({ id: s.id, label: tr(s.label[0], s.label[1]), icon: s.icon }));
}

export function getAddressInput() {
  return addressInput;
}

export function getFindInput() {
  return findInput;
}

export function hideAddressSuggestions() {
  closeSuggestions();
}
