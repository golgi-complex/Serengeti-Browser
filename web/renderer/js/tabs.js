import {
  core, state, api, emit, icon, tr, countLabel, activeTab, tabById,
  startPageUrl, startFileUrl, isStartFileUrl, isErrorFileUrl, errorFileUrl,
  debounce, formatBytes, esc, isDark, isInternalPage, faviconServiceUrl, $, $$,
} from './state.js';

const contentEl = () => document.getElementById('content');
let readabilitySourceCache = null;
let visitTimers = new Map();

// Suspend long-inactive background tabs to free their WebKit web processes.
const SUSPEND_AFTER_MS = 90 * 1000;
setInterval(() => {
  const now = Date.now();
  for (const tab of state.tabs) {
    if (!tab || tab.id === state.activeTabId) continue;
    if (tab.lazy || tab.suspended || tab.loading) continue;
    if (!tab.guestId) continue;
    if (!/^https?:/i.test(tab.url) || tab.internalStart || tab.onErrorPage || tab.readerActive) continue;
    if (now - (tab.lastActiveAt || 0) < SUSPEND_AFTER_MS) continue;
    tab.suspended = true;
    api('guest:suspend', { guestId: tab.guestId }).catch(() => { tab.suspended = false; });
  }
}, 20000);

// ---------------------------------------------------------------------------
// Session persistence
// ---------------------------------------------------------------------------

const persistSession = debounce(() => {
  if (state.isPrivate || !state.ui.startupDone) return;
  const indexMap = new Map();
  const tabs = [];
  state.tabs.forEach((tab, oldIndex) => {
    if (!/^https?:/i.test(tab.url) && !core.isStartUrl(tab.url)) return;
    indexMap.set(oldIndex, tabs.length);
    tabs.push({
      url: core.isStartUrl(tab.url) ? 'serengeti://start/' : tab.url,
      title: tab.title,
      pinned: !!tab.pinned,
    });
  });
  const groups = (state.groups || []).map((group) => ({
    id: group.id,
    name: group.name,
    color: group.color,
    order: group.order || 0,
    tabIndexes: (group.tabIds || [])
      .map((id) => state.tabs.findIndex((tab) => tab.id === id))
      .filter((oldIndex) => indexMap.has(oldIndex))
      .map((oldIndex) => indexMap.get(oldIndex)),
  })).filter((group) => group.tabIndexes.length);
  const oldActive = state.tabs.findIndex((tab) => tab.id === state.activeTabId);
  const activeIndex = indexMap.has(oldActive) ? indexMap.get(oldActive) : 0;
  api('session:save', {
    tabs,
    groups,
    activeIndex,
    sidebarOpen: state.ui.sidebarOpen,
  }).catch(() => {});
}, 350);

const persistGroups = debounce(() => {
  api('groups:save', state.groups || []).catch(() => {});
}, 250);

export function saveSessionSoon() {
  persistSession();
}

// ---------------------------------------------------------------------------
// Tab creation
// ---------------------------------------------------------------------------

export function tabFaviconHtml(tab, sizeClass = '') {
  if (tab.onErrorPage || tab.internalError) {
    return `<span class="favicon error-favicon ${sizeClass}">${icon('warning', 12)}</span>`;
  }
  if (core.isStartUrl(tab.url) || tab.internalStart) {
    return `<span class="favicon start-favicon ${sizeClass}">${icon('compass', 12)}</span>`;
  }
  const host = core.hostOf(tab.url);
  const title = tab.title || host;
  const initials = (title.trim()[0] || host[0] || '?').toUpperCase();
  const favUrl = faviconServiceUrl(tab.url);
  return `<span class="favicon ${sizeClass}" style="--fav-color:${colorForHost(host || title)}">` +
    `<span class="favicon-fallback">${esc(initials)}</span>` +
    (favUrl ? `<img data-favicon src="${esc(favUrl)}" alt="" draggable="false">` : '') +
    '</span>';
}

const FAV_COLORS = ['#0a84ff', '#5e5ce6', '#ff375f', '#ff9f0a', '#30b0c7', '#bf5af2', '#32d74b', '#ff6b35', '#3b82f6', '#14b8a6'];
function colorForHost(seed) {
  let hash = 0;
  for (const ch of String(seed || '')) hash = (hash * 33 + ch.charCodeAt(0)) >>> 0;
  return FAV_COLORS[hash % FAV_COLORS.length];
}

function normalizeTabTitle(tab) {
  if (tab.onErrorPage || tab.internalError) return tr('Не удаётся открыть страницу', 'Page couldn’t be opened');
  if (core.isStartUrl(tab.url)) return tr('Новая вкладка', 'New Tab');
  return tab.title || core.titleFromUrl(tab.url) || core.hostOf(tab.url) || tr('Новая вкладка', 'New Tab');
}

function isErrorUrl(url) {
  return typeof url === 'string' && (url.startsWith('serengeti://error/') || isErrorFileUrl(url));
}

function isStartHref(url) {
  return typeof url === 'string' && (core.isStartUrl(url) || isStartFileUrl(url));
}

export function createTab(options = {}) {
  let rawUrl = options.url || '';
  const start = !rawUrl || core.isStartUrl(rawUrl);
  if (start) {
    rawUrl = startPageUrl();
  } else if (core.isInternalUrl(rawUrl) && !isErrorUrl(rawUrl)) {
    rawUrl = startPageUrl();
  }
  const isStart = core.isStartUrl(rawUrl);
  const id = core.uid('tab');
  const tab = {
    id,
    url: rawUrl,
    title: options.title || (isStart ? tr('Новая вкладка', 'New Tab') : core.titleFromUrl(rawUrl)),
    favicon: '',
    loading: options.lazy ? false : (isStart ? false : true),
    canGoBack: false,
    canGoForward: false,
    pinned: !!options.pinned,
    muted: false,
    groupId: options.groupId || null,
    onErrorPage: false,
    internalError: false,
    internalStart: isStart,
    error: null,
    readerAvailable: false,
    readerActive: false,
    readerArticle: null,
    readerCssKey: null,
    previewDataUrl: null,
    zoom: 1,
    guestId: 0,
    themeColor: null,
    translated: false,
    createdAt: Date.now(),
    lastActiveAt: Date.now(),
    webview: null,
    viewEl: null,
    pendingErrorUrl: '',
    lazy: !!options.lazy,
    suspended: false,
  };
  tab.title = normalizeTabTitle(tab);
  tab.topic = core.topicForUrl(tab.url, tab.title);

  const viewEl = document.createElement('div');
  viewEl.className = 'tab-view';
  viewEl.dataset.tabId = id;

  const webview = window.SerengetiWebView ? window.SerengetiWebView.create() : document.createElement('webview');
  webview.setAttribute('partition', state.partition);
  webview.setAttribute('preload', state.guestPreloadUrl);
  webview.setAttribute('allowpopups', '');
  webview.setAttribute('webpreferences', 'contextIsolation=yes,nodeIntegration=no,sandbox=yes,autoplayPolicy=document-user-activation-required');
  webview.dataset.tabId = id;
  webview.dataset.internal = String(isStart || isErrorUrl(rawUrl));
  tab.webview = webview;
  tab.viewEl = viewEl;
  viewEl.appendChild(webview);
  contentEl().appendChild(viewEl);

  attachWebviewEvents(tab, webview);
  if (!tab.lazy) webview.setAttribute('src', isStart ? startFileUrl() : rawUrl);

  // Insert adjacent to the active tab when opening in background, otherwise at the end.
  const activeIdx = state.tabs.findIndex((t) => t.id === state.activeTabId);
  if (activeIdx >= 0 && options.activate === false) {
    state.tabs.splice(activeIdx + 1, 0, tab);
  } else {
    state.tabs.push(tab);
  }

  if (options.activate !== false) {
    activateTab(id, { focusAddress: !!options.focusAddress, keepFilter: false });
  } else {
    emit('tabs:updated', { reason: 'create', tabId: id });
    saveSessionSoon();
  }
  return tab;
}

