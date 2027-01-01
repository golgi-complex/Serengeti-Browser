import {
  core, state, api, emit, on, icon, tr, countLabel, plural, activeTab, tabById, esc, $, $$,
  debounce, startPageUrl, isDark, currentThemeDark, formatShortDate,
} from './state.js';
import { setLanguage } from './i18n.js';
import {
  initChrome, refreshChrome, refreshSidebar, applyDocumentSettings, updateShellClasses, setSidebarOpen,
  setSidebarSection, sidebarSections, focusAddressBar, openFindBar, closeFindBar, isFindOpen, findNextMatch,
  showToast, setMenubarHover, menubarShown, closeSuggestionsExternal, isSuggestionsOpen, tabBuckets, renderMenubar,
} from './chrome.js';
import {
  createTab, activateTab, activateTabAt, closeTab, closeTabs, closeOtherTabs, closeTabsToRight, reopenClosedTab,
  duplicateTab, togglePinTab, toggleMuteTab, nextTab, submitAddress, navigateTab, goBack, goForward, reloadTab,
  stopTab, zoomIn, zoomOut, resetZoom, toggleReader, toggleAdaptiveDark, adaptiveDarkEnabledFor,
  captureTab, bootTabs, saveSessionSoon, sendToGuest, tabFaviconHtml, refreshPageTint,
} from './tabs.js';
import {
  initMenus, registerMenuActions, closeMenus, isMenuOpen, openMenubar, openPageMenu, openContextMenu, openFavoriteContextMenu, openTabContextMenu, runMenuAction,
} from './menus.js';
import {
  initPopovers, closePopover, isPopoverOpen, isAnyPopoverOpen, toggleDownloadsPopover, toggleSharePopover,
  openReaderPopover, toggleSidebarMenuPopover, toggleTabOverview, closeTabOverview, isTabOverviewOpen,
} from './popovers.js';
import {
  initModals, closeModal, isModalOpen, activeModalType, dismissModalWithEscape, openSettings, openPrivacyReport,
  openStartEditor, openQuickNote, openMonitorDialog, openClearDataDialog, openBookmarkDialog, openFavoriteDialog, openGroupDialog,
  openShortcuts, openAbout, openPermissionPrompt, openPasswordPrompt,
} from './modals.js';

let downloadsTimer = null;
let pendingDownloads = null;
let fullscreenTimer = null;
let fullscreenHintShown = false;
let stateRefreshTimer = null;

// ---------------------------------------------------------------------------
// Bootstrap
// ---------------------------------------------------------------------------

function applyBootstrap(payload) {
  state.bootstrap = payload;
  state.settings = payload.settings;
  state.profiles = payload.profiles || [];
  state.activeProfile = payload.activeProfile;
  state.profileId = payload.profileId;
  state.isPrivate = !!payload.isPrivate;
  state.platform = payload.platform || 'linux';
  state.windowId = payload.windowId;
  state.partition = payload.partition;
  state.guestPreloadUrl = payload.guestPreloadUrl;
  state.internalUrls = payload.internalUrls || { start: '', error: '' };
  state.restoreSession = payload.restoreSession !== false;
  state.searchEngines = payload.searchEngines || [];
  state.backgrounds = payload.backgrounds || [];
  state.data = payload.data;
  state.groups = Array.isArray(state.data.groups) ? state.data.groups : [];
  state.systemDark = !!payload.dark;
  state.ui.systemDark = !!payload.dark;
  state.ui.maximized = !!(payload.windowState && payload.windowState.maximized);
  state.ui.fullScreen = !!(payload.windowState && payload.windowState.fullScreen);
  state.ui.tabStripFilter = 'all';
  state.ui.sidebarQuery = '';
  state.ui.chromeVisible = true;
  setLanguage(state.settings.language || 'ru');
  const restoreSidebar = state.settings.tabLayout === 'vertical' ||
    (!state.isPrivate && state.settings.restoreSession && state.data.session && state.data.session.sidebarOpen);
  state.ui.sidebarOpen = !!restoreSidebar;
  state.ui.sidebarSection = 'tabs';
}

async function refreshStateNow() {
  let payload;
  try {
    payload = await api('app:get-state');
  } catch (error) {
    return;
  }
  const oldLanguage = state.settings.language;
  const oldTheme = state.settings.theme;
  const prevPrivacy = state.data.privacy;
  const prevDownloads = state.data.downloads;
  state.settings = payload.settings;
  state.profiles = payload.profiles || state.profiles;
  state.activeProfile = payload.activeProfile || state.activeProfile;
  // Tab groups are window-local (they reference live tab ids). Keep the in-memory
  // copy authoritative during ordinary store refreshes so a pending group edit is
  // never overwritten by an older persisted snapshot.
  const localGroups = state.groups;
  if (state.isPrivate) {
    const privDownloads = state.data.downloads;
    state.data = payload.data;
    state.data.privacy = prevPrivacy || state.data.privacy;
    state.data.downloads = Array.isArray(privDownloads) ? privDownloads : [];
    state.groups = localGroups;
  } else {
    state.data = payload.data;
    state.groups = localGroups;
  }
  if (oldLanguage !== state.settings.language) {
    setLanguage(state.settings.language || 'ru');
    renderMenubar();
  }
  applyDocumentSettings();
  updateShellClasses();
  refreshChrome();
  emit('state:refreshed');
  forwardThemeToStartTabs();
  forwardStoreToStartTabs();
}

function refreshStateSoon() {
  if (stateRefreshTimer) return;
  stateRefreshTimer = setTimeout(() => {
    stateRefreshTimer = null;
    refreshStateNow();
  }, 45);
}

function startTabs() {
  return state.tabs.filter((tab) => core.isStartUrl(tab.url) || tab.internalStart);
}

function forwardStoreToStartTabs() {
  for (const tab of startTabs()) sendToGuest(tab, 'sg:store-changed');
}

function forwardThemeToStartTabs() {
  const payload = { dark: isDark(), theme: state.settings.theme };
  for (const tab of startTabs()) sendToGuest(tab, 'sg:theme', payload);
}

