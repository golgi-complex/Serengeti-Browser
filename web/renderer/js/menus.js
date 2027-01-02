import { core, state, icon, tr, activeTab, tabById, esc, emit } from './state.js';
import { anchorForMenu, cancelMenubarHide, markMenubarOpen, scheduleMenubarHide, updateMenubar } from './chrome.js';

let menuLayer = null;
let menuBackdrop = null;
let menuActions = {};
/** @type {Array<{el:HTMLElement, items:any[], level:number, parentItemEl?:HTMLElement, parentMenu?:any}>} */
let openMenus = [];
let currentMenuId = null;
let menuCloseCallback = null;
let lastMenuMirror = '';
let menuMirrorRaf = 0;
let menuMirrorListeners = false;
let mirrorHoverEl = null;

function updateMirrorHover(target) {
  const item = target && typeof target.closest === 'function' ? target.closest('.menu-item') : null;
  if (item === mirrorHoverEl) return;
  if (mirrorHoverEl) mirrorHoverEl.classList.remove('sg-mirror-hover');
  mirrorHoverEl = item;
  if (item) item.classList.add('sg-mirror-hover');
  scheduleMenuMirror();
}

function collectMenuMirror() {
  if (!menuLayer) return null;
  const root = document.documentElement;
  const layerRect = menuLayer.getBoundingClientRect();
  const rects = [];
  const menus = Array.from(menuLayer.children).filter((el) => el.classList && el.classList.contains('menu'));
  for (const el of menus) {
    const w = el.offsetWidth;
    const h = el.offsetHeight;
    if (!(w > 0.5 && h > 0.5)) continue;
    const cs = getComputedStyle(el);
    let radius = parseFloat(cs.borderTopLeftRadius || '0');
    if (!Number.isFinite(radius)) radius = 0;
    rects.push({
      x: layerRect.left + el.offsetLeft,
      y: layerRect.top + el.offsetTop,
      w,
      h,
      r: Math.round(radius * 100) / 100,
      blur: root.classList.contains('sg-glass-off') ? 0 : 34,
    });
  }
  const htmlClass = Array.from(root.classList)
    .filter((name) => name !== 'sg-menu-mirrored')
    .join(' ');
  const appEl = document.getElementById('app');
  return {
    html: menuLayer.hidden ? '' : menuLayer.innerHTML,
    hidden: menuLayer.hidden,
    rects,
    theme: root.dataset.theme || 'light',
    htmlClass,
    rootStyle: root.getAttribute('style') || '',
    bodyClass: document.body.className || '',
    appClass: appEl ? appEl.className || '' : '',
  };
}

function sendMenuMirror() {
  menuMirrorRaf = 0;
  const payload = collectMenuMirror();
  if (!payload) return;
  let serialized = '';
  try { serialized = JSON.stringify(payload); } catch (_) { return; }
  if (serialized === lastMenuMirror) return;
  lastMenuMirror = serialized;
  try {
    if (window.serengeti && typeof window.serengeti.invoke === 'function') {
      window.serengeti.invoke('shell:menu-mirror', payload).catch(() => {});
    }
  } catch (_) { /* ignore */ }
}

function scheduleMenuMirror() {
  if (menuMirrorRaf) return;
  menuMirrorRaf = requestAnimationFrame(sendMenuMirror);
}

export function initMenus() {
  menuLayer = document.getElementById('menu-layer');
  menuBackdrop = document.getElementById('menu-backdrop');
  if (!menuMirrorListeners) {
    menuMirrorListeners = true;
    if (window.serengeti && typeof window.serengeti.on === 'function') {
      window.serengeti.on('shell:menu-overlay', () => {
        lastMenuMirror = '';
        scheduleMenuMirror();
      });
    }
    menuLayer.addEventListener('pointermove', (event) => updateMirrorHover(event.target));
    menuLayer.addEventListener('pointerleave', () => updateMirrorHover(null));
  }
  document.addEventListener('mousedown', (event) => {
    if (!isMenuOpen()) return;
    if (event.target.closest('.menu')) return;
    if (event.target.closest('.menubar [data-menu], .menubar [data-action="open-menubar"]')) return;
    if (event.target.closest('[data-menu-trigger]')) return;
    closeMenus();
  }, true);
  window.addEventListener('resize', () => { if (isMenuOpen()) closeMenus(); });
  document.addEventListener('contextmenu', (event) => {
    // Native context menus are replaced by the in-app frosted menu everywhere.
    if (event.target.closest('.tab-pill, .sidebar-row, .site-tile, .favorite, .favorite-pill, .favorites-bar, .menu, .popover, .modal-layer')) {
      // Handled by dedicated handlers where available; prevent the default Chromium menu.
      if (!event.target.closest('.tab-view webview')) event.preventDefault();
    }
  });
}

