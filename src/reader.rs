use crate::*;

pub(crate) const READABILITY_JS: &str = include_str!("../Readability.js");


pub(crate) fn tab_thumbnail_key(webview: &WebView) -> usize {
    webview.as_ptr() as usize
}


pub(crate) fn reader_mode_active_key(key: usize) -> bool {
    READER_MODE_TABS.with(|tabs| tabs.borrow().contains(&key))
}


pub(crate) fn reader_mode_active(webview: &WebView) -> bool {
    reader_mode_active_key(tab_thumbnail_key(webview))
}


pub(crate) fn set_reader_mode_active_key(key: usize, active: bool) {
    READER_MODE_TABS.with(|tabs| {
        if active {
            tabs.borrow_mut().insert(key);
        } else {
            tabs.borrow_mut().remove(&key);
        }
    });
}


pub(crate) fn capture_tab_thumbnail(webview: &WebView) {
    let key = tab_thumbnail_key(webview);
    let weak = webview.downgrade();
    webview.snapshot(
        SnapshotRegion::Visible,
        SnapshotOptions::NONE,
        None::<&gio::Cancellable>,
        move |result| {
            if let Ok(texture) = result {
                if weak.upgrade().is_some() {
                    TAB_THUMBNAILS.with(|thumbnails| {
                        thumbnails.borrow_mut().insert(key, texture);
                    });
                }
            }
        },
    );
}


pub(crate) fn cached_tab_thumbnail(webview: &WebView) -> Option<gdk::Texture> {
    let key = tab_thumbnail_key(webview);
    TAB_THUMBNAILS.with(|thumbnails| thumbnails.borrow().get(&key).cloned())
}


/// Включает стандартные элементы управления у видео/аудио под курсором
/// (или у первого медиаэлемента на странице, если под курсором его нет).
pub(crate) fn show_media_controls(webview: &WebView, x: f64, y: f64) {
    let script = format!(
        r#"(function() {{
            var el = document.elementFromPoint({x}, {y});
            var media = el && el.closest ? el.closest('video,audio') : null;
            if (!media) {{
                var all = document.querySelectorAll('video,audio');
                for (var i = 0; i < all.length; i++) {{
                    if (!all[i].paused) {{ media = all[i]; break; }}
                }}
                if (!media && all.length > 0) media = all[0];
            }}
            if (!media) return 'NONE';
            media.controls = true;
            media.setAttribute('controls', '');
            return media.tagName;
        }})();"#,
        x = x.round() as i32,
        y = y.round() as i32
    );
    webview.evaluate_javascript(&script, None, None, None::<&gio::Cancellable>, |_| {});
}