// ---------------------------------------------------------------------------
// Shell-level events from the main process
// ---------------------------------------------------------------------------

function setupIpcEvents() {
  const listen = (channel, handler) => window.serengeti.on(channel, (payload) => {
    try { handler(payload); } catch (error) { console.error('[app] ' + channel + ' failed:', error); }
  });

  listen('store:changed', (payload) => {
    if (payload && payload.profileId && payload.profileId !== state.profileId && !payload.settings) return;
    refreshStateSoon();
  });

  listen('privacy:changed', (payload) => {
    if (!payload) return;
    if (payload.private && !state.isPrivate) return;
    if (!payload.private && state.isPrivate) return;
    if (payload.profileId && payload.profileId !== state.profileId) return;
    state.data.privacy = payload.privacy || state.data.privacy;
    forwardStoreToStartTabs();
    refreshChrome();
    emit('state:refreshed');
  });

  listen('downloads:changed', (payload) => {
    if (!payload) return;
    if (payload.profileId && payload.profileId !== state.profileId) return;
    pendingDownloads = payload.downloads || [];
    if (downloadsTimer) return;
    downloadsTimer = setTimeout(() => {
      downloadsTimer = null;
      const next = pendingDownloads || [];
      pendingDownloads = null;
      if (state.isPrivate) {
        state.data.downloads = next;
      } else {
        state.data.downloads = next;
      }
      emit('downloads:updated');
      refreshChrome();
    }, 160);
  });

  listen('monitor:changed', (payload) => {
    if (!payload || !payload.changed) return;
    const label = payload.monitor ? (payload.monitor.label || payload.monitor.pageTitle || core.hostOf(payload.monitor.url) || tr('Страница', 'Page')) : tr('Страница', 'Page');
    showToast(tr('Страница изменилась: ', 'Page changed: ') + label, 'bell');
    refreshStateSoon();
  });

  listen('theme:changed', (payload) => {
    state.ui.systemDark = !!(payload && payload.dark);
    applyDocumentSettings();
    updateShellClasses();
    refreshChrome();
    forwardThemeToStartTabs();
    forwardStoreToStartTabs();
    emit('state:refreshed');
    // Sites with prefers-color-scheme may repaint after the native theme flips.
    setTimeout(() => {
      const tab = activeTab();
      if (tab) refreshPageTint(tab).catch(() => {});
    }, 260);
  });

  listen('window:state', (payload) => {
    if (!payload) return;
    applyWindowState(payload);
  });

  listen('shell:devtools-state', (payload) => {
    state.ui.shellDevtoolsOpen = !!(payload && payload.open);
  });

  listen('app:profile-changed', () => {
    if (state.isPrivate) return;
    window.location.reload();
  });

  listen('app:open-url', (payload) => {
    if (!payload || !payload.url) return;
    openExternalIntoBrowser(payload.url, payload.newTab !== false);
  });

  listen('guest:open-url', (payload) => {
    if (!payload || !payload.url) return;
    const url = payload.url;
    if (/^https?:\/\//i.test(url)) {
      createTab({ url, activate: !payload.background });
    } else if (/^(mailto:|tel:)/i.test(url)) {
      api('app:open-url', { url }).catch(() => {});
    } else if (url.startsWith('serengeti://start')) {
      createTab({ url: startPageUrl(), activate: !payload.background });
    }
  });

  listen('guest:shortcut', (payload) => {
    if (!payload || !payload.input) return;
    handleShortcut(payload.input, true);
  });

  listen('guest:alt-key', (payload) => {
    if (!payload) return;
    if (payload.down) {
      if (!state.settings.showMenuBar && !isModalOpen()) setMenubarHover(true);
    } else if (!state.settings.showMenuBar && !isMenuOpen() && !isModalOpen()) {
      setMenubarHover(false);
    }
  });

  listen('guest:context-menu', (payload) => {
    if (!payload || !payload.params) return;
    const content = document.getElementById('content');
    const rect = content ? content.getBoundingClientRect() : { left: 0, top: 0 };
    openContextMenu(payload.params, rect.left + (payload.params.x || 0), rect.top + (payload.params.y || 0));
  });

  listen('guest:destroyed', (payload) => {
    const tab = payload && tabById(payload.tabId);
    if (!tab) return;
    tab.loading = false;
    emit('tabs:updated', { reason: 'guest-destroyed', tabId: tab.id });
    showToast(tr('Страница перестала отвечать. Обновите вкладку.', 'The page stopped responding. Try reloading the tab.'), 'warning');
  });

  listen('permission:request', (payload) => {
    if (payload) openPermissionPrompt(payload);
  });

  listen('internal:action', (payload) => {
    if (!payload || !payload.action) return;
    handleInternalAction(payload.action, payload.tabId);
  });
}

function applyWindowState(payload) {
  state.ui.maximized = !!payload.maximized;
  state.ui.fullScreen = !!payload.fullScreen;
  if (state.ui.fullScreen) {
    state.ui.chromeVisible = true;
    if (!state.ui.htmlFullscreenOwned) resetFullscreenTimer();
  } else {
    state.ui.chromeVisible = true;
    clearTimeout(fullscreenTimer);
  }
  updateShellClasses();
  emit('window:state-changed');
}

function resetFullscreenTimer() {
  clearTimeout(fullscreenTimer);
  if (!state.ui.fullScreen) return;
  fullscreenTimer = setTimeout(() => {
    if (!state.ui.fullScreen) return;
    if (isMenuOpen() || isAnyPopoverOpen() || isModalOpen() || state.ui.addressFocused) {
      resetFullscreenTimer();
      return;
    }
    state.ui.chromeVisible = false;
    state.ui.menuBarHover = false;
    updateShellClasses();
  }, 2600);
}

function openExternalIntoBrowser(url, newTab = false) {
  const clean = core.normalizeInput(url, state.settings.searchEngine);
  if (!clean) return;
  if (newTab) {
    createTab({ url: clean, activate: true });
  } else {
    const tab = activeTab();
    if (tab) navigateTab(tab, clean);
    else createTab({ url: clean, activate: true });
  }
}

