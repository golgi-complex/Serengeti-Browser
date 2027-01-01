/*
 * Serengeti guest bridge — injected by the Rust host into every content WebView
 * (internal Start/Error pages and remote websites) at document start.
 *
 * It mirrors the Electron guest-preload: exposes window.serengetiPage for bundled
 * pages, and wires link previews, password autofill, login detection, context menu
 * data, mouse/keyboard forwarding and tracker reporting for websites.
 */
(function () {
  'use strict';

  const TRACKERS = Array.isArray(window.__SG_TRACKERS) ? window.__SG_TRACKERS.slice() : [];
  const post = (msg) => {
    try {
      const handler = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.sgGuest;
      if (handler) handler.postMessage(JSON.stringify(msg));
    } catch (_) { /* ignore */ }
  };

  const isInternalPage = location.protocol === 'serengeti:' ||
    (location.protocol === 'file:' && new URLSearchParams(location.search || '').has('sg'));
  const isStartPage = (location.protocol === 'serengeti:' && location.pathname.startsWith('/start')) ||
    (location.protocol === 'file:' && new URLSearchParams(location.search || '').get('sg') === 'start');

  let invokeSeq = 0;
  const pendingInvokes = new Map();

  window.__sgPageResolve = (id, value) => {
    const entry = pendingInvokes.get(id);
    if (!entry) return;
    pendingInvokes.delete(id);
    entry.resolve(value);
  };
  window.__sgPageReject = (id, message) => {
    const entry = pendingInvokes.get(id);
    if (!entry) return;
    pendingInvokes.delete(id);
    entry.reject(new Error(String(message || 'Request failed')));
  };

  function invoke(channel, args) {
    return new Promise((resolve, reject) => {
      const id = ++invokeSeq;
      pendingInvokes.set(id, { resolve, reject });
      post({ kind: 'invoke', id, channel, args: args || {} });
    });
  }

  const receiveHandlers = { internal: new Map(), remote: [] };
  function registerReceive(name, cb) {
    const list = receiveHandlers.internal.get(name) || [];
    list.push(cb);
    receiveHandlers.internal.set(name, list);
  }
  window.__sgReceive = (channel, payload) => {
    if (channel === 'sg:config') {
      if (payload && typeof payload === 'object' && typeof payload.blockTrackers === 'boolean') {
        blockTrackers = payload.blockTrackers;
      }
      return;
    }
    const list = receiveHandlers.internal.get(channel);
    if (list) {
      for (const cb of list.slice()) {
        try { cb(payload); } catch (_) { /* ignore */ }
      }
    }
    for (const cb of receiveHandlers.remote.slice()) {
      try { cb(channel, payload); } catch (_) { /* ignore */ }
    }
  };

  /* ------------------------- mouse move (menubar edge) ---------------------- */
  let lastMoveReport = 0;
  window.addEventListener('mousemove', (event) => {
    const now = Date.now();
    if (now - lastMoveReport < 50) return;
    lastMoveReport = now;
    post({ kind: 'mousemove', x: event.clientX, y: event.clientY });
  }, { capture: true, passive: true });

  /* -------------------- scroll notifications for backdrop ------------------- */
  // Coalesce scroll bursts into one notification per animation frame (~60 fps)
  // so the Rust backdrop pipeline receives a fresh request on every frame.
  let scrollReportRaf = 0;
  window.addEventListener('scroll', () => {
    if (scrollReportRaf) return;
    scrollReportRaf = requestAnimationFrame(() => {
      scrollReportRaf = 0;
      const y = Math.max(0, window.scrollY || window.pageYOffset || document.documentElement.scrollTop || 0);
      post({ kind: 'scrolled', y });
    });
  }, { capture: true, passive: true });

  /* --------------------------- forwarded shortcuts -------------------------- */
  function isForwardedShortcut(input) {
    const key = String(input.key || '').toLowerCase();
    const mod = input.control || input.meta;
    if (input.key === 'F5' || input.key === 'F6' || input.key === 'F11' || input.key === 'F12') return true;
    if (input.alt && (key === 'arrowleft' || key === 'arrowright')) return true;
    if (!mod) return false;
    if (input.alt) {
      if (['i', 'j', 'c', 'u', 'b', 'left', 'right'].includes(key)) return true;
      if (key === 'arrowleft' || key === 'arrowright') return true;
    }
    if (input.shift) {
      if (['b', 'l', 't', 'r', 'n', 'w', 'h', 'tab', 'delete', 'backspace', ']', '}'].includes(key)) return true;
      if (key === 'g') return true;
    }
    if (['l', 't', 'w', 'r', 'f', 'g', 'p', 's', 'd', 'h', 'j', 'o', 'n', 'b', 'y', 'u', 'e', 'k', 'tab', '+', '=', '-', '_', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '[', ']', ',', '/', '.'].includes(key)) return true;
    return false;
  }

  window.addEventListener('keydown', (event) => {
    if (event.isComposing) return;
    const plainAlt = event.key === 'Alt' && !event.ctrlKey && !event.metaKey && !event.shiftKey;
    if (plainAlt) {
      event.preventDefault();
      event.stopPropagation();
      if (!event.repeat) post({ kind: 'alt-key', down: true });
      return;
    }
    const input = {
      key: event.key, code: event.code, control: event.ctrlKey, meta: event.metaKey,
      alt: event.altKey, shift: event.shiftKey,
    };
    if (isForwardedShortcut(input)) {
      event.preventDefault();
      event.stopPropagation();
      post({ kind: 'shortcut', input });
    }
  }, true);

  window.addEventListener('keyup', (event) => {
    if (event.key === 'Alt' && !event.ctrlKey && !event.metaKey && !event.shiftKey) {
      post({ kind: 'alt-key', down: false });
    }
  }, true);

  /* ------------------------------ context menu ------------------------------ */
  function absoluteHttpUrl(raw) {
    if (!raw) return '';
    try {
      const u = new URL(raw, location.href);
      if (u.protocol === 'http:' || u.protocol === 'https:') return u.toString();
    } catch (_) { /* ignore */ }
    return '';
  }

  window.addEventListener('contextmenu', (event) => {
    const target = event.target && event.target.nodeType === 1 ? event.target : event.target && event.target.parentElement;
    if (!target || typeof target.closest !== 'function') return;
    const anchor = target.closest('a[href]');
    const image = target.closest('img[src], picture img[src]');
    const media = target.closest('video, audio');
    const editableEl = target.closest('input, textarea, [contenteditable=""], [contenteditable="true"]');
    const favoriteEl = target.closest('.favorite[data-open]');
    const startContentEl = target.closest('button, a, input, textarea, select, [contenteditable=""], [contenteditable="true"], img, .glass-card, .start-section-head, .start-edit-button');
    const selection = window.getSelection ? String(window.getSelection().toString() || '') : '';
    const startEmpty = isStartPage && !startContentEl && !anchor && !image && !media && !editableEl && !favoriteEl && !selection;
    const params = {
      x: Math.round(event.clientX),
      y: Math.round(event.clientY),
      linkURL: anchor ? absoluteHttpUrl(anchor.getAttribute('href')) : '',
      linkText: anchor ? String(anchor.textContent || '').slice(0, 200) : '',
      srcURL: image ? absoluteHttpUrl(image.currentSrc || image.getAttribute('src') || '') : '',
      selectionText: selection.slice(0, 2000),
      isEditable: !!editableEl,
      pageURL: location.href,
      frameURL: location.href,
      mediaType: image ? 'image' : (media ? media.tagName.toLowerCase() : 'none'),
      misspelledWord: '',
      favoriteId: favoriteEl ? (favoriteEl.getAttribute('data-favorite-id') || '') : '',
      favoriteURL: favoriteEl ? (absoluteHttpUrl(favoriteEl.getAttribute('data-open')) || String(favoriteEl.getAttribute('data-open') || '')) : '',
      startPage: isStartPage,
      startEmpty,
      editFlags: {
        canUndo: true, canRedo: true, canCut: !!editableEl, canCopy: true, canPaste: !!editableEl,
      },
    };
    post({ kind: 'context-menu', params });
    event.preventDefault();
    event.stopPropagation();
  }, true);

  /* ============ Native real-time glass blur layers (all pages) ============ */
  // Shell surfaces (menus, popovers, find bar, modals, tab overview, ...) sit
  // in a transparent WebView above the page, so CSS backdrop-filter there
  // cannot sample page pixels. The shell sends each visible glass surface's
  // rectangle in window coordinates; we mirror it as a fixed, pointer-events:
  // none layer with backdrop-filter inside the page so the blur runs live on
  // the compositor, just like the top chrome strip.
  let sgChromeBottom = 0;
  let sgChromeZoom = 1;
  let sgGlassPayload = null;
  let sgOverlayTimer = 0;
  const sgGlassEls = new Map();

  function sgStyle(el, prop, value) {
    el.style.setProperty(prop, value, 'important');
  }

  function sgSetZoom(value) {
    const z = Number(value);
    if (Number.isFinite(z) && z > 0.05) sgChromeZoom = z;
  }

  function sgEffectiveZoom() {
    const z = Number(sgChromeZoom);
    return Number.isFinite(z) && z > 0.05 ? z : 1;
  }

  function sgEnsureTopBlur() {
    const root = document.documentElement;
    if (!root) return null;
    let el = document.getElementById('sg-top-blur');
    if (!el) {
      el = document.createElement('div');
      el.id = 'sg-top-blur';
      el.setAttribute('aria-hidden', 'true');
      sgStyle(el, 'position', 'fixed');
      sgStyle(el, 'top', '0');
      sgStyle(el, 'left', '0');
      sgStyle(el, 'right', '0');
      sgStyle(el, 'margin', '0');
      sgStyle(el, 'padding', '0');
      sgStyle(el, 'border', '0');
      sgStyle(el, 'box-sizing', 'border-box');
      sgStyle(el, 'z-index', '2147483647');
      sgStyle(el, 'pointer-events', 'none');
      sgStyle(el, 'background', 'rgba(255,255,255,0.001)');
    }
    if (el.parentNode !== root) root.appendChild(el);
    // Page zoom scales CSS pixels inside the guest; divide window-space sizes
    // so the in-page top strip stays aligned with the shell chrome.
    const zoom = sgEffectiveZoom();
    const h = sgChromeBottom > 0 ? (sgChromeBottom + 4) / zoom : 0;
    const hv = (Math.round(h * 100) / 100) + 'px';
    const blurPx = Math.round((20 / zoom) * 100) / 100;
    const filter = 'blur(' + blurPx + 'px) saturate(1.3)';
    const sig = hv + '|' + filter;
    if (el.dataset.sgSig !== sig) {
      el.dataset.sgSig = sig;
      sgStyle(el, 'height', hv);
      sgStyle(el, 'display', h > 0 ? 'block' : 'none');
      sgStyle(el, '-webkit-backdrop-filter', filter);
      sgStyle(el, 'backdrop-filter', filter);
    }
    return el;
  }

  function sgRemoveStaleGlass(wanted) {
    for (const [key, el] of Array.from(sgGlassEls)) {
      if (!wanted.has(key)) {
        try { el.remove(); } catch (_) { /* ignore */ }
        sgGlassEls.delete(key);
      }
    }
  }

  function sgRenderGlass() {
    const root = document.documentElement;
    if (!root || !sgGlassPayload) return;
    const data = sgGlassPayload;
    const surfaces = Array.isArray(data.surfaces) ? data.surfaces : [];
    const originX = Number(data.originX) || 0;
    const originY = Number(data.originY) || 0;
    const zoom = Number(data.zoom) > 0.05 ? Number(data.zoom) : 1;
    const wanted = new Set();
    const ordered = [];
    for (let i = 0; i < surfaces.length; i++) {
      const s = surfaces[i] || {};
      const w = Number(s.w);
      const h = Number(s.h);
      if (!(w > 0.5 && h > 0.5)) continue;
      const opacity = s.opacity == null ? 1 : Number(s.opacity);
      if (!(opacity > 0.001)) continue;
      const key = String(s.k || ('s' + i));
      if (wanted.has(key)) continue;
      wanted.add(key);
      ordered.push({ key, s, order: Number(s.order) || 0, index: i });
    }
    sgRemoveStaleGlass(wanted);
    ordered.sort((a, b) => (a.order - b.order) || (a.index - b.index));
    const orderKey = ordered.map((o) => o.key).join('|');
    const orderChanged = root.dataset.sgGlassOrder !== orderKey;
    if (orderChanged) root.dataset.sgGlassOrder = orderKey;
    for (const item of ordered) {
      const { key, s } = item;
      let el = sgGlassEls.get(key);
      if (!el) {
        el = document.createElement('div');
        el.className = 'sg-glass-blur';
        el.dataset.sgGlassKey = key;
        el.setAttribute('aria-hidden', 'true');
        sgStyle(el, 'position', 'fixed');
        sgStyle(el, 'margin', '0');
        sgStyle(el, 'padding', '0');
        sgStyle(el, 'border', '0');
        sgStyle(el, 'box-sizing', 'border-box');
        sgStyle(el, 'overflow', 'hidden');
        sgStyle(el, 'pointer-events', 'none');
        sgStyle(el, 'z-index', '2147483647');
        sgStyle(el, 'background', 'rgba(255,255,255,0.001)');
        sgStyle(el, 'will-change', 'backdrop-filter');
        sgGlassEls.set(key, el);
      }
      const x = ((Number(s.x) || 0) - originX) / zoom;
      const y = ((Number(s.y) || 0) - originY) / zoom;
      const w = (Number(s.w) || 0) / zoom;
      const h = (Number(s.h) || 0) / zoom;
      const r = (Number(s.r) || 0) / zoom;
      const blur = Math.max(0, Number(s.blur) || 0) / zoom;
      const sat = Number(s.sat);
      const opacity = Math.min(1, Math.max(0, Number(s.opacity == null ? 1 : s.opacity)));
      const filter = 'blur(' + (Math.round(blur * 100) / 100) + 'px)' +
        (Number.isFinite(sat) && sat > 0 && sat !== 1 ? ' saturate(' + sat + ')' : '');
      const sig = [x.toFixed(2), y.toFixed(2), w.toFixed(2), h.toFixed(2), r.toFixed(2), filter, opacity.toFixed(3)].join(',');
      if (el.dataset.sgSig !== sig) {
        el.dataset.sgSig = sig;
        sgStyle(el, 'left', x.toFixed(2) + 'px');
        sgStyle(el, 'top', y.toFixed(2) + 'px');
        sgStyle(el, 'width', w.toFixed(2) + 'px');
        sgStyle(el, 'height', h.toFixed(2) + 'px');
        sgStyle(el, 'border-radius', r.toFixed(2) + 'px');
        sgStyle(el, '-webkit-backdrop-filter', filter);
        sgStyle(el, 'backdrop-filter', filter);
        sgStyle(el, 'opacity', opacity.toFixed(3));
      }
      if (el.parentNode !== root || orderChanged) root.appendChild(el);
    }
    if (orderChanged) {
      // Keep the top strip underneath overlay blur layers (both share the max
      // z-index, so paint order is DOM order), then restore shell z-order.
      const top = document.getElementById('sg-top-blur');
      if (top && top.parentNode === root) root.appendChild(top);
      for (const item of ordered) {
        const el = sgGlassEls.get(item.key);
        if (el) root.appendChild(el);
      }
    }
  }

  function sgHandleChromeLayout(data) {
    if (!data || typeof data !== 'object') return;
    if (typeof data.zoom === 'number') sgSetZoom(data.zoom);
    const raw = Number(data.chromeBottom);
    sgChromeBottom = data.fullscreenIdle ? 0 : (Number.isFinite(raw) ? Math.max(0, Math.min(600, Math.round(raw))) : 0);
    sgEnsureTopBlur();
  }

  function sgMaintainOverlays() {
    sgEnsureTopBlur();
    sgRenderGlass();
  }

  registerReceive('sg:chrome-layout', sgHandleChromeLayout);
  registerReceive('sg:glass-blur', (data) => {
    if (!data || typeof data !== 'object') return;
    if (typeof data.zoom === 'number') sgSetZoom(data.zoom);
    sgGlassPayload = data;
    sgEnsureTopBlur();
    sgRenderGlass();
  });

  (function sgBootOverlays() {
    if (document.readyState === 'loading') {
      document.addEventListener('DOMContentLoaded', sgMaintainOverlays, { once: true });
    }
    if (window.MutationObserver && document.documentElement) {
      const obs = new MutationObserver(() => sgMaintainOverlays());
      obs.observe(document.documentElement, { childList: true });
    }
    window.addEventListener('load', sgMaintainOverlays, { once: true });
    // Reader mode rewrites the document (document.open/write), which drops
    // injected nodes and observers; a light timer re-mounts them reliably.
    sgOverlayTimer = setInterval(() => {
      if (!document.hidden) sgMaintainOverlays();
    }, 300);
    // Tell the Rust host that this guest supports real-time in-page glass
    // blur; until this arrives the shell keeps the snapshot fallback path.
    post({ kind: 'glass-ready' });
  })();

  /* ============================ INTERNAL PAGES ============================== */
  if (isInternalPage) {
    const params = new URLSearchParams(location.search || '');
    const profileId = params.get('p') || '';
    const isPrivate = params.get('private') === '1';
    let lastChromeLayout = null;

    registerReceive('sg:store-changed', () => {});
    registerReceive('sg:theme', () => {});
    registerReceive('sg:chrome-layout', (data) => { lastChromeLayout = data; });

    const storeListeners = new Set();
    const themeListeners = new Set();
    const layoutListeners = new Set();

    // These sets are populated by the public bridge methods below, while
    // __sgReceive dispatches to them through the generic registry.
    registerReceive('__sg_store', () => { for (const cb of Array.from(storeListeners)) { try { cb(); } catch (_) {} } });
    registerReceive('__sg_theme', (data) => { for (const cb of Array.from(themeListeners)) { try { cb(data); } catch (_) {} } });
    registerReceive('__sg_layout', (data) => {
      if (!data || typeof data !== 'object') return;
      lastChromeLayout = data;
      for (const cb of Array.from(layoutListeners)) { try { cb(data); } catch (_) {} }
    });

    // Map the public channel names to listener sets.
    const originalReceive = window.__sgReceive;
    window.__sgReceive = (channel, payload) => {
      if (channel === 'sg:store-changed') { originalReceive('__sg_store', payload); return; }
      if (channel === 'sg:theme') { originalReceive('__sg_theme', payload); return; }
      if (channel === 'sg:chrome-layout') { sgHandleChromeLayout(payload); originalReceive('__sg_layout', payload); return; }
      originalReceive(channel, payload);
    };

    window.serengetiPage = {
      getData() {
        return invoke('internal:start-data', { profileId, isPrivate });
      },
      action(action) {
        return invoke('internal:host-action', Object.assign({ profileId }, action || {}));
      },
      onStoreChanged(callback) { if (typeof callback === 'function') storeListeners.add(callback); },
      onThemeChanged(callback) { if (typeof callback === 'function') themeListeners.add(callback); },
      onChromeLayout(callback) {
        if (typeof callback !== 'function') return;
        layoutListeners.add(callback);
        if (lastChromeLayout) {
          try { callback(lastChromeLayout); } catch (_) { /* ignore */ }
        }
      },
    };
    return;
  }

  /* ============================= REMOTE PAGES =============================== */
  /* ------------------- chrome top inset for full-bleed pages ----------------- */
  // The WebView fills the window under the floating glass chrome so scrolled content
  // slides underneath it and gets blurred. At scroll=0 we reserve the chrome height
  // as top padding (and offset top-fixed bars by the remaining inset) so websites
  // start below the toolbar/tab strip and their fixed headers stay visible.
  let chromeInset = 0;
  let lastAppliedInset = -1;
  let lastAppliedZoom = -1;
  let insetStyleReady = false;
  let fixedShiftRaf = 0;
  let lastFixedShift = '';
  const fixedShiftEls = new Set();
  const rootShiftEls = new Set();
  let fixedScanTimer = null;
  let insetResizeTimer = null;

  function remoteEnsureInsetStyle() {
    if (!document.documentElement) return false;
    if (document.getElementById('sg-chrome-inset-style')) {
      insetStyleReady = true;
      return true;
    }
    const style = document.createElement('style');
    style.id = 'sg-chrome-inset-style';
    style.textContent = [
      ':root { --sg-chrome-inset: 0px; --sg-fixed-shift: 0px; }',
      'html.sg-chrome-inset { padding-top: var(--sg-chrome-inset) !important; box-sizing: border-box !important; scroll-padding-top: var(--sg-chrome-inset) !important; }',
      '.sg-fixed-inset { top: calc(var(--sg-fixed-top, 0px) + var(--sg-fixed-shift, 0px)) !important; }',
      '.sg-root-inset { top: calc(var(--sg-root-top, 0px) + var(--sg-chrome-inset)) !important; }',
    ].join('\n');
    (document.head || document.documentElement).appendChild(style);
    insetStyleReady = true;
    return true;
  }

  function remoteUnshiftFixed(el) {
    if (!(el instanceof Element)) return;
    if (el.classList.contains('sg-fixed-inset')) el.classList.remove('sg-fixed-inset');
    el.style.removeProperty('--sg-fixed-top');
    try { delete el.dataset.sgOrigTop; } catch (_) { /* ignore */ }
    fixedShiftEls.delete(el);
  }

  function remoteUpdateFixedShift(force) {
    if (!document.documentElement) return;
    const scrollY = Math.max(0, window.scrollY || window.pageYOffset || document.documentElement.scrollTop || 0);
    const shift = Math.max(0, chromeInset - scrollY);
    const value = (Math.round(shift * 100) / 100) + 'px';
    if (!force && value === lastFixedShift) return;
    lastFixedShift = value;
    document.documentElement.style.setProperty('--sg-fixed-shift', value);
  }

  function remoteScanFixedTop(force) {
    if (!document.body || !chromeInset) return;
    for (const el of Array.from(fixedShiftEls)) {
      if (!el.isConnected) remoteUnshiftFixed(el);
    }
    if (force) {
      for (const el of Array.from(fixedShiftEls)) remoteUnshiftFixed(el);
    }
    const vh = window.innerHeight || 1;
    const selector = 'body > *, header, nav, footer, aside, [role="banner"], [role="navigation"], ' +
      '[id*="header" i], [id*="masthead" i], [class*="header" i], [class*="masthead" i], ' +
      '[class*="navbar" i], [class*="nav-bar" i], [class*="topbar" i], [class*="top-bar" i], ' +
      '[class*="appbar" i], [class*="app-bar" i], [style*="position: fixed"], [style*="position:fixed"], ' +
      '[style*="position: sticky"], [style*="position:sticky"]';
    let candidates;
    try { candidates = document.querySelectorAll(selector); } catch (_) { candidates = []; }
    const maxTop = Math.max(160, chromeInset + 80);
    for (const el of candidates) {
      if (!(el instanceof Element)) continue;
      if (el.classList.contains('sg-root-inset')) {
        if (fixedShiftEls.has(el)) remoteUnshiftFixed(el);
        continue;
      }
      let cs;
      try { cs = getComputedStyle(el); } catch (_) { continue; }
      if (!cs || cs.position !== 'fixed') {
        if (fixedShiftEls.has(el)) remoteUnshiftFixed(el);
        continue;
      }
      const already = el.classList.contains('sg-fixed-inset') && el.dataset.sgOrigTop;
      const top = already ? parseFloat(el.dataset.sgOrigTop) : parseFloat(cs.top);
      let height = 0;
      try { height = el.getBoundingClientRect().height; } catch (_) { height = 0; }
      // WebKit resolves computed top/bottom to used pixel values, so a
      // bottom-anchored fixed element has a large top; only top-anchored bars
      // within maxTop are shifted. Top-anchored sidebars (e.g. YouTube guide)
      // are tall but still need shifting; full-viewport overlays are skipped.
      const fullOverlay = top <= 1 && height >= vh * 0.92;
      const valid = Number.isFinite(top) && top >= -1 && top <= maxTop &&
        height > 0 && !fullOverlay;
      if (!valid) {
        if (fixedShiftEls.has(el)) remoteUnshiftFixed(el);
        continue;
      }
      if (!already) {
        el.dataset.sgOrigTop = String(top);
        el.style.setProperty('--sg-fixed-top', top + 'px');
        el.classList.add('sg-fixed-inset');
        lastFixedShift = '';
      }
      fixedShiftEls.add(el);
    }
    remoteUpdateFixedShift(true);
  }

  function remoteUnshiftRoot(el) {
    if (!(el instanceof Element)) return;
    if (el.classList.contains('sg-root-inset')) el.classList.remove('sg-root-inset');
    el.style.removeProperty('--sg-root-top');
    try { delete el.dataset.sgRootTop; } catch (_) { /* ignore */ }
    rootShiftEls.delete(el);
  }

  function remoteScanRoots(force) {
    if (!document.body || !chromeInset) return;
    for (const el of Array.from(rootShiftEls)) {
      if (!el.isConnected) remoteUnshiftRoot(el);
    }
    if (force) {
      for (const el of Array.from(rootShiftEls)) remoteUnshiftRoot(el);
    }
    const vw = window.innerWidth || 1;
    const vh = window.innerHeight || 1;
    const candidates = Array.from(document.body.children || []);
    for (const el of candidates) {
      if (!(el instanceof Element)) continue;
      let cs;
      try { cs = getComputedStyle(el); } catch (_) { continue; }
      const pos = cs && cs.position;
      const already = el.classList.contains('sg-root-inset') && el.dataset.sgRootTop;
      const top = already ? parseFloat(el.dataset.sgRootTop) : parseFloat(cs ? cs.top : 'NaN');
      const rect = el.getBoundingClientRect();
      // App shells such as YouTube's <ytd-app> are absolutely/fixed positioned
      // at viewport top and ignore html padding; shift the whole root by the
      // chrome inset so its flow starts below the fixed header/browser panels.
      const valid = (pos === 'absolute' || pos === 'fixed') &&
        !el.classList.contains('sg-fixed-inset') &&
        Number.isFinite(top) && Math.abs(top) <= 2 &&
        rect.width >= vw * 0.5 && rect.height >= Math.max(160, vh * 0.35);
      if (!valid) {
        if (rootShiftEls.has(el)) remoteUnshiftRoot(el);
        continue;
      }
      if (!already) {
        el.dataset.sgRootTop = String(top);
        el.style.setProperty('--sg-root-top', top + 'px');
        el.classList.add('sg-root-inset');
      }
      rootShiftEls.add(el);
    }
  }

  function remoteApplyChromeLayout(data) {
    if (!data || typeof data !== 'object') return;
    const raw = Number(data.chromeBottom);
    const nextWindow = data.fullscreenIdle ? 0 : (Number.isFinite(raw) ? Math.max(0, Math.min(600, Math.round(raw))) : 0);
    const zoom = typeof data.zoom === 'number' && data.zoom > 0.05 ? data.zoom : 1;
    if (nextWindow === lastAppliedInset && zoom === lastAppliedZoom && insetStyleReady) return;
    lastAppliedInset = nextWindow;
    lastAppliedZoom = zoom;
    // The shell reports window-space pixels; convert to guest CSS pixels.
    chromeInset = nextWindow / zoom;
    if (!remoteEnsureInsetStyle()) {
      document.addEventListener('DOMContentLoaded', () => remoteApplyChromeLayout(data), { once: true });
      return;
    }
    const root = document.documentElement;
    root.style.setProperty('--sg-chrome-inset', chromeInset + 'px');
    root.classList.toggle('sg-chrome-inset', chromeInset > 0);
    lastFixedShift = '';
    remoteUpdateFixedShift(true);
    remoteScanRoots(false);
    remoteScanFixedTop(false);
  }

  registerReceive('sg:chrome-layout', remoteApplyChromeLayout);

  window.addEventListener('scroll', () => {
    if (!chromeInset || fixedShiftEls.size === 0 || fixedShiftRaf) return;
    fixedShiftRaf = requestAnimationFrame(() => {
      fixedShiftRaf = 0;
      remoteUpdateFixedShift(false);
    });
  }, { passive: true });

  window.addEventListener('resize', () => {
    if (!chromeInset || insetResizeTimer) return;
    insetResizeTimer = setTimeout(() => {
      insetResizeTimer = null;
      remoteScanRoots(true);
      remoteScanFixedTop(true);
    }, 200);
  }, { passive: true });

  const remoteBootInset = () => {
    remoteEnsureInsetStyle();
    if (chromeInset > 0) {
      if (document.documentElement) {
        document.documentElement.style.setProperty('--sg-chrome-inset', chromeInset + 'px');
        document.documentElement.classList.add('sg-chrome-inset');
      }
      lastFixedShift = '';
      remoteUpdateFixedShift(true);
      remoteScanRoots(false);
      remoteScanFixedTop(false);
    }
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', remoteBootInset, { once: true });
  else remoteBootInset();
  window.addEventListener('load', () => {
    if (chromeInset > 0) { remoteUpdateFixedShift(true); remoteScanRoots(false); remoteScanFixedTop(false); }
  }, { once: true });
  setTimeout(() => { if (chromeInset > 0) { remoteScanRoots(false); remoteScanFixedTop(false); } }, 700);
  setTimeout(() => { if (chromeInset > 0) { remoteScanRoots(false); remoteScanFixedTop(false); } }, 2200);

  if (window.MutationObserver && document.documentElement) {
    const insetObserver = new MutationObserver(() => {
      if (!chromeInset || document.hidden || fixedScanTimer) return;
      fixedScanTimer = setTimeout(() => {
        fixedScanTimer = null;
        if (chromeInset > 0) { remoteScanRoots(false); remoteScanFixedTop(false); }
      }, 700);
    });
    insetObserver.observe(document.documentElement, { childList: true, subtree: true });
  }
  let lastHref = '';
  function reportLink(href) {
    if (href === lastHref) return;
    lastHref = href;
    post({ kind: 'link', href });
  }
  function anchorHref(target) {
    const element = target && target.nodeType === 1 ? target : target && target.parentElement;
    if (!element || typeof element.closest !== 'function') return '';
    const anchor = element.closest('a[href]');
    if (!anchor) return '';
    try {
      const url = new URL(anchor.getAttribute('href'), location.href);
      if (url.protocol === 'http:' || url.protocol === 'https:') return url.toString();
    } catch (_) { /* ignore */ }
    return '';
  }
  document.addEventListener('mouseover', (event) => { reportLink(anchorHref(event.target)); }, true);
  document.addEventListener('mouseout', (event) => { if (!anchorHref(event.relatedTarget)) reportLink(''); }, true);
  window.addEventListener('scroll', () => reportLink(''), true);
  window.addEventListener('blur', () => reportLink(''), true);

  function setNativeValue(input, value) {
    try {
      const proto = input instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
      const setter = Object.getOwnPropertyDescriptor(proto, 'value').set;
      setter.call(input, value);
    } catch (_) { input.value = value; }
    input.dispatchEvent(new Event('input', { bubbles: true }));
    input.dispatchEvent(new Event('change', { bubbles: true }));
  }
  function visiblePasswordInput() {
    const inputs = Array.from(document.querySelectorAll('input[type="password"]'));
    return inputs.find((el) => !el.disabled && !el.readOnly && (el.offsetWidth > 0 || el.offsetHeight > 0)) || inputs[0] || null;
  }
  function usernameInputFor(passwordInput) {
    if (!passwordInput) return null;
    const scope = passwordInput.form || document;
    const candidates = Array.from(scope.querySelectorAll(
      'input[autocomplete="username"], input[type="email"], input[type="text"], input[type="tel"], input[name*="user" i], input[name*="login" i], input[name*="email" i], input[id*="user" i], input[id*="login" i], input[id*="email" i]',
    ));
    const visible = candidates.find((el) => !el.disabled && !el.readOnly && el !== passwordInput && (el.offsetWidth > 0 || el.offsetHeight > 0));
    return visible || candidates.find((el) => el !== passwordInput) || null;
  }
  let lastDetectedKey = '';
  function reportLoginForm() {
    const password = visiblePasswordInput();
    if (!password) return;
    const username = usernameInputFor(password);
    const key = location.hostname + '|' + location.pathname + '|' + (username ? username.value : '');
    if (key === lastDetectedKey) return;
    lastDetectedKey = key;
    post({
      kind: 'login-detected',
      host: location.hostname.replace(/^www\./i, ''),
      username: username ? username.value : '',
      hasUsername: !!username,
    });
  }
  document.addEventListener('submit', (event) => {
    const form = event.target;
    if (!form || !form.querySelector) return;
    const passwordInput = form.querySelector('input[type="password"]');
    if (!passwordInput || !passwordInput.value) return;
    const username = usernameInputFor(passwordInput);
    post({
      kind: 'login-submitted',
      host: location.hostname.replace(/^www\./i, ''),
      username: username ? username.value : '',
      password: passwordInput.value,
      pageUrl: location.href,
    });
  }, true);
  receiveHandlers.remote.push((channel, credentials) => {
    if (channel !== 'autofill:fill' || !credentials) return;
    const password = visiblePasswordInput();
    if (!password) return;
    const username = usernameInputFor(password);
    if (username && typeof credentials.username === 'string') setNativeValue(username, credentials.username);
    if (typeof credentials.password === 'string') setNativeValue(password, credentials.password);
    password.focus();
  });
  function bootLogin() {
    reportLoginForm();
    setTimeout(reportLoginForm, 1200);
    setTimeout(reportLoginForm, 3000);
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', bootLogin, { once: true });
  else bootLogin();

  /* --------------------------- tracker prevention --------------------------- */
  let blockTrackers = true;

  function trackerForHost(host) {
    const h = (host || '').toLowerCase().replace(/\.$/, '');
    for (const domain of TRACKERS) {
      if (h === domain || h.endsWith('.' + domain)) return domain;
    }
    return '';
  }
  function isThirdParty(pageHost, tracker) {
    if (!pageHost) return true;
    return !(pageHost === tracker || pageHost.endsWith('.' + tracker) || tracker.endsWith('.' + pageHost));
  }
  function reportTracker(domain, url, resourceType) {
    post({
      kind: 'tracker',
      domain,
      url: String(url || ''),
      pageHost: location.hostname.replace(/^www\./i, '').toLowerCase(),
      resourceType: resourceType || 'other',
    });
  }
  function checkResourceUrl(raw, resourceType) {
    if (!raw || !blockTrackers) return '';
    let u;
    try { u = new URL(raw, location.href); } catch (_) { return ''; }
    if (!/^https?:$/.test(u.protocol)) return '';
    const host = u.hostname.toLowerCase();
    const tracker = trackerForHost(host);
    if (!tracker) return '';
    const page = location.hostname.replace(/^www\./i, '').toLowerCase();
    if (!isThirdParty(page, tracker)) return '';
    reportTracker(tracker, u.href, resourceType);
    return tracker;
  }

  const scannedEls = new WeakSet();
  let scanTimer = null;
  const pendingScanRoots = new Set();
  function queueScanRoot(node) {
    if (!node || node.nodeType !== 1) return;
    pendingScanRoots.add(node);
    if (scanTimer) return;
    scanTimer = setTimeout(() => {
      scanTimer = null;
      if (document.hidden) {
        pendingScanRoots.clear();
        return;
      }
      const roots = Array.from(pendingScanRoots);
      pendingScanRoots.clear();
      for (const root of roots) scanTree(root);
    }, 250);
  }
  function scanElement(el) {
    if (!(el instanceof Element)) return;
    if (scannedEls.has(el)) return;
    let attr = '';
    let resourceType = 'other';
    const tag = el.tagName.toLowerCase();
    if (tag === 'script') { attr = 'src'; resourceType = 'script'; }
    else if (tag === 'img') { attr = 'src'; resourceType = 'image'; }
    else if (tag === 'iframe') { attr = 'src'; resourceType = 'subFrame'; }
    else if (tag === 'link') { attr = 'href'; resourceType = 'stylesheet'; }
    else if (tag === 'video' || tag === 'audio' || tag === 'source') { attr = 'src'; resourceType = 'media'; }
    else if (tag === 'embed') { attr = 'src'; resourceType = 'object'; }
    else if (tag === 'object') { attr = 'data'; resourceType = 'object'; }
    if (!attr) return;
    const raw = el.getAttribute(attr);
    if (!raw) return;
    scannedEls.add(el);
    checkResourceUrl(raw, resourceType);
  }
  function scanTree(root) {
    if (!root) return;
    if (root.nodeType === 1) scanElement(root);
    if (root.querySelectorAll) {
      const els = root.querySelectorAll('script[src],img[src],iframe[src],link[href],video[src],audio[src],source[src],embed[src],object[data]');
      for (const el of els) scanElement(el);
    }
  }
  if (/^https?:$/.test(location.protocol) && TRACKERS.length) {
    const observer = new MutationObserver((mutations) => {
      if (document.hidden) return;
      for (const m of mutations) {
        if (m.type === 'attributes' && m.target instanceof Element) scanElement(m.target);
        if (m.addedNodes && m.addedNodes.length) {
          for (const node of m.addedNodes) {
            if (node.nodeType === 1) {
              pendingScanRoots.add(node);
              if (scanTimer) continue;
            }
          }
          if (pendingScanRoots.size) queueScanRoot(pendingScanRoots.values().next().value);
        }
      }
    });
    const startObserving = () => observer.observe(document.documentElement || document, {
      childList: true, subtree: true, attributes: true, attributeFilter: ['src', 'href', 'data'],
    });
    if (document.documentElement) startObserving();
    else document.addEventListener('DOMContentLoaded', startObserving, { once: true });
    document.addEventListener('DOMContentLoaded', () => { scanTree(document); }, { once: true });
    window.addEventListener('load', () => { scanTree(document); setTimeout(() => scanTree(document), 600); });
    setTimeout(() => scanTree(document), 300);

    // Block and report dynamic requests to known trackers.
    const origFetch = window.fetch;
    if (origFetch) {
      window.fetch = function (input, init) {
        let url = '';
        try { url = typeof input === 'string' ? input : (input && input.url) || ''; } catch (_) {}
        const tracker = checkResourceUrl(url, 'fetch');
        if (tracker) return Promise.reject(new TypeError('Blocked by Serengeti'));
        return origFetch.apply(this, arguments);
      };
    }
    const XHR = window.XMLHttpRequest;
    if (XHR && XHR.prototype) {
      const origOpen = XHR.prototype.open;
      const origSend = XHR.prototype.send;
      XHR.prototype.open = function (method, url) {
        try {
          if (checkResourceUrl(url, 'xhr')) { this.__sgBlocked = true; return; }
        } catch (_) {}
        this.__sgBlocked = false;
        return origOpen.apply(this, arguments);
      };
      XHR.prototype.send = function () {
        if (this.__sgBlocked) return;
        return origSend.apply(this, arguments);
      };
    }
    if (navigator.sendBeacon) {
      const origBeacon = navigator.sendBeacon.bind(navigator);
      navigator.sendBeacon = function (url, data) {
        if (checkResourceUrl(url, 'ping')) return false;
        return origBeacon(url, data);
      };
    }
    const OrigWebSocket = window.WebSocket;
    if (OrigWebSocket) {
      window.WebSocket = function (url, protocols) {
        let host = '';
        try { host = new URL(url, location.href).hostname.toLowerCase(); } catch (_) {}
        const tracker = trackerForHost(host);
        const page = location.hostname.replace(/^www\./i, '').toLowerCase();
        if (tracker && blockTrackers && isThirdParty(page, tracker)) {
          reportTracker(tracker, url, 'websocket');
          throw new DOMException('Blocked by Serengeti', 'SecurityError');
        }
        return protocols === undefined ? new OrigWebSocket(url) : new OrigWebSocket(url, protocols);
      };
      window.WebSocket.prototype = OrigWebSocket.prototype;
      Object.assign(window.WebSocket, { CONNECTING: 0, OPEN: 1, CLOSING: 2, CLOSED: 3 });
    }
    const OrigEventSource = window.EventSource;
    if (OrigEventSource) {
      window.EventSource = function (url, config) {
        let host = '';
        try { host = new URL(url, location.href).hostname.toLowerCase(); } catch (_) {}
        const tracker = trackerForHost(host);
        const page = location.hostname.replace(/^www\./i, '').toLowerCase();
        if (tracker && blockTrackers && isThirdParty(page, tracker)) {
          reportTracker(tracker, url, 'eventsource');
          throw new DOMException('Blocked by Serengeti', 'SecurityError');
        }
        return config === undefined ? new OrigEventSource(url) : new OrigEventSource(url, config);
      };
      window.EventSource.prototype = OrigEventSource.prototype;
      Object.assign(window.EventSource, { CONNECTING: 0, OPEN: 1, CLOSED: 2 });
    }
  }

})();
