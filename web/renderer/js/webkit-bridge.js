/*
 * WebKitGTK host bridge for the Serengeti shell.
 * Provides the `window.serengeti` API used by the renderer and emulates the
 * Electron <webview> surface on top of native WebKitWebView widgets managed by
 * the Rust host process.
 */
(function () {
  'use strict';

  const pendingInvokes = new Map();
  let invokeSeq = 0;

  function rawInvoke(channel, args) {
    return new Promise((resolve, reject) => {
      const id = ++invokeSeq;
      pendingInvokes.set(id, { resolve, reject });
      try {
        window.webkit.messageHandlers.serengeti.postMessage(JSON.stringify({ id, channel, args }));
      } catch (error) {
        pendingInvokes.delete(id);
        reject(error);
      }
    });
  }

  window.__sgResolve = (id, value) => {
    const entry = pendingInvokes.get(id);
    if (!entry) return;
    pendingInvokes.delete(id);
    entry.resolve(value);
  };
  window.__sgReject = (id, message) => {
    const entry = pendingInvokes.get(id);
    if (!entry) return;
    pendingInvokes.delete(id);
    entry.reject(new Error(String(message == null ? 'Request failed' : message)));
  };

  let listenerSeq = 0;
  const listeners = new Map();

  window.__sgEmit = (channel, payload) => {
    for (const entry of Array.from(listeners.values())) {
      if (entry.channel !== channel) continue;
      try { entry.callback(payload); } catch (error) {
        console.error('[shell] event handler failed (' + channel + '):', error);
      }
    }
  };

  const platform = 'linux';

  window.serengeti = {
    platform,
    versions: {
      electron: 'WebKitGTK 6.0',
      chrome: 'WebKitGTK 6.0',
      node: 'Rust',
      webkit: 'WebKitGTK 6.0',
    },
    invoke(channel, ...args) {
      return rawInvoke(channel, args);
    },
    getPathForFile(file) {
      try {
        if (file && typeof file.path === 'string') return file.path;
        if (file && typeof file.webkitRelativePath === 'string') return file.webkitRelativePath;
      } catch (_) { /* ignore */ }
      return '';
    },
    on(channel, callback) {
      const id = ++listenerSeq;
      listeners.set(id, { channel, callback });
      return id;
    },
    off(id) {
      listeners.delete(id);
    },
  };

  /* ---------------------------------------------------------------------- */
  /* Layout & pointer pass-through telemetry                                 */
  /* ---------------------------------------------------------------------- */

  const baseLayout = {
    chromeBottom: 60,
    sidebarOpen: false,
    fullBleed: true,
    nativeBlur: false,
    activeTabId: null,
    zoom: 1,
    fullScreen: false,
    maximized: false,
    fullscreenIdle: false,
  };
  let layoutTimer = null;
  let lastLayoutSent = '';

  function isVisible(id) {
    const el = document.getElementById(id);
    if (!el || el.hidden) return false;
    const rect = el.getBoundingClientRect();
    return rect.width > 0 && rect.height > 0;
  }

  function sendLayout() {
    layoutTimer = null;
    const appEl = document.getElementById('app');
    const findEl = document.getElementById('find-bar');
    let findRect = null;
    if (findEl && !findEl.hidden) {
      const r = findEl.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) findRect = { x: r.left, y: r.top, w: r.width, h: r.height };
    }
    const captureAll = isVisible('menu-layer') || isVisible('popover-layer') || isVisible('modal-layer') ||
      isVisible('tab-overview') || isVisible('suggestions') || isVisible('drop-overlay');
    const sidebarEl = document.getElementById('sidebar');
    const payload = {
      chromeBottom: baseLayout.chromeBottom,
      sidebarOpen: !!(sidebarEl && !sidebarEl.hidden),
      fullBleed: baseLayout.fullBleed,
      nativeBlur: baseLayout.nativeBlur,
      activeTabId: baseLayout.activeTabId,
      fullScreen: !!(appEl && appEl.classList.contains('is-fullscreen')) || baseLayout.fullScreen,
      maximized: !!(appEl && appEl.classList.contains('is-maximized')) || baseLayout.maximized,
      fullscreenIdle: !!(appEl && appEl.classList.contains('fullscreen-idle')) || baseLayout.fullscreenIdle,
      captureAll,
      findBar: findRect,
      viewportWidth: window.innerWidth,
      viewportHeight: window.innerHeight,
    };
    // The top chrome strip always uses the in-page real-time blur on regular
    // pages, including while the sidebar or menus are open; those surfaces get
    // their own full-page snapshot from the Rust host.
    const pageBlur = !!(baseLayout.nativeBlur && baseLayout.fullBleed &&
      !payload.fullscreenIdle && payload.chromeBottom > 0);
    document.documentElement.classList.toggle('sg-page-blur', pageBlur);
    const serialized = JSON.stringify(payload);
    if (serialized === lastLayoutSent) return;
    lastLayoutSent = serialized;
    syncGlassBackdrops();
    rawInvoke('shell:layout', [payload]).catch(() => {});
  }

  function scheduleLayout() {
    scheduleGlassSync(380);
    if (layoutTimer) return;
    layoutTimer = setTimeout(sendLayout, 0);
  }

  window.serengetiNative = {
    updateLayout(info) {
      if (!info || typeof info !== 'object') return;
      if (typeof info.chromeBottom === 'number') baseLayout.chromeBottom = info.chromeBottom;
      if (typeof info.sidebarOpen === 'boolean') baseLayout.sidebarOpen = info.sidebarOpen;
      if (typeof info.fullBleed === 'boolean') baseLayout.fullBleed = info.fullBleed;
      if (typeof info.nativeBlur === 'boolean') baseLayout.nativeBlur = info.nativeBlur;
      if (info.activeTabId !== undefined) baseLayout.activeTabId = info.activeTabId;
      if (typeof info.zoom === 'number' && info.zoom > 0.05) baseLayout.zoom = info.zoom;
      if (typeof info.fullScreen === 'boolean') baseLayout.fullScreen = info.fullScreen;
      if (typeof info.maximized === 'boolean') baseLayout.maximized = info.maximized;
      if (typeof info.fullscreenIdle === 'boolean') baseLayout.fullscreenIdle = info.fullscreenIdle;
      scheduleLayout();
    },
    layoutChanged() { scheduleLayout(); },
    focusShell() { rawInvoke('shell:focus', []).catch(() => {}); },
    reloadNotifications() { scheduleLayout(); },
  };

  /* ---------------------------------------------------------------------- */
  /* Frosted-glass backdrop alignment for all glass panels                   */
  /* ---------------------------------------------------------------------- */

  const GLASS_SELECTOR = [
    '.chrome-glass',
    '.glass-capsule',
    '.address-shell',
    '.menubar',
    '.tabstrip-wrap[data-layout="separate"]',
    '.tab-pill',
    '.tab-add-button',
    '.topic-chip',
    '.favorites-bar',
    '.find-bar',
    '.menu',
    '.popover',
    '.suggestions-panel',
    '.sidebar',
    '.tab-overview-backdrop',
    '.modal-layer',
    '.sheet',
    '.favorite-sheet .text-input',
    '.bookmark-sheet .text-input',
    '.quick-note-sheet .text-input',
    '.quick-note-sheet .textarea-input',
    '.settings-window',
    '.status-pill',
    '.zoom-hud',
    '.toast',
    '.drop-overlay',
  ].join(',');

  // Glass surfaces that the active guest mirrors as real-time in-page
  // backdrop-filter layers. `blur`/`sat` match the original CSS values (in
  // shell pixels); `order` follows the shell z-index stacking order.
  const GLASS_LAYERS = [
    { sel: '.status-pill', kind: 'status', blur: 24, sat: 1.7, order: 60 },
    { sel: '.suggestions-panel', kind: 'suggestions', blur: 34, sat: 1.8, order: 65 },
    { sel: '.find-bar', kind: 'find', blur: 34, sat: 1.8, order: 70 },
    { sel: '.zoom-hud', kind: 'zoom', blur: 26, sat: 1.8, order: 75 },
    { sel: '.tab-overview-backdrop', kind: 'tab-overview', blur: 34, sat: 1.35, order: 80 },
    { sel: '.popover', kind: 'popover', blur: 34, sat: 1.8, order: 140 },
    { sel: '.menu', kind: 'menu', blur: 34, sat: 1.8, order: 150 },
    { sel: '.modal-layer', kind: 'modal', blur: 10, sat: 1.15, order: 200 },
    { sel: '.sheet.favorite-sheet', kind: 'favorite-sheet', blur: 34, sat: 1.8, order: 201 },
    { sel: '.favorite-sheet .text-input', kind: 'favorite-input', blur: 36, sat: 1.95, order: 202 },
    { sel: '.sheet.bookmark-sheet', kind: 'bookmark-sheet', blur: 34, sat: 1.8, order: 201 },
    { sel: '.bookmark-sheet .text-input', kind: 'bookmark-input', blur: 36, sat: 1.95, order: 202 },
    { sel: '.sheet.quick-note-sheet', kind: 'quick-note-sheet', blur: 34, sat: 1.8, order: 201 },
    { sel: '.quick-note-sheet .text-input', kind: 'quick-note-input', blur: 36, sat: 1.95, order: 202 },
    { sel: '.quick-note-sheet .textarea-input', kind: 'quick-note-textarea', blur: 36, sat: 1.95, order: 202 },
    { sel: '.toast', kind: 'toast', blur: 24, sat: 1.6, order: 320 },
    { sel: '.drop-overlay', kind: 'drop', blur: 8, sat: 1, order: 400 },
  ];

  let glassRaf = null;
  let glassBurstUntil = 0;
  let lastGlassTarget = null;
  let lastGlassSent = '';
  const glassIds = new WeakMap();
  let glassIdSeq = 0;

  function glassIdFor(el) {
    let id = glassIds.get(el);
    if (!id) {
      id = ++glassIdSeq;
      glassIds.set(el, id);
    }
    return id;
  }

  function roundTo(n, digits) {
    const m = Math.pow(10, digits);
    return Math.round(n * m) / m;
  }

  function collectGlassSurfaces() {
    const content = document.getElementById('content');
    if (!content) return null;
    const cr = content.getBoundingClientRect();
    const zoom = baseLayout.zoom > 0.05 ? baseLayout.zoom : 1;
    const surfaces = [];
    for (const spec of GLASS_LAYERS) {
      let els;
      try { els = document.querySelectorAll(spec.sel); } catch (_) { continue; }
      for (const el of els) {
        if (!(el instanceof HTMLElement)) continue;
        const rect = el.getBoundingClientRect();
        if (rect.width < 0.5 || rect.height < 0.5) continue;
        let cs;
        try { cs = getComputedStyle(el); } catch (_) { continue; }
        if (!cs || cs.display === 'none' || cs.visibility === 'hidden') continue;
        const opacity = parseFloat(cs.opacity);
        if (Number.isFinite(opacity) && opacity <= 0.001) continue;
        const rawRadius = cs.borderTopLeftRadius || '0px';
        let radius = parseFloat(rawRadius);
        if (!Number.isFinite(radius)) radius = 0;
        if (rawRadius.trim().endsWith('%')) radius = (Math.min(rect.width, rect.height) * radius) / 100;
        surfaces.push({
          k: spec.kind + ':' + glassIdFor(el),
          x: roundTo(rect.left, 2),
          y: roundTo(rect.top, 2),
          w: roundTo(rect.width, 2),
          h: roundTo(rect.height, 2),
          r: roundTo(radius, 2),
          blur: spec.blur,
          sat: spec.sat,
          order: spec.order,
          opacity: roundTo(Number.isFinite(opacity) ? opacity : 1, 3),
        });
        if (surfaces.length >= 64) break;
      }
      if (surfaces.length >= 64) break;
    }
    return {
      originX: roundTo(cr.left, 2),
      originY: roundTo(cr.top, 2),
      zoom: roundTo(zoom, 4),
      surfaces,
    };
  }

  function syncNativeGlass() {
    const root = document.documentElement;
    if (!root || !root.classList.contains('sg-native-glass') || !baseLayout.nativeBlur) return;
    const active = document.querySelector('.tab-view.active .sg-webview');
    if (!active || typeof active.send !== 'function') return;
    if (active !== lastGlassTarget) {
      lastGlassTarget = active;
      lastGlassSent = '';
    }
    const payload = collectGlassSurfaces();
    if (!payload) return;
    const serialized = JSON.stringify(payload);
    if (serialized === lastGlassSent) return;
    lastGlassSent = serialized;
    try { active.send('sg:glass-blur', payload); } catch (_) { /* ignore */ }
  }

  function syncGlassBackdrops() {
    const root = document.documentElement;
    const w = window.innerWidth || 1440;
    const h = window.innerHeight || 920;
    const bw = w + 'px';
    const bh = h + 'px';
    if (root.style.getPropertyValue('--sg-bw') !== bw) root.style.setProperty('--sg-bw', bw);
    if (root.style.getPropertyValue('--sg-bh') !== bh) root.style.setProperty('--sg-bh', bh);
    const els = document.querySelectorAll(GLASS_SELECTOR);
    for (const el of els) {
      const rect = el.getBoundingClientRect();
      if (rect.width < 1 || rect.height < 1) continue;
      const bx = (-rect.left) + 'px';
      const by = (-rect.top) + 'px';
      if (el.style.getPropertyValue('--sg-bx') !== bx) el.style.setProperty('--sg-bx', bx);
      if (el.style.getPropertyValue('--sg-by') !== by) el.style.setProperty('--sg-by', by);
    }
    syncNativeGlass();
  }

  function scheduleGlassSync(burstMs = 0) {
    if (burstMs > 0) {
      glassBurstUntil = Math.max(glassBurstUntil, performance.now() + burstMs);
    }
    if (glassRaf !== null) return;
    const step = () => {
      syncGlassBackdrops();
      if (performance.now() < glassBurstUntil) {
        glassRaf = requestAnimationFrame(step);
      } else {
        glassRaf = null;
      }
    };
    glassRaf = requestAnimationFrame(step);
  }

  let backdropFrontSlot = 'b';
  let backdropLastAt = 0;
  let backdropIntervalMs = 32;
  // Motion compensation is temporarily disabled while we verify that the
  // remaining scroll jitter comes from the snapshot shift rather than the
  // crossfade. Set to true to re-enable translated backdrop layers.
  const SCROLL_SHIFT_ENABLED = false;
  let backdropBand = false;
  let backdropMaxShift = 0;
  let backdropScrollY = 0;
  let backdropLag = 0;
  let backdropBusy = false;
  let backdropLoading = false;
  let pendingBackdropPayload = null;
  let backdropTransitionTimer = 0;
  const backdropSlotRefs = { a: 0, b: 0 };
  const backdropSlotShifts = { a: '', b: '' };

  function updateScrollShifts() {
    const root = document.documentElement;
    for (const slot of ['a', 'b']) {
      let value = '0px';
      if (SCROLL_SHIFT_ENABLED && backdropBand) {
        let raw = backdropScrollY - (backdropSlotRefs[slot] || 0);
        if (!Number.isFinite(raw) || raw < 0) raw = 0;
        if (raw > backdropMaxShift) raw = backdropMaxShift;
        // Integer CSS pixels avoid sub-pixel re-sampling shimmer while the
        // compositor translates the layer via translate3d.
        value = Math.round(raw) + 'px';
      }
      if (backdropSlotShifts[slot] !== value) {
        backdropSlotShifts[slot] = value;
        root.style.setProperty(slot === 'a' ? '--sg-shift-a' : '--sg-shift-b', value);
      }
    }
  }

  function swapBackdropLayer(url, band, scrollRef, modeChanged) {
    const root = document.documentElement;
    const backSlot = backdropFrontSlot === 'a' ? 'b' : 'a';
    const prefix = band ? '--sg-band-' : '--sg-backdrop-';
    const urlValue = 'url("' + url + '")';
    root.style.setProperty(prefix + backSlot, urlValue);
    if (modeChanged) {
      // When switching between band and full modes, initialize both layers
      // of the new mode to the incoming image so the crossfade never fades
      // from a stale/transparent layer (which would flash the glass).
      root.style.setProperty(prefix + 'a', urlValue);
      root.style.setProperty(prefix + 'b', urlValue);
    }
    if (band) {
      backdropSlotRefs[backSlot] = scrollRef;
      if (modeChanged) { backdropSlotRefs.a = scrollRef; backdropSlotRefs.b = scrollRef; }
    }
    backdropFrontSlot = backSlot;
    root.classList.toggle('sg-backdrop-front-a', backdropFrontSlot === 'a');
    root.classList.toggle('sg-backdrop-front-b', backdropFrontSlot === 'b');
  }

  function updateBackdropTransition() {
    const now = performance.now();
    if (backdropLastAt > 0) {
      const dt = now - backdropLastAt;
      if (dt >= 4 && dt <= 140) {
        backdropIntervalMs = backdropIntervalMs * 0.55 + dt * 0.45;
      }
    }
    backdropLastAt = now;
    // Keep each fade shorter than the typical snapshot interval; the queue
    // below also prevents overlapping opacity transitions.
    const duration = Math.max(10, Math.min(42, Math.round(backdropIntervalMs * 0.78)));
    document.documentElement.style.setProperty('--sg-crossfade-ms', duration + 'ms');
    return duration;
  }

  window.serengeti.on('shell:scroll', (payload) => {
    const y = Number(payload && payload.y);
    if (!Number.isFinite(y)) return;
    backdropScrollY = Math.max(0, y);
    updateScrollShifts();
  });

  function applyBackdropPayload(payload) {
    const root = document.documentElement;
    const rootStyle = root.style;
    const band = !!(payload.band && payload.bandHeight);
    const modeChanged = band !== backdropBand;
    let scrollRef = Number(payload.scrollY);
    if (!Number.isFinite(scrollRef)) scrollRef = backdropScrollY;
    if (band) {
      // Smooth the estimated capture lag so small timing variations between
      // snapshots don't alternate the shift and make the blur tremble.
      const rawLag = backdropScrollY - scrollRef;
      if (Number.isFinite(rawLag) && rawLag >= 0 && rawLag <= 120) {
        backdropLag = backdropLag > 0 ? backdropLag * 0.65 + rawLag * 0.35 : rawLag;
        scrollRef = backdropScrollY - backdropLag;
      } else if (rawLag < 0) {
        backdropLag = 0;
      }
      backdropBand = true;
      backdropMaxShift = Math.max(0, Number(payload.maxShift) || 0);
      root.classList.add('sg-backdrop-band');
      rootStyle.setProperty('--sg-band-h', payload.bandHeight + 'px');
      rootStyle.setProperty('--sg-band-max-shift', backdropMaxShift + 'px');
    } else {
      backdropBand = false;
      backdropMaxShift = 0;
      root.classList.remove('sg-backdrop-band');
      rootStyle.setProperty('--sg-band-max-shift', '0px');
      rootStyle.setProperty('--sg-backdrop', 'url("' + payload.url + '")');
      rootStyle.setProperty('--sg-backdrop-soft', 'url("' + (payload.softUrl || payload.url) + '")');
    }
    const duration = updateBackdropTransition();
    swapBackdropLayer(payload.url, band, scrollRef, modeChanged);
    updateScrollShifts();
    scheduleGlassSync(60);
    // Never start another opacity swap until this crossfade has finished.
    backdropBusy = true;
    if (backdropTransitionTimer) clearTimeout(backdropTransitionTimer);
    backdropTransitionTimer = setTimeout(() => {
      backdropTransitionTimer = 0;
      backdropBusy = false;
      pumpBackdrop();
    }, duration + 8);
  }

  function pumpBackdrop() {
    if (backdropBusy || backdropLoading || !pendingBackdropPayload) return;
    const payload = pendingBackdropPayload;
    pendingBackdropPayload = null;
    backdropLoading = true;
    const img = new Image();
    let started = false;
    let settled = false;
    const proceed = () => {
      if (settled) return;
      settled = true;
      backdropLoading = false;
      applyBackdropPayload(payload);
      pumpBackdrop();
    };
    const startDecode = () => {
      if (started) return;
      started = true;
      if (img.decode && typeof img.decode === 'function') {
        img.decode().then(proceed, proceed);
      } else {
        proceed();
      }
    };
    img.onload = startDecode;
    img.onerror = proceed;
    img.src = payload.url;
    if (img.complete && img.naturalWidth > 0) startDecode();
  }

  window.serengeti.on('shell:backdrop', (payload) => {
    if (!payload || !payload.url) return;
    pendingBackdropPayload = payload;
    pumpBackdrop();
  });

  // The guest preload acknowledges real-time in-page blur support; from then
  // on shell surfaces only paint their tint/border/shadow over guest blur
  // layers and the Rust snapshots are no longer requested.
  window.serengeti.on('shell:menu-overlay', (payload) => {
    document.documentElement.classList.toggle('sg-menu-mirrored', !!(payload && payload.active));
  });

  window.serengeti.on('shell:native-glass', (payload) => {
    const active = !!(payload && payload.active);
    document.documentElement.classList.toggle('sg-native-glass', active);
    lastGlassTarget = null;
    lastGlassSent = '';
    scheduleGlassSync(360);
  });

  function installLayoutObservers() {
    const ids = ['menu-layer', 'popover-layer', 'modal-layer', 'tab-overview', 'suggestions', 'drop-overlay', 'find-bar', 'sidebar', 'tabstrip', 'favorites-bar', 'chrome', 'toast-layer', 'status-pill', 'zoom-hud'];
    const observer = new MutationObserver(() => scheduleLayout());
    for (const id of ids) {
      const el = document.getElementById(id);
      if (el) observer.observe(el, { attributes: true, attributeFilter: ['hidden', 'class'], childList: true, subtree: false });
    }
    // Content changes inside floating layers (submenus, async popover content,
    // toast/status text, zoom HUD value) can resize glass surfaces without a
    // class/hidden flip; mirror the new geometry as soon as they happen.
    const glassContentIds = ['menu-layer', 'popover-layer', 'modal-layer', 'tab-overview', 'suggestions', 'drop-overlay', 'toast-layer', 'status-pill', 'zoom-hud'];
    const contentObserver = new MutationObserver(() => scheduleGlassSync(420));
    for (const id of glassContentIds) {
      const el = document.getElementById(id);
      if (el) contentObserver.observe(el, { childList: true, subtree: true, characterData: true });
    }
    const appEl = document.getElementById('app');
    if (appEl) observer.observe(appEl, { attributes: true, attributeFilter: ['class', 'data-platform'] });
    const bodyObserver = new MutationObserver(() => {
      scheduleGlassSync(520);
      scheduleLayout();
    });
    bodyObserver.observe(document.body, { attributes: true, attributeFilter: ['class', 'style'] });
    window.addEventListener('resize', () => { scheduleGlassSync(300); scheduleLayout(); });
    document.addEventListener('transitionend', () => scheduleGlassSync(140), true);
    document.addEventListener('animationend', () => scheduleGlassSync(140), true);
  }

  /* ---------------------------------------------------------------------- */
  /* Electron <webview> emulation                                            */
  /* ---------------------------------------------------------------------- */

  const guestEls = new Map();
  let guestSeq = 0;

  function dispatchGuestEvent(guestId, type, data) {
    const el = guestEls.get(Number(guestId));
    if (!el) return;
    try { el.__sgGuestEvent(type, data || {}); } catch (error) { console.error('[webview] event failed:', type, error); }
  }

  window.serengeti.on('bridge:guest-event', (payload) => {
    if (!payload || !payload.guestId) return;
    dispatchGuestEvent(payload.guestId, payload.type, payload.data);
  });

  function createGuestElement() {
    const el = document.createElement('div');
    el.className = 'sg-webview';
    const guestId = ++guestSeq;
    guestEls.set(guestId, el);
    const gstate = {
      url: '',
      title: '',
      canGoBack: false,
      canGoForward: false,
      loading: false,
      internal: false,
      partition: '',
    };
    let cssSeq = 0;

    el.getWebContentsId = () => guestId;
    el.getURL = () => gstate.url;
    el.canGoBack = () => gstate.canGoBack;
    el.canGoForward = () => gstate.canGoForward;
    el.getTitle = () => gstate.title;
    el.isLoading = () => gstate.loading;

    el.loadURL = (url) => {
      const target = String(url == null ? '' : url);
      gstate.url = target;
      return rawInvoke('guest:load', [{ guestId, url: target }]).then(() => undefined);
    };
    el.reload = () => rawInvoke('guest:reload', [{ guestId, ignoreCache: false }]).then(() => undefined);
    el.reloadIgnoringCache = () => rawInvoke('guest:reload', [{ guestId, ignoreCache: true }]).then(() => undefined);
    el.stop = () => rawInvoke('guest:stop', [{ guestId }]).then(() => undefined);
    el.goBack = () => rawInvoke('guest:back', [{ guestId }]).then(() => undefined);
    el.goForward = () => rawInvoke('guest:forward', [{ guestId }]).then(() => undefined);
    el.setAudioMuted = (muted) => rawInvoke('guest:set-muted', [{ guestId, muted: !!muted }]).then(() => undefined);
    el.setZoomFactor = (zoom) => rawInvoke('guest:set-zoom', [{ guestId, zoom: Number(zoom) || 1 }]).then(() => undefined);
    el.focus = () => rawInvoke('guest:focus', [{ guestId }]).then(() => undefined).catch(() => {});
    el.send = (channel, payload) => rawInvoke('guest:message', [{ guestId, channel: String(channel), payload: payload == null ? null : payload }]).then(() => undefined);
    el.findInPage = (text, options) => rawInvoke('guest:find', [{ guestId, text: String(text || ''), options: options || {} }]).then(() => undefined).catch(() => {});
    el.stopFindInPage = (action) => rawInvoke('guest:stop-find', [{ guestId, action: String(action || 'clearSelection') }]).then(() => undefined).catch(() => {});
    el.executeJavaScript = (code) => rawInvoke('guest:exec', [{ guestId, code: String(code == null ? '' : code) }]);
    el.insertCSS = (css) => {
      const key = 'sgcss_' + guestId + '_' + (++cssSeq);
      const js = '(function(){var s=document.getElementById(' + JSON.stringify(key) + ');if(!s){s=document.createElement("style");s.id=' + JSON.stringify(key) + ';(document.head||document.documentElement).appendChild(s);}s.textContent=' + JSON.stringify(String(css || '')) + ';return true;})()';
      return el.executeJavaScript(js).then(() => key);
    };
    el.removeInsertedCSS = (key) => {
      const js = '(function(){var s=document.getElementById(' + JSON.stringify(String(key || '')) + ');if(s)s.remove();return true;})()';
      return el.executeJavaScript(js).then(() => undefined);
    };
    el.remove = () => {
      try { rawInvoke('guest:destroy', [{ guestId }]).catch(() => {}); } catch (_) { /* ignore */ }
      guestEls.delete(guestId);
      if (el.parentNode) el.parentNode.removeChild(el);
    };

    const origSetAttribute = el.setAttribute.bind(el);
    el.setAttribute = (name, value) => {
      origSetAttribute(name, value);
      const key = String(name).toLowerCase();
      if (key === 'partition') gstate.partition = String(value);
      if (key === 'src') {
        const url = String(value == null ? '' : value);
        gstate.url = url;
        gstate.internal = el.dataset.internal === 'true';
        rawInvoke('guest:create', [{
          guestId,
          tabId: el.dataset.tabId || '',
          url,
          internal: gstate.internal,
          partition: gstate.partition,
        }]).catch((error) => console.error('[webview] create failed:', error));
      }
    };

    el.__sgGuestEvent = (type, data) => {
      if (type === 'state') {
        if (typeof data.url === 'string' && data.url) gstate.url = data.url;
        if (typeof data.title === 'string') gstate.title = data.title;
        if (typeof data.canGoBack === 'boolean') gstate.canGoBack = data.canGoBack;
        if (typeof data.canGoForward === 'boolean') gstate.canGoForward = data.canGoForward;
        if (typeof data.loading === 'boolean') gstate.loading = data.loading;
        return;
      }
      if (type === 'ipc-message') {
        const ev = new Event('ipc-message');
        ev.channel = data.channel;
        ev.args = [data.payload];
        el.dispatchEvent(ev);
        return;
      }
      const ev = new Event(type);
      const payload = data && typeof data === 'object' ? data : {};
      for (const key of Object.keys(payload)) {
        try { ev[key] = payload[key]; } catch (_) { /* ignore */ }
      }
      el.dispatchEvent(ev);
    };

    return el;
  }

  window.SerengetiWebView = { create: createGuestElement };

  document.addEventListener('DOMContentLoaded', () => {
    installLayoutObservers();
    scheduleGlassSync(600);
    scheduleLayout();
  });
})();