// ---------------------------------------------------------------------------
// Internal page actions (start page, error page)
// ---------------------------------------------------------------------------

function handleInternalAction(action, tabId) {
  const type = action.type;
  const tab = tabById(tabId);
  if (type === 'open-url') {
    const url = String(action.url || '');
    if (!/^https?:\/\//i.test(url)) return;
    if (action.newTab) {
      createTab({ url, activate: true });
    } else if (tab) {
      navigateTab(tab, url);
    } else {
      openExternalIntoBrowser(url, false);
    }
  } else if (type === 'edit-start') {
    openStartEditor(action.tab || 'background');
  } else if (type === 'privacy-report') {
    openPrivacyReport(action.tab || 'sites');
  } else if (type === 'error-retry') {
    if (tab) {
      const url = action.url || (tab.error && tab.error.url) || '';
      if (url) navigateTab(tab, url); else reloadTab(tab);
    }
  } else if (type === 'error-back') {
    if (tab) goBack(tab);
  } else if (type === 'error-start') {
    if (tab) navigateTab(tab, startPageUrl());
    else createTab({ url: startPageUrl(), activate: true });
  }
}

// ---------------------------------------------------------------------------
// Login autofill and save-password prompts (from guest preload)
// ---------------------------------------------------------------------------

on('guest:login-detected', async (detail) => {
  if (state.isPrivate || !state.settings.autofillPasswords) return;
  const tab = tabById(detail.tabId);
  if (!tab || !detail.host) return;
  try {
    const creds = await api('passwords:find', detail.host);
    if (!Array.isArray(creds) || !creds.length) return;
    const preferred = (detail.username && creds.find((c) => c.username && c.username.toLowerCase() === String(detail.username).toLowerCase())) || creds[0];
    if (!preferred) return;
    // Re-check that the user is still on the same tab before filling.
    if (!tabById(detail.tabId) || !tab.webview) return;
    sendToGuest(tab, 'autofill:fill', preferred);
  } catch (_) { /* ignore */ }
});

on('guest:login-submitted', async (detail) => {
  if (state.isPrivate || !state.settings.autofillPasswords) return;
  if (!detail.host || !detail.password) return;
  try {
    const existing = await api('passwords:find', detail.host);
    const duplicate = Array.isArray(existing) && existing.some((c) => c.username === detail.username && c.password === detail.password);
    if (duplicate) return;
    openPasswordPrompt({ host: detail.host, username: detail.username || '', password: detail.password, pageUrl: detail.pageUrl || '' });
  } catch (_) { /* ignore */ }
});

// ---------------------------------------------------------------------------
// Window / chrome action helpers
// ---------------------------------------------------------------------------

async function windowControl(action) {
  try {
    const res = await api('window:control', action);
    if (res && typeof res.maximized === 'boolean') applyWindowState(res);
  } catch (_) { /* ignore */ }
}

async function toggleFullscreen() {
  await windowControl('fullscreen');
}

function rememberMenubarState() {
  setMenubarHover(menubarShown());
}

async function openFileDialog() {
  try {
    const files = await api('dialog:open-files');
    if (!Array.isArray(files)) return;
    for (const file of files) {
      if (file && file.url) createTab({ url: file.url, activate: true });
    }
  } catch (_) { /* ignore */ }
}

async function saveActivePage(kind) {
  const tab = activeTab();
  if (!tab || !tab.guestId || (tab.internalStart && !tab.readerActive) || tab.onErrorPage) {
    showToast(tr('Эту страницу нельзя сохранить', 'This page can’t be saved'));
    return;
  }
  try {
    const res = await api('page:save', { guestId: tab.guestId, kind, suggestedName: tab.title || 'page' });
    if (res && res.ok) showToast(tr('Файл сохранён: ', 'Saved: ') + res.path, 'check');
    else if (res && res.error) showToast(tr('Не удалось сохранить: ', 'Could not save: ') + res.error);
  } catch (error) {
    showToast(tr('Не удалось сохранить файл', 'Could not save the file'));
  }
}

async function printActivePage() {
  const tab = activeTab();
  if (!tab || !tab.guestId || (tab.internalStart && !tab.readerActive) || tab.onErrorPage) {
    showToast(tr('Эту страницу нельзя напечатать', 'This page can’t be printed'));
    return;
  }
  try { await api('page:print', tab.guestId); } catch (_) { showToast(tr('Не удалось открыть печать', 'Could not open printing')); }
}

async function openWebInspector() {
  const tab = activeTab();
  if (!tab || !tab.guestId || tab.internalStart || tab.onErrorPage) {
    showToast(tr('Веб-инспектор недоступен для этой страницы', 'Web Inspector isn’t available for this page'));
    return;
  }
  try {
    const res = await api('page:devtools', tab.guestId);
    if (res && typeof res.open === 'boolean') tab.devtoolsOpen = res.open;
  } catch (_) { /* ignore */ }
}

async function getSelectedText() {
  const tab = activeTab();
  if (!tab || !tab.webview || tab.internalStart || tab.onErrorPage || !/^https?:/i.test(tab.url)) return '';
  try {
    const text = await tab.webview.executeJavaScript('String(window.getSelection ? window.getSelection().toString() : "")', true);
    return String(text || '').trim();
  } catch (_) {
    return '';
  }
}

async function openFindFromSelection(useSelection = true) {
  if (isFindOpen()) {
    const input = document.getElementById('find-input');
    if (input) { input.focus(); input.select(); }
    return;
  }
  let text = '';
  if (useSelection) text = await getSelectedText();
  openFindBar(text.slice(0, 160));
}

async function webviewEditAction(action) {
  const active = document.activeElement;
  if (active && (active.tagName === 'INPUT' || active.tagName === 'TEXTAREA') && !active.closest('webview')) {
    try { document.execCommand(action); } catch (_) { /* ignore */ }
    return;
  }
  const tab = activeTab();
  if (!tab || !tab.webview) return;
  const method = action === 'selectAll' ? 'selectAll' : action;
  try {
    if (typeof tab.webview[method] === 'function') tab.webview[method]();
  } catch (_) { /* ignore */ }
}

async function copyText(text, okMessage) {
  if (!text) return;
  try {
    await api('clipboard:write', String(text));
    showToast(okMessage || tr('Скопировано', 'Copied'), 'check');
  } catch (_) {
    showToast(tr('Не удалось скопировать', 'Could not copy'));
  }
}

async function copyCurrentLink() {
  const tab = activeTab();
  if (!tab || !/^https?:/i.test(tab.url)) {
    showToast(tr('На этой странице нет ссылки', 'There is no link on this page'));
    return;
  }
  await copyText(tab.url, tr('Ссылка скопирована', 'Link copied'));
}

function removeFavorite(id, url) {
  const favorites = state.data.favorites || [];
  const removed = favorites.find((f) => (id && f.id === id) || (url && f.url === url));
  if (!removed) {
    showToast(tr('Сайт не найден в избранном', 'Site is not in Favorites'));
    return;
  }
  state.data.favorites = favorites.filter((f) => f !== removed);
  if (removed.id) api('favorites:remove', removed.id).catch(() => {});
  refreshChrome();
  emit('state:refreshed');
  showToast(tr('Удалено из избранного', 'Removed from Favorites'), 'star-filled');
}

async function addCurrentReading() {
  const tab = activeTab();
  if (!tab || !/^https?:/i.test(tab.url)) {
    showToast(tr('Эту страницу нельзя добавить в список для чтения', 'This page can’t be added to Reading List'));
    return;
  }
  let excerpt = '';
  try {
    excerpt = await tab.webview.executeJavaScript(`(() => { const m = document.querySelector('meta[name="description"], meta[property="og:description"]'); return m ? (m.getAttribute('content') || '') : ''; })()`, true);
  } catch (_) { excerpt = ''; }
  try {
    const existed = (state.data.readingList || []).some((r) => r.url === tab.url);
    const item = await api('reading:add', { title: tab.title, url: tab.url, excerpt: excerpt || '' });
    state.data.readingList = state.data.readingList || [];
    if (item && !state.data.readingList.some((r) => r.id === item.id)) state.data.readingList.unshift(item);
    refreshChrome();
    emit('state:refreshed');
    showToast(existed ? tr('Страница уже в списке для чтения', 'Already in Reading List') : tr('Добавлено в список для чтения', 'Added to Reading List'), 'reader');
  } catch (_) {
    showToast(tr('Не удалось добавить страницу', 'Could not add the page'));
  }
}

async function toggleBooleanSetting(key) {
  const next = !state.settings[key];
  state.settings[key] = next;
  if (key === 'showMenuBar' && !next) {
    state.ui.menuBarPinned = false;
    state.ui.menuBarHover = false;
  }
  applyDocumentSettings();
  try { await api('settings:update', { [key]: next }); } catch (_) { /* ignore */ }
  emit('settings:applied');
  emit('state:refreshed');
}

async function setTabLayoutFromMenu(layout) {
  if (!['compact', 'separate', 'vertical'].includes(layout)) return;
  const prev = state.settings.tabLayout;
  state.settings.tabLayout = layout;
  if (layout === 'vertical') {
    state.ui.sidebarOpen = true;
    state.ui.sidebarSection = 'tabs';
  } else if (prev === 'vertical') {
    state.ui.sidebarOpen = false;
  }
  try { await api('settings:update', { tabLayout: layout }); } catch (_) { /* ignore */ }
  applyDocumentSettings();
  emit('settings:applied');
  emit('state:refreshed');
  saveSessionSoon();
}

function handleTabClick(id, event, keepOnTopic = true) {
  const filter = state.ui.tabStripFilter;
  let keep = false;
  if (filter !== 'all') {
    const bucket = tabBuckets().find((b) => b.id === filter);
    keep = !!(bucket && bucket.tabs.some((t) => t.id === id));
  }
  activateTab(id, { keepFilter: keep });
}

function topicFilterClick(filter) {
  if (!filter) return;
  if (state.ui.tabStripFilter === filter) {
    state.ui.tabStripFilter = 'all';
    emit('tabs:updated', { reason: 'topic-filter' });
    return;
  }
  const bucket = tabBuckets().find((b) => b.id === filter);
  state.ui.tabStripFilter = filter;
  if (bucket && bucket.tabs.length) {
    activateTab(bucket.tabs[0].id, { keepFilter: true });
  } else {
    emit('tabs:updated', { reason: 'topic-filter' });
  }
}

function openUrlFromUi(url, newTab) {
  if (!url) return;
  if (newTab) createTab({ url, activate: true });
  else {
    const tab = activeTab();
    if (tab) navigateTab(tab, url);
    else createTab({ url, activate: true });
  }
}

// ---------------------------------------------------------------------------
// Menu action registry
// ---------------------------------------------------------------------------

const menuActions = {
  'app-quit': () => api('app:quit').catch(() => {}),
  'about': () => openAbout(false),
  'whats-new': () => openAbout(true),
  'shortcuts': () => openShortcuts(),
  'settings': () => openSettings('general'),
  'new-window': () => api('app:new-window', { private: false }).catch(() => {}),
  'new-private-window': () => api('app:new-window', { private: true }).catch(() => {}),
  'new-tab': () => createTab({ url: '', activate: true }),
  'new-tab-group': () => openGroupDialog(null),
  'open-file': () => openFileDialog(),
  'close-tab': () => { if (state.activeTabId) closeTab(state.activeTabId); },
  'reload-tab': (id) => { const tab = tabById(id); if (tab) reloadTab(tab); },
  'duplicate-tab': (id) => { if (id) duplicateTab(id); },
  'toggle-pin-tab': (id) => { if (id) togglePinTab(id); },
  'toggle-mute-tab': (id) => { if (id) toggleMuteTab(id); },
  'edit-tab-group': (id) => {
    const tab = tabById(id);
    const existing = tab && tab.groupId ? (state.groups || []).find((g) => g.id === tab.groupId) : null;
    openGroupDialog(id, existing ? existing.id : null);
  },
  'close-tab-id': (id) => { if (id) closeTab(id); },
  'close-other-tabs': (id) => { if (id) closeOtherTabs(id); },
  'close-tabs-right': (id) => { if (id) closeTabsToRight(id); },
  'reopen-closed-tab': () => reopenClosedTab(),
  'close-window': () => windowControl('close'),
  'window-minimize': () => windowControl('minimize'),
  'window-maximize': () => windowControl('maximize'),
  'window-close': () => windowControl('close'),
  'save-pdf': () => saveActivePage('pdf'),
  'save-html': () => saveActivePage('html'),
  'print-page': () => printActivePage(),
  'edit-undo': () => webviewEditAction('undo'),
  'edit-redo': () => webviewEditAction('redo'),
  'edit-cut': () => webviewEditAction('cut'),
  'edit-copy': () => webviewEditAction('copy'),
  'edit-paste': () => webviewEditAction('paste'),
  'edit-select-all': () => webviewEditAction('selectAll'),
  'open-find': () => openFindFromSelection(true),
  'find-next': () => findNextMatch(true),
  'find-prev': () => findNextMatch(false),
  'find-selection': () => openFindFromSelection(true),
  'toggle-sidebar': () => setSidebarOpen(!state.ui.sidebarOpen),
  'sidebar-section': (section) => setSidebarSection(section),
  'toggle-favorites-bar': () => toggleBooleanSetting('showFavoritesBar'),
  'hide-favorites-bar': () => { if (state.settings.showFavoritesBar) return toggleBooleanSetting('showFavoritesBar'); },
  'toggle-menubar-pinned': () => toggleBooleanSetting('showMenuBar'),
  'set-tab-layout': (layout) => setTabLayoutFromMenu(layout),
  'toggle-auto-topics': () => toggleBooleanSetting('autoTopics'),
  'tab-overview': () => toggleTabOverview(),
  'reload': () => reloadTab(activeTab()),
  'stop': () => stopTab(activeTab()),
  'zoom-in': () => zoomIn(activeTab()),
  'zoom-out': () => zoomOut(activeTab()),
  'zoom-reset': () => resetZoom(activeTab()),
  'toggle-adaptive-dark': () => toggleAdaptiveDark(activeTab()),
  'toggle-fullscreen': () => toggleFullscreen(),
  'edit-start': () => openStartEditor('background'),
  'go-back': () => goBack(activeTab()),
  'go-forward': () => goForward(activeTab()),
  'open-closed-entry': (entry) => { if (entry && entry.url) createTab({ url: entry.url, title: entry.title, pinned: !!entry.pinned, activate: true }); },
  'clear-history': () => openClearDataDialog(),
  'add-bookmark': () => openBookmarkDialog(),
  'add-favorite': () => openFavoriteDialog(),
  'edit-favorite': (favorite) => {
    if (!favorite) return;
    const current = (state.data.favorites || []).find((f) =>
      (favorite.id && f.id === favorite.id) || (favorite.url && f.url === favorite.url));
    if (current) openFavoriteDialog({ id: current.id, title: current.title || '', url: current.url || '' });
  },
  'remove-favorite': (id, url) => removeFavorite(id, url),
  'add-reading': () => addCurrentReading(),
  'devtools': () => openWebInspector(),
  'shell-devtools': async () => {
    try {
      const res = await api('window:control', 'devtools');
      if (res && typeof res.devtoolsOpen === 'boolean') state.ui.shellDevtoolsOpen = res.devtoolsOpen;
    } catch (_) { /* ignore */ }
  },
  'clear-cache': async () => {
    try {
      await api('data:clear', { cache: true, cookies: false, history: false, storages: false });
      showToast(tr('Кэш очищен', 'Caches emptied'), 'check');
    } catch (_) { showToast(tr('Не удалось очистить кэш', 'Could not empty caches')); }
  },
  'next-tab': () => nextTab(1),
  'prev-tab': () => nextTab(-1),
  'toggle-reader': () => toggleReader(activeTab()),
  'copy-link': () => copyCurrentLink(),
  'monitor-current': () => openMonitorDialog(),
  'quick-note': () => openQuickNote(),
  'site-settings': () => openSettings('websites'),
  'ctx-open-link-new-tab': (url) => { if (url) createTab({ url, activate: false }); },
  'ctx-open-link-new-window': (url) => { if (url) api('app:new-window', { private: state.isPrivate, urls: [url] }).catch(() => {}); },
  'ctx-copy-link': (url) => copyText(url, tr('Ссылка скопирована', 'Link copied')),
  'copy-text': (text) => copyText(text, tr('Текст скопирован', 'Text copied')),
  'ctx-find-text': (text) => { if (text) openFindBar(text); },
  'ctx-search-selection': (text) => {
    if (!text) return;
    createTab({ url: core.buildSearchUrl(text, state.settings.searchEngine), activate: true });
  },
  'ctx-translate-selection': (text) => {
    if (!text) return;
    const target = tr('ru', 'en');
    createTab({ url: 'https://translate.google.com/?sl=auto&tl=' + target + '&text=' + encodeURIComponent(text) + '&op=translate', activate: true });
  },
};

// ---------------------------------------------------------------------------
// Click actions from chrome / sidebar / tabs
// ---------------------------------------------------------------------------

async function handleAction(action, target, event) {
  switch (action) {
    case 'window-close': windowControl('close'); break;
    case 'window-minimize': windowControl('minimize'); break;
    case 'window-maximize': windowControl('maximize'); break;
    case 'toggle-sidebar':
      closeSuggestionsExternal();
      setSidebarOpen(!state.ui.sidebarOpen);
      break;
    case 'sidebar-menu':
      toggleSidebarMenuPopover(target);
      break;
    case 'back':
      goBack(activeTab());
      break;
    case 'forward':
      goForward(activeTab());
      break;
    case 'reload': {
      const tab = activeTab();
      if (!tab) break;
      if (tab.loading) stopTab(tab); else reloadTab(tab);
      break;
    }
    case 'page-menu': {
      const tab = activeTab();
      if (tab && tab.readerActive) {
        if (isPopoverOpen('reader')) closePopover(); else openReaderPopover(target);
      } else {
        openPageMenu(target);
      }
      break;
    }
    case 'reader': {
      const tab = activeTab();
      if (!tab) break;
      if (tab.readerActive) {
        if (isPopoverOpen('reader')) closePopover(); else openReaderPopover(target);
      } else {
        closePopover();
        await toggleReader(tab);
      }
      break;
    }
    case 'share':
      toggleSharePopover(target);
      break;
    case 'downloads':
      toggleDownloadsPopover(target);
      break;
    case 'new-tab':
      closePopover();
      createTab({ url: '', activate: true });
      break;
    case 'tab-overview':
      toggleTabOverview();
      break;
    case 'open-menubar':
      openMenubar(target.dataset.menu);
      break;
    case 'topic-filter':
      topicFilterClick(target.dataset.filter);
      break;
    case 'activate-tab':
      if (target.dataset.tabId) handleTabClick(target.dataset.tabId, event);
      break;
    case 'close-tab':
      if (target.dataset.tabId) closeTab(target.dataset.tabId);
      break;
    case 'open-favorite-bar':
      openUrlFromUi(target.dataset.url, event.metaKey || event.ctrlKey || event.shiftKey);
      break;
    case 'sidebar-section':
      setSidebarSection(target.dataset.section);
      break;
    case 'open-reading': {
      const id = target.dataset.id;
      const url = target.dataset.url;
      if (id) {
        api('reading:update', { id, read: true }).catch(() => {});
        const item = (state.data.readingList || []).find((r) => r.id === id);
        if (item) item.read = true;
      }
      refreshSidebar();
      openUrlFromUi(url, event.metaKey || event.ctrlKey || event.shiftKey);
      break;
    }
    case 'remove-reading': {
      const id = target.dataset.id;
      state.data.readingList = (state.data.readingList || []).filter((r) => r.id !== id);
      api('reading:remove', id).catch(() => {});
      refreshChrome();
      emit('state:refreshed');
      break;
    }
    case 'add-current-reading': addCurrentReading(); break;
    case 'add-current-bookmark': openBookmarkDialog(); break;
    case 'open-clear-history': openClearDataDialog(); break;
    case 'quick-note': openQuickNote(); break;
    case 'edit-note': openQuickNote(target.dataset.id); break;
    case 'monitor-current': openMonitorDialog(); break;
    case 'open-monitor-url':
      openUrlFromUi(target.dataset.url, event.metaKey || event.ctrlKey || event.shiftKey);
      break;
    case 'check-monitor': {
      showToast(tr('Проверяем страницу…', 'Checking the page…'), 'reload');
      try {
        const res = await api('monitors:check', target.dataset.id);
        if (res && res.monitors) state.data.monitors = res.monitors;
        showToast(tr('Проверка завершена', 'Check complete'), 'check');
      } catch (_) { showToast(tr('Не удалось проверить страницу', 'Could not check the page')); }
      refreshSidebar();
      break;
    }
    case 'remove-monitor': {
      const id = target.dataset.id;
      state.data.monitors = (state.data.monitors || []).filter((m) => m.id !== id);
      api('monitors:remove', id).catch(() => {});
      refreshSidebar();
      break;
    }
    case 'privacy-report': openPrivacyReport('sites'); break;
    case 'clear-data-modal': openClearDataDialog(); break;
    case 'open-bookmark-at':
    case 'open-history':
      openUrlFromUi(target.dataset.url, event.metaKey || event.ctrlKey || event.shiftKey);
      break;
    case 'remove-bookmark': {
      const id = target.dataset.id;
      state.data.bookmarks = (state.data.bookmarks || []).filter((b) => b.id !== id);
      api('bookmarks:remove', id).catch(() => {});
      refreshChrome();
      emit('state:refreshed');
      break;
    }
    case 'remove-history': {
      const id = target.dataset.id;
      state.data.history = (state.data.history || []).filter((h) => h.id !== id);
      api('history:remove', id).catch(() => {});
      refreshSidebar();
      break;
    }
    case 'find-prev': findNextMatch(false); break;
    case 'find-next': findNextMatch(true); break;
    case 'find-close': closeFindBar(); break;
    default:
      break;
  }
}

// ---------------------------------------------------------------------------
// Keyboard shortcuts
// ---------------------------------------------------------------------------

function handleShortcut(input, fromGuest = false) {
  const key = String(input.key || '').toLowerCase();
  const mod = !!(input.control || input.meta);
  const alt = !!input.alt;
  const shift = !!input.shift;

  if (key === 'escape') {
    if (isMenuOpen()) { closeMenus(); return true; }
    if (isAnyPopoverOpen()) { closePopover(); return true; }
    if (isTabOverviewOpen()) { closeTabOverview(); return true; }
    if (isModalOpen()) { dismissModalWithEscape(); return true; }
    if (isFindOpen()) { closeFindBar(); return true; }
    if (isSuggestionsOpen() && fromGuest) { closeSuggestionsExternal(); return true; }
    if (state.ui.fullScreen && !state.ui.chromeVisible) return true;
    const tab = activeTab();
    if (tab && /^https?:/i.test(tab.url) && !tab.onErrorPage) {
      if (tab.loading) { stopTab(tab); return true; }
    }
    return false;
  }

  if (!mod && !alt && key === 'f5') { reloadTab(activeTab()); return true; }
  if (!mod && key === 'f11') { toggleFullscreen(); return true; }
  if (!mod && !alt && key === 'f12') { openWebInspector(); return true; }
  if (!mod && !alt && key === 'f6') { focusAddressBar(); return true; }
  if (!mod && alt && key === 'arrowleft') { goBack(activeTab()); return true; }
  if (!mod && alt && key === 'arrowright') { goForward(activeTab()); return true; }
  if (alt && !mod && !fromGuest) { return false; }

  if (mod && alt && key === 'i') { openWebInspector(); return true; }
  if (mod && alt && key === 'b') { setSidebarSection('bookmarks'); return true; }

  if (mod && shift) {
    switch (key) {
      case 't': reopenClosedTab(); return true;
      case 'w': windowControl('close'); return true;
      case 'n': api('app:new-window', { private: true }).catch(() => {}); return true;
      case 'b': toggleBooleanSetting('showFavoritesBar'); return true;
      case 'l': setSidebarOpen(!state.ui.sidebarOpen); return true;
      case 'r': toggleReader(activeTab()); return true;
      case 'h': setSidebarSection('history'); return true;
      case 'd': addCurrentReading(); return true;
      case '\\':
      case '|': toggleTabOverview(); return true;
      case 'tab': nextTab(-1); return true;
      case 'g': findNextMatch(false); return true;
      case 'delete':
      case 'backspace': openClearDataDialog(); return true;
      case ']': nextTab(1); return true;
      default: return false;
    }
  }

  if (!mod) return false;

  if (key === 'tab') { nextTab(shift ? -1 : 1); return true; }
  switch (key) {
    case 't': createTab({ url: '', activate: true }); return true;
    case 'w': if (state.activeTabId) closeTab(state.activeTabId); return true;
    case 'l': focusAddressBar(); return true;
    case 'r': reloadTab(activeTab()); return true;
    case 'f': openFindFromSelection(true); return true;
    case 'g': findNextMatch(true); return true;
    case 'd': openBookmarkDialog(); return true;
    case 'p': printActivePage(); return true;
    case 's': saveActivePage('html'); return true;
    case 'o': openFileDialog(); return true;
    case 'n': api('app:new-window', { private: false }).catch(() => {}); return true;
    case 'y': setSidebarSection('history'); return true;
    case 'j': toggleDownloadsPopover(document.getElementById('btn-downloads')); return true;
    case 'e': openFindFromSelection(true); return true;
    case '=':
    case '+': zoomIn(activeTab()); return true;
    case '-':
    case '_': zoomOut(activeTab()); return true;
    case '0': resetZoom(activeTab()); return true;
    case ',': openSettings('general'); return true;
    case 'q': api('app:quit').catch(() => {}); return true;
    case '/': openShortcuts(); return true;
    case '1': case '2': case '3': case '4': case '5': case '6': case '7': case '8': activateTabAt(Number(key) - 1); return true;
    case '9': activateTabAt(state.tabs.length - 1); return true;
    default: return false;
  }
}

// ---------------------------------------------------------------------------
// Global DOM listeners
// ---------------------------------------------------------------------------

function setupShellListeners() {
  document.addEventListener('click', (event) => {
    const target = event.target.closest('[data-action]');
    if (!target) return;
    // Don't handle an action from another layer inside a modal/popover/menu.
    if (target.closest('#modal-layer, #popover-layer, #menu-layer')) return;
    const action = target.dataset.action;
    handleAction(action, target, event);
  });

  document.addEventListener('contextmenu', (event) => {
    if (event.target.closest('.tab-view webview, .menu, .popover, .modal-layer')) return;
    const favoriteEl = event.target.closest('.favorite-pill[data-url], .favorite[data-open]');
    const favoritesBarEl = event.target.closest('.favorites-bar');
    if (favoriteEl || favoritesBarEl) {
      event.preventDefault();
      let favorite = null;
      if (favoriteEl) {
        favorite = {
          id: favoriteEl.dataset.favoriteId || favoriteEl.dataset.id || '',
          url: favoriteEl.dataset.url || favoriteEl.dataset.open || '',
        };
      } else {
        const first = (state.data.favorites || [])[0];
        favorite = first ? { id: first.id || '', url: first.url || '' } : {};
      }
      openFavoriteContextMenu(favorite, event.clientX, event.clientY, { fromFavoritesBar: !!favoritesBarEl });
      return;
    }
    const tabOwner = event.target.closest('.tab-pill[data-tab-id], .sidebar-row[data-tab-id]');
    if (!tabOwner) return;
    const tabId = tabOwner.dataset.tabId;
    if (!tabId || !tabById(tabId)) return;
    event.preventDefault();
    openTabContextMenu(tabId, event.clientX, event.clientY);
  });

  document.addEventListener('auxclick', (event) => {
    if (event.button !== 1) return;
    const tabPill = event.target.closest('.tab-pill');
    if (tabPill && tabPill.dataset.tabId) {
      event.preventDefault();
      closeTab(tabPill.dataset.tabId);
      return;
    }
    const link = event.target.closest('[data-url][data-action]');
    if (link && /^https?:\/\//i.test(link.dataset.url || '')) {
      event.preventDefault();
      createTab({ url: link.dataset.url, activate: false });
    }
  });

  document.addEventListener('keydown', (event) => {
    if (event.isComposing) return;
    if (event.key === 'Alt' && !event.ctrlKey && !event.metaKey && !event.shiftKey) {
      if (event.repeat) return;
      setMenubarHover(true);
      return;
    }
    const input = {
      key: event.key,
      code: event.code,
      control: event.ctrlKey,
      meta: event.metaKey,
      alt: event.altKey,
      shift: event.shiftKey,
    };
    if (handleShortcut(input, false)) {
      event.preventDefault();
      event.stopPropagation();
    }
  });

  document.addEventListener('keyup', (event) => {
    if (event.key === 'Alt' && !state.settings.showMenuBar && !isMenuOpen() && !isModalOpen()) {
      setMenubarHover(false);
    }
  });

  window.addEventListener('mousemove', (event) => {
    if (state.ui.fullScreen) {
      if (event.clientY <= 8) {
        if (!state.ui.chromeVisible) {
          state.ui.chromeVisible = true;
          updateShellClasses();
        }
        resetFullscreenTimer();
      }
    }
    if (!state.ui.chromeVisible) return;
    if (event.clientY <= 8) {
      setMenubarHover(true);
    } else if (state.ui.menuBarHover && !state.settings.showMenuBar && !isMenuOpen() && !isModalOpen() && event.clientY > 46) {
      setMenubarHover(false);
    }
  });

  window.addEventListener('blur', () => {
    if (!state.settings.showMenuBar && !isMenuOpen()) setMenubarHover(false);
  });

  // Drag & drop URLs and files into the window.
  const dropOverlay = document.getElementById('drop-overlay');
  let dragDepth = 0;
  const hasPayload = (event) => {
    const types = event.dataTransfer && event.dataTransfer.types ? Array.from(event.dataTransfer.types) : [];
    return types.includes('Files') || types.includes('text/uri-list') || types.includes('text/plain');
  };
  window.addEventListener('dragenter', (event) => {
    if (!hasPayload(event)) return;
    event.preventDefault();
    dragDepth += 1;
    if (dropOverlay) dropOverlay.hidden = false;
  });
  window.addEventListener('dragover', (event) => {
    if (!hasPayload(event)) return;
    event.preventDefault();
    try { event.dataTransfer.dropEffect = 'copy'; } catch (_) { /* ignore */ }
  });
  window.addEventListener('dragleave', (event) => {
    if (!hasPayload(event)) return;
    dragDepth = Math.max(0, dragDepth - 1);
    if (dragDepth === 0 && dropOverlay) dropOverlay.hidden = true;
  });
  window.addEventListener('drop', (event) => {
    if (!hasPayload(event)) return;
    event.preventDefault();
    dragDepth = 0;
    if (dropOverlay) dropOverlay.hidden = true;
    const dt = event.dataTransfer;
    if (!dt) return;
    let opened = 0;
    if (dt.files && dt.files.length) {
      for (const file of Array.from(dt.files)) {
        try {
          const filePath = window.serengeti.getPathForFile ? window.serengeti.getPathForFile(file) : '';
          if (filePath) {
            createTab({ url: pathToFileUrl(filePath), activate: opened === 0 });
            opened += 1;
          }
        } catch (_) { /* ignore */ }
      }
    }
    if (!opened) {
      const text = dt.getData('text/uri-list') || dt.getData('text/plain') || '';
      const urls = text.split(/\r?\n/).map((line) => line.trim()).filter((line) => line && !line.startsWith('#'));
      const valid = urls.map((u) => core.normalizeInput(u, state.settings.searchEngine)).filter((u) => u && /^https?:\/\//i.test(u));
      for (const url of valid.slice(0, 8)) {
        createTab({ url, activate: opened === 0 });
        opened += 1;
      }
    }
    if (opened) showToast(countLabel(opened, ['вкладка', 'вкладки', 'вкладок'], ['tab', 'tabs']) + ' ' + tr('открыто', 'opened'), 'plus');
  });

  on('guest:mousemove', (detail) => {
    const content = document.getElementById('content');
    const contentTop = content ? content.getBoundingClientRect().top : 0;
    const clientY = contentTop + (Number(detail && detail.y) || 0);
    if (clientY <= 8) {
      if (state.ui.fullScreen && !state.ui.chromeVisible) {
        state.ui.chromeVisible = true;
        updateShellClasses();
      }
      if (!state.settings.showMenuBar && !isModalOpen()) {
        setMenubarHover(true);
        resetFullscreenTimer();
      }
    } else if (state.ui.menuBarHover && !state.settings.showMenuBar && !isMenuOpen() && !isModalOpen() && clientY > 46) {
      setMenubarHover(false);
    }
  });
  on('ui:close-find', () => closeFindBar());
  on('find:closed', () => {
    const tab = activeTab();
    if (tab && tab.webview) {
      try { tab.webview.focus(); } catch (_) { /* ignore */ }
    }
  });
  on('html-fullscreen', (detail) => {
    if (!detail) return;
    if (detail.active) {
      if (!state.ui.fullScreen) {
        state.ui.htmlFullscreenOwned = true;
        toggleFullscreen();
      }
    } else if (state.ui.htmlFullscreenOwned) {
      state.ui.htmlFullscreenOwned = false;
      if (state.ui.fullScreen) toggleFullscreen();
    }
  });
  on('tab:crashed', () => {
    showToast(tr('Вкладка аварийно завершилась. Обновите страницу.', 'The tab crashed. Try reloading the page.'), 'warning');
  });
}

function pathToFileUrl(filePath) {
  let normalized = String(filePath || '').replace(/\\/g, '/');
  if (!normalized.startsWith('/')) normalized = '/' + normalized;
  const parts = normalized.split('/');
  const encoded = parts.map((part, idx) => (/^[A-Za-z]:$/.test(part) && idx === 1 ? part : encodeURIComponent(part))).join('/');
  return 'file://' + encoded;
}

// ---------------------------------------------------------------------------
// Start
// ---------------------------------------------------------------------------

async function boot() {
  try {
    const payload = await api('app:bootstrap');
    applyBootstrap(payload);
  } catch (error) {
    console.error('[app] bootstrap failed:', error);
    document.body.innerHTML = '<div style="position:absolute;inset:0;display:grid;place-items:center;font-family:sans-serif;color:#333;background:#f5f5f7"><div style="text-align:center"><h2>Serengeti</h2><p>Не удалось запустить оболочку браузера.</p><pre style="max-width:70vw;white-space:pre-wrap;color:#888">' + String(error && error.message ? error.message : error) + '</pre></div></div>';
    return;
  }

  initChrome();
  initMenus();
  initPopovers();
  initModals();
  registerMenuActions(menuActions);
  setupIpcEvents();
  setupShellListeners();

  state.ui.startupDone = false;
  bootTabs(state.bootstrap.initialUrls || []);
  state.ui.chromeVisible = true;
  applyDocumentSettings();
  updateShellClasses();
  refreshChrome();
  emit('state:refreshed');
  forwardThemeToStartTabs();

  // Re-measure after webfonts and layout settle.
  setTimeout(() => {
    refreshChrome();
    updateShellClasses();
  }, 80);
  document.documentElement.dataset.ready = '1';
}

boot();

export { handleShortcut, menuActions };