export function registerMenuActions(actions) {
  menuActions = Object.assign(menuActions, actions || {});
}

export function runMenuAction(id, ...args) {
  const fn = menuActions[id];
  if (typeof fn !== 'function') {
    console.warn('[menu] Unknown action:', id);
    return undefined;
  }
  try {
    return fn(...args);
  } catch (error) {
    console.error('[menu] Action failed:', id, error);
    return undefined;
  }
}

export function isMenuOpen() {
  return openMenus.length > 0;
}

export function closeMenus(options = {}) {
  if (!menuLayer) return;
  const had = openMenus.length > 0;
  openMenus = [];
  mirrorHoverEl = null;
  menuLayer.innerHTML = '';
  menuLayer.hidden = true;
  if (menuBackdrop) menuBackdrop.hidden = true;
  scheduleMenuMirror();
  if (had && options.keepMenubar !== true) {
    const cb = menuCloseCallback;
    menuCloseCallback = null;
    if (cb) cb();
  }
}

function layerPoint(clientX, clientY) {
  const rect = menuLayer.getBoundingClientRect();
  return { x: clientX - rect.left, y: clientY - rect.top };
}

function placeMenu(el, x, y) {
  const layerW = menuLayer.clientWidth;
  const layerH = menuLayer.clientHeight;
  el.style.left = '0px';
  el.style.top = '0px';
  const w = el.offsetWidth;
  const h = el.offsetHeight;
  const px = Math.max(6, Math.min(layerW - w - 6, x));
  const py = Math.max(6, Math.min(layerH - h - 6, y));
  el.style.left = Math.round(px) + 'px';
  el.style.top = Math.round(py) + 'px';
}

function isChecked(check) {
  if (typeof check === 'function') {
    try { return !!check(); } catch (_) { return false; }
  }
  return !!check;
}

function buildMenuElement(meta, items, level) {
  const el = document.createElement('div');
  el.className = 'menu';
  el.style.zIndex = String(10 + level);
  el.dataset.level = String(level);
  el.setAttribute('role', 'menu');
  let html = '';
  items.forEach((item, idx) => {
    if (!item) return;
    if (item.type === 'separator') {
      html += '<div class="menu-sep" role="separator"></div>';
      return;
    }
    if (item.type === 'header') {
      html += `<div class="menu-header">${esc(item.label || '')}</div>`;
      return;
    }
    const checked = isChecked(item.checked);
    const disabled = isChecked(item.disabled) || item.disabled === true;
    const classes = ['menu-item'];
    if (checked) classes.push('checked');
    if (disabled) classes.push('disabled');
    if (item.danger) classes.push('danger');
    const shortcut = item.shortcut ? `<span class="menu-shortcut">${esc(item.shortcut)}</span>` : '';
    const arrow = item.submenu ? `<span class="menu-arrow">${icon('chevron-right', 11)}</span>` : '';
    const checkMark = checked ? icon('check', 13) : '';
    html += `<button type="button" role="menuitem" class="${classes.join(' ')}" data-index="${idx}" ${disabled ? 'aria-disabled="true"' : ''} tabindex="-1">` +
      `<span class="menu-check">${checkMark}</span><span class="menu-label">${esc(item.label || '')}</span>${shortcut}${arrow}</button>`;
  });
  el.innerHTML = html;

  el.addEventListener('click', (event) => {
    const btn = event.target.closest('.menu-item');
    if (!btn || btn.classList.contains('disabled')) return;
    const idx = Number(btn.dataset.index);
    const item = items[idx];
    if (!item) return;
    if (typeof item.submenu === 'function') {
      openSubmenu(meta, item, btn);
    } else {
      invokeItem(item);
    }
  });
  el.addEventListener('mousemove', (event) => {
    const btn = event.target.closest('.menu-item');
    if (!btn) return;
    const idx = Number(btn.dataset.index);
    const item = items[idx];
    if (!item) return;
    if (typeof item.submenu === 'function') {
      if (!btn.classList.contains('submenu-open')) openSubmenu(meta, item, btn);
    } else if (openMenus.length > meta.level + 1) {
      closeSubmenus(meta.level);
    }
  });
  return el;
}