function ensureGuestRegistered(tab) {
  const webview = tab.webview;
  if (!webview) return;
  let guestId = 0;
  try {
    guestId = webview.getWebContentsId();
  } catch (_) {
    guestId = 0;
  }
  if (!guestId || guestId === tab.guestId) return;
  tab.guestId = guestId;
  webview.dataset.guestId = String(guestId);
  api('guest:register', { guestId, tabId: tab.id }).catch(() => {});
}

function setZoomOnWebview(tab, zoom) {
  try {
    tab.webview.setZoomFactor(zoom);
  } catch (_) { /* not attached yet */ }
}

function siteZoomFor(tab) {
  if (!tab || !/^https?:/i.test(tab.url)) return 1;
  const host = core.hostOf(tab.url);
  const settings = state.data.siteSettings || {};
  const site = settings[host] || {};
  return Number(site.zoom) > 0 ? Number(site.zoom) : 1;
}

function attachWebviewEvents(tab, webview) {
  webview.addEventListener('dom-ready', () => {
    ensureGuestRegistered(tab);
    refreshNav(tab);
    try { tab.zoom = siteZoomFor(tab); setZoomOnWebview(tab, tab.zoom); } catch (_) { /* ignore */ }
    applyAdaptiveDarkForTab(tab, { silent: true }).catch(() => {});
    if (tab.url && !isErrorUrl(tab.url) && !core.isStartUrl(tab.url) && webview.getURL && webview.getURL() !== tab.url) {
      // Browser restored or redirected; keep the real URL.
      const realUrl = webview.getURL();
      if (/^https?:/i.test(realUrl)) tab.url = realUrl;
    }
    updateTabDerived(tab);
    emit('tabs:updated', { reason: 'dom-ready', tabId: tab.id });
  });

  webview.addEventListener('did-start-loading', () => {
    ensureGuestRegistered(tab);
    tab.loading = true;
    if (tab.onErrorPage) tab.loading = false;
    emit('tabs:updated', { reason: 'loading', tabId: tab.id });
  });

  webview.addEventListener('did-stop-loading', () => {
    tab.loading = false;
    refreshNav(tab);
    emit('tabs:updated', { reason: 'stop-loading', tabId: tab.id });
    saveSessionSoon();
  });

  webview.addEventListener('did-start-navigation', (event) => {
    if (!event.isMainFrame) return;
    tab.previewDataUrl = null;
    const url = event.url || '';
    if (isErrorUrl(url)) {
      tab.pageTint = null;
      return;
    }
    if (isStartHref(url)) {
      tab.url = startPageUrl();
      tab.internalStart = true;
      tab.onErrorPage = false;
      tab.internalError = false;
      tab.pageTint = null;
    } else if (/^https?:/i.test(url)) {
      tab.url = url;
      tab.internalStart = false;
      tab.pageTint = null;
      if (!tab.onErrorPage) tab.onErrorPage = false;
      if (!tab.pendingErrorUrl) {
        tab.error = null;
        tab.internalError = false;
      }
      tab.translated = false;
      if (!tab.readerActive) {
        tab.readerAvailable = false;
        tab.readerArticle = null;
      }
    }
    updateTabDerived(tab);
    emit('tabs:updated', { reason: 'navigating', tabId: tab.id });
  });

  webview.addEventListener('did-navigate', (event) => {
    tab._sgChromeLayoutKey = null;
    const url = event.url || '';
    if (isErrorUrl(url)) {
      tab.onErrorPage = true;
      tab.loading = false;
      tab.internalError = false;
      tab.pendingErrorUrl = '';
      tab.webview.dataset.internal = 'true';
      refreshNav(tab);
      emit('tabs:updated', { reason: 'error-page', tabId: tab.id });
      return;
    }
    if (isStartHref(url)) {
      tab.onErrorPage = false;
      tab.internalError = false;
      tab.error = null;
      tab.pendingErrorUrl = '';
      tab.url = startPageUrl();
      tab.internalStart = true;
      tab.title = tr('Новая вкладка', 'New Tab');
      tab.webview.dataset.internal = 'true';
      updateTabDerived(tab);
      refreshNav(tab);
      emit('tabs:updated', { reason: 'navigate', tabId: tab.id });
      return;
    }
    if (tab.pendingErrorUrl && url !== tab.pendingErrorUrl) {
      // Guard against a transient did-navigate during error handling.
      return;
    }
    tab.onErrorPage = false;
    tab.internalError = false;
    tab.error = null;
    if (/^https?:/i.test(url)) {
      tab.url = url;
      tab.internalStart = false;
      // Leaving reader mode through a link means the reader styles no longer apply.
      if (tab.readerActive && url !== tab.readerBaseUrl) {
        tab.readerActive = false;
        tab.readerCssKey = null;
        tab.readerBaseUrl = '';
      }
    }
    tab.webview.dataset.internal = String(tab.internalStart || tab.onErrorPage);
    updateTabDerived(tab);
    refreshNav(tab);
    emit('tabs:updated', { reason: 'navigate', tabId: tab.id });
    saveSessionSoon();
  });

  webview.addEventListener('did-navigate-in-page', (event) => {
    if (!event.isMainFrame) return;
    tab._sgChromeLayoutKey = null;
    tab.url = event.url || tab.url;
    updateTabDerived(tab);
    emit('tabs:updated', { reason: 'navigate-in-page', tabId: tab.id });
    scheduleVisit(tab);
    saveSessionSoon();
  });

  webview.addEventListener('page-title-updated', (event) => {
    if (tab.internalStart || tab.onErrorPage) {
      tab.title = normalizeTabTitle(tab);
      return;
    }
    if (event.title) {
      tab.title = event.title.trim().slice(0, 260);
      updateTabDerived(tab);
      emit('tabs:updated', { reason: 'title', tabId: tab.id });
      saveSessionSoon();
    }
  });

  webview.addEventListener('page-favicon-updated', (event) => {
    const icons = event.favicons || [];
    if (icons.length && /^https?:/i.test(tab.url)) {
      tab.favicon = icons[icons.length - 1];
      emit('tabs:updated', { reason: 'favicon', tabId: tab.id });
    }
  });

  webview.addEventListener('did-finish-load', () => {
    tab._sgChromeLayoutKey = null;
    tab.loading = false;
    refreshNav(tab);
    if (tab.internalStart || tab.onErrorPage || isErrorUrl(tab.url)) {
      emit('tabs:updated', { reason: 'finish', tabId: tab.id });
      return;
    }
    const currentUrl = (webview.getURL && webview.getURL()) || tab.url;
    if (/^https?:/i.test(currentUrl)) {
      if (!tab.readerActive) {
        scheduleVisit(tab);
        detectReader(tab).catch(() => {});
      }
      webview.executeJavaScript('String(document.documentElement.lang || "").slice(0, 2).toLowerCase()', true)
        .then((lang) => { tab.pageLang = String(lang || '').toLowerCase(); })
        .catch(() => {});
      applyAdaptiveDarkForTab(tab, { silent: true }).catch(() => {});
      // Theme color / page background for tinted glass, sampled now and
      // again after client-side hydration (YouTube, SPAs) settles.
      refreshPageTint(tab).catch(() => {});
      setTimeout(() => {
        if (state.tabs.includes(tab) && !tab.readerActive && !tab.onErrorPage) refreshPageTint(tab).catch(() => {});
      }, 1500);
    } else if (/^file:/i.test(currentUrl) && !tab.internalStart && !tab.onErrorPage) {
      refreshPageTint(tab).catch(() => {});
      setTimeout(() => {
        if (state.tabs.includes(tab) && !tab.onErrorPage) refreshPageTint(tab).catch(() => {});
      }, 600);
    }
    emit('tabs:updated', { reason: 'finish', tabId: tab.id });
  });

  webview.addEventListener('did-fail-load', (event) => {
    if (!event.isMainFrame) return;
    const code = Number(event.errorCode);
    if (code === -3) return; // ERR_ABORTED (usually a new navigation or download)
    const failedUrl = event.validatedURL || tab.url || '';
    if (isErrorUrl(failedUrl) || isStartHref(failedUrl) || tab.pendingErrorUrl === failedUrl) return;
    if (!/^(https?|file):/i.test(failedUrl)) return;
    tab.error = { url: failedUrl, code, description: event.errorDescription || '' };
    tab.url = failedUrl;
    tab.title = tr('Не удаётся открыть страницу', 'Page couldn’t be opened');
    tab.pendingErrorUrl = failedUrl;
    tab.onErrorPage = false;
    tab.internalError = true;
    tab.loading = false;
    tab.pageTint = null;
    const errorUrl = errorFileUrl(failedUrl, code, event.errorDescription || '');
    emit('tabs:updated', { reason: 'fail', tabId: tab.id });
    setTimeout(() => {
      try {
        webview.loadURL(errorUrl).catch(() => {});
      } catch (_) { /* ignore */ }
    }, 20);
  });

  webview.addEventListener('found-in-page', (event) => {
    emit('find:result', { tabId: tab.id, result: event.result || {} });
  });

  webview.addEventListener('ipc-message', (event) => {
    const payload = (event.args && event.args[0]) || {};
    if (event.channel === 'guest:link') {
      emit('status:link', { href: payload.href || '' });
    } else if (event.channel === 'guest:login-detected') {
      emit('guest:login-detected', Object.assign({ tabId: tab.id }, payload));
    } else if (event.channel === 'guest:login-submitted') {
      emit('guest:login-submitted', Object.assign({ tabId: tab.id }, payload));
    } else if (event.channel === 'guest:mousemove') {
      emit('guest:mousemove', Object.assign({ tabId: tab.id }, payload));
    }
  });

  webview.addEventListener('enter-html-full-screen', () => emit('html-fullscreen', { tabId: tab.id, active: true }));
  webview.addEventListener('leave-html-full-screen', () => emit('html-fullscreen', { tabId: tab.id, active: false }));
  webview.addEventListener('crashed', () => {
    emit('tab:crashed', { tabId: tab.id });
  });
}

