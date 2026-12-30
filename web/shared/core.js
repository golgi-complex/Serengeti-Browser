/*
 * Serengeti shared core — pure functions used by the main process, renderer and tests.
 * UMD wrapper: `require()` in Node/Electron main, `window.SerengetiCore` in pages.
 */
(function (root, factory) {
  if (typeof module === 'object' && module.exports) {
    module.exports = factory();
  } else {
    root.SerengetiCore = factory();
  }
})(typeof globalThis !== 'undefined' ? globalThis : this, function () {
  'use strict';

  const INTERNAL_PREFIX = 'serengeti://';

  const SEARCH_ENGINES = {
    google: {
      name: 'Google',
      searchUrl: 'https://www.google.com/search?q=%s',
      suggestUrl: 'https://suggestqueries.google.com/complete/search?client=firefox&hl=ru&q=%s',
      parseSuggest: (data) => (Array.isArray(data) && Array.isArray(data[1]) ? data[1] : []),
    },
    duckduckgo: {
      name: 'DuckDuckGo',
      searchUrl: 'https://duckduckgo.com/?q=%s',
      suggestUrl: 'https://duckduckgo.com/ac/?type=list&q=%s',
      parseSuggest: (data) => (Array.isArray(data) ? data.map((item) => (typeof item === 'string' ? item : item && item.phrase)).filter(Boolean) : []),
    },
    bing: {
      name: 'Bing',
      searchUrl: 'https://www.bing.com/search?q=%s',
      suggestUrl: 'https://api.bing.com/osjson.aspx?query=%s',
      parseSuggest: (data) => (Array.isArray(data) && Array.isArray(data[1]) ? data[1] : []),
    },
    yandex: {
      name: 'Яндекс',
      searchUrl: 'https://yandex.ru/search/?text=%s',
      suggestUrl: 'https://suggest.yandex.ru/suggest-ff.cgi?srv=serengeti&part=%s',
      parseSuggest: (data) => (Array.isArray(data) && Array.isArray(data[1]) ? data[1] : []),
    },
    startpage: {
      name: 'Startpage',
      searchUrl: 'https://www.startpage.com/sp/search?query=%s',
      suggestUrl: '',
    },
    brave: {
      name: 'Brave Search',
      searchUrl: 'https://search.brave.com/search?q=%s',
      suggestUrl: '',
    },
    ecosia: {
      name: 'Ecosia',
      searchUrl: 'https://www.ecosia.org/search?q=%s',
      suggestUrl: '',
    },
  };

  const TOPIC_LABELS = {
    work: { ru: 'Работа', en: 'Work', color: '#0a84ff', icon: 'briefcase' },
    tech: { ru: 'Технологии', en: 'Technology', color: '#5e5ce6', icon: 'cpu' },
    media: { ru: 'Развлечения', en: 'Entertainment', color: '#ff375f', icon: 'play' },
    learning: { ru: 'Обучение', en: 'Learning', color: '#30b0c7', icon: 'book' },
    news: { ru: 'Новости', en: 'News', color: '#ff9f0a', icon: 'newspaper' },
    shopping: { ru: 'Покупки', en: 'Shopping', color: '#bf5af2', icon: 'bag' },
    travel: { ru: 'Путешествия', en: 'Travel', color: '#32d74b', icon: 'map' },
    social: { ru: 'Общение', en: 'Social', color: '#64d2ff', icon: 'chat' },
    finance: { ru: 'Финансы', en: 'Finance', color: '#30d158', icon: 'wallet' },
    health: { ru: 'Здоровье', en: 'Health', color: '#ff453a', icon: 'heart' },
    other: { ru: 'Другое', en: 'Other', color: '#8e8e93', icon: 'globe' },
  };

  const HOST_TOPICS = [
    ['mail.google.com', 'work'], ['docs.google.com', 'work'], ['drive.google.com', 'work'],
    ['sheets.google.com', 'work'], ['slides.google.com', 'work'], ['calendar.google.com', 'work'],
    ['figma.com', 'work'], ['notion.so', 'work'], ['notion.site', 'work'], ['slack.com', 'work'],
    ['trello.com', 'work'], ['asana.com', 'work'], ['jira.com', 'work'], ['atlassian.net', 'work'],
    ['miro.com', 'work'], ['linear.app', 'work'], ['zoom.us', 'work'], ['teams.microsoft.com', 'work'],
    ['outlook.com', 'work'], ['hh.ru', 'work'], ['linkedin.com', 'work'],
    ['github.com', 'tech'], ['gitlab.com', 'tech'], ['stackoverflow.com', 'tech'], ['stackexchange.com', 'tech'],
    ['habr.com', 'tech'], ['npmjs.com', 'tech'], ['crates.io', 'tech'],
    ['developer.mozilla.org', 'tech'], ['webkit.org', 'tech'], ['electronjs.org', 'tech'], ['electron.build', 'tech'],
    ['youtube.com', 'media'], ['youtu.be', 'media'], ['netflix.com', 'media'], ['twitch.tv', 'media'],
    ['spotify.com', 'media'], ['kinopoisk.ru', 'media'], ['steampowered.com', 'media'],
    ['store.steampowered.com', 'media'], ['soundcloud.com', 'media'],
    ['wikipedia.org', 'learning'], ['coursera.org', 'learning'], ['khanacademy.org', 'learning'],
    ['duolingo.com', 'learning'], ['stepik.org', 'learning'], ['arxiv.org', 'learning'], ['scholar.google.com', 'learning'],
    ['rbc.ru', 'news'], ['lenta.ru', 'news'], ['bbc.com', 'news'], ['bbc.co.uk', 'news'], ['cnn.com', 'news'],
    ['reuters.com', 'news'], ['meduza.io', 'news'], ['kommersant.ru', 'news'], ['vedomosti.ru', 'news'],
    ['ria.ru', 'news'], ['tass.ru', 'news'], ['theverge.com', 'news'], ['techcrunch.com', 'news'],
    ['ozon.ru', 'shopping'], ['wildberries.ru', 'shopping'], ['amazon.com', 'shopping'], ['ebay.com', 'shopping'],
    ['aliexpress.com', 'shopping'], ['market.yandex.ru', 'shopping'], ['avito.ru', 'shopping'], ['dns-shop.ru', 'shopping'],
    ['booking.com', 'travel'], ['airbnb.com', 'travel'], ['tripadvisor.com', 'travel'], ['aviasales.ru', 'travel'],
    ['rzd.ru', 'travel'], ['tutu.ru', 'travel'], ['yandex.ru/travel', 'travel'], ['trip.com', 'travel'],
    ['vk.com', 'social'], ['reddit.com', 'social'], ['x.com', 'social'], ['twitter.com', 'social'],
    ['instagram.com', 'social'], ['facebook.com', 'social'], ['t.me', 'social'], ['telegram.org', 'social'],
    ['tiktok.com', 'social'], ['pinterest.com', 'social'], ['threads.net', 'social'], ['whatsapp.com', 'social'],
    ['sberbank.ru', 'finance'], ['online.sberbank.ru', 'finance'], ['tinkoff.ru', 'finance'], ['tbank.ru', 'finance'],
    ['gosuslugi.ru', 'finance'], ['nalog.ru', 'finance'], ['alfabank.ru', 'finance'], ['vtb.ru', 'finance'],
    ['investing.com', 'finance'], ['tradingview.com', 'finance'],
    ['who.int', 'health'], ['zdravcity.ru', 'health'], ['apteka.ru', 'health'], ['webmd.com', 'health'],
  ];

  const KEYWORD_TOPICS = [
    ['work', ['figma', 'notion', 'slack', 'trello', 'jira', 'confluence', 'miro', 'ваканс', 'резюме', 'собеседован', 'проект', 'документооборот', 'рабоч', 'дедлайн', 'презентац', 'отчёт', 'отчет']],
    ['tech', ['github', 'gitlab', 'stack overflow', 'habr', 'хабр', 'npm', 'crates', 'developer', 'документац', 'api', 'программ', 'разработ', 'webkit', 'electron', 'linux', 'python', 'javascript', 'typescript', 'rust', 'react', 'docker', 'kubernetes', 'нейросет', 'искусственн', 'код', 'компилятор', 'браузер']],
    ['learning', ['wikipedia', 'википеди', 'coursera', 'khan academy', 'duolingo', 'урок', 'курс', 'обучен', 'учебник', 'энциклопед', 'наук', 'исследован', 'лекци', 'словар']],
    ['media', ['youtube', 'netflix', 'twitch', 'spotify', 'кино', 'фильм', 'сериал', 'видео', 'музык', 'подкаст', 'игр', 'game', 'плеер', 'концерт', 'альбом']],
    ['shopping', ['ozon', 'wildberries', 'amazon', 'ebay', 'aliexpress', 'маркет', 'купить', 'заказ', 'товар', 'магазин', 'скидк', 'доставк', 'корзин', 'распродаж', 'цена']],
    ['travel', ['booking', 'airbnb', 'tripadvisor', 'aviasales', 'билет', 'отел', 'гостиниц', 'путешеств', 'туризм', 'маршрут', 'рейс', 'самолёт', 'самолет', 'поезд', 'виза', 'курорт']],
    ['social', ['vk.com', 'reddit', 'twitter', 'instagram', 'facebook', 't.me', 'telegram', 'whatsapp', 'tiktok', 'pinterest', 'соцсет', 'мессендж', 'сообщен', 'друз']],
    ['finance', ['сбер', 'тинькофф', 'т-банк', 'банк', 'госуслуг', 'налог', 'кредит', 'ипотек', 'инвест', 'брокер', 'акци', 'валют', 'курс', 'платёж', 'платеж', 'кошел']],
    ['health', ['здоров', 'медиц', 'врач', 'симптом', 'лечен', 'фитнес', 'трениров', 'питани', 'калор', 'диет', 'аптек', 'лекарств']],
    ['news', ['новост', 'news', 'происшеств', 'политик', 'выбор', 'срочно', 'сегодня']],
  ];

  function escapeHtml(value) {
    return String(value == null ? '' : value)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#39;');
  }

  function uid(prefix) {
    const rand = Math.random().toString(36).slice(2, 9);
    return (prefix || 'id') + '_' + Date.now().toString(36) + rand;
  }

  function isInternalUrl(url) {
    return typeof url === 'string' && url.startsWith(INTERNAL_PREFIX);
  }

  function isStartUrl(url) {
    return typeof url === 'string' && /^serengeti:\/\/start\/?/.test(url);
  }

  function isReaderUrl(url) {
    return typeof url === 'string' && /^serengeti:\/\/reader\/?/.test(url);
  }

  function hostOf(url) {
    try {
      const parsed = new URL(url);
      return parsed.hostname.replace(/^www\./i, '').toLowerCase();
    } catch (_) {
      return '';
    }
  }

  function looksLikeUrl(text) {
    const value = String(text || '').trim();
    if (!value || /\s/.test(value)) return false;
    if (/^(https?|file|ftp|serengeti|about|chrome|view-source):/i.test(value)) return true;
    if (/^localhost(:\d+)?([/?#].*)?$/i.test(value)) return true;
    if (/^(\d{1,3}\.){3}\d{1,3}(:\d+)?([/?#].*)?$/.test(value)) return true;
    if (/^\[[0-9a-f:]+\](:\d+)?([/?#].*)?$/i.test(value)) return true;
    // domain.tld with optional port/path; accepts IDN and punycode
    if (/^[\p{L}\p{N}](?:[\p{L}\p{N}-]{0,61}[\p{L}\p{N}])?(?:\.[\p{L}\p{N}](?:[\p{L}\p{N}-]{0,61}[\p{L}\p{N}])?)+(?::\d{1,5})?(?:[/?#].*)?$/u.test(value)) {
      return true;
    }
    return false;
  }

  function buildSearchUrl(query, engineId) {
    const engine = SEARCH_ENGINES[engineId] || SEARCH_ENGINES.google;
    return engine.searchUrl.replace('%s', encodeURIComponent(query));
  }

  /**
   * Turns whatever the user typed in the address field into a navigable URL.
   * Returns null for empty input.
   */
  function normalizeInput(input, engineId) {
    const raw = String(input == null ? '' : input).trim();
    if (!raw) return null;
    if (raw.startsWith(INTERNAL_PREFIX)) return raw;
    if (/^(https?|file|ftp|about):/i.test(raw)) return raw;
    if (/^(javascript|data|vbscript):/i.test(raw)) return buildSearchUrl(raw, engineId);
    if (looksLikeUrl(raw)) {
      if (/^localhost(:\d+)?([/?#].*)?$/i.test(raw) || /^(\d{1,3}\.){3}\d{1,3}(:\d+)?([/?#].*)?$/.test(raw)) {
        return 'http://' + raw;
      }
      return 'https://' + raw;
    }
    return buildSearchUrl(raw, engineId);
  }

  function prettyUrl(url) {
    if (!url || isInternalUrl(url)) return '';
    try {
      const parsed = new URL(url);
      if (!/^https?:$/.test(parsed.protocol)) return url;
      let host = parsed.hostname.replace(/^www\./i, '');
      if (parsed.port) host += ':' + parsed.port;
      let path = parsed.pathname;
      if (path === '/') path = '';
      try {
        path = decodeURI(path);
      } catch (_) { /* keep encoded */ }
      return host + path + parsed.search;
    } catch (_) {
      return url;
    }
  }

  function fullUrlForEditing(url) {
    if (!url || isInternalUrl(url)) return '';
    return url;
  }

  function titleFromUrl(url) {
    if (!url) return '';
    if (isStartUrl(url)) return 'Стартовая страница';
    if (isReaderUrl(url)) return 'Режим чтения';
    try {
      const parsed = new URL(url);
      if (!/^https?:$/.test(parsed.protocol)) return url;
      const host = parsed.hostname.replace(/^www\./i, '');
      const last = parsed.pathname.split('/').filter(Boolean).pop();
      if (last) {
        try {
          return decodeURIComponent(last).replace(/[-_]+/g, ' ').replace(/\.(html?|php|aspx?)$/i, '');
        } catch (_) { /* ignore */ }
      }
      return host;
    } catch (_) {
      return url;
    }
  }

  function topicForUrl(url, title) {
    if (!url || isInternalUrl(url)) return 'other';
    let host = '';
    let path = '';
    try {
      const parsed = new URL(url);
      host = parsed.hostname.toLowerCase();
      path = parsed.pathname.toLowerCase();
    } catch (_) {
      return 'other';
    }
    const hostNoWww = host.replace(/^www\./, '');
    for (const [pattern, topic] of HOST_TOPICS) {
      if (pattern.includes('/')) {
        const [pHost, pPath] = pattern.split('/');
        if (hostNoWww === pHost || hostNoWww.endsWith('.' + pHost)) {
          if (path.startsWith('/' + pPath)) return topic;
        }
      } else if (hostNoWww === pattern || hostNoWww.endsWith('.' + pattern)) {
        return topic;
      }
    }
    const haystack = ((title || '') + ' ' + host + ' ' + path).toLowerCase();
    for (const [topic, keywords] of KEYWORD_TOPICS) {
      for (const keyword of keywords) {
        if (haystack.includes(keyword)) return topic;
      }
    }
    const generic = ['google.', 'yandex.', 'bing.com', 'duckduckgo.com', 'search.'];
    if (generic.some((part) => host.includes(part))) return 'other';
    return 'other';
  }

  function topicLabel(topicId, language) {
    const info = TOPIC_LABELS[topicId] || TOPIC_LABELS.other;
    return info[language] || info.ru;
  }

  function topicInfo(topicId) {
    return TOPIC_LABELS[topicId] || TOPIC_LABELS.other;
  }

  /**
   * Groups tab descriptors by topic (or by an explicit group id when present).
   * Returns [{ id, kind: 'group'|'topic', name?, color?, tabs: [...] }]
   */
  function groupTabs(tabs, groups, language) {
    const groupByTab = new Map();
    for (const group of groups || []) {
      for (const tabId of group.tabIds || []) groupByTab.set(tabId, group);
    }
    const buckets = new Map();
    for (const tab of tabs || []) {
      const manual = groupByTab.get(tab.id);
      let key;
      let bucket;
      if (manual) {
        key = 'group:' + manual.id;
        bucket = buckets.get(key);
        if (!bucket) {
          bucket = { id: key, kind: 'group', name: manual.name, color: manual.color, tabs: [], order: manual.order || 0 };
          buckets.set(key, bucket);
        }
      } else {
        const topic = tab.topic || topicForUrl(tab.url, tab.title);
        key = 'topic:' + topic;
        bucket = buckets.get(key);
        if (!bucket) {
          const info = topicInfo(topic);
          bucket = { id: key, kind: 'topic', topic, name: topicLabel(topic, language || 'ru'), color: info.color, icon: info.icon, tabs: [], order: 100 };
          buckets.set(key, bucket);
        }
      }
      bucket.tabs.push(tab);
    }
    return Array.from(buckets.values()).sort((a, b) => {
      if (a.order !== b.order) return a.order - b.order;
      return b.tabs.length - a.tabs.length;
    });
  }

  function isTrackerHost(hostname, trackerList) {
    if (!hostname) return false;
    const host = hostname.toLowerCase().replace(/\.$/, '');
    for (const domain of trackerList || []) {
      if (host === domain || host.endsWith('.' + domain)) return true;
    }
    return false;
  }

  function sanitizeFilename(name) {
    const cleaned = String(name || 'download').replace(/[\\/:*?"<>|\u0000-\u001f]/g, '_').trim();
    return cleaned || 'download';
  }

  function formatBytes(bytes) {
    const n = Number(bytes) || 0;
    if (n < 1024) return n + ' Б';
    if (n < 1024 * 1024) return (n / 1024).toFixed(n < 10240 ? 1 : 0) + ' КБ';
    if (n < 1024 * 1024 * 1024) return (n / 1024 / 1024).toFixed(n < 10485760 ? 1 : 0) + ' МБ';
    return (n / 1024 / 1024 / 1024).toFixed(2) + ' ГБ';
  }

  function dayKey(timestamp) {
    const d = new Date(timestamp || Date.now());
    const y = d.getFullYear();
    const m = String(d.getMonth() + 1).padStart(2, '0');
    const day = String(d.getDate()).padStart(2, '0');
    return y + '-' + m + '-' + day;
  }

  function lastNDays(n, endTime) {
    const end = endTime ? new Date(endTime) : new Date();
    end.setHours(12, 0, 0, 0);
    const out = [];
    for (let i = n - 1; i >= 0; i--) {
      const d = new Date(end.getTime());
      d.setDate(end.getDate() - i);
      out.push(dayKey(d.getTime()));
    }
    return out;
  }

  function clamp(value, min, max) {
    return Math.min(max, Math.max(min, value));
  }

  function debounce(fn, wait) {
    let timer = null;
    return function debounced(...args) {
      clearTimeout(timer);
      timer = setTimeout(() => fn.apply(this, args), wait);
    };
  }

  return {
    INTERNAL_PREFIX,
    SEARCH_ENGINES,
    TOPIC_LABELS,
    HOST_TOPICS,
    escapeHtml,
    uid,
    isInternalUrl,
    isStartUrl,
    isReaderUrl,
    hostOf,
    looksLikeUrl,
    buildSearchUrl,
    normalizeInput,
    prettyUrl,
    fullUrlForEditing,
    titleFromUrl,
    topicForUrl,
    topicLabel,
    topicInfo,
    groupTabs,
    isTrackerHost,
    sanitizeFilename,
    formatBytes,
    dayKey,
    lastNDays,
    clamp,
    debounce,
  };
});
