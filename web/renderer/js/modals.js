import {
  core, state, api, emit, on, icon, tr, countLabel, plural, activeTab, tabById, esc, $, $$,
  formatBytes, formatShortDate, formatTime, timeAgo, siteTileHtml, faviconImgHtml, colorForString, debounce,
} from './state.js';
import { createTab, saveSessionSoon, tabFaviconHtml } from './tabs.js';
import {
  refreshChrome, applyDocumentSettings, showToast, setSidebarSection,
} from './chrome.js';
import { setLanguage } from './i18n.js';
import { closePopover } from './popovers.js';
import { closeMenus } from './menus.js';

let modalLayer = null;
let activeModal = null;
let lastFocusBeforeModal = null;
const rangeTimers = new Map();

const BACKGROUND_NAMES_EN = {
  none: 'None', custom: 'Custom', 'wallpaper-1': 'Butterfly', 'wallpaper-2': 'Clouds', 'wallpaper-3': 'Waves',
  'wallpaper-4': 'Breeze', 'wallpaper-5': 'Twilight', 'wallpaper-6': 'Sunset', 'wallpaper-7': 'Orange',
  'wallpaper-8': 'Lime', 'wallpaper-9': 'Azure',
};

const SETTING_DEFAULTS = {
  theme: 'auto', liquidGlass: 0.72, language: 'ru', searchEngine: 'google', tabLayout: 'compact',
  showFavoritesBar: false, autoTopics: true, restoreSession: true, adaptiveDarkMode: false,
  blockTrackers: true, showStatusBar: true, askDownloadLocation: false, showMenuBar: false,
  readerTheme: 'auto', readerFontSize: 18, autofillPasswords: true, quickNoteEnabled: true,
  showFullUrl: false, alwaysShowTabBar: false, startBackground: 'none', startBackgroundCustom: '',
};

// ---------------------------------------------------------------------------
// Initialization and generic modal plumbing
// ---------------------------------------------------------------------------

export function initModals() {
  modalLayer = document.getElementById('modal-layer');
  modalLayer.addEventListener('click', onModalClick);
  modalLayer.addEventListener('input', onModalInput);
  modalLayer.addEventListener('change', onModalChange);
  modalLayer.addEventListener('keydown', onModalKeydown);
  on('state:refreshed', () => {
    if (!activeModal) return;
    if (activeModal.type === 'privacy') renderActiveModal(true);
  });
}

function openModal(def, options = {}) {
  if (!modalLayer) return;
  closeMenus();
  closePopover();
  if (!activeModal) lastFocusBeforeModal = document.activeElement;
  modalLayer.hidden = false;
  activeModal = def;
  renderActiveModal(false, options.focus !== false);
  if (options.focusSelector) {
    const el = modalLayer.querySelector(options.focusSelector);
    if (el) {
      el.focus();
      if (el.select && options.select) el.select();
    }
  }
}

export function closeModal() {
  if (!modalLayer) return;
  modalLayer.hidden = true;
  modalLayer.innerHTML = '';
  activeModal = null;
  const tab = activeTab();
  if (tab && tab.webview) {
    try { tab.webview.focus(); } catch (_) { /* ignore */ }
  }
  emit('modal:closed');
}

export function isModalOpen() {
  return !!activeModal;
}

function closeModalWithReturn() {
  const returnTo = activeModal && activeModal.returnTo;
  closeModal();
  if (returnTo === 'settings-tabs') openSettings('tabs');
}

export async function dismissModalWithEscape() {
  if (!activeModal) return;
  if (activeModal.type === 'permission') {
    const payload = { id: activeModal.id, allow: false, remember: false, host: activeModal.host };
    closeModal();
    try { await api('permission:respond', payload); } catch (_) { /* ignore */ }
    return;
  }
  closeModalWithReturn();
}

export function activeModalType() {
  return activeModal ? activeModal.type : null;
}

function renderActiveModal(preserveScroll = true, focus = false) {
  if (!modalLayer || !activeModal) return;
  const scrollEl = modalLayer.querySelector('.privacy-body, .settings-body, .sheet-body');
  const scrollTop = preserveScroll && scrollEl ? scrollEl.scrollTop : 0;
  let html = '';
  switch (activeModal.type) {
    case 'privacy': html = renderPrivacyReport(); break;
    case 'settings': html = renderSettings(); break;
    case 'start-edit': html = renderStartEditor(); break;
    case 'quick-note': html = renderQuickNote(); break;
    case 'monitor': html = renderMonitorDialog(); break;
    case 'clear-data': html = renderClearData(); break;
    case 'bookmark': html = renderBookmarkDialog(); break;
    case 'favorite': html = renderFavoriteDialog(); break;
    case 'group': html = renderGroupDialog(); break;
    case 'shortcuts': html = renderShortcuts(); break;
    case 'about': html = renderAbout(); break;
    case 'permission': html = renderPermission(); break;
    case 'password-save': html = renderPasswordPrompt(); break;
    default: html = '';
  }
  modalLayer.innerHTML = html;
  if (scrollTop) {
    const nextScroll = modalLayer.querySelector('.privacy-body, .settings-body, .sheet-body');
    if (nextScroll) nextScroll.scrollTop = scrollTop;
  }
  if (focus) {
    const auto = modalLayer.querySelector('.js-autofocus');
    if (auto) {
      auto.focus();
      if (auto.select && auto.tagName === 'INPUT' && auto.dataset.select === 'true') auto.select();
    }
  }
}

// ---------------------------------------------------------------------------
// Small HTML builders
// ---------------------------------------------------------------------------

function sw(key, value, extraClass = '') {
  return `<button type="button" class="switch${value ? ' on' : ''} ${extraClass}" role="switch" aria-checked="${value ? 'true' : 'false'}" data-ov-action="set-setting" data-key="${esc(key)}" data-value="${value ? 'false' : 'true'}"></button>`;
}

function row(title, sub, control, extraClass = '') {
  return `<div class="settings-row ${extraClass}"><div class="settings-row-info"><div class="settings-row-title">${title}</div>${sub ? `<div class="settings-row-sub">${sub}</div>` : ''}</div><div class="settings-row-control">${control}</div></div>`;
}

function segmented(key, options, current) {
  return `<div class="segmented">` + options.map(([value, label]) =>
    `<button type="button" class="${value === current ? 'active' : ''}" data-ov-action="set-setting" data-key="${esc(key)}" data-value="${esc(value)}">${label}</button>`).join('') + '</div>';
}

function selectSetting(key, options, current, extraClass = '') {
  return `<select class="select-input settings-select ${extraClass}" data-setting-select="${esc(key)}" aria-label="${esc(key)}">` +
    options.map(([value, label]) => `<option value="${esc(value)}" ${value === current ? 'selected' : ''}>${esc(label)}</option>`).join('') + '</select>';
}

function pageHostFor(tab) {
  return tab && /^https?:/i.test(tab.url) ? core.hostOf(tab.url) : '';
}