function updateTabDerived(tab) {
  tab.internalStart = core.isStartUrl(tab.url);
  tab.topic = core.topicForUrl(tab.internalStart ? '' : tab.url, tab.title);
  tab.title = normalizeTabTitle(tab);
}

function refreshNav(tab) {
  try {
    tab.canGoBack = !!tab.webview.canGoBack();
    tab.canGoForward = !!tab.webview.canGoForward();
  } catch (_) {
    tab.canGoBack = false;
    tab.canGoForward = false;
  }
}

function scheduleVisit(tab) {
  if (state.isPrivate || !/^https?:/i.test(tab.url)) return;
  const key = tab.id + '|' + tab.url;
  clearTimeout(visitTimers.get(key));
  visitTimers.set(key, setTimeout(() => {
    visitTimers.delete(key);
    if (!state.tabs.includes(tab) || !/^https?:/i.test(tab.url)) return;
    api('history:add', { url: tab.url, title: tab.title }).catch(() => {});
  }, 450));
}

// ---------------------------------------------------------------------------
// Activation and closing
// ---------------------------------------------------------------------------

export function activateTab(id, options = {}) {
  const tab = tabById(id);
  if (!tab) return;
  const changed = state.activeTabId !== id;
  state.activeTabId = id;
  tab.lastActiveAt = Date.now();
  if (tab.lazy) {
    tab.lazy = false;
    const isStart = tab.internalStart || core.isStartUrl(tab.url);
    tab.loading = !isStart;
    try { tab.webview.setAttribute('src', isStart ? startFileUrl() : tab.url); } catch (_) { /* ignore */ }
    setTimeout(() => {
      if (state.tabs.includes(tab) && state.activeTabId === tab.id) {
        try { tab.webview.focus(); } catch (_) { /* ignore */ }
      }
    }, 350);
  } else if (tab.suspended) {
    tab.suspended = false;
    const isStart = tab.internalStart || core.isStartUrl(tab.url);
    tab.loading = !isStart;
    try { tab.webview.loadURL(isStart ? startFileUrl() : tab.url); } catch (_) { /* ignore */ }
    setTimeout(() => {
      if (state.tabs.includes(tab) && state.activeTabId === tab.id) {
        try { tab.webview.focus(); } catch (_) { /* ignore */ }
      }
    }, 350);
  }
  for (const other of state.tabs) {
    if (other.viewEl) other.viewEl.classList.toggle('active', other.id === id);
  }
  if (!options.keepFilter) state.ui.tabStripFilter = 'all';
  if (changed) {
    refreshNav(tab);
    if (tab.webview && !options.focusAddress) {
      try { tab.webview.focus(); } catch (_) { /* ignore */ }
    }
  }
  emit('tabs:updated', { reason: 'activate', tabId: id });
  emit('tab:activated', { tabId: id, focusAddress: !!options.focusAddress });
  saveSessionSoon();
}

export function nextTab(delta = 1) {
  if (state.tabs.length < 2) return;
  const idx = state.tabs.findIndex((t) => t.id === state.activeTabId);
  const next = (idx + delta + state.tabs.length) % state.tabs.length;
  activateTab(state.tabs[next].id);
}