pub(crate) fn toggle_reader(webview: &WebView, settings: &Settings) {
    let webview_key = tab_thumbnail_key(webview);
    let webview_clone = webview.clone();
    let font_size = settings.get_int("reader_font_size", 18).clamp(14, 28);
    let theme_setting = settings.get("reader_theme", "auto");
    let dark_system = theme_prefers_dark(settings);
    let effective_theme = if theme_setting == "auto" {
        if dark_system { "dark" } else { "light" }
    } else {
        theme_setting.as_str()
    };
    let css_literal = format!("{:?}", reader_css_for(settings));
    let theme_literal = json_string(effective_theme);
    let bar_title_literal = json_string(tr("Режим чтения", "Reader Mode"));
    let font_down_literal = json_string(tr("Уменьшить шрифт", "Decrease text size"));
    let font_up_literal = json_string(tr("Увеличить шрифт", "Increase text size"));
    let theme_title_literal = json_string(tr("Сменить тему", "Switch theme"));
    let exit_title_literal = json_string(tr("Закрыть режим чтения", "Exit Reader Mode"));

    webview.evaluate_javascript(
        "window._serengeti_reader_active === true",
        None,
        None,
        None::<&webkit6::gio::Cancellable>,
        move |result| {
                let is_active = result
                    .ok()
                    .map(|v| v.to_str().to_string() == "true")
                    .unwrap_or(false);

                if is_active {
                    set_reader_mode_active_key(webview_key, false);
                    webview_clone.evaluate_javascript(
                        "if (window._serengeti_restore) { window._serengeti_restore(); }",
                        None,
                        None,
                        None::<&webkit6::gio::Cancellable>,
                        |_| {},
                    );
                } else {
                    let script = format!(
                        r#"(function() {{
                            if (!window._serengeti_original) {{
                                window._serengeti_original = document.documentElement.outerHTML;
                                window._serengeti_restore = function() {{
                                    document.open();
                                    document.write(window._serengeti_original);
                                    document.close();
                                    window._serengeti_reader_active = false;
                                    try {{
                                        if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.serengeti) {{
                                            window.webkit.messageHandlers.serengeti.postMessage('reader-exit');
                                        }}
                                    }} catch (e) {{}}
                                }};
                            }}
                            if (typeof Readability === 'undefined') {{
                                {js}
                            }}
                            try {{
                                var article = new Readability(document).parse();
                                if (!article || !article.content) {{
                                    return 'NO_ARTICLE';
                                }}
                                document.body.innerHTML = article.content;
                                var style = document.createElement('style');
                                style.id = 'serengeti-reader-style';
                                style.textContent = {css};
                                document.head.appendChild(style);
                                var themes = {{
                                    light: {{ bg: '#ffffff', text: '#1d1d1f', link: '#0066cc', code: '#f2f2f4', bar: 'rgba(250,250,252,0.86)', border: 'rgba(0,0,0,0.12)' }},
                                    sepia: {{ bg: '#f4ecd8', text: '#3d3223', link: '#8a5a1f', code: '#e8ddc4', bar: 'rgba(244,236,216,0.86)', border: 'rgba(61,50,35,0.16)' }},
                                    dark: {{ bg: '#1c1c1e', text: '#e5e5e7', link: '#64b5ff', code: '#2c2c2e', bar: 'rgba(36,36,38,0.86)', border: 'rgba(255,255,255,0.14)' }}
                                }};
                                var order = ['light', 'sepia', 'dark'];
                                var currentTheme = {theme};
                                if (!themes[currentTheme]) currentTheme = 'light';
                                var fontSize = {font};
                                function applyTheme(name) {{
                                    var t = themes[name] || themes.light;
                                    var root = document.documentElement.style;
                                    root.setProperty('--reader-bg', t.bg);
                                    root.setProperty('--reader-text', t.text);
                                    root.setProperty('--reader-link', t.link);
                                    root.setProperty('--reader-code-bg', t.code);
                                    root.setProperty('--reader-bar-bg', t.bar);
                                    root.setProperty('--reader-bar-border', t.border);
                                    currentTheme = name;
                                    window._serengeti_reader_theme = name;
                                }}
                                function applyFont(size) {{
                                    fontSize = Math.max(14, Math.min(32, size));
                                    document.documentElement.style.setProperty('--reader-font-size', fontSize + 'px');
                                }}
                                applyTheme(currentTheme);
                                applyFont(fontSize);
                                var bar = document.createElement('div');
                                bar.id = 'serengeti-reader-bar';
                                var label = document.createElement('span');
                                label.className = 'rs-title';
                                label.textContent = {bar_title};
                                bar.appendChild(label);
                                function makeButton(text, title, handler) {{
                                    var b = document.createElement('button');
                                    b.type = 'button';
                                    b.textContent = text;
                                    b.title = title;
                                    b.setAttribute('aria-label', title);
                                    b.addEventListener('click', handler);
                                    bar.appendChild(b);
                                }}
                                makeButton('A−', {font_down_title}, function() {{ applyFont(fontSize - 1); }});
                                makeButton('A+', {font_up_title}, function() {{ applyFont(fontSize + 1); }});
                                makeButton('◐', {theme_title}, function() {{
                                    var next = order[(order.indexOf(currentTheme) + 1) % order.length];
                                    applyTheme(next);
                                }});
                                makeButton('✕', {exit_title}, function() {{
                                    if (window._serengeti_restore) window._serengeti_restore();
                                }});
                                document.body.insertBefore(bar, document.body.firstChild);
                                window._serengeti_reader_active = true;
                                try {{
                                    if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.serengeti) {{
                                        window.webkit.messageHandlers.serengeti.postMessage('reader-enter');
                                    }}
                                }} catch (e) {{}}
                                return 'OK';
                            }} catch (e) {{
                                return 'ERROR: ' + e.message;
                            }}
                        }})();"#,
                        js = READABILITY_JS,
                        css = css_literal,
                        theme = theme_literal,
                        font = font_size,
                        bar_title = bar_title_literal,
                        font_down_title = font_down_literal,
                        font_up_title = font_up_literal,
                        theme_title = theme_title_literal,
                        exit_title = exit_title_literal,
                    );

                    webview_clone.evaluate_javascript(
                        &script,
                        None,
                        None,
                        None::<&webkit6::gio::Cancellable>,
                        move |result| {
                            let s = result
                                .ok()
                                .map(|v| v.to_str().to_string())
                                .unwrap_or_default();
                            if s == "NO_ARTICLE" {
                                set_reader_mode_active_key(webview_key, false);
                                eprintln!("Reader Mode: статья не найдена");
                            } else if s.starts_with("ERROR") {
                                set_reader_mode_active_key(webview_key, false);
                                eprintln!("Reader Mode: {}", s);
                            } else if s == "OK" {
                                set_reader_mode_active_key(webview_key, true);
                            }
                        },
                    );
                }
        },
    );
}