function openSubmenu(parentMeta, item, itemEl) {
  closeSubmenus(parentMeta.level);
  const subItems = typeof item.submenu === 'function' ? item.submenu() : [];
  if (!subItems || !subItems.length) return;
  parentMeta.el.querySelectorAll('.menu-item.submenu-open').forEach((el) => el.classList.remove('submenu-open'));
  itemEl.classList.add('submenu-open');
  const meta = { el: null, items: subItems, level: parentMeta.level + 1, parentItemEl: itemEl, parentMenu: parentMeta };
  const el = buildMenuElement(meta, subItems, meta.level);
  meta.el = el;
  menuLayer.appendChild(el);
  const parentRect = parentMeta.el.getBoundingClientRect();
  const itemRect = itemEl.getBoundingClientRect();
  const layerRect = menuLayer.getBoundingClientRect();
  const relX = parentRect.right - layerRect.left + 2;
  const relY = itemRect.top - layerRect.top - 5;
  const width = el.offsetWidth;
  const layerW = menuLayer.clientWidth;
  let finalX = relX;
  if (relX + width > layerW - 6) finalX = parentRect.left - layerRect.left - width - 2;
  placeMenu(el, finalX, relY);
  openMenus.push(meta);
  scheduleMenuMirror();
}

function closeSubmenus(parentLevel) {
  while (openMenus.length && openMenus[openMenus.length - 1].level > parentLevel) {
    const removed = openMenus.pop();
    removed.el.remove();
  }
  if (openMenus.length) {
    openMenus[openMenus.length - 1].el.querySelectorAll('.menu-item.submenu-open').forEach((el) => el.classList.remove('submenu-open'));
  }
  scheduleMenuMirror();
}

function invokeItem(item) {
  const action = item.action;
  const arg = item.arg;
  closeMenus();
  if (typeof action === 'function') {
    try { action(arg); } catch (error) { console.error('[menu] action failed:', error); }
  } else if (typeof action === 'string') {
    runMenuAction(action, arg);
  }
}

function openRoot(items, clientX, clientY, options = {}) {
  if (!items || !items.length) return;
  closeMenus({ keepMenubar: options.keepMenubar === true });
  currentMenuId = options.id || null;
  menuCloseCallback = options.onClose || null;
  menuLayer.hidden = false;
  if (menuBackdrop) menuBackdrop.hidden = false;
  const meta = { el: null, items, level: 0 };
  const el = buildMenuElement(meta, items, 0);
  meta.el = el;
  menuLayer.appendChild(el);
  openMenus.push(meta);
  const p = layerPoint(clientX, clientY);
  placeMenu(el, p.x, p.y);
  // If the menu is anchored on the right side and overflows, align its right edge to the anchor.
  if (options.anchorRect) {
    const layerRect = menuLayer.getBoundingClientRect();
    const anchorRight = options.anchorRect.right - layerRect.left;
    if (options.alignRight) {
      const width = el.offsetWidth;
      placeMenu(el, anchorRight - width, options.anchorRect.bottom - layerRect.top + 6);
    }
  }
  scheduleMenuMirror();
}

// ---------------------------------------------------------------------------
// Public menu openers
// ---------------------------------------------------------------------------

export function openMenubar(menuId) {
  if (!menuLayer) return;
  if (isMenuOpen() && currentMenuId === menuId) {
    closeMenus();
    return;
  }
  const anchor = anchorForMenu(menuId);
  if (!anchor) return;
  const builder = MENU_BUILDERS[menuId];
  const items = builder ? builder() : [];
  if (!items.length) return;
  cancelMenubarHide();
  state.ui.menuBarHover = true;
  state.ui.menuOpen = true;
  // Clicking a menu item only happens while the panel is already revealed, so this
  // is a no-op there. For programmatic opening from the hidden state it suppresses
  // the slide-in for this frame so the dropdown anchors to the final panel position.
  document.body.classList.add('menubar-instant');
  updateMenubar();
  const rect = anchor.getBoundingClientRect();
  openMenus = [];
  openRoot(items, rect.left, rect.bottom + 2, {
    id: menuId,
    keepMenubar: true,
    onClose: () => {
      currentMenuId = null;
      state.ui.menuOpen = false;
      if (!state.settings.showMenuBar) scheduleMenubarHide();
      markMenubarOpen(null);
      updateMenubar();
    },
  });
  if (currentMenuId === menuId) {
    markMenubarOpen(menuId);
  } else {
    // openRoot called closeMenus which may have invoked a previous onClose after we set the id.
    currentMenuId = menuId;
    menuCloseCallback = () => {
      currentMenuId = null;
      state.ui.menuOpen = false;
      if (!state.settings.showMenuBar) scheduleMenubarHide();
      markMenubarOpen(null);
      updateMenubar();
    };
    markMenubarOpen(menuId);
  }
  requestAnimationFrame(() => requestAnimationFrame(() => {
    document.body.classList.remove('menubar-instant');
  }));
}