export function activateTabAt(index) {
  const tab = state.tabs[index];
  if (tab) activateTab(tab.id);
}

export function closeTab(id, options = {}) {
  const idx = state.tabs.findIndex((t) => t.id === id);
  if (idx === -1) return;
  const tab = state.tabs[idx];
  const wasActive = state.activeTabId === id;

  if (/^https?:/i.test(tab.url) && !tab.internalStart) {
    const closed = { url: tab.url, title: tab.title, pinned: !!tab.pinned };
    if (state.isPrivate) {
      state.closedLocal.unshift(closed);
      if (state.closedLocal.length > 25) state.closedLocal.length = 25;
    } else {
      api('closed:push', closed).catch(() => {});
    }
  }

  // Remove from manual groups.
  if (state.groups && state.groups.length) {
    let touched = false;
    for (const group of state.groups) {
      const before = group.tabIds.length;
      group.tabIds = group.tabIds.filter((tabId) => tabId !== id);
      if (group.tabIds.length !== before) touched = true;
    }
    state.groups = state.groups.filter((group) => group.tabIds.length > 0 || group.keepEmpty);
    if (touched) persistGroups();
  }

  if (tab.guestId) api('guest:unregister', { guestId: tab.guestId, tabId: tab.id }).catch(() => {});
  try { tab.webview.remove(); } catch (_) { /* ignore */ }
  if (tab.viewEl && tab.viewEl.parentNode) tab.viewEl.parentNode.removeChild(tab.viewEl);
  tab.webview = null;
  tab.viewEl = null;
  state.tabs.splice(idx, 1);

  if (state.tabs.length === 0) {
    if (options.createReplacement !== false) {
      createTab({ activate: true });
    } else {
      state.activeTabId = null;
      emit('tabs:updated', { reason: 'close', tabId: id });
    }
    return;
  }

  if (wasActive) {
    const next = state.tabs[Math.min(idx, state.tabs.length - 1)];
    state.ui.tabStripFilter = 'all';
    activateTab(next.id);
  } else {
    emit('tabs:updated', { reason: 'close', tabId: id });
  }
  saveSessionSoon();
}

export function closeTabs(ids, options = {}) {
  const set = new Set(ids);
  const doClose = options.createReplacement !== false;
  const hadActive = set.has(state.activeTabId);
  for (const id of ids) {
    // Avoid creating a new tab on every close; we add one replacement at the end if needed.
    closeTabInternalWithoutReplacement(id, ids[ids.length - 1] === id);
  }
  if (state.tabs.length === 0 && doClose) {
    createTab({ activate: true });
  } else if (hadActive && state.activeTabId && !tabById(state.activeTabId)) {
    activateTab(state.tabs[0].id);
  }
  emit('tabs:updated', { reason: 'close-many' });
  saveSessionSoon();
}

function closeTabInternalWithoutReplacement(id, last) {
  const before = state.tabs.length;
  closeTab(id, { createReplacement: false });
  if (last && state.tabs.length === 0) {
    state.activeTabId = null;
  } else if (state.tabs.length && !tabById(state.activeTabId)) {
    activateTab(state.tabs[Math.min(before - 1, state.tabs.length - 1)].id);
  }
}

export function closeOtherTabs(id) {
  const keep = tabById(id);
  if (!keep) return;
  const ids = state.tabs.filter((tab) => tab.id !== id).map((tab) => tab.id);
  if (!ids.length) return;
  state.activeTabId = id;
  closeTabs(ids);
  activateTab(id);
}

export function closeTabsToRight(id) {
  const idx = state.tabs.findIndex((tab) => tab.id === id);
  if (idx === -1) return;
  const ids = state.tabs.slice(idx + 1).map((tab) => tab.id);
  if (ids.length) closeTabs(ids);
  activateTab(id);
}

export async function reopenClosedTab() {
  let closed = null;
  if (state.isPrivate) {
    closed = state.closedLocal.shift() || null;
  } else {
    try { closed = await api('closed:pop'); } catch (_) { closed = null; }
  }
  if (!closed) {
    return null;
  }
  return createTab({ url: closed.url, title: closed.title, pinned: closed.pinned, activate: true });
}

export function duplicateTab(id) {
  const tab = tabById(id);
  if (!tab) return;
  createTab({ url: tab.url, activate: true });
}

export function togglePinTab(id) {
  const tab = tabById(id);
  if (!tab) return;
  tab.pinned = !tab.pinned;
  // Pinned tabs always sort before regular tabs.
  const pinned = state.tabs.filter((t) => t.pinned);
  const regular = state.tabs.filter((t) => !t.pinned);
  state.tabs = [...pinned, ...regular];
  emit('tabs:updated', { reason: 'pin', tabId: id });
  saveSessionSoon();
}

export function toggleMuteTab(id) {
  const tab = tabById(id);
  if (!tab || !tab.webview) return;
  tab.muted = !tab.muted;
  try { tab.webview.setAudioMuted(tab.muted); } catch (_) { /* ignore */ }
  emit('tabs:updated', { reason: 'mute', tabId: id });
}

export function moveTab(id, targetIndex) {
  const from = state.tabs.findIndex((t) => t.id === id);
  if (from === -1) return;
  const tab = state.tabs[from];
  const pinnedCount = state.tabs.filter((t) => t.pinned).length;
  let to = Math.max(0, Math.min(state.tabs.length, targetIndex));
  if (tab.pinned) to = Math.min(to, pinnedCount);
  else to = Math.max(to, pinnedCount);
  state.tabs.splice(from, 1);
  if (to > from) to -= 1;
  state.tabs.splice(to, 0, tab);
  emit('tabs:updated', { reason: 'move', tabId: id });
  saveSessionSoon();
}

// ---------------------------------------------------------------------------
// Navigation
// ---------------------------------------------------------------------------

export function navigateTab(tab, url) {
  if (!tab || !tab.webview || !url) return;
  if (core.isStartUrl(url)) {
    const target = startPageUrl();
    tab.url = target;
    tab.internalStart = true;
    tab.onErrorPage = false;
    tab.internalError = false;
    tab.error = null;
    tab.pendingErrorUrl = '';
    tab.pageTint = null;
    tab.title = tr('Новая вкладка', 'New Tab');
    tab.webview.dataset.internal = 'true';
    // Guest webviews load bundled pages over file://; tab.url keeps the clean
    // serengeti://start logical address for the address field and sessions.
    try {
      const p = tab.webview.loadURL(startFileUrl());
      if (p && p.catch) p.catch(() => {});
    } catch (_) { /* ignore */ }
    updateTabDerived(tab);
    emit('tabs:updated', { reason: 'start', tabId: tab.id });
    saveSessionSoon();
    return;
  }
  tab.url = url;
  tab.internalStart = false;
  tab.onErrorPage = false;
  tab.internalError = false;
  tab.error = null;
  tab.pendingErrorUrl = '';
  tab.title = core.titleFromUrl(url);
  tab.readerAvailable = false;
  tab.readerActive = false;
  tab.readerArticle = null;
  tab.readerCssKey = null;
  tab.translated = false;
  tab.pageTint = null;
  tab.webview.dataset.internal = 'false';
  tab.loading = true;
  try {
    const p = tab.webview.loadURL(url);
    if (p && p.catch) p.catch(() => {});
  } catch (_) { /* ignore */ }
  updateTabDerived(tab);
  emit('tabs:updated', { reason: 'navigate-request', tabId: tab.id });
  saveSessionSoon();
}

