/* Serengeti start page (runs inside an internal webview with guest preload bridge). */
(function () {
  'use strict';

  const core = window.SerengetiCore;
  const bridge = window.serengetiPage;
  const root = document.getElementById('start');
  const bgEl = document.getElementById('bg');
  const editButton = document.getElementById('edit-start');

  let data = null;

  const ICON = {
    shield: '<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3.2 19 6v5.4c0 4.3-2.8 7.6-7 9.4-4.2-1.8-7-5.1-7-9.4V6z"/><path d="M8.8 12l2.2 2.2 4.3-4.5"/></svg>',
    pencil: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 19.5l1-4.4L16.8 3.8a1.7 1.7 0 0 1 2.4 0l1 1a1.7 1.7 0 0 1 0 2.4L8.9 18.5z"/><path d="M14.8 5.8l3.4 3.4"/></svg>',
    arrow: '<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M9.5 5.5 16 12l-6.5 6.5"/></svg>',
    book: '<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 5.5h6.2a2.3 2.3 0 0 1 2.3 2.3v11.4a1.9 1.9 0 0 0-1.9-1.9H4z"/><path d="M20 5.5h-5.2a2.3 2.3 0 0 0-2.3 2.3v11.4a1.9 1.9 0 0 1 1.9-1.9H20z"/></svg>',
  };

  const WALLPAPERS = {
    'wallpaper-1': '1.jpg', 'wallpaper-2': '2.jpg', 'wallpaper-3': '3.jpg',
    'wallpaper-4': '4.jpg', 'wallpaper-5': '5.jpg', 'wallpaper-6': '6.jpg',
    'wallpaper-7': '7.jpg', 'wallpaper-8': '8.jpg', 'wallpaper-9': '9.jpg',
  };
  const PALETTE = ['#0a84ff', '#5e5ce6', '#ff375f', '#ff9f0a', '#30b0c7', '#bf5af2', '#32d74b', '#ff6b35', '#3b82f6', '#14b8a6', '#e11d48', '#7c3aed'];

  function T(ru, en) {
    return data && data.language === 'en' ? en : ru;
  }

  function esc(value) {
    return core.escapeHtml(value == null ? '' : value);
  }

  function colorFor(seed) {
    let hash = 0;
    for (const ch of String(seed || '')) hash = (hash * 33 + ch.charCodeAt(0)) >>> 0;
    return PALETTE[hash % PALETTE.length];
  }

  function faviconUrl(url) {
    const host = core.hostOf(url);
    if (!host || host === 'localhost' || !host.includes('.') || /^\d{1,3}(\.\d{1,3}){3}$/.test(host) || /^\[?[0-9a-f:]+\]?$/i.test(host)) return '';
    return 'https://icons.duckduckgo.com/ip3/' + encodeURIComponent(host) + '.ico';
  }

  function siteTile(item, className, glyphOverride) {
    const url = item.url || '';
    const host = core.hostOf(url);
    const title = item.title || host || '';
    const color = item.color || colorFor(host || title);
    const textColor = item.textColor || '#ffffff';
    const glyph = glyphOverride || item.glyph || (title.trim()[0] || '•').toUpperCase();
    const fav = faviconUrl(url);
    const showFavicon = item.favicon !== false && !!fav;
    return `<span class="site-tile ${className}" style="--tile-color:${esc(color)};--tile-text:${esc(textColor)}">` +
      `<span class="tile-glyph">${esc(glyph)}</span>` +
      (showFavicon ? `<img class="tile-favicon" data-favicon data-src="${esc(fav)}" alt="" draggable="false">` : '') +
      '</span>';
  }

  function smallFavicon(url, title) {
    const host = core.hostOf(url);
    const color = colorFor(host || title || '');
    const letter = ((title || host || '?').trim()[0] || '?').toUpperCase();
    const fav = faviconUrl(url);
    return `<span class="favicon" style="--fav-color:${esc(color)}"><span class="favicon-fallback">${esc(letter)}</span>` +
      (fav ? `<img data-favicon data-src="${esc(fav)}" alt="" draggable="false" style="position:absolute;inset:0;width:100%;height:100%;object-fit:contain;background:var(--fav-color);padding:4%">` : '') + '</span>';
  }

  let faviconLoader = 0;
  function loadDeferredFavicons() {
    if (faviconLoader) clearTimeout(faviconLoader);
    faviconLoader = setTimeout(() => {
      faviconLoader = 0;
      const imgs = document.querySelectorAll('img[data-favicon][data-src]');
      for (const img of imgs) {
        const src = img.getAttribute('data-src');
        if (!src) continue;
        img.removeAttribute('data-src');
        img.src = src;
      }
    }, 180);
  }

  function applyGlass(settings) {
    const glass = !settings || settings.liquidGlass !== false;
    document.documentElement.classList.toggle('sg-glass-off', !glass);
  }

  function applyBackground(settings) {
    const requested = settings.startBackground || 'none';
    const custom = typeof settings.startBackgroundCustom === 'string' ? settings.startBackgroundCustom.trim() : '';
    const customId = requested === 'custom' && custom ? 'custom' : '';
    const id = requested === 'none' || WALLPAPERS[requested] ? requested : (customId || 'none');
    document.documentElement.classList.toggle('no-wallpaper', id === 'none');
    bgEl.className = 'bg bg-' + id;
    bgEl.style.backgroundImage = '';
    if (WALLPAPERS[id]) {
      bgEl.style.backgroundImage = `url("serengeti://assets/backgrounds/display/${WALLPAPERS[id]}")`;
    } else if (id === 'custom') {
      bgEl.style.backgroundImage = `url("${custom.replace(/["\\\n\r]/g, '')}")`;
    }
  }

  function applyTheme(dark) {
    document.documentElement.dataset.theme = dark ? 'dark' : 'light';
  }

  function applyChromeLayout(layout) {
    if (layout && typeof layout.glass === 'boolean') {
      document.documentElement.classList.toggle('sg-glass-off', !layout.glass);
    }
    const bottom = Number(layout && layout.chromeBottom);
    const px = Number.isFinite(bottom) ? Math.max(0, Math.round(bottom)) : 0;
    document.documentElement.style.setProperty('--start-chrome-bottom', px + 'px');
  }

  function renderFavorites(settings) {
    if (!settings.startSections.favorites) return '';
    const favorites = (data.favorites || []).slice(0, 16);
    const body = favorites.length
      ? `<div class="favorites-grid">${favorites.map((fav) =>
          `<button class="favorite" type="button" data-favorite-id="${esc(fav.id || '')}" data-open="${esc(fav.url)}" title="${esc(fav.url)}">` +
            siteTile(fav, '') +
            `<span class="favorite-label">${esc(fav.title || core.hostOf(fav.url))}</span>` +
          '</button>').join('')}</div>`
      : `<div class="glass-card"><div class="card-empty">${T('Добавьте любимые сайты, чтобы открывать их в один клик.', 'Add your favorite sites for one-click access.')}<br>` +
        `<button class="empty-action" type="button" data-action="edit-start">${T('Изменить', 'Edit')}</button></div></div>`;
    return `<section class="start-section" aria-label="${T('Избранное', 'Favorites')}">
      <div class="start-section-head"><h2 class="start-section-title">${T('Избранное', 'Favorites')}</h2><span class="start-section-count">${favorites.length}</span></div>
      ${body}
    </section>`;
  }

  function renderReading(settings) {
    if (!settings.startSections.reading) return '';
    const items = data.readingList || [];
    const body = items.length
      ? `<div class="glass-card reading-card">${items.map((item) => {
          const color = item.color || colorFor(core.hostOf(item.url) || item.title);
          return `<button class="reading-item" type="button" data-open="${esc(item.url)}" title="${esc(item.url)}">` +
            siteTile({ url: item.url, title: item.title, color, textColor: '#ffffff', glyph: item.glyph || (item.title || '?')[0], favicon: false }, 'reading-tile') +
            `<span class="reading-main">` +
              `<span class="reading-title">${esc(item.title)}</span>` +
              `<span class="reading-excerpt">${esc(item.excerpt || '')}</span>` +
              `<span class="reading-domain">${esc(item.domain || core.hostOf(item.url))}</span>` +
            `</span>` +
            (!item.read ? '<span class="reading-unread" title="' + T('Не прочитано', 'Unread') + '"></span>' : '') +
          '</button>';
        }).join('')}</div>`
      : `<div class="glass-card"><div class="card-empty">${T('Список для чтения пуст. Сохраняйте интересные статьи, чтобы вернуться к ним позже.', 'Your Reading List is empty. Save articles to read later.')}</div></div>`;
    return `<section class="start-section" aria-label="${T('Список для чтения', 'Reading List')}">
      <div class="start-section-head"><h2 class="start-section-title">${T('Список для чтения', 'Reading List')}</h2><span class="start-section-count">${items.length}</span></div>
      ${body}
    </section>`;
  }

  function renderPrivacy(settings, privacy) {
    if (!settings.startSections.privacy) return '';
    const days = core.lastNDays(7);
    const counts = days.map((key) => Number((privacy.byDay || {})[key] || 0));
    const total7 = counts.reduce((sum, n) => sum + n, 0);
    const sites = Object.keys(privacy.bySite || {}).length;
    const max = Math.max(1, ...counts);
    const shortDay = (key) => {
      const [y, m, d] = key.split('-').map(Number);
      try {
        return new Intl.DateTimeFormat(data.language === 'en' ? 'en-US' : 'ru-RU', { weekday: 'short' }).format(new Date(y, m - 1, d, 12)).replace('.', '');
      } catch (_) {
        return key.slice(8);
      }
    };
    const bars = days.map((key, idx) => {
      const count = counts[idx];
      const pct = count === 0 ? 0 : Math.max(12, Math.round((count / max) * 100));
      return `<div class="privacy-chart-col${count === 0 ? ' zero' : ''}" title="${esc(key + ': ' + count)}">` +
        `<div class="privacy-chart-bar-wrap"><div class="privacy-chart-bar" style="height:${pct}%"></div></div>` +
        `<span class="privacy-chart-day">${esc(shortDay(key))}</span></div>`;
    }).join('');
    return `<section class="start-section" aria-label="${T('Отчёт о конфиденциальности', 'Privacy Report')}">
      <div class="start-section-head"><h2 class="start-section-title">${T('Отчёт о конфиденциальности', 'Privacy Report')}</h2></div>
      <div class="glass-card privacy-card">
        <div class="privacy-intro">
          <span class="privacy-shield">${ICON.shield}</span>
          <div class="privacy-intro-main">
            <h3 class="privacy-heading">${T('Конфиденциальность под защитой', 'Privacy, built in')}</h3>
            <div class="privacy-kicker">${T('За последние 7 дней', 'Last 7 days')}</div>
            <p class="privacy-text">${T(
              `Serengeti предотвращает отслеживание: известные трекеры блокируются до того, как успевают собрать данные о ваших действиях в сети.`,
              `Serengeti prevents tracking: known trackers are blocked before they can collect data about what you do online.`
            )}</p>
            <button class="privacy-more" type="button" data-action="privacy-report">${T('Подробнее…', 'Learn more…')} ${ICON.arrow}</button>
          </div>
        </div>
        <div class="privacy-right">
          <div class="privacy-stats">
            <div class="privacy-stat"><div class="privacy-stat-value">${total7}</div><div class="privacy-stat-label">${T('Трекеров заблокировано', 'Trackers prevented')}</div></div>
            <div class="privacy-stat"><div class="privacy-stat-value">${sites}</div><div class="privacy-stat-label">${T('Сайтов с трекерами', 'Websites with trackers')}</div></div>
          </div>
          <div class="privacy-chart" role="img" aria-label="${T('Заблокированные трекеры по дням', 'Trackers blocked per day')}">${bars}</div>
        </div>
      </div>
    </section>`;
  }

  function renderResume(settings) {
    if (!settings.startSections.resume) return '';
    const topics = data.resume || [];
    if (!topics.length) return '';
    const cards = topics.map((topic) => {
      const first = topic.tabs && topic.tabs[0];
      if (!first) return '';
      const rows = topic.tabs.slice(0, 3).map((tab) =>
        `<div class="resume-tab-row">${smallFavicon(tab.url, tab.title)}<span>${esc(tab.title || core.hostOf(tab.url))}</span></div>`).join('');
      return `<button class="resume-topic" type="button" data-open="${esc(first.url)}" style="--topic-color:${esc(topic.color || '#0a84ff')}">` +
        `<span class="resume-topic-head"><span class="resume-dot"></span><span class="resume-topic-name">${esc(topic.name)}</span><span class="resume-topic-count">${topic.count}</span></span>` +
        rows + '</button>';
    }).join('');
    return `<section class="start-section" aria-label="${T('Недавно просмотренные', 'Resume Browsing')}">
      <div class="start-section-head"><h2 class="start-section-title">${T('Недавно просмотренные', 'Resume Browsing')}</h2><span class="start-section-hint">${T('Вкладки, которые вы недавно закрыли', 'Tabs you recently closed')}</span></div>
      <div class="glass-card resume-card">${cards}</div>
    </section>`;
  }

  function render() {
    if (!data) return;
    const settings = data.settings || {};
    applyTheme(!!data.dark);
    applyGlass(settings);
    applyBackground(settings);
    document.documentElement.lang = data.language === 'en' ? 'en' : 'ru';
    const sections = [
      renderFavorites(settings),
      renderReading(settings),
      renderPrivacy(settings, data.privacy || {}),
      renderResume(settings),
    ].join('');
    root.innerHTML = sections || `<div class="glass-card"><div class="card-empty">${T('Стартовая страница пуста. Включите нужные разделы в настройках.', 'Your start page is empty. Turn sections back on in Edit.')}</div></div>`;
    editButton.innerHTML = `${ICON.pencil}<span>${T('Изменить', 'Edit')}</span>`;
    editButton.setAttribute('aria-label', T('Изменить стартовую страницу', 'Edit start page'));
  }

  async function load() {
    if (!bridge) {
      root.innerHTML = '<div class="glass-card"><div class="card-empty">Serengeti bridge недоступен.</div></div>';
      return;
    }
    try {
      const next = await bridge.getData();
      const firstLoad = !data;
      data = next;
      render();
      loadDeferredFavicons();
      if (firstLoad) document.documentElement.dataset.ready = '1';
    } catch (error) {
      root.innerHTML = `<div class="glass-card"><div class="card-empty">${esc(String(error && error.message ? error.message : error))}</div></div>`;
    }
  }

  function openTarget(target, event, forceNewTab) {
    const url = target.getAttribute('data-open');
    if (!url) return;
    const newTab = forceNewTab || event.metaKey || event.ctrlKey || event.shiftKey;
    bridge.action({ type: 'open-url', url, newTab }).catch(() => {});
  }

  document.addEventListener('click', (event) => {
    const target = event.target.closest('[data-open], [data-action]');
    if (!target) return;
    if (target.hasAttribute('data-open')) {
      openTarget(target, event, false);
      return;
    }
    const action = target.getAttribute('data-action');
    if (action === 'edit-start') bridge.action({ type: 'edit-start' }).catch(() => {});
    else if (action === 'privacy-report') bridge.action({ type: 'privacy-report' }).catch(() => {});
  });

  document.addEventListener('auxclick', (event) => {
    if (event.button !== 1) return;
    const target = event.target.closest('[data-open]');
    if (target) {
      event.preventDefault();
      openTarget(target, event, true);
    }
  });

  document.addEventListener('error', (event) => {
    const img = event.target;
    if (img && img.matches && img.matches('img[data-favicon]')) img.classList.add('favicon-failed');
  }, true);

  editButton.addEventListener('click', () => {
    if (bridge) bridge.action({ type: 'edit-start' }).catch(() => {});
  });

  if (bridge) {
    bridge.onStoreChanged(() => { load(); });
    bridge.onThemeChanged((theme) => { if (theme && typeof theme.dark === 'boolean') applyTheme(theme.dark); });
    if (typeof bridge.onChromeLayout === 'function') bridge.onChromeLayout(applyChromeLayout);
  }

  load();
})();