export function openPageMenu(anchorEl) {
  const tab = activeTab();
  const anchor = anchorEl || document.getElementById('btn-page-menu');
  if (!anchor) return;
  if (isMenuOpen() && currentMenuId === 'page') {
    closeMenus();
    return;
  }
  const rect = anchor.getBoundingClientRect();
  const items = buildPageMenu(tab);
  openMenus = [];
  state.ui.menuOpen = true;
  openRoot(items, rect.left, rect.bottom + 6, { id: 'page', onClose: () => { state.ui.menuOpen = false; } });
  if (currentMenuId === 'page') {
    menuCloseCallback = () => { state.ui.menuOpen = false; };
  }
}

export function openContextMenu(params, clientX, clientY) {
  const items = buildContextMenu(params || {});
  if (!items.length) return;
  openRoot(items, clientX, clientY, { id: 'context' });
}

export function openFavoriteContextMenu(favorite, clientX, clientY, options = {}) {
  const fav = favorite || {};
  const url = String(fav.url || '');
  const id = String(fav.id || '');
  const items = buildFavoriteContextMenu({ id, url }, options || {});
  openRoot(items, clientX, clientY, { id: 'favorite-context' });
}

function buildStartContextMenu() {
  const tab = activeTab();
  return [
    item(tr('Назад', 'Back'), () => runMenuAction('go-back'), { disabled: !(tab && tab.canGoBack) }),
    item(tr('Вперёд', 'Forward'), () => runMenuAction('go-forward'), { disabled: !(tab && tab.canGoForward) }),
    item(tr('Обновить страницу', 'Reload Page'), () => runMenuAction('reload')),
    sep,
    item(tr('Добавить в избранное', 'Add to Favorites'), () => runMenuAction('add-favorite')),
    item(tr('Добавить закладку', 'Add Bookmark'), () => runMenuAction('add-bookmark')),
    item(tr('Быстрая заметка...', 'Quick Note...'), () => runMenuAction('quick-note')),
    sep,
    item(tr('Настроить стартовую страницу', 'Customize Start Page'), () => runMenuAction('edit-start')),
  ];
}

function buildFavoriteContextMenu(favorite, options = {}) {
  const { id, url } = favorite || {};
  const existing = (state.data.favorites || []).find((f) =>
    (id && f.id === id) || (url && f.url === url));
  const exists = !!existing;
  const favTitle = existing ? (existing.title || '') : '';
  const items = [
    item(tr('Назад', 'Back'), () => runMenuAction('go-back'), { disabled: !(activeTab() && activeTab().canGoBack) }),
    item(tr('Вперёд', 'Forward'), () => runMenuAction('go-forward'), { disabled: !(activeTab() && activeTab().canGoForward) }),
    sep,
    item(tr('Добавить в избранное', 'Add to Favorites'), () => runMenuAction('add-favorite')),
    item(tr('Редактировать', 'Edit'), () => runMenuAction('edit-favorite', { id, title: favTitle, url }), { disabled: !exists }),
    item(tr('Удалить из избранного', 'Remove from Favorites'), () => runMenuAction('remove-favorite', id, url), { disabled: !exists }),
    sep,
    item(tr('Обновить страницу', 'Reload Page'), () => runMenuAction('reload')),
    item(tr('Быстрая заметка', 'Quick Note'), () => runMenuAction('quick-note')),
  ];
  if (options && options.fromFavoritesBar) {
    items.push(sep, item(tr('Скрыть строку избранного', 'Hide Favorites Bar'), () => runMenuAction('hide-favorites-bar')));
  }
  return items;
}

export function openTabContextMenu(tabId, clientX, clientY) {
  const tab = state.tabs.find((t) => t.id === tabId);
  if (!tab) return;
  const idx = state.tabs.findIndex((t) => t.id === tabId);
  const items = [
    item(tr('Обновить', 'Reload'), () => runMenuAction('reload-tab', tabId)),
    item(tr('Дублировать вкладку', 'Duplicate Tab'), () => runMenuAction('duplicate-tab', tabId)),
    item(tab.pinned ? tr('Открепить вкладку', 'Unpin Tab') : tr('Закрепить вкладку', 'Pin Tab'), () => runMenuAction('toggle-pin-tab', tabId), { checked: () => !!tab.pinned }),
    item(tab.muted ? tr('Включить звук', 'Unmute Tab') : tr('Выключить звук', 'Mute Tab'), () => runMenuAction('toggle-mute-tab', tabId), { checked: () => !!tab.muted }),
    sep,
    item(tr('Переместить в группу…', 'Move to Tab Group…'), () => runMenuAction('edit-tab-group', tabId)),
    sep,
    item(tr('Закрыть вкладку', 'Close Tab'), () => runMenuAction('close-tab-id', tabId), { shortcut: 'Ctrl+W' }),
    item(tr('Закрыть другие вкладки', 'Close Other Tabs'), () => runMenuAction('close-other-tabs', tabId), { disabled: () => state.tabs.length <= 1 }),
    item(tr('Закрыть вкладки справа', 'Close Tabs to the Right'), () => runMenuAction('close-tabs-right', tabId), { disabled: () => idx >= state.tabs.length - 1 }),
    sep,
    item(tr('Переоткрыть закрытую вкладку', 'Reopen Closed Tab'), () => runMenuAction('reopen-closed-tab'), { shortcut: 'Ctrl+Shift+T' }),
  ];
  openRoot(items, clientX, clientY, { id: 'tab-context' });
}