export function submitAddress(raw, options = {}) {
  const url = core.normalizeInput(raw, state.settings.searchEngine);
  if (!url) return;
  if (options.newTab) {
    createTab({ url, activate: true });
    return;
  }
  const tab = activeTab();
  if (!tab) {
    createTab({ url, activate: true });
    return;
  }
  if (core.isStartUrl(url)) {
    // Already on a start tab: reload it; otherwise reuse current tab.
    navigateTab(tab, url);
    return;
  }
  navigateTab(tab, url);
}

export function goBack(tab = activeTab()) {
  if (!tab || !tab.webview) return;
  if (tab.onErrorPage) {
    navigateTab(tab, tab.url);
    return;
  }
  try { if (tab.webview.canGoBack()) tab.webview.goBack(); } catch (_) { /* ignore */ }
}

export function goForward(tab = activeTab()) {
  if (!tab || !tab.webview) return;
  try { if (tab.webview.canGoForward()) tab.webview.goForward(); } catch (_) { /* ignore */ }
}

export function reloadTab(tab = activeTab(), options = {}) {
  if (!tab || !tab.webview) return;
  if (tab.onErrorPage || tab.internalError) {
    if (tab.error && tab.error.url) navigateTab(tab, tab.error.url);
    else navigateTab(tab, startPageUrl());
    return;
  }
  if (tab.readerActive) {
    navigateTab(tab, tab.url);
    return;
  }
  try {
    if (options.ignoreCache) tab.webview.reloadIgnoringCache();
    else tab.webview.reload();
  } catch (_) { /* ignore */ }
}

export function stopTab(tab = activeTab()) {
  if (!tab || !tab.webview) return;
  try { tab.webview.stop(); } catch (_) { /* ignore */ }
  tab.loading = false;
  emit('tabs:updated', { reason: 'stop', tabId: tab.id });
}

export function loadUrlInTab(tabId, url) {
  const tab = tabById(tabId);
  if (tab) navigateTab(tab, url);
}

// ---------------------------------------------------------------------------
// Zoom
// ---------------------------------------------------------------------------

export function setZoom(tab, zoomValue, options = {}) {
  if (!tab) return;
  const zoom = Math.min(5, Math.max(0.25, Math.round(zoomValue * 100) / 100));
  tab.zoom = zoom;
  setZoomOnWebview(tab, zoom);
  if (/^https?:/i.test(tab.url)) {
    const host = core.hostOf(tab.url);
    if (host) {
      api('site:settings', { host, zoom }).catch(() => {});
      state.data.siteSettings[host] = Object.assign({}, state.data.siteSettings[host] || {}, { zoom });
    }
  }
  if (!options.silent) emit('zoom:hud', { zoom, tabId: tab.id });
  emit('tabs:updated', { reason: 'zoom', tabId: tab.id });
}

export function zoomIn(tab = activeTab()) {
  if (!tab) return;
  const steps = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3, 4, 5];
  const current = tab.zoom || 1;
  const next = steps.find((s) => s > current + 0.001) || 5;
  setZoom(tab, next);
}

export function zoomOut(tab = activeTab()) {
  if (!tab) return;
  const steps = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3, 4, 5];
  const current = tab.zoom || 1;
  const next = [...steps].reverse().find((s) => s < current - 0.001) || 0.25;
  setZoom(tab, next);
}

export function resetZoom(tab = activeTab()) {
  if (!tab) return;
  setZoom(tab, 1);
}

// ---------------------------------------------------------------------------
// Reader mode
// ---------------------------------------------------------------------------

async function getReadabilitySource() {
  if (readabilitySourceCache) return readabilitySourceCache;
  const res = await fetch('serengeti://assets/vendor/Readability.js');
  if (!res.ok) throw new Error('Readability source unavailable: HTTP ' + res.status);
  readabilitySourceCache = await res.text();
  return readabilitySourceCache;
}

async function extractArticle(tab) {
  if (!tab || !tab.webview || !/^https?:/i.test(tab.url)) return null;
  const source = await getReadabilitySource();
  const expression = `(() => { try { ${source}\n; const clone = document.cloneNode(true); const reader = new Readability(clone, { charThreshold: 350 }); const article = reader.parse(); if (!article || !article.content) return null; return { title: article.title || document.title, byline: article.byline || '', excerpt: article.excerpt || '', siteName: article.siteName || location.hostname, content: article.content, length: article.length || 0, dir: article.dir || 'ltr', lang: article.lang || document.documentElement.lang || '' }; } catch (e) { return { error: String(e && e.message || e) }; } })()`;
  try {
    const result = await tab.webview.executeJavaScript(expression, true);
    if (!result || result.error || !result.content) return null;
    if ((result.length || result.content.length) < 350) return null;
    return result;
  } catch (_) {
    return null;
  }
}

async function detectReader(tab) {
  if (!tab || tab.readerActive || !/^https?:/i.test(tab.url)) return;
  const article = await extractArticle(tab);
  if (!state.tabs.includes(tab)) return;
  if (article) {
    tab.readerArticle = article;
    if (!tab.readerAvailable) {
      tab.readerAvailable = true;
      emit('tabs:updated', { reason: 'reader', tabId: tab.id });
    }
  } else if (tab.readerAvailable) {
    tab.readerAvailable = false;
    tab.readerArticle = null;
    emit('tabs:updated', { reason: 'reader', tabId: tab.id });
  }
}

function readerPalette(themeRef) {
  let theme = state.settings.readerTheme || 'auto';
  if (theme === 'auto') theme = isDark() ? 'dark' : 'light';
  if (themeRef) theme = themeRef === 'auto' ? (isDark() ? 'dark' : 'light') : themeRef;
  const fontSize = Math.min(34, Math.max(13, Number(state.settings.readerFontSize) || 18));
  const palettes = {
    light: { bg: '#fbfbfd', text: '#1d1d1f', sub: '#6e6e73', link: '#0a7cff', code: '#f2f2f4', rule: 'rgba(0,0,0,.1)' },
    sepia: { bg: '#f4ecd8', text: '#3d3223', sub: '#7d6b55', link: '#9a5b13', code: '#e8dcc2', rule: 'rgba(61,50,35,.16)' },
    dark: { bg: '#1c1c1f', text: '#e8e8ed', sub: '#9a9aa3', link: '#6cb4ff', code: '#2b2b30', rule: 'rgba(255,255,255,.12)' },
  };
  return { palette: palettes[theme] || palettes.light, fontSize, theme };
}

