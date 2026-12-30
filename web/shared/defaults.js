(function (root, factory) {
  if (typeof module === 'object' && module.exports) {
    module.exports = factory();
  } else {
    root.SerengetiDefaults = factory();
  }
})(typeof globalThis !== 'undefined' ? globalThis : this, function () {
  'use strict';

  const START_URL = 'serengeti://start/';

  const DEFAULT_SETTINGS = {
    language: 'ru',
    theme: 'auto', // auto | light | dark
    liquidGlass: 0.72, // 0.35 (ultra clear) .. 1 (tinted)
    tabLayout: 'compact', // compact | separate | vertical
    showFavoritesBar: false,
    autoTopics: true,
    restoreSession: true,
    searchEngine: 'google',
    homepage: 'start',
    adaptiveDarkMode: false,
    blockTrackers: true,
    blockPopups: true,
    showStatusBar: true,
    askDownloadLocation: false,
    showMenuBar: false,
    startBackground: 'none',
    startBackgroundCustom: '',
    startSections: {
      favorites: true,
      reading: true,
      privacy: true,
      resume: true,
    },
    readerTheme: 'auto',
    readerFontSize: 18,
    autofillPasswords: true,
    quickNoteEnabled: true,
    showFullUrl: false,
    alwaysShowTabBar: false,
    showSidebar: false,
    sidebarSection: 'tabs',
    zoomLevels: {},
    siteSettings: {},
  };

  const BACKGROUNDS = [
    { id: 'none', name: 'Без обоев', kind: 'solid' },
    { id: 'wallpaper-1', name: 'Бабочка', file: '1.jpg' },
    { id: 'wallpaper-2', name: 'Облака', file: '2.jpg' },
    { id: 'wallpaper-3', name: 'Волны', file: '3.jpg' },
    { id: 'wallpaper-4', name: 'Бриз', file: '4.jpg' },
    { id: 'wallpaper-5', name: 'Сумерки', file: '5.jpg' },
    { id: 'wallpaper-6', name: 'Закат', file: '6.jpg' },
    { id: 'wallpaper-7', name: 'Апельсин', file: '7.jpg' },
    { id: 'wallpaper-8', name: 'Лайм', file: '8.jpg' },
    { id: 'wallpaper-9', name: 'Лазурь', file: '9.jpg' },
  ];

  function defaultFavorites() {
    return [
      { id: 'fav_wikipedia', title: 'Википедия', url: 'https://www.wikipedia.org/', color: '#f5f5f7', textColor: '#1d1d1f', glyph: 'W', favicon: true },
      { id: 'fav_youtube', title: 'YouTube', url: 'https://www.youtube.com/', color: '#ff2d55', textColor: '#ffffff', glyph: '▶', favicon: true },
      { id: 'fav_github', title: 'GitHub', url: 'https://github.com/', color: '#24292f', textColor: '#ffffff', glyph: 'GH', favicon: true },
      { id: 'fav_reddit', title: 'Reddit', url: 'https://www.reddit.com/', color: '#ff4500', textColor: '#ffffff', glyph: 'R', favicon: true },
      { id: 'fav_habr', title: 'Хабр', url: 'https://habr.com/ru/', color: '#2f6fb3', textColor: '#ffffff', glyph: 'H', favicon: true },
      { id: 'fav_x', title: 'X', url: 'https://x.com/', color: '#0b0b0c', textColor: '#ffffff', glyph: 'X', favicon: true },
      { id: 'fav_figma', title: 'Figma', url: 'https://www.figma.com/', color: '#a259ff', textColor: '#ffffff', glyph: 'F', favicon: true },
      { id: 'fav_notion', title: 'Notion', url: 'https://www.notion.so/', color: '#f7f6f3', textColor: '#1d1d1f', glyph: 'N', favicon: true },
    ];
  }

  function defaultReadingList() {
    const now = Date.now();
    return [
      {
        id: 'read_web_standards',
        title: 'Веб-стандарты — MDN',
        url: 'https://developer.mozilla.org/ru/docs/Web',
        excerpt: 'Справочник по HTML, CSS и JavaScript для современных сайтов.',
        domain: 'developer.mozilla.org',
        color: '#0a84ff',
        glyph: 'M',
        addedAt: now - 1000 * 60 * 42,
        read: false,
      },
      {
        id: 'read_browser',
        title: 'Браузер — Википедия',
        url: 'https://ru.wikipedia.org/wiki/Браузер',
        excerpt: 'Как появились веб-браузеры и как они работают.',
        domain: 'ru.wikipedia.org',
        color: '#3b82f6',
        glyph: 'Б',
        addedAt: now - 1000 * 60 * 60 * 5,
        read: false,
      },
      {
        id: 'read_privacy',
        title: 'Конфиденциальность — Википедия',
        url: 'https://ru.wikipedia.org/wiki/Конфиденциальность',
        excerpt: 'Что такое приватность в интернете и как защитить свои данные.',
        domain: 'ru.wikipedia.org',
        color: '#14b8a6',
        glyph: 'К',
        addedAt: now - 1000 * 60 * 60 * 26,
        read: false,
      },
      {
        id: 'read_webkit',
        title: 'WebKit — Википедия',
        url: 'https://ru.wikipedia.org/wiki/WebKit',
        excerpt: 'Открытый браузерный движок для современных веб-страниц.',
        domain: 'ru.wikipedia.org',
        color: '#f97316',
        glyph: 'W',
        addedAt: now - 1000 * 60 * 60 * 49,
        read: false,
      },
    ];
  }

  function defaultProfileData() {
    return {
      favorites: defaultFavorites(),
      bookmarks: [],
      history: [],
      readingList: defaultReadingList(),
      closedTabs: [],
      downloads: [],
      groups: [],
      monitors: [],
      notes: [],
      passwords: [],
      privacy: { total: 0, byDomain: {}, byDay: {}, bySite: {} },
      siteSettings: {},
      session: null,
      recentTopics: [],
    };
  }

  function defaultProfiles() {
    return [
      { id: 'personal', name: 'Личный', color: '#0a84ff', icon: 'person' },
      { id: 'work', name: 'Работа', color: '#5e5ce6', icon: 'briefcase' },
    ];
  }

  function createDefaultStore() {
    const profiles = defaultProfiles();
    return {
      version: 2,
      settings: Object.assign({}, DEFAULT_SETTINGS, { startSections: Object.assign({}, DEFAULT_SETTINGS.startSections) }),
      activeProfile: 'personal',
      profiles,
      data: {
        personal: defaultProfileData(),
        work: defaultProfileData(),
      },
    };
  }

  return {
    START_URL,
    DEFAULT_SETTINGS,
    BACKGROUNDS,
    defaultFavorites,
    defaultReadingList,
    defaultProfileData,
    defaultProfiles,
    createDefaultStore,
  };
});