// ---------------------------------------------------------------------------
// Menu builders
// ---------------------------------------------------------------------------

const sep = { type: 'separator' };
const header = (label) => ({ type: 'header', label });
const item = (label, action, options = {}) => Object.assign({ label, action }, options);
const submenu = (label, children, options = {}) => Object.assign({ label, submenu: children }, options);

const SEARCH_ENGINE_NAMES = () => core.SEARCH_ENGINES;

function buildAppMenu() {
  return [
    item(tr('Настройки…', 'Settings…'), 'settings', { shortcut: 'Ctrl+,' }),
    sep,
    item(tr('Скрыть Serengeti', 'Hide Serengeti'), 'window-minimize', { shortcut: 'Ctrl+H' }),
    item(tr('Завершить Serengeti', 'Quit Serengeti'), 'app-quit', { shortcut: 'Ctrl+Q' }),
  ];
}

function buildFileMenu() {
  return [
    item(tr('Новое окно', 'New Window'), 'new-window', { shortcut: 'Ctrl+N' }),
    item(tr('Новое приватное окно', 'New Private Window'), 'new-private-window', { shortcut: 'Ctrl+Shift+N' }),
    item(tr('Новая вкладка', 'New Tab'), 'new-tab', { shortcut: 'Ctrl+T' }),
    item(tr('Новая группа вкладок…', 'New Tab Group…'), 'new-tab-group'),
    sep,
    item(tr('Открыть файл…', 'Open File…'), 'open-file', { shortcut: 'Ctrl+O' }),
    sep,
    item(tr('Сохранить как PDF…', 'Export as PDF…'), 'save-pdf'),
    item(tr('Сохранить страницу как…', 'Save Page As…'), 'save-html', { shortcut: 'Ctrl+S' }),
    item(tr('Печать…', 'Print…'), 'print-page', { shortcut: 'Ctrl+P' }),
  ];
}

function buildEditMenu() {
  return [
    item(tr('Отменить', 'Undo'), 'edit-undo', { shortcut: 'Ctrl+Z' }),
    item(tr('Повторить', 'Redo'), 'edit-redo', { shortcut: 'Ctrl+Shift+Z' }),
    sep,
    item(tr('Вырезать', 'Cut'), 'edit-cut', { shortcut: 'Ctrl+X' }),
    item(tr('Копировать', 'Copy'), 'edit-copy', { shortcut: 'Ctrl+C' }),
    item(tr('Вставить', 'Paste'), 'edit-paste', { shortcut: 'Ctrl+V' }),
    item(tr('Выделить всё', 'Select All'), 'edit-select-all', { shortcut: 'Ctrl+A' }),
    sep,
    submenu(tr('Найти', 'Find'), () => [
      item(tr('Найти на странице…', 'Find on Page…'), 'open-find', { shortcut: 'Ctrl+F' }),
      item(tr('Найти далее', 'Find Next'), 'find-next', { shortcut: 'Ctrl+G' }),
      item(tr('Найти ранее', 'Find Previous'), 'find-prev', { shortcut: 'Ctrl+Shift+G' }),
      sep,
      item(tr('Использовать выделенное для поиска', 'Use Selection for Find'), 'find-selection', { shortcut: 'Ctrl+E' }),
    ]),
  ];
}