function readerCssFor(themeRef) {
  const { palette, fontSize } = readerPalette(themeRef);
  return `
    :root { color-scheme: ${palette.bg === '#1c1c1f' ? 'dark' : 'light'}; }
    html, body.sg-reader { background: ${palette.bg} !important; color: ${palette.text} !important; margin: 0 !important; padding: 0 !important; }
    body.sg-reader { font-family: 'Inter', 'Georgia', 'Iowan Old Style', 'Charter', 'Noto Serif', serif !important; font-size: ${fontSize}px !important; line-height: 1.68 !important; -webkit-font-smoothing: antialiased; }
    .sg-reader-wrap { max-width: 720px; margin: 0 auto; padding: 112px 32px 110px; }
    .sg-reader-header { margin-bottom: 30px; padding-bottom: 22px; border-bottom: 1px solid ${palette.rule}; }
    .sg-reader-site { font-family: 'Inter Variable','Inter','Segoe UI',sans-serif; font-size: 12px; font-weight: 650; letter-spacing: .06em; text-transform: uppercase; color: ${palette.sub}; margin-bottom: 12px; }
    .sg-reader-header h1 { margin: 0 0 12px; font-family: 'Inter Variable','Inter','Segoe UI',sans-serif; font-size: ${Math.round(fontSize * 2.15)}px; line-height: 1.14; font-weight: 750; letter-spacing: -0.035em; color: ${palette.text}; }
    .sg-reader-byline { margin: 0; font-family: 'Inter Variable','Inter','Segoe UI',sans-serif; font-size: 13.5px; color: ${palette.sub}; }
    .sg-reader-article { word-wrap: break-word; }
    .sg-reader-article p { margin: 0 0 1.15em; }
    .sg-reader-article a { color: ${palette.link} !important; text-decoration: underline; text-decoration-color: color-mix(in srgb, ${palette.link} 45%, transparent); text-underline-offset: 3px; }
    .sg-reader-article h1, .sg-reader-article h2, .sg-reader-article h3, .sg-reader-article h4 { font-family: 'Inter Variable','Inter','Segoe UI',sans-serif; color: ${palette.text}; line-height: 1.25; letter-spacing: -0.02em; margin: 1.5em 0 .55em; }
    .sg-reader-article h2 { font-size: 1.45em; } .sg-reader-article h3 { font-size: 1.2em; }
    .sg-reader-article img, .sg-reader-article video, .sg-reader-article figure, .sg-reader-article iframe { max-width: 100% !important; height: auto !important; border-radius: 12px; }
    .sg-reader-article figure { margin: 1.6em 0; } .sg-reader-article figcaption { margin-top: 8px; font-family: 'Inter Variable','Inter','Segoe UI',sans-serif; font-size: .78em; color: ${palette.sub}; line-height: 1.45; }
    .sg-reader-article blockquote { margin: 1.4em 0; padding: 4px 0 4px 20px; border-left: 3px solid ${palette.link}; color: ${palette.sub}; font-style: italic; }
    .sg-reader-article pre { padding: 14px 16px; border-radius: 10px; background: ${palette.code}; overflow-x: auto; font-size: .82em; line-height: 1.5; }
    .sg-reader-article code { font-family: 'SF Mono','Cascadia Code','DejaVu Sans Mono',monospace; font-size: .86em; background: ${palette.code}; padding: 2px 5px; border-radius: 5px; }
    .sg-reader-article pre code { background: transparent; padding: 0; }
    .sg-reader-article ul, .sg-reader-article ol { padding-left: 1.4em; margin: 0 0 1.1em; } .sg-reader-article li { margin-bottom: .4em; }
    .sg-reader-article table { width: 100%; border-collapse: collapse; font-size: .85em; margin: 1.4em 0; } .sg-reader-article td, .sg-reader-article th { padding: 8px 10px; border: 1px solid ${palette.rule}; text-align: left; }
    .sg-reader-article hr { border: 0; border-top: 1px solid ${palette.rule}; margin: 2em 0; }
    ::selection { background: color-mix(in srgb, ${palette.link} 28%, transparent); }
    ::-webkit-scrollbar { width: 10px; height: 10px; }
    ::-webkit-scrollbar-track { background: transparent; }
    ::-webkit-scrollbar-thumb { background: color-mix(in srgb, ${palette.text} 30%, transparent); border-radius: 10px; border: 3px solid transparent; background-clip: padding-box; }
    ::-webkit-scrollbar-thumb:hover { background: color-mix(in srgb, ${palette.text} 46%, transparent); background-clip: padding-box; }
    @media (max-width: 640px) { .sg-reader-wrap { padding: 100px 20px 80px; } }
  `;
}

function readerDocumentHtml(article, tab) {
  const dir = article.dir === 'rtl' ? 'rtl' : 'ltr';
  const site = esc(article.siteName || core.hostOf(tab.url));
  const byline = article.byline ? `<p class="sg-reader-byline">${esc(article.byline)}</p>` : '';
  const base = esc(tab.url);
  return `<!doctype html><html lang="${esc(article.lang || 'ru')}" dir="${dir}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><base href="${base}"><title>${esc(article.title || tab.title)}</title></head><body class="sg-reader"><div class="sg-reader-wrap"><header class="sg-reader-header"><div class="sg-reader-site">${site}</div><h1>${esc(article.title || tab.title)}</h1>${byline}</header><article class="sg-reader-article">${article.content}</article></div></body></html>`;
}

async function applyReaderCss(tab) {
  if (!tab.webview) return;
  if (tab.readerCssKey) {
    try { await tab.webview.removeInsertedCSS(tab.readerCssKey); } catch (_) { /* ignore */ }
    tab.readerCssKey = null;
  }
  try {
    tab.readerCssKey = await tab.webview.insertCSS(readerCssFor());
  } catch (_) { /* ignore */ }
}

export async function updateReaderStyle(tab = activeTab()) {
  if (!tab || !tab.readerActive) return;
  await applyReaderCss(tab);
}

export async function enterReader(tab) {
  if (!tab) return;
  if (!tab.readerArticle) {
    tab.readerArticle = await extractArticle(tab);
  }
  if (!tab.readerArticle) {
    emit('toast', { message: tr('На этой странице не удалось включить режим чтения', 'Reader mode isn’t available on this page') });
    return;
  }
  const html = readerDocumentHtml(tab.readerArticle, tab);
  try {
    await tab.webview.executeJavaScript(`(() => { document.open(); document.write(${JSON.stringify(html)}); document.close(); return true; })()`, true);
  } catch (error) {
    emit('toast', { message: tr('Не удалось открыть режим чтения', 'Could not open Reader mode') });
    return;
  }
  tab.readerActive = true;
  tab.readerAvailable = true;
  tab.readerBaseUrl = tab.url;
  tab.onErrorPage = false;
  tab.translated = false;
  tab.loading = false;
  tab.pageTint = null;
  tab.webview.dataset.internal = 'true';
  await applyReaderCss(tab);
  emit('tabs:updated', { reason: 'reader', tabId: tab.id });
}

