use crate::*;

#[derive(Clone, Copy)]
pub(crate) struct ReaderTheme {
    bg: &'static str,
    text: &'static str,
    link: &'static str,
    code_bg: &'static str,
    bar_bg: &'static str,
    bar_border: &'static str,
}


pub(crate) fn reader_theme_colors(name: &str, dark_system: bool) -> ReaderTheme {
    match name {
        "light" => ReaderTheme {
            bg: "#ffffff",
            text: "#1d1d1f",
            link: "#0066cc",
            code_bg: "#f2f2f4",
            bar_bg: "rgba(250, 250, 252, 0.86)",
            bar_border: "rgba(0, 0, 0, 0.12)",
        },
        "sepia" => ReaderTheme {
            bg: "#f4ecd8",
            text: "#3d3223",
            link: "#8a5a1f",
            code_bg: "#e8ddc4",
            bar_bg: "rgba(244, 236, 216, 0.86)",
            bar_border: "rgba(61, 50, 35, 0.16)",
        },
        "dark" => ReaderTheme {
            bg: "#1c1c1e",
            text: "#e5e5e7",
            link: "#64b5ff",
            code_bg: "#2c2c2e",
            bar_bg: "rgba(36, 36, 38, 0.86)",
            bar_border: "rgba(255, 255, 255, 0.14)",
        },
        _ if dark_system => ReaderTheme {
            bg: "#1c1c1e",
            text: "#e5e5e7",
            link: "#64b5ff",
            code_bg: "#2c2c2e",
            bar_bg: "rgba(36, 36, 38, 0.86)",
            bar_border: "rgba(255, 255, 255, 0.14)",
        },
        _ => ReaderTheme {
            bg: "#ffffff",
            text: "#1d1d1f",
            link: "#0066cc",
            code_bg: "#f2f2f4",
            bar_bg: "rgba(250, 250, 252, 0.86)",
            bar_border: "rgba(0, 0, 0, 0.12)",
        },
    }
}


pub(crate) fn reader_css_for(settings: &Settings) -> String {
    let font_size = settings.get_int("reader_font_size", 18).clamp(14, 28);
    let width = match settings.get("reader_width", "medium").as_str() {
        "narrow" => 600,
        "wide" => 900,
        _ => 720,
    };
    let theme_setting = settings.get("reader_theme", "auto");
    let dark_system = theme_prefers_dark(settings);
    let effective = if theme_setting == "auto" {
        if dark_system { "dark" } else { "light" }
    } else {
        theme_setting.as_str()
    };
    let colors = reader_theme_colors(effective, dark_system);
    format!(
        r#"<style>
:root {{
    --reader-font-size: {font}px;
    --reader-bg: {bg};
    --reader-text: {text};
    --reader-link: {link};
    --reader-code-bg: {code_bg};
    --reader-bar-bg: {bar_bg};
    --reader-bar-border: {bar_border};
}}
html, body {{
    background: var(--reader-bg) !important;
    color: var(--reader-text) !important;
}}
body {{
    background: var(--reader-bg) !important;
    color: var(--reader-text) !important;
    font-family: Georgia, "Times New Roman", serif !important;
    line-height: 1.72 !important;
    max-width: {width}px !important;
    width: auto !important;
    margin: 64px auto 48px !important;
    padding: 0 22px !important;
    font-size: var(--reader-font-size) !important;
    transition: background-color 160ms ease, color 160ms ease !important;
}}
body * {{ color: inherit !important; }}
h1, h2, h3, h4, h5, h6 {{ font-family: -apple-system, BlinkMacSystemFont, "SF Pro Display", "Segoe UI", sans-serif !important; line-height: 1.25 !important; letter-spacing: -0.015em; }}
h1 {{ font-size: 1.75em !important; margin-top: 0 !important; }}
a, a * {{ color: var(--reader-link) !important; }}
img, video, iframe, figure {{ max-width: 100% !important; height: auto !important; }}
figure {{ margin: 1.4em 0 !important; }}
pre, code {{ background: var(--reader-code-bg) !important; padding: 2px 6px !important; border-radius: 5px !important; font-family: ui-monospace, SFMono-Regular, Menlo, monospace !important; font-size: 0.86em !important; }}
pre {{ padding: 12px 14px !important; overflow-x: auto !important; }}
blockquote {{ border-left: 3px solid var(--reader-link) !important; margin-left: 0 !important; padding-left: 16px !important; opacity: 0.9; }}
#serengeti-reader-bar {{
    position: fixed !important;
    top: 0 !important; left: 0 !important; right: 0 !important;
    z-index: 2147483647 !important;
    display: flex !important;
    align-items: center !important;
    gap: 6px !important;
    padding: 8px 14px !important;
    background: var(--reader-bar-bg) !important;
    border-bottom: 1px solid var(--reader-bar-border) !important;
    -webkit-backdrop-filter: blur(18px) saturate(1.5) !important;
    backdrop-filter: blur(18px) saturate(1.5) !important;
    font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI", sans-serif !important;
    font-size: 12px !important;
    color: var(--reader-text) !important;
}}
#serengeti-reader-bar .rs-title {{ margin-right: auto !important; font-weight: 600 !important; opacity: 0.78; }}
#serengeti-reader-bar button {{
    appearance: none !important;
    border: 1px solid var(--reader-bar-border) !important;
    background: transparent !important;
    color: var(--reader-text) !important;
    border-radius: 7px !important;
    min-width: 30px !important;
    height: 28px !important;
    padding: 0 9px !important;
    font: inherit !important;
    font-weight: 600 !important;
    cursor: pointer !important;
}}
#serengeti-reader-bar button:hover {{ background: rgba(127, 127, 127, 0.18) !important; }}
</style>"#,
        font = font_size,
        width = width,
        bg = colors.bg,
        text = colors.text,
        link = colors.link,
        code_bg = colors.code_bg,
        bar_bg = colors.bar_bg,
        bar_border = colors.bar_border,
    )
}