function buildViewMenu() {
  const tab = activeTab();
  return [
    item(state.ui.sidebarOpen ? tr('Скрыть боковую панель', 'Hide Sidebar') : tr('Показать боковую панель', 'Show Sidebar'), 'toggle-sidebar', { shortcut: 'Ctrl+Shift+L', checked: () => state.ui.sidebarOpen }),
    submenu(tr('Боковая панель', 'Sidebar'), () => [
      item(tr('Вкладки', 'Tabs'), () => runMenuAction('sidebar-section', 'tabs'), { checked: () => state.ui.sidebarOpen && state.ui.sidebarSection === 'tabs' }),
      item(tr('Список для чтения', 'Reading List'), () => runMenuAction('sidebar-section', 'reading'), { checked: () => state.ui.sidebarOpen && state.ui.sidebarSection === 'reading' }),
      item(tr('Закладки', 'Bookmarks'), () => runMenuAction('sidebar-section', 'bookmarks'), { checked: () => state.ui.sidebarOpen && state.ui.sidebarSection === 'bookmarks' }),
      item(tr('История', 'History'), () => runMenuAction('sidebar-section', 'history'), { checked: () => state.ui.sidebarOpen && state.ui.sidebarSection === 'history' }),
      item(tr('Заметки', 'Notes'), () => runMenuAction('sidebar-section', 'notes'), { checked: () => state.ui.sidebarOpen && state.ui.sidebarSection === 'notes' }),
      item(tr('Конфиденциальность', 'Privacy'), () => runMenuAction('sidebar-section', 'privacy'), { checked: () => state.ui.sidebarOpen && state.ui.sidebarSection === 'privacy' }),
    ]),
    item(tr('Строка избранного', 'Favorites Bar'), 'toggle-favorites-bar', { shortcut: 'Ctrl+Shift+B', checked: () => !!state.settings.showFavoritesBar }),
    item(tr('Всегда показывать строку меню', 'Always Show Menu Bar'), 'toggle-menubar-pinned', { checked: () => !!state.settings.showMenuBar }),
    sep,
    submenu(tr('Макет вкладок', 'Tab Layout'), () => [
      item(tr('Компактный', 'Compact'), () => runMenuAction('set-tab-layout', 'compact'), { checked: () => state.settings.tabLayout === 'compact' }),
      item(tr('Отдельная строка', 'Separate'), () => runMenuAction('set-tab-layout', 'separate'), { checked: () => state.settings.tabLayout === 'separate' }),
      item(tr('Вертикальные вкладки', 'Vertical Tabs'), () => runMenuAction('set-tab-layout', 'vertical'), { checked: () => state.settings.tabLayout === 'vertical' }),
    ]),
    item(tr('Автоматические темы вкладок', 'Auto-Group Tabs by Topic'), 'toggle-auto-topics', { checked: () => !!state.settings.autoTopics }),
    item(tr('Обзор открытых вкладок', 'Tab Overview'), 'tab-overview', { shortcut: 'Ctrl+Shift+\\' }),
    sep,
    item(tr('Обновить страницу', 'Reload Page'), 'reload', { shortcut: 'Ctrl+R' }),
    item(tr('Остановить загрузку', 'Stop Loading'), 'stop', { shortcut: 'Esc', disabled: () => !(tab && tab.loading) }),
    sep,
    item(tr('Увеличить', 'Zoom In'), 'zoom-in', { shortcut: 'Ctrl++' }),
    item(tr('Уменьшить', 'Zoom Out'), 'zoom-out', { shortcut: 'Ctrl+−' }),
    item(tr('Фактический размер', 'Actual Size'), 'zoom-reset', { shortcut: 'Ctrl+0' }),
    sep,
    item(tr('Адаптивная тёмная тема', 'Adaptive Dark Mode'), 'toggle-adaptive-dark', { checked: () => !!(tab && (state.data.siteSettings[core.hostOf(tab.url)] || {}).adaptiveDarkMode) }),
    sep,
    item(tr('Настроить стартовую страницу…', 'Customize Start Page…'), 'edit-start'),
    item(tr('Перейти в полноэкранный режим', 'Enter Full Screen'), 'toggle-fullscreen', { shortcut: 'F11' }),
  ];
}

function buildHistoryMenu() {
  const closed = state.isPrivate ? (state.closedLocal || []) : (state.data.closedTabs || []);
  return [
    item(tr('Назад', 'Back'), 'go-back', { shortcut: 'Alt+←', disabled: () => !(activeTab() && activeTab().canGoBack) }),
    item(tr('Вперёд', 'Forward'), 'go-forward', { shortcut: 'Alt+→', disabled: () => !(activeTab() && activeTab().canGoForward) }),
    sep,
    item(tr('Показать всю историю', 'Show All History'), () => runMenuAction('sidebar-section', 'history'), { shortcut: 'Ctrl+Shift+H' }),
    submenu(tr('Недавно закрытые', 'Recently Closed'), () => {
      const list = closed.slice(0, 10);
      if (!list.length) return [item(tr('Нет недавно закрытых вкладок', 'No Recently Closed Tabs'), null, { disabled: true })];
      return list.map((entry) => item(entry.title || core.hostOf(entry.url) || entry.url, () => runMenuAction('open-closed-entry', entry)));
    }),
    sep,
    item(tr('Очистить историю…', 'Clear History…'), 'clear-history'),
  ];
}