export async function exitReader(tab = activeTab()) {
  if (!tab || !tab.readerActive) return;
  navigateTab(tab, tab.url);
}

export async function toggleReader(tab = activeTab()) {
  if (!tab) return;
  if (tab.readerActive) {
    await exitReader(tab);
  } else {
    await enterReader(tab);
  }
}

// ---------------------------------------------------------------------------
// Adaptive Dark Mode & page translation
// ---------------------------------------------------------------------------

export function adaptiveDarkEnabledFor(tab) {
  if (!tab || !/^https?:/i.test(tab.url)) return false;
  const host = core.hostOf(tab.url);
  const site = (state.data.siteSettings || {})[host] || {};
  if (typeof site.adaptiveDarkMode === 'boolean') return site.adaptiveDarkMode;
  return !!state.settings.adaptiveDarkMode;
}

export async function applyAdaptiveDarkForTab(tab, options = {}) {
  if (!tab || !tab.webview || !/^https?:/i.test(tab.url) || tab.readerActive) return false;
  const enabled = adaptiveDarkEnabledFor(tab);
  const expression = `(() => { try {
    const old = document.getElementById('sg-adaptive-dark'); if (old) old.remove();
    ${enabled ? `
    const bodyBg = getComputedStyle(document.body).backgroundColor || '';
    const htmlBg = getComputedStyle(document.documentElement).backgroundColor || '';
    const parse = (s) => { const m = String(s).match(/[\\d.]+/g); if (!m || m.length < 3) return null; if (m.length > 3 && Number(m[3]) < 0.2) return null; return (0.2126 * Number(m[0]) + 0.7152 * Number(m[1]) + 0.0722 * Number(m[2])) / 255; };
    const lum = parse(bodyBg) ?? parse(htmlBg) ?? 1;
    if (lum < 0.34) return 'native-dark';
    const style = document.createElement('style');
    style.id = 'sg-adaptive-dark';
    style.textContent = 'html{filter:invert(1) hue-rotate(180deg) !important;background:#f0f0ee !important}html body{background:transparent !important}img,video,picture,canvas,svg,iframe,embed,object,[style*="background-image"],.sg-adaptive-keep{filter:invert(1) hue-rotate(180deg) !important}';
    document.documentElement.appendChild(style);
    return 'applied';` : `return 'off';`}
  } catch (e) { return 'error'; } })()`;
  try {
    const result = await tab.webview.executeJavaScript(expression, true);
    if (!options.silent) {
      if (result === 'applied') emit('toast', { message: tr('Адаптивная тёмная тема включена', 'Adaptive Dark Mode is on') });
      else if (result === 'native-dark') emit('toast', { message: tr('Сайт уже поддерживает тёмную тему', 'This website already supports dark mode') });
      else if (result === 'off') emit('toast', { message: tr('Адаптивная тёмная тема выключена', 'Adaptive Dark Mode is off') });
    }
    return result;
  } catch (_) {
    return 'error';
  }
}

export async function toggleAdaptiveDark(tab = activeTab()) {
  if (!tab || !/^https?:/i.test(tab.url)) return;
  const host = core.hostOf(tab.url);
  const next = !adaptiveDarkEnabledFor(tab);
  await api('site:settings', { host, adaptiveDarkMode: next }).catch(() => {});
  state.data.siteSettings[host] = Object.assign({}, state.data.siteSettings[host] || {}, { adaptiveDarkMode: next });
  await applyAdaptiveDarkForTab(tab, { silent: false });
  await refreshPageTint(tab);
  emit('tabs:updated', { reason: 'adaptive-dark', tabId: tab.id });
}

/**
 * Samples the active website's theme color (or body/html background) so the shell can
 * tint its Liquid Glass chrome to match the page.
 */
async function extractPageTint(tab) {
  if (!tab || !tab.webview || !/^(https?|file):/i.test(tab.url) || tab.readerActive || tab.onErrorPage) return null;
  const expression = `(() => {
    try {
      if (document.getElementById('sg-adaptive-dark')) return [18, 18, 20];
      const parse = (value) => {
        const m = String(value || '').match(/rgba?\\(\\s*(\\d+)\\s*,\\s*(\\d+)\\s*,\\s*(\\d+)(?:\\s*,\\s*([\\d.]+))?\\s*\\)/);
        if (!m) return null;
        const alpha = m[4] === undefined ? 1 : Number(m[4]);
        if (!(alpha >= 0.35)) return null;
        return [Number(m[1]), Number(m[2]), Number(m[3])].map((n) => Math.max(0, Math.min(255, n)));
      };
      const lum = (c) => (0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]) / 255;
      let background = null;
      try {
        background = parse(getComputedStyle(document.body).backgroundColor) ||
          parse(getComputedStyle(document.documentElement).backgroundColor);
      } catch (_) { background = null; }
      // Sample the painted surface at a few points. Many modern apps (YouTube, Gmail,
      // SPAs) paint their dark/light surface on a wrapper element instead of body/html.
      let surface = null;
      try {
        const points = [[6, 6], [Math.min(window.innerWidth - 6, 640), 12], [Math.min(window.innerWidth / 2, window.innerWidth - 10), Math.min(120, window.innerHeight - 10)]];
        for (const [x, y] of points) {
          let el = document.elementFromPoint(x, y);
          let depth = 0;
          while (el && depth < 8) {
            const color = parse(getComputedStyle(el).backgroundColor);
            if (color) { surface = color; break; }
            el = el.parentElement;
            depth += 1;
          }
          if (surface) break;
        }
      } catch (_) { surface = null; }
      let actual = surface || background;
      if (surface && background && Math.abs(lum(surface) - lum(background)) <= 0.45) actual = background;
      let metaColor = null;
      const metas = Array.from(document.querySelectorAll('meta[name="theme-color"]'));
      for (const meta of metas) {
        const content = (meta.getAttribute('content') || '').trim();
        if (!content) continue;
        try {
          const probe = document.createElement('span');
          probe.style.cssText = 'position:absolute;left:-9999px;top:-9999px;color:' + content;
          document.documentElement.appendChild(probe);
          const color = parse(getComputedStyle(probe).color);
          probe.remove();
          if (color) { metaColor = color; break; }
        } catch (_) { /* try next meta */ }
      }
      let chosen = metaColor || actual || background;
      // Some sites ship a stale light theme-color in dark mode; trust the real dark
      // painted surface in that case so the glass does not turn pale over a dark UI.
      if (metaColor && actual && lum(metaColor) > 0.62 && lum(actual) < 0.32) chosen = actual;
      if (chosen) return chosen;
    } catch (_) { /* ignore */ }
    return null;
  })()`;
  try {
    const tint = await tab.webview.executeJavaScript(expression, true);
    if (!Array.isArray(tint) || tint.length !== 3) return null;
    return tint.map((n) => Math.max(0, Math.min(255, Math.round(Number(n) || 0))));
  } catch (_) {
    return null;
  }
}