/// Возвращает true, если в системе включена тёмная тема.
/// Основной источник — настройка GNOME color-scheme, запасной — имя GTK-темы.
pub(crate) fn system_prefers_dark() -> bool {
    if let Some(source) = gio::SettingsSchemaSource::default() {
        if source.lookup("org.gnome.desktop.interface", true).is_some() {
            let settings = gio::Settings::new("org.gnome.desktop.interface");
            return settings.get::<String>("color-scheme") == "prefer-dark";
        }
    }

    if let Some(settings) = gtk4::Settings::default() {
        if let Some(theme) = settings.gtk_theme_name() {
            let theme = theme.to_lowercase();
            return theme.ends_with("-dark") || theme.ends_with(":dark");
        }
    }

    false
}


pub(crate) const THEME_SETTING_KEY: &str = "theme";

pub(crate) const TRANSPARENCY_SETTING_KEY: &str = "transparency";


pub(crate) fn theme_preference(settings: &Settings) -> String {
    match settings.get(THEME_SETTING_KEY, "auto").as_str() {
        "dark" => "dark".to_string(),
        "light" => "light".to_string(),
        _ => "auto".to_string(),
    }
}


pub(crate) fn theme_prefers_dark(settings: &Settings) -> bool {
    match theme_preference(settings).as_str() {
        "dark" => true,
        "light" => false,
        _ => system_prefers_dark(),
    }
}


pub(crate) fn page_theme(settings: &Settings) -> &'static str {
    let theme_mode = theme_preference(settings);
    let dark = match theme_mode.as_str() {
        "dark" => true,
        "light" => false,
        _ => system_prefers_dark(),
    };
    if dark { "dark" } else { "light" }
}


/// Обновляет тему уже открытых стартовых страниц без перезагрузки вкладки.
pub(crate) fn update_start_pages_theme(window: &Window, dark: bool, mode: &str) {
    let mut webviews = Vec::new();
    collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut webviews);

    let theme = if dark { "dark" } else { "light" };
    for webview in webviews {
        let is_start = webview
            .uri()
            .map(|uri| is_start_page(&uri))
            .unwrap_or(false);
        if is_start {
            let script = format!(
                "document.documentElement.setAttribute('data-theme', '{theme}');\
                 document.documentElement.setAttribute('data-theme-mode', '{mode}');\
                 if (window._serengetiSyncTheme) window._serengetiSyncTheme();",
                theme = theme,
                mode = mode
            );
            webview.evaluate_javascript(&script, None, None, None::<&gio::Cancellable>, |_| {});
        }
    }
}