function buildBookmarksMenu() {
  return [
    item(tr('Показать закладки', 'Show Bookmarks'), () => runMenuAction('sidebar-section', 'bookmarks'), { shortcut: 'Ctrl+Alt+B' }),
    item(tr('Показать список для чтения', 'Show Reading List'), () => runMenuAction('sidebar-section', 'reading')),
    sep,
    item(tr('Добавить закладку…', 'Add Bookmark…'), 'add-bookmark', { shortcut: 'Ctrl+D' }),
    item(tr('Добавить в избранное', 'Add to Favorites'), 'add-favorite'),
    item(tr('Добавить в список для чтения', 'Add to Reading List'), 'add-reading', { shortcut: 'Ctrl+Shift+D' }),
    sep,
    item(tr('Изменить стартовую страницу…', 'Edit Start Page…'), 'edit-start'),
  ];
}

function pageDevModeOn() {
  const tab = activeTab();
  return !!(tab && tab.devtoolsOpen);
}

function devModeOn() {
  return !!(state.ui.shellDevtoolsOpen || pageDevModeOn());
}

function buildDevelopMenu() {
  return [
    item(tr('Режим разработчика', 'Developer Mode'), 'devtools', { shortcut: 'F12', checked: pageDevModeOn }),
    item(tr('Режим разработчика', 'Developer Mode'), 'shell-devtools', { checked: () => !!state.ui.shellDevtoolsOpen }),
    sep,
    item(tr('Очистить кэш', 'Empty Caches'), 'clear-cache'),
  ];
}

function buildWindowMenu() {
  return [
    item(tr('Свернуть', 'Minimize'), 'window-minimize', { shortcut: 'Ctrl+M' }),
    item(state.ui.maximized ? tr('Восстановить', 'Restore') : tr('Развернуть', 'Maximize'), 'window-maximize'),
    item(tr('Во весь экран', 'Enter Full Screen'), 'toggle-fullscreen', { shortcut: 'F11' }),
    sep,
    item(tr('Следующая вкладка', 'Next Tab'), 'next-tab', { shortcut: 'Ctrl+Tab' }),
    item(tr('Предыдущая вкладка', 'Previous Tab'), 'prev-tab', { shortcut: 'Ctrl+Shift+Tab' }),
    sep,
    item(tr('Закрыть вкладку', 'Close Tab'), 'close-tab', { shortcut: 'Ctrl+W', disabled: () => state.tabs.length === 0 }),
    item(tr('Закрыть окно', 'Close Window'), 'close-window', { shortcut: 'Ctrl+Shift+W' }),
  ];
}

function buildHelpMenu() {
  return [
    item(tr('О Serengeti', 'About Serengeti'), 'about'),
    item(tr('Сочетания клавиш', 'Keyboard Shortcuts'), 'shortcuts', { shortcut: 'Ctrl+/' }),
  ];
}

const MENU_BUILDERS = {
  app: buildAppMenu,
  file: buildFileMenu,
  edit: buildEditMenu,
  view: buildViewMenu,
  history: buildHistoryMenu,
  bookmarks: buildBookmarksMenu,
  develop: buildDevelopMenu,
  window: buildWindowMenu,
  help: buildHelpMenu,
};

export function buildPageMenu(tab) {
  const isWeb = !!(tab && /^https?:/i.test(tab.url));
  const host = tab ? core.hostOf(tab.url) : '';
  const site = (state.data.siteSettings || {})[host] || {};
  const darkOn = typeof site.adaptiveDarkMode === 'boolean' ? site.adaptiveDarkMode : !!state.settings.adaptiveDarkMode;
  return [
    header(host || tr('Страница', 'Page')),
    item(tab && tab.readerActive ? tr('Закрыть режим чтения', 'Hide Reader') : tr('Показать режим чтения', 'Show Reader'), 'toggle-reader', {
      disabled: () => !(tab && (tab.readerAvailable || tab.readerActive)),
    }),
    sep,
    item(tr('Добавить в список для чтения', 'Add to Reading List'), 'add-reading', { disabled: !isWeb }),
    item(tr('Добавить закладку…', 'Add Bookmark…'), 'add-bookmark', { disabled: !isWeb }),
    item(tr('Добавить в избранное', 'Add to Favorites'), 'add-favorite', { disabled: !isWeb }),
    sep,
    item(tr('Скопировать ссылку', 'Copy Link'), 'copy-link', { disabled: !isWeb }),
    item(tr('Уведомлять об изменениях…', 'Notify Me…'), 'monitor-current', { disabled: !isWeb }),
    item(tr('Быстрая заметка…', 'Quick Note…'), 'quick-note', { disabled: !isWeb }),
    sep,
    item(tr('Адаптивная тёмная тема', 'Adaptive Dark Mode'), 'toggle-adaptive-dark', { checked: () => darkOn, disabled: !isWeb }),
    sep,
    item(tr('Сохранить как PDF…', 'Export as PDF…'), 'save-pdf', { disabled: !tab }),
    item(tr('Сохранить страницу как…', 'Save Page As…'), 'save-html', { disabled: !tab }),
    item(tr('Печать…', 'Print…'), 'print-page', { disabled: !tab }),
    sep,
    item(tr('Настройки сайта…', 'Website Settings…'), 'site-settings', { disabled: !isWeb }),
    item(tr('Режим разработчика', 'Developer Mode'), 'devtools', { checked: devModeOn, disabled: !isWeb }),
  ];
}

