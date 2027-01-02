/*
 * Mirrored menu layer for the unified GTK/GSK scene.
 *
 * The shell keeps the real menu DOM for input, geometry and state, but renders
 * it transparently. This overlay WebView paints the same menu markup above a
 * GPU-blurred copy of the complete base scene (page + browser chrome), so the
 * menu backdrop blurs both the website and the browser interface behind it.
 */
(function () {
  'use strict';

  const layer = document.getElementById('menu-layer');
  const app = document.getElementById('app');

  function syncAttributes(el, tpl) {
    const cls = tpl.getAttribute('class') || '';
    if (el.getAttribute('class') !== cls) el.setAttribute('class', cls);
    const style = tpl.getAttribute('style') || '';
    if (el.getAttribute('style') !== style) el.setAttribute('style', style);
    const html = tpl.innerHTML;
    if (el.innerHTML !== html) el.innerHTML = html;
  }

  window.__sgOverlayUpdate = function (data) {
    if (!data || typeof data !== 'object') return;
    const root = document.documentElement;

    if (data.theme) root.dataset.theme = String(data.theme);
    if (typeof data.htmlClass === 'string') {
      root.className = data.htmlClass;
    }
    if (typeof data.rootStyle === 'string') {
      if (data.rootStyle) root.setAttribute('style', data.rootStyle);
      else root.removeAttribute('style');
    }
    if (typeof data.bodyClass === 'string') document.body.className = data.bodyClass;
    if (app && typeof data.appClass === 'string') {
      const isMax = /\bis-maximized\b/.test(data.appClass);
      const isFullscreen = /\bis-fullscreen\b/.test(data.appClass);
      const isPrivate = /\bis-private\b/.test(data.appClass);
      app.classList.toggle('is-maximized', isMax);
      app.classList.toggle('is-fullscreen', isFullscreen);
      app.classList.toggle('is-private', isPrivate);
    }

    const html = typeof data.html === 'string' ? data.html : '';
    if (!html) {
      while (layer.firstChild) layer.removeChild(layer.firstChild);
      layer.hidden = true;
      return;
    }

    const template = document.createElement('div');
    template.innerHTML = html;
    const next = Array.from(template.children);

    // Reconcile child menus by index. Existing `.menu` nodes are updated in
    // place so their entry animation (and focus/geometry) never restarts on
    // submenu hover updates.
    while (layer.children.length > next.length) {
      layer.lastElementChild.remove();
    }
    for (let i = 0; i < next.length; i++) {
      const tpl = next[i];
      const existing = layer.children[i];
      if (!existing) {
        layer.appendChild(tpl.cloneNode(true));
      } else {
        syncAttributes(existing, tpl);
      }
    }
    layer.hidden = !!data.hidden;
  };
})();