pub(crate) fn transparency_override_css(dark: bool) -> &'static str {
    if dark {
        r#"
entry, entry.url-entry, button.site-panel-button, .tab-group-icon { background-color: #343538; }
entry.url-entry { background-color: #3a3b3e; }
.toolbar-group, .toolbar-pill, .nav-group { background-color: #343538; }
.tab-group-new-icon { background-color: #1f3a5c; }
.tab-overview-tile { background-color: #313134; }
.tab-overview-tile:hover { background-color: #3a3a3d; }
button.tab-overview-preview { background-color: #36363a; }
button.tab-overview-preview:hover { background-color: #3e3e42; }
popover.frosted-popover > contents, popover.site-info-popover > contents, popover.tab-groups-menu > contents, popover.tab-overview-popover > contents { background-color: #252222; }
"#
    } else {
        r#"
entry, entry.url-entry { background-color: #ffffff; }
.toolbar-group, .toolbar-pill, .nav-group { background-color: #dcdee2; }
button.site-panel-button, .tab-group-icon { background-color: #e7e8eb; }
.tab-group-new-icon { background-color: #d6e6fb; }
.tab-overview-tile { background-color: #ffffff; }
.tab-overview-tile:hover { background-color: #ffffff; }
button.tab-overview-preview { background-color: #e6e7ea; }
button.tab-overview-preview:hover { background-color: #d9dbdf; }
popover.frosted-popover > contents, popover.site-info-popover > contents, popover.tab-groups-menu > contents, popover.tab-overview-popover > contents { background-color: #fcf9f8; }
"#
    }
}


pub(crate) fn refresh_transparency_css(dark: bool) {
    TRANSPARENCY_PROVIDER.with(|cell| {
        if let Some(provider) = cell.borrow().as_ref() {
            let enabled = Settings::new()
                .map(|s| transparency_enabled(&s))
                .unwrap_or(true);
            provider.load_from_data(if enabled {
                "/* transparency enabled */"
            } else {
                transparency_override_css(dark)
            });
        }
    });
}


/// Включает или выключает прозрачность во всём интерфейсе без перезапуска.
pub(crate) fn refresh_transparency(app: Option<&Application>) {
    let (dark, _) = match Settings::new() {
        Ok(settings) => {
            let mode = theme_preference(&settings);
            let dark = match mode.as_str() {
                "dark" => true,
                "light" => false,
                _ => system_prefers_dark(),
            };
            (dark, mode)
        }
        Err(_) => (system_prefers_dark(), "auto".to_string()),
    };
    refresh_transparency_css(dark);
    let enabled = Settings::new()
        .map(|s| transparency_enabled(&s))
        .unwrap_or(true);
    let value = if enabled { "on" } else { "off" };
    if let Some(app) = app {
        for window in app.windows() {
            let mut webviews = Vec::new();
            collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut webviews);
            for webview in webviews {
                let script = format!(
                    "document.documentElement.setAttribute('data-transparency', '{}');",
                    value
                );
                webview.evaluate_javascript(&script, None, None, None::<&gio::Cancellable>, |_| {});
            }
        }
    }
}


/// Применяет светлую или тёмную тему: загружает нужный CSS, синхронизирует
/// GTK-предпочтение (для prefers-color-scheme в WebKit и стандартных виджетов)
/// и обновляет открытые стартовые страницы.
pub(crate) fn apply_theme(provider: &gtk4::CssProvider, app: Option<&Application>) -> bool {
    let (dark, mode) = match Settings::new() {
        Ok(settings) => {
            let mode = theme_preference(&settings);
            let dark = match mode.as_str() {
                "dark" => true,
                "light" => false,
                _ => system_prefers_dark(),
            };
            (dark, mode)
        }
        Err(_) => (system_prefers_dark(), "auto".to_string()),
    };

    if let Some(settings) = gtk4::Settings::default() {
        if settings.is_gtk_application_prefer_dark_theme() != dark {
            settings.set_gtk_application_prefer_dark_theme(dark);
        }
    }

    let css_file = if dark { "style-dark.css" } else { "style.css" };
    let css_path = resource_file(css_file);
    provider.load_from_path(&css_path);
    refresh_transparency_css(dark);

    if let Some(app) = app {
        for window in app.windows() {
            update_share_icons(&window, dark);
            update_start_pages_theme(&window, dark, &mode);
        }
    }

    dark
}


/// Повторно применяет тему после изменения настройки пользователем.
pub(crate) fn refresh_theme(app: Option<&Application>) {
    THEME_PROVIDER.with(|cell| {
        if let Some(provider) = cell.borrow().as_ref() {
            apply_theme(provider, app);
        }
    });
}


/// Настраивает провайдер CSS и следит за системной темой.
pub(crate) fn setup_theme(app: &Application) {
    let provider = gtk4::CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    THEME_PROVIDER.with(|cell| {
        *cell.borrow_mut() = Some(provider.clone());
    });
    let transparency_provider = gtk4::CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &transparency_provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
    }
    TRANSPARENCY_PROVIDER.with(|cell| {
        *cell.borrow_mut() = Some(transparency_provider);
    });
    apply_theme(&provider, None);

    // GNOME: переключение светлой/тёмной темы в настройках системы.
    if let Some(source) = gio::SettingsSchemaSource::default() {
        if source.lookup("org.gnome.desktop.interface", true).is_some() {
            let interface = gio::Settings::new("org.gnome.desktop.interface");
            let provider_for_signal = provider.clone();
            let app_for_signal = app.clone();
            let keep_alive = interface.clone();
            interface.connect_changed(Some("color-scheme"), move |_, _| {
                let _ = &keep_alive;
                apply_theme(&provider_for_signal, Some(&app_for_signal));
            });
        }
    }

    // Запасной вариант: смена GTK-темы (в том числе в системах без GNOME).
    if let Some(settings) = gtk4::Settings::default() {
        let provider_for_signal = provider.clone();
        let app_for_signal = app.clone();
        settings.connect_gtk_theme_name_notify(move |_| {
            apply_theme(&provider_for_signal, Some(&app_for_signal));
        });
    }
}