function buildContextMenu(params) {
  if (params.favoriteURL || params.favoriteId) {
    return buildFavoriteContextMenu({ id: params.favoriteId || '', url: params.favoriteURL || '' });
  }
  if (params.startPage && params.startEmpty) {
    return buildStartContextMenu();
  }
  const items = [];
  const { linkURL, linkText, selectionText, isEditable, srcURL, mediaType, editFlags } = params;
  if (linkURL && /^https?:/i.test(linkURL)) {
    items.push(item(tr('Открыть ссылку в новой вкладке', 'Open Link in New Tab'), () => runMenuAction('ctx-open-link-new-tab', linkURL)));
    items.push(item(tr('Открыть ссылку в новом окне', 'Open Link in New Window'), () => runMenuAction('ctx-open-link-new-window', linkURL)));
    items.push(item(tr('Скопировать ссылку', 'Copy Link'), () => runMenuAction('ctx-copy-link', linkURL)));
    if (linkText) items.push(item(tr('Скопировать текст ссылки', 'Copy Link Text'), () => runMenuAction('copy-text', linkText)));
    items.push(sep);
  }
  if (srcURL && (mediaType === 'image' || /\.(png|jpe?g|gif|webp|svg|avif)(\?|$)/i.test(srcURL))) {
    items.push(item(tr('Открыть изображение в новой вкладке', 'Open Image in New Tab'), () => runMenuAction('ctx-open-link-new-tab', srcURL)));
    items.push(item(tr('Скопировать адрес изображения', 'Copy Image Address'), () => runMenuAction('ctx-copy-link', srcURL)));
    items.push(sep);
  }
  if (isEditable) {
    const flags = editFlags || {};
    items.push(item(tr('Отменить', 'Undo'), 'edit-undo', { shortcut: 'Ctrl+Z', disabled: flags.canUndo === false }));
    items.push(item(tr('Повторить', 'Redo'), 'edit-redo', { shortcut: 'Ctrl+Shift+Z', disabled: flags.canRedo === false }));
    items.push(sep);
    items.push(item(tr('Вырезать', 'Cut'), 'edit-cut', { shortcut: 'Ctrl+X', disabled: flags.canCut === false }));
    items.push(item(tr('Копировать', 'Copy'), 'edit-copy', { shortcut: 'Ctrl+C', disabled: flags.canCopy === false }));
    items.push(item(tr('Вставить', 'Paste'), 'edit-paste', { shortcut: 'Ctrl+V', disabled: flags.canPaste === false }));
    items.push(item(tr('Выделить всё', 'Select All'), 'edit-select-all', { shortcut: 'Ctrl+A' }));
    items.push(sep);
  } else if (selectionText) {
    items.push(item(tr('Копировать', 'Copy'), 'edit-copy', { shortcut: 'Ctrl+C' }));
    items.push(item(tr('Найти «%s» на странице', 'Find “%s” on Page').replace('%s', selectionText.length > 28 ? selectionText.slice(0, 28) + '…' : selectionText), () => runMenuAction('ctx-find-text', selectionText)));
    items.push(item(tr('Искать в %s', 'Search with %s').replace('%s', core.SEARCH_ENGINES[state.settings.searchEngine]?.name || 'Google'), () => runMenuAction('ctx-search-selection', selectionText)));
    items.push(item(tr('Перевести выделенное', 'Translate Selection'), () => runMenuAction('ctx-translate-selection', selectionText)));
    items.push(sep);
  }
  items.push(item(tr('Назад', 'Back'), 'go-back', { disabled: !(activeTab() && activeTab().canGoBack) }));
  items.push(item(tr('Вперёд', 'Forward'), 'go-forward', { disabled: !(activeTab() && activeTab().canGoForward) }));
  items.push(item(tr('Обновить страницу', 'Reload Page'), 'reload'));
  items.push(sep);
  items.push(item(tr('Добавить закладку…', 'Add Bookmark…'), 'add-bookmark'));
  items.push(item(tr('Добавить в список для чтения', 'Add to Reading List'), 'add-reading'));
  items.push(item(tr('Быстрая заметка…', 'Quick Note…'), 'quick-note'));
  items.push(sep);
  items.push(item(tr('Режим разработчика', 'Developer Mode'), 'devtools', { checked: devModeOn }));
  return items;
}

export { SEARCH_ENGINE_NAMES };