export async function refreshPageTint(tab) {
  if (!tab || !state.tabs.includes(tab)) return;
  const tint = await extractPageTint(tab);
  if (!state.tabs.includes(tab)) return;
  const before = JSON.stringify(tab.pageTint || null);
  const after = JSON.stringify(tint || null);
  tab.pageTint = tint;
  if (before !== after) emit('tabs:updated', { reason: 'tint', tabId: tab.id });
}

export async function translatePage(tab = activeTab()) {
  if (!tab || !tab.webview || !/^https?:/i.test(tab.url)) return;
  try {
    const info = await tab.webview.executeJavaScript(`(() => {
      const skip = new Set(['SCRIPT','STYLE','NOSCRIPT','TEXTAREA','CODE','PRE','SVG','MATH','KBD','SAMP']);
      const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT, { acceptNode(node) {
        if (!node.nodeValue || !node.nodeValue.trim()) return NodeFilter.FILTER_REJECT;
        const parent = node.parentElement; if (!parent || skip.has(parent.tagName)) return NodeFilter.FILTER_REJECT;
        const style = getComputedStyle(parent); if (style.display === 'none' || style.visibility === 'hidden') return NodeFilter.FILTER_REJECT;
        return NodeFilter.FILTER_ACCEPT;
      }});
      const nodes = []; let n; while ((n = walker.nextNode()) && nodes.length < 90) nodes.push(n);
      window.__sgTextNodes = nodes;
      return { texts: nodes.map((x) => x.nodeValue.trim()), lang: String(document.documentElement.lang || '').slice(0, 2).toLowerCase() };
    })()`, true);
    const texts = info && Array.isArray(info.texts) ? info.texts : [];
    if (!texts.length) {
      emit('toast', { message: tr('На странице нет текста для перевода', 'No text to translate on this page') });
      return;
    }
    // Translate into the interface language; if the page is already in that language,
    // translate it into the other language instead of sending a no-op request.
    let target = tr('ru', 'en');
    const pageLang = info && info.lang ? String(info.lang).toLowerCase() : '';
    if (pageLang && pageLang === target) target = target === 'ru' ? 'en' : 'ru';
    emit('toast', { message: tr('Перевод страницы…', 'Translating page…') });
    const res = await api('translate:text', { texts, target });
    if (!res || !Array.isArray(res.translations) || res.translations.length !== texts.length) {
      emit('toast', { message: tr('Не удалось перевести страницу', 'Could not translate the page') });
      return;
    }
    await tab.webview.executeJavaScript(`(() => { const nodes = window.__sgTextNodes || []; const values = ${JSON.stringify(res.translations)}; nodes.forEach((node, i) => { if (typeof values[i] === 'string' && node.isConnected) node.nodeValue = values[i]; }); return true; })()`, true);
    tab.translated = true;
    emit('tabs:updated', { reason: 'translated', tabId: tab.id });
    emit('toast', { message: tr('Страница переведена', 'Page translated') });
  } catch (error) {
    emit('toast', { message: tr('Не удалось перевести страницу', 'Could not translate the page') });
  }
}

// ---------------------------------------------------------------------------
// Find in page & capture
// ---------------------------------------------------------------------------

export function findInPage(query, options = {}) {
  const tab = activeTab();
  if (!tab || !tab.webview) return;
  const text = String(query || '');
  if (!text) {
    try { tab.webview.stopFindInPage('clearSelection'); } catch (_) { /* ignore */ }
    return;
  }
  try {
    tab.webview.findInPage(text, { forward: options.forward !== false, findNext: !!options.findNext, matchCase: !!options.matchCase });
  } catch (_) { /* ignore */ }
}

export function stopFind(action = 'clearSelection') {
  const tab = activeTab();
  if (!tab || !tab.webview) return;
  try { tab.webview.stopFindInPage(action); } catch (_) { /* ignore */ }
}

export async function captureTab(tab) {
  if (!tab) return null;
  try {
    if (!tab.guestId && tab.webview) ensureGuestRegistered(tab);
    if (!tab.guestId) return null;
    const dataUrl = await api('page:capture', tab.guestId);
    if (dataUrl) tab.previewDataUrl = dataUrl;
    return dataUrl;
  } catch (_) {
    return null;
  }
}

export function webviewOf(tab = activeTab()) {
  return tab ? tab.webview : null;
}

export function sendToGuest(tab, channel, payload) {
  if (!tab || !tab.webview) return;
  try { tab.webview.send(channel, payload); } catch (_) { /* ignore */ }
}

// ---------------------------------------------------------------------------
// Bootstrapping tabs for a fresh window
// ---------------------------------------------------------------------------

export function bootTabs(initialUrls = []) {
  const urls = Array.isArray(initialUrls) ? initialUrls.filter(Boolean) : [];
  if (urls.length) {
    urls.forEach((url, idx) => {
      const clean = /^https?:\/\//i.test(url) || core.isInternalUrl(url) ? url : core.normalizeInput(url, state.settings.searchEngine);
      if (clean) createTab({ url: clean, activate: idx === 0, lazy: idx > 0 });
    });
    if (state.tabs.length) activateTab(state.tabs[0].id);
    state.ui.startupDone = true;
    return state.tabs[0] || null;
  }
  const session = state.settings.restoreSession && state.restoreSession !== false && !state.isPrivate ? state.data.session : null;
  if (session && Array.isArray(session.tabs) && session.tabs.length) {
    const savedActive = Math.max(0, Math.min(session.tabs.length - 1, Number(session.activeIndex) || 0));
    session.tabs.forEach((saved, savedIndex) => {
      if (!saved || !saved.url) return;
      createTab({ url: saved.url, title: saved.title, pinned: !!saved.pinned, activate: false, lazy: savedIndex !== savedActive });
    });
    if (state.tabs.length) {
      // Remap saved tab group indexes onto the freshly created tab ids.
      if (Array.isArray(session.groups) && session.groups.length) {
        const mappedGroups = session.groups.map((group) => ({
          id: group.id || core.uid('grp'),
          name: group.name || tr('Группа', 'Group'),
          color: group.color || '#0a84ff',
          order: Number(group.order) || 0,
          tabIds: (Array.isArray(group.tabIndexes) ? group.tabIndexes : [])
            .map((index) => state.tabs[index] && state.tabs[index].id)
            .filter(Boolean),
        })).filter((group) => group.tabIds.length);
        state.groups = mappedGroups;
        for (const tab of state.tabs) {
          const owner = mappedGroups.find((group) => group.tabIds.includes(tab.id));
          tab.groupId = owner ? owner.id : null;
        }
        api('groups:save', mappedGroups).catch(() => {});
      }
      const idx = Math.max(0, Math.min(state.tabs.length - 1, Number(session.activeIndex) || 0));
      state.ui.startupDone = true;
      activateTab(state.tabs[idx].id);
      return state.tabs[idx];
    }
  }
  const tab = createTab({ url: startPageUrl(), activate: true });
  state.ui.startupDone = true;
  saveSessionSoon();
  return tab;
}

export function refreshAllTabDerived() {
  for (const tab of state.tabs) updateTabDerived(tab);
}

export function updateChromeFromState() {
  emit('tabs:updated', { reason: 'external' });
}