function formatUpdated(ts) {
  if (!ts) return '';
  return `${formatShortDate(ts)} ${formatTime(ts)}`;
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

const SETTINGS_PANELS = [
  { id: 'general', icon: 'gear', label: ['Общие', 'General'] },
  { id: 'tabs', icon: 'tabs', label: ['Вкладки', 'Tabs'] },
  { id: 'search', icon: 'search', label: ['Поиск', 'Search'] },
  { id: 'privacy', icon: 'shield', label: ['Конфиденциальность', 'Privacy'] },
  { id: 'passwords', icon: 'key', label: ['Пароли', 'Passwords'] },
  { id: 'websites', icon: 'globe', label: ['Веб-сайты', 'Websites'] },
  { id: 'extensions', icon: 'sparkles', label: ['Расширения', 'Extensions'] },
  { id: 'advanced', icon: 'sliders', label: ['Дополнения', 'Advanced'] },
  { id: 'about', icon: 'info', label: ['О программе', 'About'] },
];

export function openSettings(panel = 'general') {
  activeModal = null;
  openModal({ type: 'settings', panel, revealed: {} }, { focus: false });
  if (panel === 'passwords') ensurePasswordsLoaded();
}

async function ensurePasswordsLoaded() {
  try {
    state.ui.passwordsCache = await api('passwords:list');
  } catch (_) {
    state.ui.passwordsCache = [];
  }
  if (activeModal && activeModal.type === 'settings' && activeModal.panel === 'passwords') {
    renderActiveModal(true);
  }
}

function renderSettings() {
  const panel = activeModal.panel || 'general';
  const profile = state.profiles.find((p) => p.id === state.profileId) || { name: tr('Личный', 'Personal'), color: '#0a84ff' };
  const nav = SETTINGS_PANELS.map((p) => {
    const label = tr(p.label[0], p.label[1]);
    const badge = p.id === 'passwords' && Array.isArray(state.ui.passwordsCache) ? `<span class="settings-nav-badge">${state.ui.passwordsCache.length}</span>` : '';
    return `<button class="settings-nav-item${p.id === panel ? ' active' : ''}" type="button" data-ov-action="settings-nav" data-panel="${p.id}">${icon(p.icon, 16)}<span>${esc(label)}</span>${badge}</button>`;
  }).join('');
  const panelTitle = SETTINGS_PANELS.find((p) => p.id === panel);
  let body = '';
  switch (panel) {
    case 'tabs': body = settingsTabsPanel(); break;
    case 'search': body = settingsSearchPanel(); break;
    case 'privacy': body = settingsPrivacyPanel(); break;
    case 'passwords': body = settingsPasswordsPanel(); break;
    case 'websites': body = settingsWebsitesPanel(); break;
    case 'extensions': body = settingsExtensionsPanel(); break;
    case 'advanced': body = settingsAdvancedPanel(); break;
    case 'about': body = settingsAboutPanel(); break;
    default: body = settingsGeneralPanel(); break;
  }
  return `<div class="settings-window" role="dialog" aria-modal="true" aria-label="${tr('Настройки', 'Settings')}">` +
    `<div class="settings-sidebar">` +
      `<div class="settings-profile"><span class="settings-profile-avatar" style="--profile-color:${esc(profile.color || '#0a84ff')}">${icon(profile.icon || 'person', 16)}</span>` +
      `<div><div class="settings-profile-name">${esc(profile.name)}</div><div class="settings-profile-sub">${state.isPrivate ? tr('Частное окно', 'Private window') : tr('Профиль', 'Profile')}</div></div></div>` +
      nav +
    `</div>` +
    `<div class="settings-main">` +
      `<div class="settings-header"><div class="settings-title">${esc(panelTitle ? tr(panelTitle.label[0], panelTitle.label[1]) : '')}</div>` +
      `<button class="settings-close" type="button" data-ov-action="modal-close" title="${tr('Закрыть', 'Close')}" aria-label="${tr('Закрыть', 'Close')}">${icon('close', 13)}</button></div>` +
      `<div class="settings-body">${body}</div>` +
    `</div>` +
  `</div>`;
}

function settingsProfilesSection() {
  const newColor = activeModal.newProfileColor || '#5e5ce6';
  const profiles = state.profiles || [];
  const rows = profiles.map((profile) => {
    const active = profile.id === state.profileId;
    const confirming = activeModal.confirmDeleteId === profile.id;
    let actions = '';
    if (confirming) {
      actions = `<button class="btn small" type="button" data-ov-action="profile-delete-cancel">${tr('Отмена', 'Cancel')}</button>` +
        `<button class="btn small danger" type="button" data-ov-action="profile-delete-confirm" data-id="${esc(profile.id)}">${tr('Удалить', 'Delete')}</button>`;
    } else {
      if (!active) actions += `<button class="btn small" type="button" data-ov-action="profile-switch" data-id="${esc(profile.id)}">${tr('Переключиться', 'Switch')}</button>`;
      else actions += `<span class="settings-row-sub">${tr('Активен', 'Active')}</span>`;
      if (profile.id !== 'personal') actions += `<button class="icon-button danger" type="button" data-ov-action="profile-delete" data-id="${esc(profile.id)}" title="${tr('Удалить профиль', 'Delete Profile')}">${icon('trash', 14)}</button>`;
    }
    return `<div class="profile-row"><span class="profile-avatar" style="--profile-color:${esc(profile.color || '#0a84ff')}">${icon(profile.icon || 'person', 15)}</span>` +
      `<div class="profile-row-main"><div class="profile-row-name">${esc(profile.name)}</div><div class="profile-row-sub">${active ? tr('Текущий профиль · отдельные история, cookie и вкладки', 'Current profile · separate history, cookies and tabs') : tr('Свои история, cookie, закладки и вкладки', 'Own history, cookies, bookmarks and tabs')}</div></div>` +
      `<div class="settings-row-control">${actions}</div></div>`;
  }).join('');
  const dots = GROUP_COLORS.map((color) =>
    `<button type="button" class="group-color-dot${newColor === color ? ' active' : ''}" data-ov-action="profile-color" data-color="${color}" style="--dot-color:${color}" aria-label="${color}"></button>`).join('');
  return `<div class="settings-section-title">${tr('Профили', 'Profiles')}</div>` +
    `<div class="settings-group" style="padding:2px 14px 4px">${rows}</div>` +
    `<div class="start-edit-add" style="padding-top:4px;border-top:0;margin-top:0">` +
      `<div class="field"><label class="field-label" for="new-profile-name">${tr('Новый профиль', 'New profile')}</label><input class="text-input" id="new-profile-name" type="text" placeholder="${tr('Например, Учёба', 'For example, Study')}" autocomplete="off"></div>` +
      `<div class="field" style="flex:0 0 auto"><span class="field-label">${tr('Цвет', 'Color')}</span><div class="group-color-row">${dots}</div></div>` +
      `<button class="btn small primary" type="button" data-ov-action="profile-create">${icon('plus', 13)} ${tr('Создать', 'Create')}</button>` +
    `</div>`;
}

function settingsGeneralPanel() {
  const s = state.settings;
  const liquid = Number.isFinite(Number(s.liquidGlass)) ? Number(s.liquidGlass) : 0.72;
  return settingsProfilesSection() +
    `<div class="settings-section-title">${tr('Оформление', 'Appearance')}</div>` +
    `<div class="settings-group">` +
      row(tr('Тема', 'Theme'), tr('Следуйте оформлению системы или выберите вручную', 'Follow the system appearance or pick one manually'),
        segmented('theme', [['auto', tr('Авто', 'Auto')], ['light', tr('Светлая', 'Light')], ['dark', tr('Тёмная', 'Dark')]], s.theme || 'auto')) +
      row(tr('Прозрачность Liquid Glass', 'Liquid Glass transparency'), tr('От почти прозрачного стекла до плотной подложки', 'From ultra-clear glass to a more tinted surface'),
        `<div class="settings-range-wrap"><input type="range" min="0.35" max="1" step="0.01" value="${liquid}" data-setting-range="liquidGlass" aria-label="Liquid Glass"><span class="settings-range-value">${Math.round(liquid * 100)}%</span></div>`) +
      row(tr('Язык интерфейса', 'Interface language'), '', selectSetting('language', [['ru', 'Русский'], ['en', 'English']], s.language || 'ru')) +
    `</div>` +
    `<div class="settings-section-title">${tr('Стартовая страница', 'Start Page')}</div>` +
    `<div class="settings-group">` +
      row(tr('Фон, разделы и избранное', 'Background, sections and favorites'), tr('Настройте стартовую страницу под себя', 'Personalize your start page'),
        `<button class="btn small" type="button" data-ov-action="open-start-edit">${tr('Изменить…', 'Edit…')}</button>`) +
      row(tr('Восстанавливать вкладки при запуске', 'Reopen tabs at launch'), tr('При следующем открытии Serengeti вернёт ваши вкладки', 'Serengeti restores your tabs the next time it opens'), sw('restoreSession', !!s.restoreSession)) +
    `</div>` +
    `<div class="settings-section-title">${tr('Интерфейс браузера', 'Browser chrome')}</div>` +
    `<div class="settings-group">` +
      row(tr('Строка избранного', 'Favorites Bar'), tr('Показывать избранные сайты под панелью вкладок', 'Show favorite websites below the tab strip'), sw('showFavoritesBar', !!s.showFavoritesBar)) +
      row(tr('Строка состояния', 'Status Bar'), tr('Показывать адрес ссылки при наведении', 'Show link addresses when hovering'), sw('showStatusBar', !!s.showStatusBar)) +
      row(tr('Всегда показывать строку меню', 'Always show the menu bar'), tr('Также строка меню открывается по нажатию Alt или при наведении на верхний край', 'The menu bar can also be revealed with Alt or by hovering the top edge'), sw('showMenuBar', !!s.showMenuBar)) +
    `</div>` +
    `<div class="settings-note">${tr('Подсказка: удерживайте <strong>Ctrl</strong> и нажимайте <strong>+</strong> или <strong>−</strong> для масштаба, <strong>Ctrl+Shift+T</strong> вернёт закрытую вкладку.', 'Tip: hold <strong>Ctrl</strong> and press <strong>+</strong> or <strong>−</strong> to zoom; <strong>Ctrl+Shift+T</strong> reopens a closed tab.')}</div>`;
}

function settingsTabsPanel() {
  const s = state.settings;
  const layouts = [
    ['compact', ['Компактный', 'Compact'], ['Вкладки и адрес в одном стекле', 'Tabs and address in one glass strip']],
    ['separate', ['Отдельная строка', 'Separate'], ['Классическая строка вкладок', 'Classic tab row under the toolbar']],
    ['vertical', ['Вертикальные вкладки', 'Vertical Tabs'], ['Список вкладок в боковой панели', 'Tab list in the sidebar']],
  ];
  const cards = layouts.map(([id, title, sub]) => {
    let preview = '';
    if (id === 'compact') preview = `<div class="layout-preview compact"><i class="lp-bar l"></i><i class="lp-bar c"></i><i class="lp-bar r"></i><div class="lp-tabs"><i></i><i></i><i></i></div><div class="lp-page"></div></div>`;
    else if (id === 'separate') preview = `<div class="layout-preview separate"><div class="lp-tabs"><i></i><i></i><i></i></div><i class="lp-bar c"></i><div class="lp-page"></div></div>`;
    else preview = `<div class="layout-preview vertical"><div class="lp-side"></div><i class="lp-bar c"></i><div class="lp-page"></div></div>`;
    return `<button class="layout-card${s.tabLayout === id ? ' active' : ''}" type="button" data-ov-action="set-tab-layout" data-layout="${id}">` +
      preview + `<div class="layout-card-title">${esc(tr(title[0], title[1]))}</div><div class="layout-card-sub">${esc(tr(sub[0], sub[1]))}</div></button>`;
  }).join('');
  const groups = state.groups || [];
  const renamingId = activeModal && activeModal.renamingGroupId;
  const groupsHtml = groups.length
    ? groups.map((g) => {
        if (renamingId === g.id) {
          return `<div class="settings-row">` +
            `<div class="settings-row-info"><input class="text-input group-rename-input" id="rename-group" type="text" value="${esc(g.name)}" placeholder="${tr('Название группы', 'Group name')}" autocomplete="off" aria-label="${tr('Название группы', 'Group name')}"></div>` +
            `<div class="settings-row-control">` +
              `<button class="btn small ghost" type="button" data-ov-action="rename-group-cancel">${tr('Отмена', 'Cancel')}</button>` +
              `<button class="btn small primary" type="button" data-ov-action="rename-group-save">${tr('Сохранить', 'Save')}</button>` +
            `</div></div>`;
        }
        return `<div class="settings-row"><div class="settings-row-info"><div class="settings-row-title"><span style="display:inline-block;width:8px;height:8px;border-radius:50%;background:${esc(g.color || '#0a84ff')};margin-right:7px"></span>${esc(g.name)}</div><div class="settings-row-sub">${countLabel(g.tabIds.length, ['вкладка', 'вкладки', 'вкладок'], ['tab', 'tabs'])}</div></div><div class="settings-row-control">` +
          `<button class="btn small ghost" type="button" data-ov-action="rename-group" data-id="${esc(g.id)}">${tr('Переименовать', 'Rename')}</button>` +
          `<button class="btn small ghost danger" type="button" data-ov-action="delete-group" data-id="${esc(g.id)}">${tr('Удалить', 'Delete')}</button>` +
        `</div></div>`;
      }).join('')
    : `<div class="settings-note" style="margin:6px 0 8px">${tr('Сохранённых групп вкладок пока нет. Нажмите «Добавить», чтобы создать группу.', 'No saved tab groups yet. Click Add to create one.')}</div>`;
  return `<div class="settings-section-title">${tr('Макет вкладок', 'Tab layout')}</div>` +
    `<div class="layout-cards">${cards}</div>` +
    `<div class="settings-section-title">${tr('Умная группировка', 'Smart organization')}</div>` +
    `<div class="settings-group">` +
      row(tr('Автоматические темы вкладок', 'Auto-group tabs by topic'), tr('Вкладки объединяются в темы «Работа», «Технологии», «Покупки» и другие', 'Tabs are organized into topics such as Work, Technology and Shopping'), sw('autoTopics', !!s.autoTopics)) +
      row(tr('Всегда показывать строку вкладок', 'Always show the tab bar'), tr('Оставлять строку вкладок видимой даже с одной вкладкой', 'Keep the tab strip visible even with a single tab'), sw('alwaysShowTabBar', !!s.alwaysShowTabBar)) +
    `</div>` +
    `<div class="settings-section-header"><div class="settings-section-title">${tr('Группы вкладок', 'Tab Groups')}</div>` +
      `<button class="btn small primary" type="button" data-ov-action="add-group">${icon('plus', 13)} ${tr('Добавить', 'Add')}</button></div>` +
    `<div class="settings-group">${groupsHtml}</div>`;
}

function settingsSearchPanel() {
  const s = state.settings;
  const engines = (state.searchEngines || []).map((e) => [e.id, e.name]);
  if (!engines.some(([id]) => id === s.searchEngine)) engines.unshift([s.searchEngine || 'google', s.searchEngine || 'Google']);
  return `<div class="settings-section-title">${tr('Поиск в адресной строке', 'Search')}</div>` +
    `<div class="settings-group">` +
      row(tr('Поисковая система', 'Search engine'), tr('Используется, когда в адресной строке введён запрос, а не адрес сайта', 'Used when you type a search query rather than a website address'), selectSetting('searchEngine', engines, s.searchEngine || 'google')) +
      row(tr('Показывать полный адрес', 'Show full website address'), tr('Отображать протокол и www в адресной строке', 'Show the protocol and www in the address field'), sw('showFullUrl', !!s.showFullUrl)) +
    `</div>` +
    `<div class="settings-section-title">${tr('Подсказки', 'Suggestions')}</div>` +
    `<div class="settings-group">` +
      row(tr('История, закладки и избранное', 'History, bookmarks and favorites'), tr('Подсказки из ваших данных всегда доступны в адресной строке', 'Suggestions from your own data are always available in the address field'), `<span class="settings-row-sub">${tr('Включено', 'On')}</span>`) +
      row(tr('Поисковые подсказки', 'Search suggestions'), tr('Запросы дополняются через выбранную поисковую систему', 'Queries are completed using the selected search engine'), `<span class="settings-row-sub">${tr('Включено', 'On')}</span>`) +
    `</div>` +
    `<div class="settings-note">${tr('Быстрый поиск: введите запрос и нажмите <strong>Enter</strong>. <strong>Ctrl+Enter</strong> или <strong>Alt+Enter</strong> откроет результат в новой вкладке.', 'Quick search: type a query and press <strong>Enter</strong>. <strong>Ctrl+Enter</strong> or <strong>Alt+Enter</strong> opens the result in a new tab.')}</div>`;
}

function settingsPrivacyPanel() {
  const s = state.settings;
  const privacy = state.data.privacy || { total: 0 };
  return `<div class="settings-section-title">${tr('Защита от отслеживания', 'Tracking prevention')}</div>` +
    `<div class="settings-group">` +
      row(tr('Блокировать известные трекеры', 'Block known trackers'), tr('Рекламные и аналитические сети не смогут собирать данные о ваших перемещениях по сайтам', 'Advertising and analytics networks can’t profile you across websites'), sw('blockTrackers', !!s.blockTrackers)) +
      row(tr('Отчёт о конфиденциальности', 'Privacy Report'), tr(`Всего предотвращено трекеров: ${Number(privacy.total) || 0}`, `Trackers prevented so far: ${Number(privacy.total) || 0}`),
        `<button class="btn small" type="button" data-ov-action="open-privacy-report">${tr('Открыть отчёт', 'Open Report')}</button>`) +
    `</div>` +
    `<div class="settings-section-title">${tr('История и данные сайтов', 'History and website data')}</div>` +
    `<div class="settings-group">` +
      row(tr('Очистить историю и данные…', 'Clear history and data…'), tr('История, кэш, cookie и другие данные сайтов', 'History, cache, cookies and other website data'),
        `<button class="btn small" type="button" data-ov-action="open-clear-data">${tr('Очистить…', 'Clear…')}</button>`) +
    `</div>` +
    `<div class="settings-note">${tr('Трекеры блокируются до того, как успевают загрузиться. Исключения для отдельных сайтов можно задать в разделе «Веб-сайты».', 'Trackers are blocked before they load. Per-site exceptions live in the Websites section.')}</div>`;
}

function settingsPasswordsPanel() {
  const s = state.settings;
  const list = state.ui.passwordsCache;
  let listHtml = '';
  if (!Array.isArray(list)) {
    listHtml = `<div class="settings-note">${tr('Загрузка…', 'Loading…')}</div>`;
  } else if (!list.length) {
    listHtml = `<div class="settings-note" style="margin:4px 0 8px">${tr('Сохранённых паролей пока нет. Они шифруются средствами операционной системы и доступны для автозаполнения на сайтах.', 'No saved passwords yet. They are encrypted with your operating system keychain and available for autofill.')}</div>`;
  } else {
    listHtml = list.map((p) => {
      const revealed = activeModal.revealed && activeModal.revealed[p.id];
      return `<div class="password-row">` +
        `<span class="favicon" style="width:26px;height:26px;border-radius:8px;--fav-color:${colorForString(p.site)}">${icon('key', 13)}</span>` +
        `<span class="password-row-main"><span class="password-row-site">${esc(p.site)}</span><span class="password-row-user">${esc(p.username || tr('Без имени пользователя', 'No username'))}</span></span>` +
        `<span class="password-row-secret">${revealed ? esc(revealed) : '••••••••••'}</span>` +
        `<button class="icon-button" type="button" data-ov-action="password-reveal" data-id="${esc(p.id)}" title="${revealed ? tr('Скрыть', 'Hide') : tr('Показать', 'Show')}">${icon(revealed ? 'eye-off' : 'eye', 15)}</button>` +
        `<button class="icon-button" type="button" data-ov-action="password-copy" data-id="${esc(p.id)}" title="${tr('Скопировать пароль', 'Copy Password')}">${icon('copy', 14)}</button>` +
        `<button class="icon-button danger" type="button" data-ov-action="password-delete" data-id="${esc(p.id)}" title="${tr('Удалить', 'Delete')}">${icon('trash', 14)}</button>` +
        `</div>`;
    }).join('');
  }
  return `<div class="settings-section-title">${tr('Автозаполнение', 'AutoFill')}</div>` +
    `<div class="settings-group">` +
      row(tr('Автоматически заполнять логины и пароли', 'Autofill usernames and passwords'), tr('При входе на сайт Serengeti предложит сохранённые данные', 'Serengeti offers saved credentials when you sign in to a website'), sw('autofillPasswords', !!s.autofillPasswords)) +
    `</div>` +
    `<div class="settings-section-title">${tr('Сохранённые пароли', 'Saved Passwords')}</div>` +
    `<div class="settings-group" style="padding:2px 14px 6px">${listHtml}</div>` +
    `<div class="settings-section-title">${tr('Добавить пароль', 'Add Password')}</div>` +
    `<div class="password-form">` +
      `<div class="field"><label class="field-label" for="pw-site">${tr('Сайт', 'Website')}</label><input class="text-input" id="pw-site" type="text" placeholder="example.com" spellcheck="false" autocomplete="off"></div>` +
      `<div class="field"><label class="field-label" for="pw-user">${tr('Логин', 'Username')}</label><input class="text-input" id="pw-user" type="text" placeholder="name@example.com" spellcheck="false" autocomplete="off"></div>` +
      `<div class="field"><label class="field-label" for="pw-pass">${tr('Пароль', 'Password')}</label><input class="text-input" id="pw-pass" type="password" autocomplete="new-password"></div>` +
      `<button class="btn small primary" type="button" data-ov-action="password-add">${icon('plus', 13)} ${tr('Добавить', 'Add')}</button>` +
    `</div>` +
    `<div class="settings-note">${tr('Пароли хранятся только на этом устройстве. При доступном системном хранилище используется шифрование ОС.', 'Passwords stay on this device. When a system keychain is available, OS encryption is used.')}</div>`;
}

function settingsWebsitesPanel() {
  const sites = state.data.siteSettings || {};
  const hosts = Object.keys(sites).filter((h) => sites[h] && Object.keys(sites[h]).length).sort();
  if (!hosts.length) {
    return `<div class="settings-section-title">${tr('Настройки веб-сайтов', 'Website Settings')}</div>` +
      `<div class="settings-group"><div class="settings-note" style="margin:14px 0">${tr('Для сайтов пока нет индивидуальных настроек. Они появятся здесь, когда вы измените масштаб страницы, разрешения или адаптивную тёмную тему.', 'There are no per-site settings yet. They will appear here after you change zoom, permissions or Adaptive Dark Mode for a website.')}</div></div>` +
      `<div class="settings-note">${tr('Настройки сайта также открываются из меню страницы слева от адресной строки.', 'Website settings are also available from the page menu to the left of the address field.')}</div>`;
  }
  const rows = hosts.map((host) => {
    const site = sites[host] || {};
    const parts = [];
    if (site.zoom && Math.abs(Number(site.zoom) - 1) > 0.001) parts.push(tr('масштаб ', 'zoom ') + Math.round(Number(site.zoom) * 100) + '%');
    if (typeof site.adaptiveDarkMode === 'boolean') parts.push(site.adaptiveDarkMode ? tr('тёмная тема', 'dark mode') : tr('обычная тема', 'light mode'));
    const perms = Object.entries(site.permissions || {});
    if (perms.length) parts.push(perms.map(([k, v]) => `${k}: ${v === 'allow' ? tr('разрешено', 'allow') : tr('запрещено', 'deny')}`).join(', '));
    if (!parts.length) parts.push(tr('настройки по умолчанию', 'defaults'));
    return `<div class="site-setting-row">${faviconImgHtml('https://' + host + '/', host)}` +
      `<div class="site-setting-main"><div class="site-setting-host">${esc(host)}</div><div class="site-setting-sub">${esc(parts.join(' · '))}</div></div>` +
      `<button class="btn small ghost" type="button" data-ov-action="site-reset" data-host="${esc(host)}">${tr('Сбросить', 'Reset')}</button></div>`;
  }).join('');
  return `<div class="settings-section-title">${tr('Настройки веб-сайтов', 'Website Settings')}</div>` +
    `<div class="settings-group" style="padding:2px 14px">${rows}</div>` +
    `<div class="settings-note">${tr('Сброс возвращает масштаб, разрешения и тему сайта к значениям по умолчанию.', 'Reset returns zoom, permissions and theme for a website to defaults.')}</div>`;
}

function settingsExtensionsPanel() {
  const s = state.settings;
  return `<div class="settings-section-title">${tr('Встроенные возможности', 'Built-in Extensions')}</div>` +
    `<div class="settings-group">` +
      row(tr('Защита от отслеживания', 'Tracking prevention'), tr('Блокирует известные рекламные и аналитические трекеры', 'Blocks known advertising and analytics trackers'), sw('blockTrackers', !!s.blockTrackers)) +
      row(tr('Адаптивная тёмная тема', 'Adaptive Dark Mode'), tr('Затемняет сайты без собственной тёмной темы', 'Darkens websites that don’t offer a dark theme'), sw('adaptiveDarkMode', !!s.adaptiveDarkMode)) +
      row(tr('Быстрые заметки', 'Quick Notes'), tr('Позволяет сохранять заметки к страницам и без них', 'Lets you save notes with or without a linked page'), sw('quickNoteEnabled', !!s.quickNoteEnabled)) +
      row(tr('Уведомления об изменениях', 'Notify Me'), tr('Следит за страницами и сообщает, когда содержимое меняется', 'Watches pages and alerts you when their content changes'), `<span class="settings-row-sub">${tr('Включено', 'On')}</span>`) +
    `</div>` +
    `<div class="settings-section-title">${tr('Совместимость', 'Compatibility')}</div>` +
    `<div class="settings-group">` +
      row(tr('Движок страниц', 'Page engine'), tr('WebKitGTK · оболочка на Rust · изолированные вкладки', 'WebKitGTK · Rust host · isolated tabs'), `<span class="settings-row-sub">${esc(window.serengeti.versions.webkit || window.serengeti.versions.chrome || 'WebKitGTK 6.0')}</span>`) +
      row(tr('Совместимый User-Agent', 'Compatible User-Agent'), tr('Сайты получают идентификатор Safari 27.3 для корректного отображения', 'Websites receive a Safari 27.3 identity for consistent rendering'), `<span class="settings-row-sub">Safari 27.3</span>`) +
    `</div>`;
}

function settingsAdvancedPanel() {
  const s = state.settings;
  return `<div class="settings-section-title">${tr('Загрузки', 'Downloads')}</div>` +
    `<div class="settings-group">` +
      row(tr('Спрашивать, где сохранить файл', 'Ask where to save each file'), tr('Перед загрузкой открывать диалог выбора папки', 'Show a save dialog before each download'), sw('askDownloadLocation', !!s.askDownloadLocation)) +
    `</div>` +
    `<div class="settings-section-title">${tr('Разработка и обслуживание', 'Developer & Maintenance')}</div>` +
    `<div class="settings-group">` +
      row(tr('Веб-инспектор оболочки', 'Shell Web Inspector'), tr('Инструменты разработчика для интерфейса браузера', 'Developer tools for the browser interface'),
        `<button class="btn small" type="button" data-ov-action="shell-devtools">${tr('Открыть', 'Open')}</button>`) +
      row(tr('Очистить кэш', 'Empty caches'), tr('Удалить кэшированные файлы без выхода из аккаунтов', 'Remove cached files without signing you out'),
        `<button class="btn small" type="button" data-ov-action="clear-cache">${tr('Очистить', 'Empty')}</button>`) +
      row(tr('Сбросить настройки', 'Reset settings'), tr('Вернуть оформление, вкладки и поиск к значениям по умолчанию', 'Restore appearance, tabs and search defaults'),
        `<button class="btn small danger" type="button" data-ov-action="reset-settings">${tr('Сбросить', 'Reset')}</button>`) +
    `</div>` +
    `<div class="settings-note">${tr('Версия оболочки: <strong>${v}</strong> · ${e} · ${c}. Данные профиля хранятся локально в папке приложения.', 'Shell version: <strong>${v}</strong> · ${e} · ${c}. Profile data is stored locally in the app data folder.')
      .replace('${v}', esc(state.bootstrap.appVersion)).replace('${e}', esc(state.bootstrap.electron)).replace('${c}', esc(window.serengeti.versions.webkit || window.serengeti.versions.chrome || ''))}</div>`;
}

function settingsAboutPanel() {
  return `<div class="settings-about">` +
    `<img class="settings-about-logo" src="serengeti://assets/brand/logo.svg" alt="Serengeti">` +
    `<div class="settings-about-name">Serengeti</div>` +
    `<div class="settings-about-version">${tr('Версия', 'Version')} ${esc(state.bootstrap.appVersion)}</div>` +
    `<div class="settings-about-text">${tr('Браузер для Linux с интерфейсом Liquid Glass, темами вкладок, отчётом о конфиденциальности и встроенными инструментами.', 'A browser for Linux with a Liquid Glass interface, tab topics, a Privacy Report and built-in tools.')}</div>` +
    `<div style="display:flex;justify-content:center;gap:8px;margin-top:16px">` +
      `<button class="btn small" type="button" data-ov-action="open-shortcuts">${tr('Сочетания клавиш', 'Keyboard Shortcuts')}</button>` +
      `<button class="btn small" type="button" data-ov-action="open-whats-new">${tr('Что нового', "What’s New")}</button>` +
    `</div>` +
    `<div class="settings-note" style="margin-top:20px">${tr('Движок страниц: WebKit (WebKitGTK), оболочка на Rust.', 'Page engine: WebKit (WebKitGTK), Rust host.')}</div>` +
  `</div>`;
}

// ---------------------------------------------------------------------------
// Privacy report
// ---------------------------------------------------------------------------

export function openPrivacyReport(tab = 'sites') {
  openModal({ type: 'privacy', tab }, { focus: false });
}

function renderPrivacyReport() {
  const privacy = state.data.privacy || { total: 0, byDomain: {}, byDay: {}, bySite: {} };
  const tab = activeModal.tab || 'sites';
  const days = core.lastNDays(7);
  const counts = days.map((day) => Number((privacy.byDay || {})[day] || 0));
  const weekTotal = counts.reduce((a, b) => a + b, 0);
  const max = Math.max(1, ...counts);
  const sites = Object.entries(privacy.bySite || {}).sort((a, b) => b[1] - a[1]);
  const trackers = Object.entries(privacy.byDomain || {}).sort((a, b) => b[1] - a[1]);
  const companies = (window.SerengetiTrackers && window.SerengetiTrackers.TRACKER_COMPANIES) || {};
  const weekdays = days.map((key) => {
    const [y, m, d] = key.split('-').map(Number);
    try { return new Intl.DateTimeFormat(tr('ru-RU', 'en-US'), { weekday: 'short' }).format(new Date(y, m - 1, d, 12)).replace('.', ''); } catch (_) { return key.slice(8); }
  });
  const chart = days.map((day, i) => {
    const n = counts[i];
    const height = n === 0 ? 4 : Math.max(10, Math.round((n / max) * 100));
    return `<div class="privacy-week-col"><div class="privacy-week-bar-wrap"><div class="privacy-week-bar" style="height:${height}%;${n === 0 ? 'background:var(--separator);' : ''}" title="${esc(day + ': ' + n)}"></div></div><div class="privacy-week-label">${esc(weekdays[i])}</div></div>`;
  }).join('');
  const topTracker = trackers[0];
  const topSite = sites[0];
  const maxSite = topSite ? Math.max(1, Number(topSite[1]) || 1) : 1;
  let listHtml = '';
  if (tab === 'sites') {
    if (!sites.length) {
      listHtml = `<div class="privacy-empty-note">${tr('Пока нет данных о сайтах. Когда Serengeti заблокирует трекеры, здесь появится статистика по каждому сайту.', 'No website data yet. Once Serengeti blocks trackers, per-site stats will appear here.')}</div>`;
    } else {
      listHtml = sites.slice(0, 12).map(([site, count]) => {
        const c = Number(count) || 0;
        return `<div class="privacy-site-row"><div class="privacy-site-main"><div class="privacy-site-name">${esc(site || tr('Другие сайты', 'Other websites'))}</div>` +
          `<div class="privacy-site-bar"><span style="width:${Math.max(4, Math.round((c / maxSite) * 100))}%"></span></div></div><div class="privacy-site-count">${c}</div></div>`;
      }).join('');
    }
  } else if (!trackers.length) {
    listHtml = `<div class="privacy-empty-note">${tr('Заблокированных трекеров пока нет. Открывайте больше сайтов — отчёт будет пополняться автоматически.', 'No blocked trackers yet. Keep browsing and this report fills in automatically.')}</div>`;
  } else {
    listHtml = trackers.slice(0, 16).map(([domain, count], idx) =>
      `<div class="privacy-tracker-row"><div class="privacy-site-count">${idx + 1}</div><div class="privacy-tracker-name"><strong>${esc(companies[domain] || domain)}</strong><span>${esc(domain)}</span></div><div class="privacy-site-count">${Number(count) || 0}</div></div>`).join('');
  }
  const heroLine = topTracker
    ? tr(`Самый частый трекер — <strong>${esc(companies[topTracker[0]] || topTracker[0])}</strong>: предотвращено <strong>${topTracker[1]}</strong> попыток отслеживания.`, `Most contacted tracker — <strong>${esc(companies[topTracker[0]] || topTracker[0])}</strong>: <strong>${topTracker[1]}</strong> tracking attempts prevented.`)
    : tr('Serengeti блокирует известные трекеры до того, как они успевают собрать данные о вас.', 'Serengeti blocks known trackers before they can collect data about you.');
  return `<div class="sheet privacy-report" role="dialog" aria-modal="true">` +
    `<div class="privacy-head"><div class="privacy-head-title">${tr('Отчёт о конфиденциальности', 'Privacy Report')}</div>` +
    `<button class="privacy-close" type="button" data-ov-action="modal-close" title="${tr('Готово', 'Done')}" aria-label="${tr('Готово', 'Done')}">${icon('check', 16)}</button></div>` +
    `<div class="privacy-body">` +
      `<div class="privacy-intro"><div class="privacy-shield">${icon('shield-check', 30)}</div><div>` +
        `<div class="privacy-intro-title">${tr('Ваша конфиденциальность под защитой', 'Your privacy is protected')}</div>` +
        `<div class="privacy-intro-text">${tr('Serengeti предотвращает отслеживание на сайтах. ' + heroLine, 'Serengeti prevents trackers from profiling you across websites. ' + heroLine)}</div>` +
      `</div></div>` +
      `<div class="privacy-period">${tr('За последние 7 дней', 'Last 7 days')} · ${tr('всего заблокировано', 'all-time blocked')}: <strong>${Number(privacy.total) || 0}</strong></div>` +
      `<div class="privacy-stats">` +
        `<div class="stat-card"><div class="stat-value">${weekTotal}</div><div class="stat-label">${tr('Трекеров предотвращено за 7 дней', 'Trackers prevented in the last 7 days')}</div></div>` +
        `<div class="stat-card"><div class="stat-value">${sites.length}</div><div class="stat-label">${tr('Сайтов, которые пытались загрузить трекеры', 'Websites that tried to load trackers')}</div></div>` +
        `<div class="stat-card" style="grid-column:1/-1"><div class="stat-label" style="margin-top:0">${tr('Самый частый трекер', 'Most contacted tracker')}</div>` +
          `<div style="margin-top:4px;font-size:14px;font-weight:600">${topTracker ? esc((companies[topTracker[0]] || topTracker[0]) + ' · ' + topTracker[1] + ' ' + tr('блокировок', 'blocks')) : tr('Пока нет данных', 'No data yet')}</div></div>` +
      `</div>` +
      `<div class="privacy-week-card"><div class="privacy-week-title">${tr('Заблокировано трекеров по дням', 'Trackers prevented by day')}</div><div class="privacy-week">${chart}</div></div>` +
      `<div class="privacy-controls"><div class="privacy-switch-wrap">` +
        `<button type="button" class="${tab === 'sites' ? 'active' : ''}" data-ov-action="privacy-tab" data-tab="sites">${tr('Веб-сайты', 'Websites')}</button>` +
        `<button type="button" class="${tab === 'trackers' ? 'active' : ''}" data-ov-action="privacy-tab" data-tab="trackers">${tr('Трекеры', 'Trackers')}</button>` +
      `</div><button class="settings-link" type="button" data-ov-action="privacy-clear">${tr('Очистить отчёт', 'Clear Report')}</button></div>` +
      `<div class="privacy-list">${listHtml}</div>` +
      `<div class="privacy-footer-note">${tr('Отчёт формируется локально на этом устройстве. Данные не отправляются в интернет. В частном доступе статистика хранится только до закрытия окна.', 'This report is generated locally on this device and never uploaded. In Private Browsing, statistics are kept only until the window closes.')}</div>` +
    `</div>` +
  `</div>`;
}

// ---------------------------------------------------------------------------
// Start page editor
// ---------------------------------------------------------------------------

export function openStartEditor(tab = 'background') {
  openModal({ type: 'start-edit', tab }, { focus: false });
}

function renderStartEditor() {
  const s = state.settings;
  const tab = activeModal.tab || 'background';
  const tabs = [
    ['background', tr('Фон', 'Background')],
    ['sections', tr('Разделы', 'Sections')],
    ['favorites', tr('Избранное', 'Favorites')],
    ['reading', tr('Список для чтения', 'Reading List')],
  ];
  let content = '';
  if (tab === 'background') {
    const backgrounds = state.backgrounds || [];
    const customUrl = (s.startBackgroundCustom || '').trim();
    const customActive = s.startBackground === 'custom' && customUrl ? ' active' : '';
    const customName = s.language === 'en' ? BACKGROUND_NAMES_EN.custom : 'Свои обои';
    const addLabel = tr('Выбрать свои обои', 'Choose custom wallpaper');
    content = `<div class="background-grid">` + backgrounds.map((bg) => {
      const name = s.language === 'en' ? (BACKGROUND_NAMES_EN[bg.id] || bg.name) : bg.name;
      const active = (s.startBackground || 'none') === bg.id ? ' active' : '';
      const style = bg.file ? `background-image:url('serengeti://assets/backgrounds/thumbs/${esc(bg.file)}')` : '';
      return `<button class="background-swatch ${esc(bg.id)}${active}" type="button" data-ov-action="start-set-background" data-id="${esc(bg.id)}" style="${style}" title="${esc(name)}"><span class="swatch-label">${esc(name)}</span></button>`;
    }).join('') +
      (customUrl ? `<button class="background-swatch custom${customActive}" type="button" data-ov-action="start-set-background" data-id="custom" style="background-image:url('${esc(customUrl)}')" title="${esc(customName)}"><span class="swatch-label">${esc(customName)}</span></button>` : '') +
      `<button class="background-swatch background-add" type="button" data-ov-action="start-choose-background" title="${esc(addLabel)}" aria-label="${esc(addLabel)}"><span class="background-add-icon">${icon('plus', 24)}</span></button>` +
      `</div>` +
      `<div class="settings-note">${tr('Фон применяется к стартовой странице. Стеклянные панели браузера автоматически подстраивают оттенок под выбранное изображение.', 'The background is used on the Start Page. Browser glass panels adapt their tint to the selected image.')}</div>`;
  } else if (tab === 'sections') {
    const sections = [
      ['favorites', ['Избранное', 'Favorites'], ['Плитки любимых сайтов', 'Tiles for your favorite websites']],
      ['reading', ['Список для чтения', 'Reading List'], ['Сохранённые статьи', 'Saved articles']],
      ['privacy', ['Отчёт о конфиденциальности', 'Privacy Report'], ['Заблокированные трекеры за неделю', 'Trackers blocked this week']],
      ['resume', ['Недавно просмотренные', 'Resume Browsing'], ['Вкладки, которые вы недавно закрыли', 'Tabs you recently closed']],
    ];
    const preview = sections.map(([key, label]) => `<span class="${s.startSections && s.startSections[key] ? 'on' : ''}">${esc(tr(label[0], label[1]))}</span>`).join('');
    content = `<div class="start-sections-preview">${preview}</div><div class="settings-group">` +
      sections.map(([key, label, sub]) => row(esc(tr(label[0], label[1])), esc(tr(sub[0], sub[1])), sw('startSections.' + key, !!(s.startSections && s.startSections[key])))).join('') +
      `</div><div class="settings-note">${tr('Отключённые разделы скрываются на стартовой странице, но их данные сохраняются.', 'Hidden sections disappear from the Start Page; their data is kept.')}</div>`;
  } else if (tab === 'favorites') {
    const favorites = (state.data.favorites || []).slice(0, 16);
    const rows = favorites.length ? favorites.map((fav) =>
      `<div class="start-edit-row">${siteTileHtml(fav, { className: 'start-edit-tile' })}` +
      `<div class="start-edit-row-main"><div class="start-edit-row-title">${esc(fav.title)}</div><div class="start-edit-row-url">${esc(core.prettyUrl(fav.url))}</div></div>` +
      `<button class="icon-button danger" type="button" data-ov-action="start-remove-favorite" data-id="${esc(fav.id)}" title="${tr('Удалить', 'Remove')}">${icon('trash', 15)}</button></div>`).join('')
      : `<div class="start-edit-empty">${tr('В избранном пока нет сайтов. Добавьте первый сайт ниже.', 'No favorites yet. Add your first website below.')}</div>`;
    content = `<div class="start-edit-list">${rows}</div>` +
      `<div class="start-edit-add">` +
        `<div class="field"><label class="field-label" for="fav-title">${tr('Название', 'Title')}</label><input class="text-input" id="fav-title" type="text" placeholder="${tr('Например, Википедия', 'For example, Wikipedia')}" autocomplete="off"></div>` +
        `<div class="field url"><label class="field-label" for="fav-url">${tr('Адрес', 'Address')}</label><input class="text-input" id="fav-url" type="text" placeholder="example.com" spellcheck="false" autocomplete="off"></div>` +
        `<button class="btn small primary" type="button" data-ov-action="start-add-favorite">${icon('plus', 13)} ${tr('Добавить', 'Add')}</button>` +
      `</div>` +
      `<div class="settings-note">${tr('Плитки показывают значок сайта, а если он недоступен — цветную букву. Нажмите на плитку на стартовой странице, чтобы открыть сайт.', 'Tiles use the website icon and fall back to a colored letter. Click a tile on the Start Page to open the website.')}</div>`;
  } else {
    const items = state.data.readingList || [];
    const rows = items.length ? items.map((item) =>
      `<div class="start-edit-row">${siteTileHtml(Object.assign({}, item, { favicon: false }), { className: 'start-edit-tile' })}` +
      `<div class="start-edit-row-main"><div class="start-edit-row-title">${esc(item.title)}</div><div class="start-edit-row-url">${esc(item.domain || core.hostOf(item.url))}${item.read ? ' · ' + tr('прочитано', 'read') : ''}</div></div>` +
      `<button class="icon-button danger" type="button" data-ov-action="start-remove-reading" data-id="${esc(item.id)}" title="${tr('Удалить', 'Remove')}">${icon('trash', 15)}</button></div>`).join('')
      : `<div class="start-edit-empty">${tr('Список для чтения пуст.', 'Your Reading List is empty.')}</div>`;
    content = `<div class="start-edit-list">${rows}</div>` +
      `<div class="settings-note">${tr('Добавляйте страницы в список для чтения из меню страницы слева от адресной строки, через «Закладки» или сочетанием Ctrl+Shift+D.', 'Add pages to your Reading List from the page menu left of the address field, the Bookmarks menu, or Ctrl+Shift+D.')}</div>`;
  }
  return `<div class="sheet start-edit-sheet" role="dialog" aria-modal="true">` +
    `<div class="sheet-header"><div><div class="sheet-title">${tr('Изменить стартовую страницу', 'Edit Start Page')}</div><div class="sheet-subtitle">${tr('Изменения сразу отображаются на стартовой странице', 'Changes appear on the Start Page immediately')}</div></div>` +
    `<button class="sheet-close" type="button" data-ov-action="modal-close" title="${tr('Закрыть', 'Close')}" aria-label="${tr('Закрыть', 'Close')}">${icon('close', 12)}</button></div>` +
    `<div class="start-edit-tabs">${tabs.map(([id, label]) => `<button class="start-edit-tab${tab === id ? ' active' : ''}" type="button" data-ov-action="start-tab" data-tab="${id}">${esc(label)}</button>`).join('')}</div>` +
    `<div class="sheet-body">${content}</div>` +
    `<div class="sheet-footer"><button class="btn primary" type="button" data-ov-action="modal-close">${tr('Готово', 'Done')}</button></div>` +
  `</div>`;
}

// ---------------------------------------------------------------------------
// Quick Note, Notify Me, Clear data, Bookmark, Tab group
// ---------------------------------------------------------------------------

export function openQuickNote(noteId = null) {
  const note = noteId ? (state.data.notes || []).find((n) => n.id === noteId) : null;
  const tab = activeTab();
  const url = note ? note.url : (tab && /^https?:/i.test(tab.url) ? tab.url : '');
  const title = note ? note.title : (tab && /^https?:/i.test(tab.url) ? tab.title : tr('Быстрая заметка', 'Quick Note'));
  openModal({ type: 'quick-note', noteId: note ? note.id : null, title: title || '', text: note ? note.text : '', url, pageTitle: tab ? tab.title : '' }, { focus: false });
  const ta = modalLayer.querySelector('#note-text');
  if (ta) ta.focus();
}

function renderQuickNote() {
  const m = activeModal;
  const pageLine = m.url
    ? `<div class="quick-note-page">${faviconImgHtml(m.url, m.pageTitle || m.url)}<span>${esc(m.url)}</span></div>`
    : `<div class="quick-note-page">${icon('note', 14)}<span>${tr('Заметка без привязки к странице', 'Note not linked to a page')}</span></div>`;
  return `<div class="sheet quick-note-sheet" role="dialog" aria-modal="true">` +
    `<div class="sheet-header"><div><div class="sheet-title">${tr('Быстрая заметка', 'Quick Note')}</div><div class="sheet-subtitle">${tr('Заметка сохранится в разделе «Заметки» боковой панели', 'Saved to Notes in the sidebar')}</div></div>` +
    `<button class="sheet-close" type="button" data-ov-action="modal-close" aria-label="${tr('Закрыть', 'Close')}">${icon('close', 12)}</button></div>` +
    `<div class="sheet-body">${pageLine}` +
      `<div class="field"><label class="field-label" for="note-title">${tr('Заголовок', 'Title')}</label><input class="text-input" id="note-title" type="text" value="${esc(m.title || '')}" autocomplete="off"></div>` +
      `<div class="field"><label class="field-label" for="note-text">${tr('Текст заметки', 'Note')}</label><textarea class="textarea-input" id="note-text" style="min-height:150px" placeholder="${tr('Запишите мысль, цитату или ссылку…', 'Write down a thought, quote or link…')}">${esc(m.text || '')}</textarea></div>` +
    `</div>` +
    `<div class="sheet-footer">${m.noteId ? `<button class="btn danger" type="button" data-ov-action="quick-note-delete">${icon('trash', 13)} ${tr('Удалить', 'Delete')}</button><span class="spread"></span>` : '<span class="spread"></span>'}` +
      `<button class="btn" type="button" data-ov-action="modal-close">${tr('Отмена', 'Cancel')}</button>` +
      `<button class="btn primary" type="button" data-ov-action="quick-note-save">${tr('Сохранить', 'Save')}</button></div>` +
  `</div>`;
}

export function openMonitorDialog() {
  openModal({ type: 'monitor' }, { focus: false });
}

function renderMonitorDialog() {
  const tab = activeTab();
  const url = tab && /^https?:/i.test(tab.url) ? tab.url : '';
  const monitors = state.data.monitors || [];
  const existing = monitors.length ? monitors.map((m) => {
    const sub = m.lastError
      ? tr('Ошибка: ', 'Error: ') + m.lastError
      : m.lastChanged ? tr('Изменено ', 'Changed ') + timeAgo(m.lastChanged)
      : m.lastChecked ? tr('Проверено ', 'Checked ') + timeAgo(m.lastChecked) + (m.lastFound === false ? ' · ' + tr('текст не найден', 'text not found') : '')
      : tr('Ожидает первой проверки', 'Waiting for first check');
    return `<div class="monitor-existing"><span class="favicon" style="width:24px;height:24px;border-radius:7px;--fav-color:${colorForString(core.hostOf(m.url))}">${icon('bell', 12)}</span>` +
      `<div class="monitor-existing-main"><div class="monitor-existing-title">${esc(m.label || m.pageTitle || core.hostOf(m.url))}</div>` +
      `<div class="monitor-existing-sub${m.lastError ? ' error' : ''}">${esc(sub)} · ${esc(freqLabel(m.frequency))}</div></div>` +
      `<button class="icon-button" type="button" data-ov-action="monitor-check" data-id="${esc(m.id)}" title="${tr('Проверить сейчас', 'Check Now')}">${icon('reload', 14)}</button>` +
      `<button class="icon-button danger" type="button" data-ov-action="monitor-remove" data-id="${esc(m.id)}" title="${tr('Удалить', 'Remove')}">${icon('trash', 14)}</button></div>`;
  }).join('') : `<div class="settings-note" style="margin:4px 0 6px">${tr('Вы ещё не отслеживаете ни одной страницы.', 'You aren’t watching any pages yet.')}</div>`;
  return `<div class="sheet narrow-sheet" role="dialog" aria-modal="true">` +
    `<div class="sheet-header"><div><div class="sheet-title">${tr('Уведомлять об изменениях', 'Notify Me')}</div><div class="sheet-subtitle">${tr('Serengeti проверит страницу и сообщит, когда на ней что-то изменится', 'Serengeti checks the page and lets you know when something changes')}</div></div>` +
    `<button class="sheet-close" type="button" data-ov-action="modal-close" aria-label="${tr('Закрыть', 'Close')}">${icon('close', 12)}</button></div>` +
    `<div class="sheet-body">` +
      `<div class="monitor-info">${icon('bell', 16)}<span>${tr('Например, можно отслеживать появление билетов, снижение цены или определённого текста на странице. Проверка выполняется не чаще раза в час.', 'For example, watch for tickets going on sale, a price drop or specific text. Checks run no more than once an hour.')}</span></div>` +
      `<div class="field"><label class="field-label" for="mon-url">${tr('Адрес страницы', 'Page address')}</label><input class="text-input" id="mon-url" type="text" value="${esc(url)}" placeholder="https://example.com/page" spellcheck="false" autocomplete="off"></div>` +
      `<div class="field"><label class="field-label" for="mon-label">${tr('Название (необязательно)', 'Name (optional)')}</label><input class="text-input" id="mon-label" type="text" value="" placeholder="${esc(tab && /^https?:/i.test(tab.url) ? tab.title : tr('Например, Билеты на концерт', 'For example, Concert tickets'))}" autocomplete="off"></div>` +
      `<div class="inline-fields">` +
        `<div class="field"><label class="field-label" for="mon-query">${tr('Что отслеживать (необязательно)', 'Watch for (optional)')}</label><input class="text-input" id="mon-query" type="text" placeholder="${tr('Текст или фраза на странице', 'Text or phrase on the page')}" autocomplete="off"></div>` +
        `<div class="field narrow"><label class="field-label" for="mon-freq">${tr('Частота', 'Frequency')}</label><select class="select-input" id="mon-freq"><option value="hourly">${tr('Каждый час', 'Hourly')}</option><option value="daily" selected>${tr('Раз в день', 'Daily')}</option><option value="weekly">${tr('Раз в неделю', 'Weekly')}</option></select></div>` +
      `</div>` +
      `<div class="settings-section-title" style="margin-top:16px">${tr('Отслеживаемые страницы', 'Watched Pages')}</div>${existing}` +
    `</div>` +
    `<div class="sheet-footer"><button class="btn" type="button" data-ov-action="modal-close">${tr('Закрыть', 'Close')}</button><button class="btn primary" type="button" data-ov-action="monitor-add">${icon('bell', 13)} ${tr('Следить за страницей', 'Notify Me')}</button></div>` +
  `</div>`;
}

function freqLabel(freq) {
  if (freq === 'hourly') return tr('каждый час', 'hourly');
  if (freq === 'weekly') return tr('раз в неделю', 'weekly');
  return tr('раз в день', 'daily');
}

export function openClearDataDialog() {
  openModal({ type: 'clear-data' }, { focus: false });
}

function renderClearData() {
  return `<div class="sheet narrow-sheet" role="dialog" aria-modal="true">` +
    `<div class="sheet-header"><div><div class="sheet-title">${tr('Очистить историю и данные', 'Clear History and Data')}</div><div class="sheet-subtitle">${tr('Выберите, что нужно удалить для текущего профиля', 'Choose what to remove for the current profile')}</div></div>` +
    `<button class="sheet-close" type="button" data-ov-action="modal-close" aria-label="${tr('Закрыть', 'Close')}">${icon('close', 12)}</button></div>` +
    `<div class="sheet-body">` +
      `<div class="settings-group" style="padding:4px 14px">` +
        row(tr('История просмотров', 'Browsing history'), tr('Список посещённых страниц', 'List of visited pages'), `<input id="clear-history" type="checkbox" checked style="accent-color:var(--accent);width:16px;height:16px">`) +
        row(tr('Cookie и данные сайтов', 'Cookies and site data'), tr('Выйдете из аккаунтов на сайтах', 'You will be signed out of websites'), `<input id="clear-cookies" type="checkbox" checked style="accent-color:var(--accent);width:16px;height:16px">`) +
        row(tr('Кэш файлов', 'Cached files'), tr('Изображения, скрипты и другие временные файлы', 'Images, scripts and other temporary files'), `<input id="clear-cache" type="checkbox" checked style="accent-color:var(--accent);width:16px;height:16px">`) +
      `</div>` +
      `<div class="field"><label class="field-label" for="clear-range">${tr('Период для истории', 'Time range for history')}</label><select class="select-input" id="clear-range"><option value="hour">${tr('За последний час', 'Last hour')}</option><option value="today">${tr('Сегодня', 'Today')}</option><option value="week">${tr('За последнюю неделю', 'Last week')}</option><option value="all" selected>${tr('За всё время', 'All history')}</option></select></div>` +
      `<div class="settings-note">${tr('Действие нельзя отменить. Закладки, избранное, заметки и пароли останутся на месте.', 'This cannot be undone. Bookmarks, favorites, notes and passwords are kept.')}</div>` +
    `</div>` +
    `<div class="sheet-footer"><button class="btn" type="button" data-ov-action="modal-close">${tr('Отмена', 'Cancel')}</button><button class="btn danger" type="button" data-ov-action="clear-data-confirm">${icon('trash', 13)} ${tr('Очистить', 'Clear')}</button></div>` +
  `</div>`;
}

export function openFavoriteDialog(prefill = {}) {
  const tab = activeTab();
  const isWeb = !!(tab && /^https?:/i.test(tab.url));
  openModal({
    type: 'favorite',
    id: prefill.id || null,
    title: prefill.title != null ? prefill.title : (isWeb ? tab.title : ''),
    url: prefill.url != null ? prefill.url : (isWeb ? tab.url : ''),
  }, { focus: false });
  const input = modalLayer.querySelector('#fav-dialog-title');
  if (input) { input.focus(); input.select(); }
}

function renderFavoriteDialog() {
  const m = activeModal;
  const editing = !!m.id;
  return `<div class="sheet narrow-sheet favorite-sheet" role="dialog" aria-modal="true">` +
    `<div class="sheet-header"><div><div class="sheet-title">${editing ? tr('Редактировать избранное', 'Edit Favorite') : tr('Добавить в избранное', 'Add to Favorites')}</div><div class="sheet-subtitle">${editing ? tr('Измените заголовок или адрес сайта', 'Change the title or website URL') : tr('Сайт появится на стартовой странице и в строке избранного', 'The site will appear on the Start Page and in the Favorites Bar')}</div></div>` +
    `<button class="sheet-close" type="button" data-ov-action="modal-close" aria-label="${tr('Закрыть', 'Close')}">${icon('close', 12)}</button></div>` +
    `<div class="sheet-body">` +
      `<div class="field"><label class="field-label" for="fav-dialog-title">${tr('Заголовок', 'Title')}</label><input class="text-input" id="fav-dialog-title" type="text" value="${esc(m.title || '')}" placeholder="${tr('Например, Мой сайт', 'For example, My Website')}" autocomplete="off"></div>` +
      `<div class="field"><label class="field-label" for="fav-dialog-url">${tr('URL адрес сайта', 'Website URL')}</label><input class="text-input" id="fav-dialog-url" type="text" value="${esc(m.url || '')}" placeholder="https://example.com" spellcheck="false" autocomplete="off"></div>` +
    `</div>` +
    `<div class="sheet-footer"><span class="spread"></span>` +
    `<button class="btn" type="button" data-ov-action="modal-close">${tr('Отмена', 'Cancel')}</button>` +
    `<button class="btn primary" type="button" data-ov-action="favorite-save">${tr('Сохранить', 'Save')}</button></div>` +
  `</div>`;
}

export function openBookmarkDialog(prefill = {}) {
  const tab = activeTab();
  const url = prefill.url || (tab && /^https?:/i.test(tab.url) ? tab.url : '');
  const title = prefill.title || (tab && /^https?:/i.test(tab.url) ? tab.title : '');
  const existing = (state.data.bookmarks || []).find((b) => b.url === url);
  openModal({
    type: 'bookmark',
    id: existing ? existing.id : null,
    title: existing ? existing.title : title,
    url,
    folder: existing ? (existing.folder || '') : '',
  }, { focus: false });
  const input = modalLayer.querySelector('#bm-title');
  if (input) { input.focus(); input.select(); }
}

function renderBookmarkDialog() {
  const m = activeModal;
  return `<div class="sheet narrow-sheet bookmark-sheet" role="dialog" aria-modal="true">` +
    `<div class="sheet-header"><div><div class="sheet-title">${m.id ? tr('Изменить закладку', 'Edit Bookmark') : tr('Добавить закладку', 'Add Bookmark')}</div><div class="sheet-subtitle">${tr('Закладка будет доступна в боковой панели и в подсказках адресной строки', 'Bookmarks appear in the sidebar and address suggestions')}</div></div>` +
    `<button class="sheet-close" type="button" data-ov-action="modal-close" aria-label="${tr('Закрыть', 'Close')}">${icon('close', 12)}</button></div>` +
    `<div class="sheet-body">` +
      `<div class="field"><label class="field-label" for="bm-title">${tr('Название', 'Title')}</label><input class="text-input" id="bm-title" type="text" value="${esc(m.title || '')}" autocomplete="off"></div>` +
      `<div class="field"><label class="field-label" for="bm-url">${tr('Адрес', 'Address')}</label><input class="text-input" id="bm-url" type="text" value="${esc(m.url || '')}" spellcheck="false" autocomplete="off"></div>` +
      `<div class="field"><label class="field-label" for="bm-folder">${tr('Папка (необязательно)', 'Folder (optional)')}</label><input class="text-input" id="bm-folder" type="text" value="${esc(m.folder || '')}" placeholder="${tr('Например, Работа', 'For example, Work')}" autocomplete="off"></div>` +
    `</div>` +
    `<div class="sheet-footer">${m.id ? `<button class="btn danger" type="button" data-ov-action="bookmark-delete">${icon('trash', 13)} ${tr('Удалить', 'Delete')}</button><span class="spread"></span>` : '<span class="spread"></span>'}` +
    `<button class="btn" type="button" data-ov-action="modal-close">${tr('Отмена', 'Cancel')}</button>` +
    `<button class="btn primary" type="button" data-ov-action="bookmark-save">${tr('Сохранить', 'Save')}</button></div>` +
  `</div>`;
}

const GROUP_COLORS = ['#0a84ff', '#5e5ce6', '#ff375f', '#ff9f0a', '#30b0c7', '#34c759', '#bf5af2', '#8e8e93'];

export function openGroupDialog(tabId = null, editGroupId = null, options = {}) {
  const existing = editGroupId ? (state.groups || []).find((g) => g.id === editGroupId) : null;
  const targetTabId = tabId || state.activeTabId;
  openModal({
    type: 'group',
    editGroupId: existing ? existing.id : null,
    name: existing ? existing.name : '',
    color: existing ? existing.color : GROUP_COLORS[0],
    selected: existing ? existing.tabIds.slice() : (targetTabId ? [targetTabId] : []),
    returnTo: options && options.returnTo ? options.returnTo : null,
  }, { focus: false });
  const input = modalLayer.querySelector('#group-name');
  if (input) { input.focus(); input.select(); }
}

function renderGroupDialog() {
  const m = activeModal;
  const selected = new Set(m.selected || []);
  const dots = GROUP_COLORS.map((color) => `<button type="button" class="group-color-dot${m.color === color ? ' active' : ''}" data-ov-action="group-color" data-color="${color}" style="--dot-color:${color}" aria-label="${color}"></button>`).join('');
  const tabs = state.tabs.map((tab) => {
    const checked = selected.has(tab.id);
    return `<label class="settings-check-row" style="padding:7px 4px;border-bottom:0.5px solid var(--separator-soft)"><input type="checkbox" name="group-tab" value="${tab.id}" ${checked ? 'checked' : ''}>` +
      `${tabFaviconHtml(tab)}<span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(tab.title || core.titleFromUrl(tab.url))}</span></label>`;
  }).join('');
  return `<div class="sheet narrow-sheet" role="dialog" aria-modal="true">` +
    `<div class="sheet-header"><div><div class="sheet-title">${m.editGroupId ? tr('Изменить группу вкладок', 'Edit Tab Group') : tr('Новая группа вкладок', 'New Tab Group')}</div><div class="sheet-subtitle">${tr('Вкладки группы можно быстро открывать с помощью темы над вкладками', 'Group tabs are shown together in the topic strip above your tabs')}</div></div>` +
    `<button class="sheet-close" type="button" data-ov-action="modal-close" aria-label="${tr('Закрыть', 'Close')}">${icon('close', 12)}</button></div>` +
    `<div class="sheet-body">` +
      `<div class="field"><label class="field-label" for="group-name">${tr('Название группы', 'Group name')}</label><input class="text-input" id="group-name" type="text" value="${esc(m.name || '')}" placeholder="${tr('Например, Путешествие', 'For example, Trip planning')}" autocomplete="off"></div>` +
      `<div class="field"><span class="field-label">${tr('Цвет', 'Color')}</span><div class="group-color-row">${dots}</div></div>` +
      `<div class="field"><span class="field-label">${tr('Вкладки в группе', 'Tabs in this group')}</span><div class="group-tabs-list">${tabs || `<div class="settings-note">${tr('Нет открытых вкладок', 'No open tabs')}</div>`}</div></div>` +
    `</div>` +
    `<div class="sheet-footer"><button class="btn" type="button" data-ov-action="modal-close">${tr('Отмена', 'Cancel')}</button><button class="btn primary" type="button" data-ov-action="group-save">${m.editGroupId ? tr('Сохранить', 'Save') : tr('Создать группу', 'Create Group')}</button></div>` +
  `</div>`;
}

// ---------------------------------------------------------------------------
// Shortcuts, About, Permission, Password prompt
// ---------------------------------------------------------------------------

export function openShortcuts() {
  openModal({ type: 'shortcuts' }, { focus: false });
}

function renderShortcuts() {
  const rows = [
    ['Ctrl+T', ['Новая вкладка', 'New tab']],
    ['Ctrl+W', ['Закрыть вкладку', 'Close tab']],
    ['Ctrl+Shift+T', ['Вернуть закрытую вкладку', 'Reopen closed tab']],
    ['Ctrl+Tab', ['Следующая вкладка', 'Next tab']],
    ['Ctrl+Shift+Tab', ['Предыдущая вкладка', 'Previous tab']],
    ['Ctrl+L', ['Перейти к адресной строке', 'Focus address field']],
    ['Ctrl+R / F5', ['Обновить страницу', 'Reload page']],
    ['Ctrl+F', ['Найти на странице', 'Find on page']],
    ['Ctrl+G', ['Следующее совпадение', 'Find next']],
    ['Ctrl+D', ['Добавить закладку', 'Add bookmark']],
    ['Ctrl+Shift+D', ['Добавить в список для чтения', 'Add to Reading List']],
    ['Ctrl+Shift+B', ['Строка избранного', 'Favorites Bar']],
    ['Ctrl+Shift+L', ['Боковая панель', 'Sidebar']],
    ['Ctrl+Shift+\\', ['Обзор всех вкладок', 'Tab overview']],
    ['Ctrl++ / Ctrl+−', ['Масштаб страницы', 'Zoom in / out']],
    ['Ctrl+0', ['Фактический размер', 'Actual size']],
    ['Alt+← / Alt+→', ['Назад / Вперёд', 'Back / Forward']],
    ['F11', ['Полноэкранный режим', 'Full screen']],
    ['F12', ['Веб-инспектор', 'Web Inspector']],
    ['Alt', ['Показать строку меню', 'Reveal the menu bar']],
    ['Ctrl+Shift+N', ['Новое приватное окно', 'New Private window']],
    ['Ctrl+,', ['Настройки', 'Settings']],
    ['Ctrl+P', ['Печать', 'Print']],
    ['Ctrl+S', ['Сохранить страницу', 'Save page']],
    ['Ctrl+Q', ['Завершить Serengeti', 'Quit Serengeti']],
    ['Esc', ['Остановить загрузку / закрыть', 'Stop loading / close overlay']],
  ];
  const html = rows.map(([keys, label]) => `<div class="shortcut-row"><span>${esc(tr(label[0], label[1]))}</span><span class="shortcut-keys">${esc(keys)}</span></div>`).join('');
  return `<div class="sheet" style="width:min(680px,calc(100vw - 70px))" role="dialog" aria-modal="true">` +
    `<div class="sheet-header"><div><div class="sheet-title">${tr('Сочетания клавиш', 'Keyboard Shortcuts')}</div><div class="sheet-subtitle">${tr('Почти все действия браузера доступны с клавиатуры', 'Almost every browser action is available from the keyboard')}</div></div>` +
    `<button class="sheet-close" type="button" data-ov-action="modal-close" aria-label="${tr('Закрыть', 'Close')}">${icon('close', 12)}</button></div>` +
    `<div class="sheet-body"><div class="shortcuts-grid">${html}</div></div>` +
    `<div class="sheet-footer"><button class="btn primary" type="button" data-ov-action="modal-close">${tr('Готово', 'Done')}</button></div>` +
  `</div>`;
}

export function openAbout(whatsNew = false) {
  openModal({ type: 'about', whatsNew: !!whatsNew }, { focus: false });
}

function renderAbout() {
  const whatsNew = !!activeModal.whatsNew;
  const highlights = whatsNew ? [
    [tr('Темы вкладок и Resume Browsing', 'Tab Topics and Resume Browsing'), tr('Вкладки автоматически собираются в темы, а недавно закрытые подборки возвращаются на стартовую страницу.', 'Tabs are grouped into topics, and recently closed collections come back on the Start Page.')],
    [tr('Вертикальные вкладки', 'Vertical Tabs'), tr('Макет для больших экранов: список вкладок и групп в боковой панели.', 'A layout for larger screens: tabs and groups live in the sidebar.')],
    [tr('Адаптивная тёмная тема', 'Adaptive Dark Mode'), tr('Сайты без тёмной темы аккуратно затемняются по команде из меню страницы.', 'Websites without a dark theme can be darkened from the page menu.')],
    [tr('Уведомления об изменениях', 'Notify Me'), tr('Serengeti следит за страницей и сообщает, когда на ней появляются изменения.', 'Serengeti watches a page and tells you when its content changes.')],
    [tr('Liquid Glass и Отчёт о конфиденциальности', 'Liquid Glass and Privacy Report'), tr('Плавающие стеклянные панели, прозрачность которых регулируется в настройках, и понятная статистика блокировки трекеров.', 'Floating glass controls with adjustable transparency, plus clear tracker-blocking statistics.')],
    [tr('Быстрые заметки', 'Quick Notes'), tr('Заметки к страницам без переключения приложений.', 'Notes attached to pages without switching apps.')],
  ] : [
    [tr('Конфиденциальность', 'Privacy'), tr('Блокировка известных трекеров, отчёт по сайтам и трекерам, приватные окна с отдельной сессией.', 'Known tracker blocking, website and tracker reports, and Private windows with a separate session.')],
    [tr('Профили и группы вкладок', 'Profiles and Tab Groups'), tr('Отдельные данные для разных профилей, группы вкладок, автоматические темы и вертикальные вкладки.', 'Separate data per profile, tab groups, automatic topics and vertical tabs.')],
  ];
  const list = highlights.map(([title, text]) => `<div class="settings-row" style="align-items:flex-start"><div class="settings-row-info"><div class="settings-row-title">${esc(title)}</div><div class="settings-row-sub">${esc(text)}</div></div></div>`).join('');
  return `<div class="sheet" style="width:min(560px,calc(100vw - 70px))" role="dialog" aria-modal="true">` +
    `<div class="sheet-header"><div><div class="sheet-title">${whatsNew ? tr('Что нового в Serengeti', 'What’s New in Serengeti') : tr('О Serengeti', 'About Serengeti')}</div><div class="sheet-subtitle">${tr('Версия', 'Version')} ${esc(state.bootstrap.appVersion)}</div></div>` +
    `<button class="sheet-close" type="button" data-ov-action="modal-close" aria-label="${tr('Закрыть', 'Close')}">${icon('close', 12)}</button></div>` +
    `<div class="sheet-body">` +
      `<div style="display:flex;align-items:center;gap:12px;margin:2px 0 10px"><img src="serengeti://assets/brand/logo.svg" alt="" style="width:52px;height:52px;filter:drop-shadow(0 5px 12px rgba(0,0,0,.22))"><div><div style="font-family:var(--font-display);font-size:19px;font-weight:700;letter-spacing:-.02em">Serengeti</div><div class="sheet-subtitle">${tr('Браузер для Linux', 'A browser for Linux')}</div></div></div>` +
      `<div class="settings-group" style="padding:0 14px">${list}</div>` +
      `<div class="settings-note">${tr('Serengeti — независимый проект. Страницы отображаются движком WebKit.', 'Serengeti is an independent project. Pages are rendered by the WebKit engine.')}</div>` +
    `</div>` +
    `<div class="sheet-footer"><button class="btn" type="button" data-ov-action="open-whats-new">${tr('Что нового', 'What’s New')}</button><span class="spread"></span><button class="btn primary" type="button" data-ov-action="modal-close">${tr('Готово', 'Done')}</button></div>` +
  `</div>`;
}

const PERMISSION_INFO = {
  notifications: ['bell', ['уведомления', 'notifications']],
  geolocation: ['location', ['определение местоположения', 'your location']],
  media: ['camera', ['камеру и микрофон', 'your camera and microphone']],
  'clipboard-read': ['copy', ['буфер обмена', 'your clipboard']],
  midi: ['sliders', ['MIDI-устройства', 'MIDI devices']],
  'display-capture': ['monitor', ['запись экрана', 'your screen']],
  'speaker-selection': ['volume', ['выбор устройств вывода звука', 'speaker selection']],
};

export function openPermissionPrompt(detail) {
  openModal({ type: 'permission', id: detail.id, permission: detail.permission, host: detail.host || '', origin: detail.origin || '', remember: false }, { focus: false });
}

function renderPermission() {
  const m = activeModal;
  const [iconName, what] = PERMISSION_INFO[m.permission] || ['info', [m.permission, m.permission]];
  return `<div class="sheet narrow-sheet permission-sheet" role="dialog" aria-modal="true">` +
    `<div class="sheet-header"><div><div class="sheet-title">${tr('Запрос разрешения', 'Permission Request')}</div><div class="sheet-subtitle">${esc(m.host || m.origin)}</div></div>` +
    `<button class="sheet-close" type="button" data-ov-action="permission-deny" aria-label="${tr('Закрыть', 'Close')}">${icon('close', 12)}</button></div>` +
    `<div class="sheet-body">` +
      `<div class="permission-card"><span class="permission-icon">${icon(iconName, 23)}</span><div>` +
        `<div class="permission-title">${tr(`Разрешить сайту «${esc(m.host || '')}» использовать ${esc(what[0])}?`, `Allow “${esc(m.host || '')}” to use ${esc(what[1])}?`)}</div>` +
        `<div class="permission-text">${tr('Сайт запрашивает доступ к этой возможности браузера. Вы можете изменить решение позже в настройках сайта.', 'The website is requesting access to this browser capability. You can change this later in Website Settings.')}</div>` +
      `</div></div>` +
      `<label class="permission-remember"><input type="checkbox" id="permission-remember"> ${tr('Запомнить для этого сайта', 'Remember for this website')}</label>` +
    `</div>` +
    `<div class="sheet-footer"><button class="btn" type="button" data-ov-action="permission-deny">${tr('Запретить', 'Deny')}</button><button class="btn primary" type="button" data-ov-action="permission-allow">${tr('Разрешить', 'Allow')}</button></div>` +
  `</div>`;
}

export function openPasswordPrompt(detail) {
  openModal({ type: 'password-save', host: detail.host || '', username: detail.username || '', password: detail.password || '', pageUrl: detail.pageUrl || '' }, { focus: false });
}

function renderPasswordPrompt() {
  const m = activeModal;
  return `<div class="sheet narrow-sheet" role="dialog" aria-modal="true">` +
    `<div class="sheet-header"><div><div class="sheet-title">${tr('Сохранить пароль?', 'Save Password?')}</div><div class="sheet-subtitle">${esc(m.host)}</div></div>` +
    `<button class="sheet-close" type="button" data-ov-action="password-save-dismiss" aria-label="${tr('Закрыть', 'Close')}">${icon('close', 12)}</button></div>` +
    `<div class="sheet-body">` +
      `<div class="permission-card"><span class="password-save-icon">${icon('key', 21)}</span><div>` +
        `<div class="permission-title">${tr(`Сохранить пароль для «${esc(m.host)}» в Serengeti?`, `Save the password for “${esc(m.host)}” in Serengeti?`)}</div>` +
        `<div class="permission-text">${tr('Пароль будет зашифрован средствами системы и автоматически подставляться при следующем входе.', 'The password is encrypted with your system keychain and filled automatically next time you sign in.')}</div>` +
      `</div></div>` +
      `<div class="password-prompt-grid">` +
        `<div class="field"><label class="field-label" for="pw-save-user">${tr('Логин', 'Username')}</label><input class="text-input" id="pw-save-user" type="text" value="${esc(m.username || '')}" autocomplete="off"></div>` +
        `<div class="field"><label class="field-label" for="pw-save-pass">${tr('Пароль', 'Password')}</label><input class="text-input" id="pw-save-pass" type="password" value="${esc(m.password || '')}" autocomplete="off"></div>` +
      `</div>` +
    `</div>` +
    `<div class="sheet-footer"><button class="btn" type="button" data-ov-action="password-save-dismiss">${tr('Не сейчас', 'Not Now')}</button><button class="btn primary" type="button" data-ov-action="password-save-confirm">${tr('Сохранить пароль', 'Save Password')}</button></div>` +
  `</div>`;
}

// ---------------------------------------------------------------------------
// Settings application & modal event handling
// ---------------------------------------------------------------------------

function parseSettingValue(key, rawValue) {
  if (rawValue === 'true') return true;
  if (rawValue === 'false') return false;
  if (key === 'liquidGlass' || key === 'readerFontSize') return Number(rawValue);
  return rawValue;
}

async function applySetting(key, rawValue) {
  if (!key) return;
  const value = parseSettingValue(key, rawValue);
  let patch;
  if (key.startsWith('startSections.')) {
    const sub = key.split('.')[1];
    state.settings.startSections = Object.assign({}, state.settings.startSections || {}, { [sub]: value });
    patch = { startSections: { [sub]: value } };
  } else {
    const prevLayout = state.settings.tabLayout;
    state.settings[key] = value;
    patch = { [key]: value };
    if (key === 'tabLayout') {
      if (value === 'vertical') {
        state.ui.sidebarOpen = true;
        state.ui.sidebarSection = 'tabs';
      } else if (prevLayout === 'vertical') {
        state.ui.sidebarOpen = false;
      }
    }
    if (key === 'language') setLanguage(value);
  }
  try {
    await api('settings:update', patch);
  } catch (error) {
    showToast(tr('Не удалось сохранить настройку', 'Could not save setting'));
  }
  applyDocumentSettings();
  emit('settings:applied');
  if (key === 'tabLayout') saveSessionSoon();
  if (activeModal && (activeModal.type === 'settings' || activeModal.type === 'start-edit')) {
    renderActiveModal(true);
  }
}

function scheduleRangeSave(key, value) {
  clearTimeout(rangeTimers.get(key));
  rangeTimers.set(key, setTimeout(() => {
    rangeTimers.delete(key);
    api('settings:update', { [key]: value }).catch(() => {});
  }, 140));
}

function onModalInput(event) {
  const target = event.target;
  if (target.matches && target.matches('[data-setting-range]')) {
    const key = target.dataset.settingRange;
    const value = Number(target.value);
    state.settings[key] = value;
    if (key === 'liquidGlass') {
      document.documentElement.style.setProperty('--glass-alpha', Math.max(0.28, Math.min(0.94, 0.18 + value * 0.65)).toFixed(3));
    }
    const label = target.parentElement.querySelector('.settings-range-value');
    if (label) label.textContent = Math.round(value * 100) + '%';
    scheduleRangeSave(key, value);
  }
}

function onModalChange(event) {
  const target = event.target;
  if (target.matches && target.matches('[data-setting-select]')) {
    applySetting(target.dataset.settingSelect, target.value);
  }
}

function onModalKeydown(event) {
  if (event.key !== 'Enter' || event.isComposing) return;
  if (!activeModal) return;
  const target = event.target;
  const inTextarea = target.tagName === 'TEXTAREA';
  if (inTextarea) {
    if (activeModal.type === 'quick-note' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      onModalClick({ target: { closest: () => ({ dataset: { ovAction: 'quick-note-save' } }) }, preventDefault() {}, stopPropagation() {}, _synthetic: true });
    }
    return;
  }
  if (target.tagName === 'SELECT') return;
  if (activeModal.type === 'settings' && target.id === 'rename-group') {
    event.preventDefault();
    const fake = { target: { closest: () => ({ dataset: { ovAction: 'rename-group-save' } }) }, preventDefault() {}, stopPropagation() {} };
    onModalClick(fake);
    return;
  }
  const map = { 'quick-note': 'quick-note-save', bookmark: 'bookmark-save', favorite: 'favorite-save', group: 'group-save', monitor: 'monitor-add' };
  if (map[activeModal.type] && (target.tagName === 'INPUT')) {
    event.preventDefault();
    const fake = { target: { closest: () => ({ dataset: { ovAction: map[activeModal.type] } }) }, preventDefault() {}, stopPropagation() {} };
    onModalClick(fake);
  }
}

async function onModalClick(event) {
  const target = event.target.closest('[data-ov-action]');
  if (!target) {
    if (event.target === modalLayer && activeModal) {
      const type = activeModal.type;
      if (type !== 'permission' && type !== 'password-save' && type !== 'quick-note' && type !== 'bookmark' && type !== 'favorite') closeModalWithReturn();
    }
    return;
  }
  const action = target.dataset.ovAction;
  const run = async () => {
    switch (action) {
      case 'modal-close': closeModalWithReturn(); break;
      case 'settings-nav': {
        activeModal.panel = target.dataset.panel || 'general';
        activeModal.revealed = {};
        activeModal.renamingGroupId = null;
        renderActiveModal(false);
        if (activeModal.panel === 'passwords') ensurePasswordsLoaded();
        break;
      }
      case 'set-setting':
        await applySetting(target.dataset.key, target.dataset.value);
        break;
      case 'set-tab-layout':
        await applySetting('tabLayout', target.dataset.layout);
        break;
      case 'open-start-edit':
        closeModal();
        openStartEditor('background');
        break;
      case 'open-privacy-report':
        closeModal();
        openPrivacyReport('sites');
        break;
      case 'open-clear-data':
        closeModal();
        openClearDataDialog();
        break;
      case 'privacy-tab':
        activeModal.tab = target.dataset.tab === 'trackers' ? 'trackers' : 'sites';
        renderActiveModal(true);
        break;
      case 'privacy-clear': {
        try {
          const res = await api('privacy:clear');
          if (res && res.privacy) state.data.privacy = res.privacy;
        } catch (_) { /* ignore */ }
        renderActiveModal(true);
        showToast(tr('Отчёт о конфиденциальности очищен', 'Privacy Report cleared'), 'shield-check');
        break;
      }
      case 'start-tab':
        activeModal.tab = target.dataset.tab || 'background';
        renderActiveModal(false);
        break;
      case 'start-set-background':
        await applySetting('startBackground', target.dataset.id);
        break;
      case 'start-choose-background': {
        const res = await api('background:choose');
        if (!res || res.canceled || !res.url) {
          if (res && res.error) showToast(tr('Не удалось выбрать изображение', 'Could not use this image'));
          break;
        }
        state.settings.startBackground = 'custom';
        state.settings.startBackgroundCustom = res.url;
        try {
          await api('settings:update', { startBackground: 'custom', startBackgroundCustom: res.url });
        } catch (_) {
          showToast(tr('Не удалось сохранить обои', 'Could not save the wallpaper'));
        }
        applyDocumentSettings();
        emit('settings:applied');
        if (activeModal && activeModal.type === 'start-edit') renderActiveModal(true);
        showToast(tr('Свои обои установлены', 'Custom wallpaper applied'), 'check');
        break;
      }
      case 'start-remove-favorite': {
        const id = target.dataset.id;
        try { await api('favorites:remove', id); } catch (_) { /* ignore */ }
        state.data.favorites = (state.data.favorites || []).filter((f) => f.id !== id);
        renderActiveModal(true);
        break;
      }
      case 'start-add-favorite': {
        const title = (modalLayer.querySelector('#fav-title')?.value || '').trim();
        const url = (modalLayer.querySelector('#fav-url')?.value || '').trim();
        if (!url) { showToast(tr('Введите адрес сайта', 'Enter a website address')); break; }
        try {
          const item = await api('favorites:add', { title, url });
          if (item) {
            state.data.favorites = state.data.favorites || [];
            if (!state.data.favorites.some((f) => f.id === item.id)) state.data.favorites.push(item);
          }
          renderActiveModal(true);
          const urlInput = modalLayer.querySelector('#fav-url');
          if (urlInput) urlInput.focus();
        } catch (error) {
          showToast(tr('Не удалось добавить сайт', 'Could not add website'));
        }
        break;
      }
      case 'start-remove-reading': {
        const id = target.dataset.id;
        try { await api('reading:remove', id); } catch (_) { /* ignore */ }
        state.data.readingList = (state.data.readingList || []).filter((r) => r.id !== id);
        renderActiveModal(true);
        break;
      }
      case 'quick-note-save': {
        const title = (modalLayer.querySelector('#note-title')?.value || '').trim();
        const text = modalLayer.querySelector('#note-text')?.value || '';
        if (!text.trim() && !title.trim()) { showToast(tr('Заметка пустая', 'The note is empty')); break; }
        try {
          await api('notes:save', { id: activeModal.noteId || undefined, title, text, url: activeModal.url || '' });
          closeModal();
          showToast(tr('Заметка сохранена', 'Note saved'), 'note');
        } catch (_) { showToast(tr('Не удалось сохранить заметку', 'Could not save note')); }
        break;
      }
      case 'quick-note-delete': {
        if (activeModal.noteId) {
          try { await api('notes:remove', activeModal.noteId); } catch (_) { /* ignore */ }
          state.data.notes = (state.data.notes || []).filter((n) => n.id !== activeModal.noteId);
        }
        closeModal();
        showToast(tr('Заметка удалена', 'Note deleted'), 'trash');
        break;
      }
      case 'monitor-add': {
        const url = (modalLayer.querySelector('#mon-url')?.value || '').trim();
        const label = (modalLayer.querySelector('#mon-label')?.value || '').trim();
        const query = (modalLayer.querySelector('#mon-query')?.value || '').trim();
        const frequency = modalLayer.querySelector('#mon-freq')?.value || 'daily';
        const tab = activeTab();
        if (!url) { showToast(tr('Введите адрес страницы', 'Enter a page address')); break; }
        try {
          const item = await api('monitors:add', { url, label, query, frequency, pageTitle: tab ? tab.title : '' });
          state.data.monitors = state.data.monitors || [];
          if (item) state.data.monitors.unshift(item);
          closeModal();
          showToast(tr('Serengeti будет следить за страницей и сообщит об изменениях', 'Serengeti will watch the page and notify you about changes'), 'bell');
        } catch (error) {
          showToast(tr('Не удалось добавить отслеживание. Проверьте адрес.', 'Could not watch this page. Check the address.'));
        }
        break;
      }
      case 'monitor-remove': {
        const id = target.dataset.id;
        try { await api('monitors:remove', id); } catch (_) { /* ignore */ }
        state.data.monitors = (state.data.monitors || []).filter((m) => m.id !== id);
        renderActiveModal(true);
        break;
      }
      case 'monitor-check': {
        const id = target.dataset.id;
        showToast(tr('Проверяем страницу…', 'Checking the page…'), 'reload');
        try {
          const res = await api('monitors:check', id);
          if (res && res.monitors) state.data.monitors = res.monitors;
          showToast(tr('Проверка завершена', 'Check complete'), 'check');
        } catch (_) { showToast(tr('Не удалось проверить страницу', 'Could not check the page')); }
        if (activeModal && activeModal.type === 'monitor') renderActiveModal(true);
        break;
      }
      case 'clear-data-confirm': {
        const range = modalLayer.querySelector('#clear-range')?.value || 'all';
        const history = !!modalLayer.querySelector('#clear-history')?.checked;
        const cookies = !!modalLayer.querySelector('#clear-cookies')?.checked;
        const cache = !!modalLayer.querySelector('#clear-cache')?.checked;
        if (!history && !cookies && !cache) { showToast(tr('Выберите, что очистить', 'Choose what to clear')); break; }
        try {
          await api('data:clear', { range, history, cookies, cache, storages: cookies });
          if (history && range === 'all') state.data.history = [];
          closeModal();
          showToast(tr('Данные очищены', 'Data cleared'), 'check');
        } catch (_) { showToast(tr('Не удалось очистить данные', 'Could not clear data')); }
        break;
      }
      case 'favorite-save': {
        const title = (modalLayer.querySelector('#fav-dialog-title')?.value || '').trim();
        const url = (modalLayer.querySelector('#fav-dialog-url')?.value || '').trim();
        if (!url) { showToast(tr('Введите URL адрес сайта', 'Enter a website URL')); break; }
        const editingId = activeModal && activeModal.id;
        try {
          if (editingId) {
            const item = await api('favorites:update', { id: editingId, title, url });
            if (!item) { closeModal(); break; }
            state.data.favorites = (state.data.favorites || []).map((f) => f.id === item.id ? item : f);
          } else {
            const item = await api('favorites:add', { title, url });
            if (!item) { closeModal(); break; }
            state.data.favorites = state.data.favorites || [];
            if (!state.data.favorites.some((f) => f.id === item.id || f.url === item.url)) {
              state.data.favorites.push(item);
            } else {
              const idx = state.data.favorites.findIndex((f) => f.id === item.id || f.url === item.url);
              if (idx >= 0) state.data.favorites[idx] = item;
            }
          }
          closeModal();
          refreshChrome();
          emit('state:refreshed');
          showToast(editingId ? tr('Избранное обновлено', 'Favorite updated') : tr('Добавлено в избранное', 'Added to Favorites'), 'star-filled');
        } catch (_) {
          showToast(editingId ? tr('Не удалось изменить избранное', 'Could not update Favorite') : tr('Не удалось добавить в избранное', 'Could not add to Favorites'));
        }
        break;
      }
      case 'bookmark-save': {
        const title = (modalLayer.querySelector('#bm-title')?.value || '').trim();
        const url = (modalLayer.querySelector('#bm-url')?.value || '').trim();
        const folder = (modalLayer.querySelector('#bm-folder')?.value || '').trim();
        if (!url) { showToast(tr('Введите адрес', 'Enter an address')); break; }
        try {
          if (activeModal.id) await api('bookmarks:update', { id: activeModal.id, title, url, folder });
          else await api('bookmarks:add', { title, url, folder });
          closeModal();
          showToast(tr('Закладка сохранена', 'Bookmark saved'), 'bookmark');
        } catch (error) { showToast(tr('Не удалось сохранить закладку', 'Could not save bookmark')); }
        break;
      }
      case 'bookmark-delete': {
        if (activeModal.id) {
          try { await api('bookmarks:remove', activeModal.id); } catch (_) { /* ignore */ }
          state.data.bookmarks = (state.data.bookmarks || []).filter((b) => b.id !== activeModal.id);
        }
        closeModal();
        showToast(tr('Закладка удалена', 'Bookmark deleted'), 'trash');
        break;
      }
      case 'group-color': {
        activeModal.color = target.dataset.color;
        $$('.group-color-dot', modalLayer).forEach((dot) => dot.classList.toggle('active', dot.dataset.color === activeModal.color));
        break;
      }
      case 'group-save': {
        const name = (modalLayer.querySelector('#group-name')?.value || '').trim();
        const checked = $$('input[name="group-tab"]:checked', modalLayer).map((el) => el.value);
        if (!name) { showToast(tr('Введите название группы', 'Enter a group name')); break; }
        if (!checked.length) { showToast(tr('Выберите хотя бы одну вкладку', 'Select at least one tab')); break; }
        const id = activeModal.editGroupId || core.uid('grp');
        state.groups = (state.groups || []).filter((g) => g.id !== id);
        for (const group of state.groups) group.tabIds = group.tabIds.filter((tid) => !checked.includes(tid));
        state.groups = state.groups.filter((g) => g.tabIds.length > 0);
        state.groups.push({ id, name, color: activeModal.color || '#0a84ff', tabIds: checked, order: state.groups.length });
        for (const tab of state.tabs) {
          if (checked.includes(tab.id)) tab.groupId = id;
          else if (tab.groupId === id) tab.groupId = null;
        }
        state.ui.tabStripFilter = 'all';
        try { await api('groups:save', state.groups); } catch (_) { /* ignore */ }
        closeModalWithReturn();
        emit('tabs:updated', { reason: 'groups' });
        emit('chrome:refresh');
        showToast(tr('Группа вкладок сохранена', 'Tab Group saved'), 'tabs');
        break;
      }
      case 'add-group':
        openGroupDialog(null, null, { returnTo: 'settings-tabs' });
        break;
      case 'rename-group':
        activeModal.renamingGroupId = target.dataset.id;
        activeModal.confirmDeleteId = null;
        renderActiveModal(true);
        {
          const input = modalLayer.querySelector('#rename-group');
          if (input) { input.focus(); input.select(); }
        }
        break;
      case 'rename-group-cancel':
        activeModal.renamingGroupId = null;
        renderActiveModal(true);
        break;
      case 'rename-group-save': {
        const id = activeModal.renamingGroupId || target.dataset.id;
        const input = modalLayer.querySelector('#rename-group');
        const name = (input?.value || '').trim();
        if (!name) {
          showToast(tr('Введите название группы', 'Enter a group name'));
          input?.focus();
          break;
        }
        const group = (state.groups || []).find((g) => g.id === id);
        if (!group) {
          activeModal.renamingGroupId = null;
          renderActiveModal(true);
          break;
        }
        group.name = name;
        try { await api('groups:save', state.groups || []); } catch (_) { /* ignore */ }
        activeModal.renamingGroupId = null;
        emit('tabs:updated', { reason: 'groups' });
        emit('chrome:refresh');
        renderActiveModal(true);
        showToast(tr('Группа переименована', 'Tab Group renamed'), 'tabs');
        break;
      }
      case 'delete-group': {
        const id = target.dataset.id;
        state.groups = (state.groups || []).filter((g) => g.id !== id);
        for (const tab of state.tabs) if (tab.groupId === id) tab.groupId = null;
        try { await api('groups:save', state.groups); } catch (_) { /* ignore */ }
        emit('tabs:updated', { reason: 'groups' });
        renderActiveModal(true);
        showToast(tr('Группа вкладок удалена', 'Tab Group deleted'), 'trash');
        break;
      }
      case 'profile-color': {
        activeModal.newProfileColor = target.dataset.color || '#5e5ce6';
        $$('.group-color-dot', modalLayer).forEach((dot) => {
          if (dot.dataset.ovAction === 'profile-color') dot.classList.toggle('active', dot.dataset.color === activeModal.newProfileColor);
        });
        break;
      }
      case 'profile-create': {
        const nameInput = modalLayer.querySelector('#new-profile-name');
        const name = (nameInput?.value || '').trim();
        if (!name) { showToast(tr('Введите название профиля', 'Enter a profile name')); nameInput?.focus(); break; }
        try {
          const profile = await api('profile:create', { name, color: activeModal.newProfileColor || '#5e5ce6' });
          if (profile) {
            state.profiles = state.profiles || [];
            if (!state.profiles.some((p) => p.id === profile.id)) state.profiles.push(profile);
          }
          renderActiveModal(true);
          showToast(tr('Профиль создан. Переключиться на него можно в этом же списке.', 'Profile created. You can switch to it from this list.'), 'person');
        } catch (_) { showToast(tr('Не удалось создать профиль', 'Could not create profile')); }
        break;
      }
      case 'profile-switch': {
        const id = target.dataset.id;
        if (!id || id === state.profileId) break;
        closeModal();
        try { await api('profile:switch', id); } catch (_) { showToast(tr('Не удалось переключить профиль', 'Could not switch profile')); }
        break;
      }
      case 'profile-delete':
        activeModal.confirmDeleteId = target.dataset.id;
        renderActiveModal(true);
        break;
      case 'profile-delete-cancel':
        activeModal.confirmDeleteId = null;
        renderActiveModal(true);
        break;
      case 'profile-delete-confirm': {
        const id = target.dataset.id;
        activeModal.confirmDeleteId = null;
        if (!id || id === 'personal') break;
        try {
          const res = await api('profile:delete', id);
          if (res && res.ok) {
            state.profiles = (state.profiles || []).filter((p) => p.id !== id);
            renderActiveModal(true);
            showToast(tr('Профиль удалён', 'Profile deleted'), 'trash');
          }
        } catch (_) { showToast(tr('Не удалось удалить профиль', 'Could not delete profile')); }
        break;
      }
      case 'password-add': {
        const site = (modalLayer.querySelector('#pw-site')?.value || '').trim();
        const username = (modalLayer.querySelector('#pw-user')?.value || '').trim();
        const password = modalLayer.querySelector('#pw-pass')?.value || '';
        if (!site || !password) { showToast(tr('Укажите сайт и пароль', 'Enter a website and password')); break; }
        try {
          await api('passwords:add', { site, username, password });
          await ensurePasswordsLoaded();
          showToast(tr('Пароль сохранён', 'Password saved'), 'key');
        } catch (_) { showToast(tr('Не удалось сохранить пароль', 'Could not save password')); }
        break;
      }
      case 'password-reveal': {
        const id = target.dataset.id;
        if (activeModal.revealed && activeModal.revealed[id]) {
          delete activeModal.revealed[id];
          renderActiveModal(true);
        } else {
          try {
            const res = await api('passwords:reveal', id);
            activeModal.revealed = activeModal.revealed || {};
            activeModal.revealed[id] = res.password || '';
            renderActiveModal(true);
          } catch (_) { /* ignore */ }
        }
        break;
      }
      case 'password-copy': {
        const id = target.dataset.id;
        try {
          const res = await api('passwords:reveal', id);
          await api('clipboard:write', res.password || '');
          showToast(tr('Пароль скопирован', 'Password copied'), 'copy');
        } catch (_) { /* ignore */ }
        break;
      }
      case 'password-delete': {
        const id = target.dataset.id;
        try { await api('passwords:remove', id); } catch (_) { /* ignore */ }
        state.ui.passwordsCache = (state.ui.passwordsCache || []).filter((p) => p.id !== id);
        if (activeModal.revealed) delete activeModal.revealed[id];
        renderActiveModal(true);
        break;
      }
      case 'site-reset': {
        const host = target.dataset.host;
        const existing = (state.data.siteSettings || {})[host] || {};
        const permissions = {};
        for (const key of Object.keys(existing.permissions || {})) permissions[key] = null;
        try {
          await api('site:settings', { host, permissions, zoom: 1, adaptiveDarkMode: null });
          state.data.siteSettings[host] = { permissions: {}, zoom: 1, adaptiveDarkMode: null };
          renderActiveModal(true);
          showToast(tr('Настройки сайта сброшены', 'Website settings reset'), 'check');
        } catch (_) { /* ignore */ }
        break;
      }
      case 'shell-devtools':
        api('window:control', 'devtools').catch(() => {});
        break;
      case 'clear-cache':
        try {
          await api('data:clear', { cache: true, cookies: false, history: false, storages: false });
          showToast(tr('Кэш очищен', 'Caches emptied'), 'check');
        } catch (_) { showToast(tr('Не удалось очистить кэш', 'Could not empty caches')); }
        break;
      case 'reset-settings': {
        state.settings = Object.assign({}, state.settings, SETTING_DEFAULTS, { startSections: { favorites: true, reading: true, privacy: true, resume: true } });
        state.ui.sidebarOpen = false;
        state.ui.sidebarSection = 'tabs';
        applyDocumentSettings();
        try { await api('settings:update', Object.assign({}, SETTING_DEFAULTS, { startSections: { favorites: true, reading: true, privacy: true, resume: true } })); } catch (_) { /* ignore */ }
        emit('settings:applied');
        renderActiveModal(true);
        showToast(tr('Настройки сброшены', 'Settings reset'), 'check');
        break;
      }
      case 'open-shortcuts':
        openShortcuts();
        break;
      case 'open-whats-new':
        openAbout(true);
        break;
      case 'permission-allow':
      case 'permission-deny': {
        const remember = !!modalLayer.querySelector('#permission-remember')?.checked;
        const allow = action === 'permission-allow';
        const payload = { id: activeModal.id, allow, remember, host: activeModal.host };
        closeModal();
        try { await api('permission:respond', payload); } catch (_) { /* ignore */ }
        break;
      }
      case 'password-save-confirm': {
        const username = (modalLayer.querySelector('#pw-save-user')?.value || '').trim();
        const password = modalLayer.querySelector('#pw-save-pass')?.value || '';
        const host = activeModal.host;
        closeModal();
        if (!host || !password) break;
        try {
          await api('passwords:add', { site: host, username, password });
          state.ui.passwordsCache = null;
          showToast(tr('Пароль сохранён', 'Password saved'), 'key');
        } catch (_) { showToast(tr('Не удалось сохранить пароль', 'Could not save password')); }
        break;
      }
      case 'password-save-dismiss':
        closeModal();
        break;
      default:
        break;
    }
  };
  try {
    await run();
  } catch (error) {
    console.error('[modal] action failed:', action, error);
    showToast(tr('Что-то пошло не так. Попробуйте ещё раз.', 'Something went wrong. Please try again.'));
  }
}


