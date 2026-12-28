// src/main.rs
mod bookmarks;
mod downloads;
mod history;
mod privacy;
mod reading_list;
mod settings;

use bookmarks::Bookmarks;
use downloads::{DownloadStatus, Downloads};
use gtk4::gdk::{self, Key};
use gtk4::gio;
use gtk4::glib;
use gtk4::pango::EllipsizeMode;
use gtk4::prelude::*;
use gtk4::gio::prelude::{ActionGroupExt, AppInfoExt, SettingsExtManual};
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, ButtonsType, CenterBox,
    DialogFlags, Entry, EventControllerKey, EventControllerLegacy, EventControllerMotion,
    FileDialog, GestureClick, HeaderBar, Image, Label, ListBox, MessageDialog, MessageType,
    Notebook, Orientation, Overlay, Paned, PickFlags, Picture, PolicyType, Popover, PositionType,
    PropagationPhase, ResponseType, Revealer, RevealerTransitionType, ScrolledWindow,
    SelectionMode, Separator, Spinner, Window,
};
use history::History;
use reading_list::ReadingList;
use settings::Settings;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use webkit6::prelude::*;
use webkit6::{
    CookieAcceptPolicy, FindOptions, GeolocationPermissionRequest, LoadEvent,
    NavigationPolicyDecision, NavigationType, NetworkError, NetworkProxyMode,
    NetworkProxySettings, NetworkSession, NotificationPermissionRequest, PermissionRequest,
    PointerLockPermissionRequest, PolicyDecisionType, SnapshotOptions, SnapshotRegion,
    UserContentFilter, UserContentFilterStore, UserContentInjectedFrames,
    UserMediaPermissionRequest, UserScript, UserScriptInjectionTime, WebView,
    WebViewSessionState, WebsiteDataTypes,
};

const READABILITY_JS: &str = include_str!("../Readability.js");

/// Ищет корневую папку проекта по файлам интерфейса, поднимаясь от
/// исполняемого файла, а затем от текущей рабочей папки.
fn project_root() -> &'static std::path::Path {
    static PROJECT_ROOT: OnceLock<std::path::PathBuf> = OnceLock::new();
    PROJECT_ROOT.get_or_init(|| {
        let is_project_root = |dir: &std::path::Path| {
            dir.join("start_page.html").is_file()
                && dir.join("style.css").is_file()
                && dir.join("style-dark.css").is_file()
        };

        if let Ok(exe) = std::env::current_exe() {
            let mut dir = exe.parent().map(std::path::Path::to_path_buf);
            while let Some(current) = dir {
                if is_project_root(&current) {
                    return current;
                }
                dir = current.parent().map(std::path::Path::to_path_buf);
            }
        }

        if let Ok(cwd) = std::env::current_dir() {
            let mut current = cwd;
            loop {
                if is_project_root(&current) {
                    return current;
                }
                match current.parent() {
                    Some(parent) => current = parent.to_path_buf(),
                    None => break,
                }
            }
        }

        std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(std::path::Path::to_path_buf))
            .unwrap_or_else(|| std::path::PathBuf::from("."))
    })
}

fn project_file(relative: impl AsRef<std::path::Path>) -> std::path::PathBuf {
    project_root().join(relative)
}

/// Папка пользовательских данных внутри проекта.
pub(crate) fn user_data_dir() -> std::path::PathBuf {
    #[cfg(test)]
    if let Ok(dir) = std::env::var("SERENGETI_TEST_DATA_DIR") {
        if !dir.trim().is_empty() {
            return std::path::PathBuf::from(dir);
        }
    }
    project_file("data")
}

pub(crate) fn user_data_file(name: &str) -> std::path::PathBuf {
    user_data_dir().join(name)
}

fn desktop_value(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "")
        .replace('\t', "\\t")
}

fn desktop_exec_arg(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", escaped)
}

fn dock_shortcut_slug(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let slug = out.trim_matches('-').to_string();
    if slug.is_empty() {
        "site".to_string()
    } else {
        slug
    }
}

/// Создаёт ярлык веб-сайта в папке data/dock проекта, устанавливает его
/// в пользовательские приложения и добавляет в избранное GNOME Shell.
fn write_dock_shortcut(
    url: &str,
    name: &str,
) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    let parsed = url::Url::parse(url).map_err(|_| "некорректный адрес сайта".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("добавить на панель можно только веб-сайт".to_string());
    }
    let host = parsed.host_str().unwrap_or("site");
    let display_name = {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            host.to_string()
        } else {
            trimmed.to_string()
        }
    };
    let exe = std::env::current_exe().map_err(|err| err.to_string())?;
    let file_name = format!("serengeti-{}.desktop", dock_shortcut_slug(host));
    let contents = format!(
        "[Desktop Entry]\nVersion=1.0\nType=Application\nName={}\nComment={}\nExec={} {}\nIcon=web-browser\nTerminal=false\nCategories=Network;WebBrowser;\nStartupWMClass=serengeti\n",
        desktop_value(&display_name),
        desktop_value(url),
        desktop_exec_arg(&exe.to_string_lossy()),
        desktop_exec_arg(url),
    );

    let project_dir = user_data_dir().join("dock");
    std::fs::create_dir_all(&project_dir).map_err(|err| err.to_string())?;
    let project_path = project_dir.join(&file_name);
    std::fs::write(&project_path, &contents).map_err(|err| err.to_string())?;

    let applications_dir = glib::user_data_dir().join("applications");
    std::fs::create_dir_all(&applications_dir).map_err(|err| err.to_string())?;
    let installed_path = applications_dir.join(&file_name);
    std::fs::write(&installed_path, &contents).map_err(|err| err.to_string())?;

    if let Some(source) = gio::SettingsSchemaSource::default() {
        if source.lookup("org.gnome.shell", true).is_some() {
            let shell = gio::Settings::new("org.gnome.shell");
            let mut favorites: Vec<String> = shell
                .strv("favorite-apps")
                .into_iter()
                .map(|item| item.to_string())
                .collect();
            if !favorites.iter().any(|item| item == &file_name) {
                favorites.push(file_name.clone());
                let _ = shell.set_strv("favorite-apps", favorites);
            }
        }
    }

    Ok((project_path, installed_path))
}

thread_local! {
    static DEFAULT_NETWORK_SESSION: RefCell<Option<NetworkSession>> = RefCell::new(None);
    static HIDDEN_WINDOWS: RefCell<Vec<Window>> = RefCell::new(Vec::new());
}

fn default_network_session() -> NetworkSession {
    DEFAULT_NETWORK_SESSION.with(|cell| {
        if let Some(session) = cell.borrow().as_ref() {
            return session.clone();
        }
        let data_dir = user_data_dir().join("webkit");
        let cache_dir = user_data_dir().join("webkit-cache");
        let _ = std::fs::create_dir_all(&data_dir);
        let _ = std::fs::create_dir_all(&cache_dir);
        let data_dir = data_dir.to_string_lossy().to_string();
        let cache_dir = cache_dir.to_string_lossy().to_string();
        let session = NetworkSession::new(Some(&data_dir), Some(&cache_dir));
        *cell.borrow_mut() = Some(session.clone());
        session
    })
}

#[derive(Clone, Copy)]
struct ReaderTheme {
    bg: &'static str,
    text: &'static str,
    link: &'static str,
    code_bg: &'static str,
    bar_bg: &'static str,
    bar_border: &'static str,
}

fn reader_theme_colors(name: &str, dark_system: bool) -> ReaderTheme {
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

fn reader_css_for(settings: &Settings) -> String {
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
fn system_prefers_dark() -> bool {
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

const DEFAULT_FAVORITES: [(&str, &str); 8] = [
    ("https://www.google.com/", "Google"),
    ("https://www.youtube.com/", "YouTube"),
    ("https://github.com/", "GitHub"),
    ("https://www.wikipedia.org/", "Wikipedia"),
    ("https://news.ycombinator.com/", "Hacker News"),
    ("https://www.reddit.com/", "Reddit"),
    ("https://duckduckgo.com/", "DuckDuckGo"),
    ("https://t.me/", "Telegram"),
];

const FALLBACK_COLORS: [&str; 8] = [
    "#007aff", "#34c759", "#ff9500", "#ff3b30", "#5856d6", "#ff2d55", "#00c7be", "#af52de",
];

const WALLPAPER_SETTING_KEY: &str = "start_page_wallpaper";
const THEME_SETTING_KEY: &str = "theme";
const TRANSPARENCY_SETTING_KEY: &str = "transparency";

const TOOLBAR_ITEMS: [(&str, &str, &str); 8] = [
    ("sidebar", "Боковая панель", "Sidebar"),
    ("reader", "Режим чтения", "Reader Mode"),
    ("bookmarks", "Закладки", "Bookmarks"),
    ("reading_list", "Список для чтения", "Reading List"),
    ("search", "Поиск по странице", "Find on Page"),
    ("downloads", "Загрузки", "Downloads"),
    ("settings", "Настройки", "Settings"),
    ("private", "Приватное окно", "Private Window"),
];

const TOOLBAR_LAYOUT_KEY: &str = "toolbar_layout";
const TOOLBAR_CUSTOM_ITEMS: [(&str, &str, &str, &str); 11] = [
    ("sidebar", "Боковая панель", "Sidebar", "sidebar-show-symbolic"),
    ("reader", "Режим чтения", "Reader Mode", "x-office-document-symbolic"),
    ("bookmarks", "Закладки", "Bookmarks", "non-starred-symbolic"),
    ("reading_list", "Список для чтения", "Reading List", "user-bookmarks-symbolic"),
    ("search", "Поиск по странице", "Find on Page", "edit-find-symbolic"),
    ("downloads", "Загрузки", "Downloads", "folder-download-symbolic"),
    ("settings", "Настройки", "Settings", "preferences-system-symbolic"),
    ("private", "Приватное окно", "Private Window", "view-conceal-symbolic"),
    ("share", "Поделиться", "Share", ""),
    ("new_tab", "Новая вкладка", "New Tab", "list-add-symbolic"),
    ("tab_overview", "Обзор вкладок", "Show All Tabs", "view-grid-symbolic"),
];

fn toolbar_item_key(id: &str) -> String {
    format!("toolbar_show_{}", id)
}

fn toolbar_item_enabled(settings: &Settings, id: &str) -> bool {
    setting_enabled(settings, &toolbar_item_key(id), false)
}

fn toolbar_item_hidden_in_private(id: &str, private_window: bool) -> bool {
    private_window && matches!(id, "bookmarks" | "reading_list" | "sidebar")
}

fn toolbar_item_known(id: &str) -> bool {
    TOOLBAR_CUSTOM_ITEMS
        .iter()
        .any(|(item_id, _, _, _)| *item_id == id)
}

#[derive(Clone, Default)]
struct ToolbarLayout {
    left: Vec<String>,
    right: Vec<String>,
}

impl ToolbarLayout {
    fn contains(&self, id: &str) -> bool {
        self.left.iter().any(|item| item == id) || self.right.iter().any(|item| item == id)
    }

    fn remove(&mut self, id: &str) -> bool {
        let left_len = self.left.len();
        let right_len = self.right.len();
        self.left.retain(|item| item != id);
        self.right.retain(|item| item != id);
        self.left.len() != left_len || self.right.len() != right_len
    }

    fn set_membership(&mut self, id: &str, visible: bool) -> bool {
        if !toolbar_item_known(id) {
            return false;
        }
        if !visible {
            return self.remove(id);
        }
        if self.contains(id) {
            return false;
        }
        if id == "sidebar" {
            self.left.insert(0, id.to_string());
        } else {
            self.right.push(id.to_string());
        }
        true
    }

    fn sanitize(&mut self) {
        let mut seen = HashSet::new();
        self.left
            .retain(|id| toolbar_item_known(id) && seen.insert(id.clone()));
        self.right
            .retain(|id| toolbar_item_known(id) && seen.insert(id.clone()));
    }

    fn encode(&self) -> String {
        format!("left={};right={}", self.left.join(","), self.right.join(","))
    }

    fn decode(raw: &str) -> Option<Self> {
        if raw.trim().is_empty() {
            return None;
        }
        let mut layout = ToolbarLayout::default();
        for part in raw.split(';') {
            if let Some(rest) = part.strip_prefix("left=") {
                layout.left = rest
                    .split(',')
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(str::to_string)
                    .collect();
            } else if let Some(rest) = part.strip_prefix("right=") {
                layout.right = rest
                    .split(',')
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(str::to_string)
                    .collect();
            } else if !part.trim().is_empty() {
                return None;
            }
        }
        layout.sanitize();
        Some(layout)
    }

    fn drop_item(&mut self, id: &str, target_left: Option<bool>, index: usize) {
        if !toolbar_item_known(id) {
            return;
        }
        self.remove(id);
        if let Some(target_left) = target_left {
            let list = if target_left {
                &mut self.left
            } else {
                &mut self.right
            };
            let position = index.min(list.len());
            list.insert(position, id.to_string());
        }
    }
}

fn default_toolbar_layout(settings: &Settings) -> ToolbarLayout {
    let mut layout = ToolbarLayout::default();
    for (id, _, _, _) in TOOLBAR_CUSTOM_ITEMS {
        let visible = if TOOLBAR_ITEMS.iter().any(|(legacy_id, _, _)| *legacy_id == id) {
            toolbar_item_enabled(settings, id)
        } else {
            true
        };
        if visible {
            layout.set_membership(id, true);
        }
    }
    layout
}

fn factory_toolbar_layout() -> ToolbarLayout {
    let mut layout = ToolbarLayout::default();
    for id in ["share", "new_tab", "tab_overview"] {
        layout.right.push(id.to_string());
    }
    layout
}

fn toolbar_layout(settings: &Settings) -> ToolbarLayout {
    ToolbarLayout::decode(&settings.get(TOOLBAR_LAYOUT_KEY, ""))
        .unwrap_or_else(|| default_toolbar_layout(settings))
}

fn save_toolbar_layout(settings: &Settings, layout: &ToolbarLayout) {
    settings.set(TOOLBAR_LAYOUT_KEY, &layout.encode());
    for (id, _, _) in TOOLBAR_ITEMS {
        settings.set(
            &toolbar_item_key(id),
            if layout.contains(id) { "1" } else { "0" },
        );
    }
}

fn toolbar_set_item_visible(settings: &Settings, id: &str, visible: bool) {
    let mut layout = toolbar_layout(settings);
    layout.set_membership(id, visible);
    save_toolbar_layout(settings, &layout);
}

struct ToolbarWindowState {
    left_box: glib::WeakRef<GtkBox>,
    right_box: glib::WeakRef<GtkBox>,
    private_window: bool,
    items: Vec<(&'static str, glib::WeakRef<Button>)>,
}

thread_local! {
    static TOOLBAR_WINDOWS: RefCell<Vec<Rc<RefCell<ToolbarWindowState>>>> = const { RefCell::new(Vec::new()) };
}

fn register_toolbar_button(
    state: &Rc<RefCell<ToolbarWindowState>>,
    id: &'static str,
    button: &Button,
) {
    button.set_visible(false);
    state
        .borrow_mut()
        .items
        .push((id, button.downgrade()));
}

fn apply_toolbar_layout(
    state: &Rc<RefCell<ToolbarWindowState>>,
    settings: &Settings,
) {
    let layout = toolbar_layout(settings);
    let state = state.borrow();
    let Some(left_box) = state.left_box.upgrade() else {
        return;
    };
    let Some(right_box) = state.right_box.upgrade() else {
        return;
    };
    for (_, weak) in &state.items {
        if let Some(button) = weak.upgrade() {
            if let Some(parent) = button.parent() {
                if let Ok(parent_box) = parent.downcast::<GtkBox>() {
                    parent_box.remove(&button);
                }
            }
        }
    }
    let mut placed: Vec<&'static str> = Vec::new();
    let mut placed_left = false;
    let mut placed_right = false;
    for (is_left, ids) in [(true, &layout.left), (false, &layout.right)] {
        for id in ids {
            if toolbar_item_hidden_in_private(id, state.private_window) {
                continue;
            }
            let Some((item_id, weak)) = state
                .items
                .iter()
                .find(|(item_id, _)| *item_id == id.as_str())
            else {
                continue;
            };
            let Some(button) = weak.upgrade() else {
                continue;
            };
            if is_left {
                left_box.append(&button);
                placed_left = true;
            } else {
                right_box.append(&button);
                placed_right = true;
            }
            button.set_visible(true);
            placed.push(*item_id);
        }
    }
    left_box.set_visible(placed_left);
    right_box.set_visible(placed_right);
    for (id, weak) in &state.items {
        if let Some(button) = weak.upgrade() {
            if !placed.iter().any(|placed_id| *placed_id == *id) {
                button.set_visible(false);
            }
        }
    }
}

fn refresh_toolbar_buttons() {
    let Ok(settings) = Settings::new() else {
        return;
    };
    refresh_toolbar_buttons_with(&settings);
}

fn refresh_toolbar_buttons_with(settings: &Settings) {
    TOOLBAR_WINDOWS.with(|list| {
        list.borrow_mut().retain(|state| {
            let state = state.borrow();
            state.left_box.upgrade().is_some() && state.right_box.upgrade().is_some()
        });
        let states = list.borrow().clone();
        for state in states {
            apply_toolbar_layout(&state, settings);
        }
    });
}

fn toolbar_customizer_icon(id: &str, icon_name: &str, dark: bool) -> Image {
    if id == "share" {
        share_icon(dark)
    } else {
        symbolic_icon(icon_name, 16)
    }
}

fn attach_toolbar_drag_source(button: &Button, id: &str) {
    let drag_id = id.to_string();
    let source = gtk4::DragSource::new();
    source.set_actions(gdk::DragAction::MOVE);
    source.connect_prepare(move |_source, _x, _y| {
        let value = drag_id.to_value();
        Some(gdk::ContentProvider::for_value(&value))
    });
    button.add_controller(source);
}

fn attach_toolbar_zone_drop_target(
    zone: &GtkBox,
    is_left: bool,
    settings: Rc<Settings>,
    schedule_refresh: Rc<dyn Fn()>,
) {
    let drop = gtk4::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
    drop.connect_drop(move |_target, value, _x, _y| {
        let Ok(drag_id) = value.get::<String>() else {
            return false;
        };
        let mut layout = toolbar_layout(&settings);
        layout.drop_item(&drag_id, Some(is_left), usize::MAX);
        save_toolbar_layout(&settings, &layout);
        refresh_toolbar_buttons();
        schedule_refresh();
        true
    });
    zone.add_controller(drop);
}

fn attach_toolbar_item_drop_target(
    button: &Button,
    target_id: &str,
    is_left: bool,
    settings: Rc<Settings>,
    schedule_refresh: Rc<dyn Fn()>,
) {
    let drop = gtk4::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
    let target_id = target_id.to_string();
    let geometry_source = button.clone();
    drop.connect_drop(move |_target, value, x, _y| {
        let Ok(drag_id) = value.get::<String>() else {
            return false;
        };
        if drag_id == target_id {
            return false;
        }
        let insert_before = x < geometry_source.width() as f64 / 2.0;
        let mut layout = toolbar_layout(&settings);
        layout.remove(&drag_id);
        let position = {
            let list = if is_left {
                &mut layout.left
            } else {
                &mut layout.right
            };
            let Some(target_pos) = list.iter().position(|id| id == &target_id) else {
                list.push(drag_id.clone());
                save_toolbar_layout(&settings, &layout);
                refresh_toolbar_buttons();
                schedule_refresh();
                return true;
            };
            if insert_before {
                target_pos
            } else {
                target_pos + 1
            }
            .min(list.len())
        };
        {
            let list = if is_left {
                &mut layout.left
            } else {
                &mut layout.right
            };
            list.insert(position, drag_id);
        }
        save_toolbar_layout(&settings, &layout);
        refresh_toolbar_buttons();
        schedule_refresh();
        true
    });
    button.add_controller(drop);
}

fn attach_toolbar_palette_drop_target(
    palette: &GtkBox,
    settings: Rc<Settings>,
    schedule_refresh: Rc<dyn Fn()>,
) {
    let drop = gtk4::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
    drop.connect_drop(move |_target, value, _x, _y| {
        let Ok(drag_id) = value.get::<String>() else {
            return false;
        };
        let mut layout = toolbar_layout(&settings);
        if layout.remove(&drag_id) {
            save_toolbar_layout(&settings, &layout);
            refresh_toolbar_buttons();
            schedule_refresh();
            true
        } else {
            false
        }
    });
    palette.add_controller(drop);
}

fn make_customizer_preview_item(
    id: &str,
    icon_name: &str,
    ru: &'static str,
    en: &'static str,
    dark: bool,
    is_left: bool,
    settings: Rc<Settings>,
    schedule_refresh: Rc<dyn Fn()>,
) -> Button {
    let button = Button::new();
    button.add_css_class("flat");
    button.add_css_class("toolbar-customizer-item");
    button.set_tooltip_text(Some(&tr(ru, en)));
    button.set_child(Some(&toolbar_customizer_icon(id, icon_name, dark)));
    attach_toolbar_drag_source(&button, id);
    attach_toolbar_item_drop_target(
        &button,
        id,
        is_left,
        settings,
        schedule_refresh,
    );
    button
}

fn make_customizer_palette_item(
    id: &str,
    icon_name: &str,
    ru: &'static str,
    en: &'static str,
    dark: bool,
) -> Button {
    let button = Button::new();
    button.add_css_class("flat");
    button.add_css_class("toolbar-customizer-item");
    button.add_css_class("toolbar-customizer-palette-item");
    button.set_tooltip_text(Some(&tr(ru, en)));
    let content = GtkBox::new(Orientation::Horizontal, 6);
    content.append(&toolbar_customizer_icon(id, icon_name, dark));
    let label = Label::new(Some(&tr(ru, en)));
    label.set_ellipsize(EllipsizeMode::End);
    label.set_max_width_chars(18);
    content.append(&label);
    button.set_child(Some(&content));
    attach_toolbar_drag_source(&button, id);
    button
}

fn make_customizer_zone(
    ids: &[String],
    is_left: bool,
    dark: bool,
    settings: Rc<Settings>,
    schedule_refresh: Rc<dyn Fn()>,
) -> GtkBox {
    let zone = GtkBox::new(Orientation::Horizontal, 4);
    zone.add_css_class("toolbar-customizer-zone");
    zone.set_size_request(170, 54);
    zone.set_hexpand(true);
    zone.set_valign(Align::Center);
    attach_toolbar_zone_drop_target(
        &zone,
        is_left,
        settings.clone(),
        schedule_refresh.clone(),
    );
    if ids.is_empty() {
        let placeholder = Label::new(Some(if is_left {
            tr("Слева от адресной строки", "Left of address bar")
        } else {
            tr("Справа от адресной строки", "Right of address bar")
        }));
        placeholder.add_css_class("toolbar-customizer-placeholder");
        placeholder.set_can_target(false);
        placeholder.set_wrap(true);
        zone.append(&placeholder);
    } else {
        for id in ids {
            let Some((item_id, ru, en, icon_name)) = TOOLBAR_CUSTOM_ITEMS
                .iter()
                .find(|(item_id, _, _, _)| *item_id == id.as_str())
                .copied()
            else {
                continue;
            };
            let item = make_customizer_preview_item(
                item_id,
                icon_name,
                ru,
                en,
                dark,
                is_left,
                settings.clone(),
                schedule_refresh.clone(),
            );
            zone.append(&item);
        }
    }
    zone
}

fn show_toolbar_customizer(parent: &ApplicationWindow, settings: Rc<Settings>) {
    let dark = theme_prefers_dark(settings.as_ref());
    let window = Window::new();
    window.set_title(Some(tr("Настроить панель инструментов", "Customize Toolbar")));
    window.set_transient_for(Some(parent));
    window.set_modal(true);
    window.set_default_size(780, 440);

    let root = GtkBox::new(Orientation::Vertical, 12);
    root.add_css_class("toolbar-customizer");
    root.set_margin_top(18);
    root.set_margin_bottom(18);
    root.set_margin_start(20);
    root.set_margin_end(20);

    let title = Label::new(Some(tr(
        "Настроить панель инструментов",
        "Customize Toolbar",
    )));
    title.add_css_class("title-2");
    title.set_xalign(0.0);
    root.append(&title);

    let hint = Label::new(Some(tr(
        "Перетаскивайте кнопки, чтобы менять порядок и размещение слева и справа от адресной строки. Перетащите кнопку вниз, чтобы скрыть её.",
        "Drag buttons to reorder them and move them left or right of the address bar. Drag a button down to hide it.",
    )));
    hint.set_wrap(true);
    hint.set_xalign(0.0);
    hint.add_css_class("dim-label");
    root.append(&hint);

    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_vexpand(true);
    root.append(&content);

    let footer = GtkBox::new(Orientation::Horizontal, 8);
    footer.set_halign(Align::End);
    let reset_button = Button::with_label(tr("Сбросить по умолчанию", "Reset to Default"));
    let done_button = Button::with_label(tr("Готово", "Done"));
    done_button.add_css_class("suggested-action");
    footer.append(&reset_button);
    footer.append(&done_button);
    root.append(&footer);
    window.set_child(Some(&root));

    let refresh_holder: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let render: Rc<dyn Fn()> = {
        let content_r = content.clone();
        let settings_r = settings.clone();
        let refresh_holder_r = refresh_holder.clone();
        Rc::new(move || {
            clear_container(&content_r);
            let layout = toolbar_layout(&settings_r);
            let schedule_refresh: Rc<dyn Fn()> = {
                let holder = refresh_holder_r.clone();
                Rc::new(move || {
                    let holder = holder.clone();
                    glib::idle_add_local_once(move || {
                        let callback = holder.borrow().as_ref().cloned();
                        if let Some(callback) = callback {
                            callback();
                        }
                    });
                })
            };

            let preview = GtkBox::new(Orientation::Horizontal, 10);
            preview.add_css_class("toolbar-customizer-preview");
            preview.set_valign(Align::Center);
            let left_zone = make_customizer_zone(
                &layout.left,
                true,
                dark,
                settings_r.clone(),
                schedule_refresh.clone(),
            );
            preview.append(&left_zone);

            let url_preview = GtkBox::new(Orientation::Horizontal, 6);
            url_preview.add_css_class("toolbar-customizer-url");
            url_preview.set_valign(Align::Center);
            url_preview.set_width_request(230);
            url_preview.append(&symbolic_icon("system-search-symbolic", 14));
            let url_label = Label::new(Some(tr(
                "Поиск или введите адрес сайта",
                "Search or enter website name",
            )));
            url_label.set_ellipsize(EllipsizeMode::End);
            url_label.set_xalign(0.0);
            url_label.set_hexpand(true);
            url_preview.append(&url_label);
            preview.append(&url_preview);

            let right_zone = make_customizer_zone(
                &layout.right,
                false,
                dark,
                settings_r.clone(),
                schedule_refresh.clone(),
            );
            preview.append(&right_zone);
            content_r.append(&preview);

            let palette_title = Label::new(Some(tr(
                "Доступные кнопки",
                "Available Buttons",
            )));
            palette_title.add_css_class("heading");
            palette_title.set_xalign(0.0);
            content_r.append(&palette_title);

            let palette = GtkBox::new(Orientation::Vertical, 8);
            palette.add_css_class("toolbar-customizer-palette");
            palette.set_hexpand(true);
            palette.set_vexpand(true);
            attach_toolbar_palette_drop_target(
                &palette,
                settings_r.clone(),
                schedule_refresh.clone(),
            );

            let available: Vec<_> = TOOLBAR_CUSTOM_ITEMS
                .iter()
                .filter(|(id, _, _, _)| !layout.contains(id))
                .collect();
            if available.is_empty() {
                let empty = Label::new(Some(tr(
                    "Все кнопки уже на панели инструментов",
                    "All buttons are already on the toolbar",
                )));
                empty.add_css_class("toolbar-customizer-placeholder");
                empty.set_margin_top(12);
                empty.set_margin_bottom(12);
                palette.append(&empty);
            } else {
                let flow = gtk4::FlowBox::new();
                flow.set_selection_mode(SelectionMode::None);
                flow.set_max_children_per_line(4);
                flow.set_min_children_per_line(1);
                flow.set_column_spacing(8);
                flow.set_row_spacing(8);
                flow.set_homogeneous(false);
                for (id, ru, en, icon_name) in available {
                    let item = make_customizer_palette_item(
                        id,
                        icon_name,
                        ru,
                        en,
                        dark,
                    );
                    flow.append(&item);
                }
                palette.append(&flow);
            }
            content_r.append(&palette);
        })
    };
    *refresh_holder.borrow_mut() = Some(render.clone());
    render();

    let reset_holder = refresh_holder.clone();
    let reset_settings = settings.clone();
    reset_button.connect_clicked(move |_| {
        let layout = factory_toolbar_layout();
        save_toolbar_layout(&reset_settings, &layout);
        refresh_toolbar_buttons();
        if let Some(callback) = reset_holder.borrow().as_ref().cloned() {
            callback();
        }
    });
    let close_window = window.clone();
    done_button.connect_clicked(move |_| close_window.close());
    window.present();
}

const VIEW_ALWAYS_SHOW_TOOLBAR_FULLSCREEN_KEY: &str = "view_always_show_toolbar_fullscreen";
const VIEW_ALWAYS_SHOW_TAB_BAR_KEY: &str = "view_always_show_tab_bar";
const VIEW_SHOW_FAVORITES_BAR_KEY: &str = "view_show_favorites_bar";
const VIEW_SHOW_STATUS_BAR_KEY: &str = "view_show_status_bar";

thread_local! {
    static FULLSCREEN_TOOLBARS: RefCell<Vec<(glib::WeakRef<ApplicationWindow>, glib::WeakRef<CenterBox>)>> = const { RefCell::new(Vec::new()) };
    static TAB_NOTEBOOKS: RefCell<Vec<glib::WeakRef<Notebook>>> = const { RefCell::new(Vec::new()) };
    static FAVORITES_BARS: RefCell<Vec<(glib::WeakRef<ScrolledWindow>, glib::WeakRef<GtkBox>, glib::WeakRef<Notebook>)>> = const { RefCell::new(Vec::new()) };
    static STATUS_BARS: RefCell<Vec<glib::WeakRef<GtkBox>>> = const { RefCell::new(Vec::new()) };
}

fn update_tab_bar_visibility(notebook: &Notebook, settings: &Settings) {
    let always_show = setting_enabled(settings, VIEW_ALWAYS_SHOW_TAB_BAR_KEY, true);
    notebook.set_show_tabs(always_show || notebook.n_pages() > 1);
}

fn refresh_tab_bar_visibility(notebook: &Notebook) {
    if let Ok(settings) = Settings::new() {
        update_tab_bar_visibility(notebook, &settings);
    }
}

fn favorites_bar_entries() -> Vec<(String, Option<String>)> {
    let mut entries = Bookmarks::new()
        .map(|bookmarks| bookmarks.list_all())
        .unwrap_or_default();
    if entries.is_empty() {
        entries = DEFAULT_FAVORITES
            .iter()
            .map(|(url, title)| (url.to_string(), Some(title.to_string())))
            .collect();
    }
    entries
}

fn rebuild_favorites_bar(content: &GtkBox, notebook: &Notebook) {
    clear_container(content);
    for (url, title) in favorites_bar_entries() {
        let label_text = title
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .unwrap_or(url.as_str())
            .to_string();
        let button = Button::new();
        button.add_css_class("flat");
        button.add_css_class("favorites-bar-item");
        let label = Label::new(Some(&label_text));
        label.set_ellipsize(EllipsizeMode::End);
        label.set_max_width_chars(28);
        button.set_child(Some(&label));
        button.set_tooltip_text(Some(&url));
        let target_url = url.clone();
        let notebook_for_click = notebook.clone();
        button.connect_clicked(move |_| {
            if let Some(webview) = get_current_webview(&notebook_for_click) {
                webview.load_uri(&target_url);
            }
        });
        content.append(&button);
    }
}

fn refresh_view_chrome() {
    let Ok(settings) = Settings::new() else {
        return;
    };
    let always_show_toolbar = setting_enabled(
        &settings,
        VIEW_ALWAYS_SHOW_TOOLBAR_FULLSCREEN_KEY,
        true,
    );
    FULLSCREEN_TOOLBARS.with(|list| {
        list.borrow_mut().retain(|(window, toolbar)| {
            if let (Some(window), Some(toolbar)) = (window.upgrade(), toolbar.upgrade()) {
                toolbar.set_visible(!window.is_fullscreen() || always_show_toolbar);
                true
            } else {
                false
            }
        });
    });
    let always_show_tabs = setting_enabled(&settings, VIEW_ALWAYS_SHOW_TAB_BAR_KEY, true);
    TAB_NOTEBOOKS.with(|list| {
        list.borrow_mut().retain(|notebook| {
            if let Some(notebook) = notebook.upgrade() {
                notebook.set_show_tabs(always_show_tabs || notebook.n_pages() > 1);
                true
            } else {
                false
            }
        });
    });
    let show_favorites = setting_enabled(&settings, VIEW_SHOW_FAVORITES_BAR_KEY, false);
    FAVORITES_BARS.with(|list| {
        list.borrow_mut().retain(|(bar, content, notebook)| {
            match (bar.upgrade(), content.upgrade(), notebook.upgrade()) {
                (Some(bar), Some(content), Some(notebook)) => {
                    bar.set_visible(show_favorites);
                    if show_favorites {
                        rebuild_favorites_bar(&content, &notebook);
                    }
                    true
                }
                _ => false,
            }
        });
    });
    let show_status_bar = setting_enabled(&settings, VIEW_SHOW_STATUS_BAR_KEY, false);
    STATUS_BARS.with(|list| {
        list.borrow_mut().retain(|bar| {
            if let Some(bar) = bar.upgrade() {
                bar.set_visible(show_status_bar);
                true
            } else {
                false
            }
        });
    });
}

fn find_status_label(window: &ApplicationWindow) -> Option<Label> {
    fn find(widget: &gtk4::Widget) -> Option<Label> {
        if widget.widget_name().as_str() == "browser-status-label" {
            if let Some(label) = widget.downcast_ref::<Label>() {
                return Some(label.clone());
            }
        }
        let mut child = widget.first_child();
        while let Some(current) = child {
            if let Some(label) = find(&current) {
                return Some(label);
            }
            child = current.next_sibling();
        }
        None
    }
    window
        .child()
        .and_then(|child| find(child.upcast_ref::<gtk4::Widget>()))
}

const HTTPS_FIRST_KEY: &str = "https_first";
const BLOCK_THIRD_PARTY_COOKIES_KEY: &str = "block_third_party_cookies";
const ITP_ENABLED_KEY: &str = "itp_enabled";
const BLOCK_WEBRTC_KEY: &str = "block_webrtc";
const RESTRICT_CLIPBOARD_KEY: &str = "restrict_clipboard";
const CLEAR_ON_EXIT_KEY: &str = "clear_on_exit";
const TRACKER_BLOCKING_KEY: &str = "tracker_blocking";
const GEOLOCATION_ALLOWED_KEY: &str = "allow_geolocation";
const TRACKER_FILTER_ID: &str = "serengeti-trackers";

const TRACKER_RULES: &str = r#"[
  {"trigger":{"url-filter":".*doubleclick\\.net.*"},"action":{"type":"block"}},
  {"trigger":{"url-filter":".*googlesyndication\\.com.*"},"action":{"type":"block"}},
  {"trigger":{"url-filter":".*google-analytics\\.com.*"},"action":{"type":"block"}},
  {"trigger":{"url-filter":".*googletagmanager\\.com.*"},"action":{"type":"block"}},
  {"trigger":{"url-filter":".*googleadservices\\.com.*"},"action":{"type":"block"}},
  {"trigger":{"url-filter":".*connect\\.facebook\\.net.*"},"action":{"type":"block"}},
  {"trigger":{"url-filter":".*scorecardresearch\\.com.*"},"action":{"type":"block"}},
  {"trigger":{"url-filter":".*quantserve\\.com.*"},"action":{"type":"block"}},
  {"trigger":{"url-filter":".*criteo\\.com.*"},"action":{"type":"block"}},
  {"trigger":{"url-filter":".*taboola\\.com.*"},"action":{"type":"block"}},
  {"trigger":{"url-filter":".*outbrain\\.com.*"},"action":{"type":"block"}},
  {"trigger":{"url-filter":".*hotjar\\.com.*"},"action":{"type":"block"}},
  {"trigger":{"url-filter":".*mc\\.yandex\\.ru.*"},"action":{"type":"block"}},
  {"trigger":{"url-filter":".*an\\.yandex\\.ru.*"},"action":{"type":"block"}}
]"#;

thread_local! {
    static TRACKER_FILTER: RefCell<Option<UserContentFilter>> = const { RefCell::new(None) };
    static TAB_THUMBNAILS: RefCell<HashMap<usize, gdk::Texture>> = RefCell::new(HashMap::new());
    static READER_MODE_TABS: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
}

fn tab_thumbnail_key(webview: &WebView) -> usize {
    webview.as_ptr() as usize
}

fn reader_mode_active_key(key: usize) -> bool {
    READER_MODE_TABS.with(|tabs| tabs.borrow().contains(&key))
}

fn reader_mode_active(webview: &WebView) -> bool {
    reader_mode_active_key(tab_thumbnail_key(webview))
}

fn set_reader_mode_active_key(key: usize, active: bool) {
    READER_MODE_TABS.with(|tabs| {
        if active {
            tabs.borrow_mut().insert(key);
        } else {
            tabs.borrow_mut().remove(&key);
        }
    });
}

fn capture_tab_thumbnail(webview: &WebView) {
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

fn cached_tab_thumbnail(webview: &WebView) -> Option<gdk::Texture> {
    let key = tab_thumbnail_key(webview);
    TAB_THUMBNAILS.with(|thumbnails| thumbnails.borrow().get(&key).cloned())
}

fn setting_enabled(settings: &Settings, key: &str, default: bool) -> bool {
    match settings.get(key, if default { "1" } else { "0" }).as_str() {
        "1" | "true" | "yes" => true,
        "0" | "false" | "no" => false,
        _ => default,
    }
}

fn transparency_enabled(settings: &Settings) -> bool {
    setting_enabled(settings, TRANSPARENCY_SETTING_KEY, true)
}

const SPELL_CHECKING_KEY: &str = "spell_checking";
const SPELL_LANGUAGES_KEY: &str = "spell_languages";
const SMART_QUOTES_KEY: &str = "smart_quotes";
const SMART_DASHES_KEY: &str = "smart_dashes";
const TEXT_REPLACEMENTS_KEY: &str = "text_replacements";
const AUTOFILL_NAME_KEY: &str = "autofill_name";
const AUTOFILL_EMAIL_KEY: &str = "autofill_email";
const AUTOFILL_PHONE_KEY: &str = "autofill_phone";
const AUTOFILL_ADDRESS_KEY: &str = "autofill_address";

fn spell_checking_enabled(settings: &Settings) -> bool {
    setting_enabled(settings, SPELL_CHECKING_KEY, true)
}

fn spell_languages(settings: &Settings) -> Vec<String> {
    let raw = settings.get(SPELL_LANGUAGES_KEY, "en_US");
    let mut languages: Vec<String> = raw
        .split(',')
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect();
    if languages.is_empty() {
        languages.push("en_US".to_string());
    }
    languages
}

fn apply_spell_checking(settings: &Settings) {
    if let Some(context) = webkit6::WebContext::default() {
        context.set_spell_checking_enabled(spell_checking_enabled(settings));
        let languages = spell_languages(settings);
        let refs: Vec<&str> = languages.iter().map(|language| language.as_str()).collect();
        context.set_spell_checking_languages(&refs);
    }
}

fn toggle_spell_language(settings: &Settings, language: &str) {
    let mut languages = spell_languages(settings);
    if let Some(position) = languages.iter().position(|item| item == language) {
        if languages.len() > 1 {
            languages.remove(position);
        }
    } else {
        languages.push(language.to_string());
    }
    settings.set(SPELL_LANGUAGES_KEY, &languages.join(","));
    apply_spell_checking(settings);
}

fn apply_web_security_settings(webview: &WebView, settings: &Settings) {
    if let Some(web_settings) = webkit6::prelude::WebViewExt::settings(webview) {
        web_settings.set_disable_web_security(false);
        web_settings.set_enable_dns_prefetching(false);
        web_settings.set_javascript_can_access_clipboard(!setting_enabled(
            settings,
            RESTRICT_CLIPBOARD_KEY,
            true,
        ));
        web_settings.set_enable_webrtc(!setting_enabled(settings, BLOCK_WEBRTC_KEY, true));
        web_settings.set_enable_developer_extras(setting_enabled(
            settings,
            DEVELOPER_EXTRAS_KEY,
            false,
        ));
        let user_agent = settings.get(USER_AGENT_KEY, "");
        if user_agent.trim().is_empty() {
            web_settings.set_user_agent(None);
        } else {
            web_settings.set_user_agent(Some(&user_agent));
        }
    }
}

const USER_AGENT_KEY: &str = "developer_user_agent";
const DEVELOPER_EXTRAS_KEY: &str = "developer_extras";

fn refresh_webview_settings(app: Option<&Application>, settings: &Settings) {
    let Some(app) = app else {
        return;
    };
    for window in app.windows() {
        let mut webviews = Vec::new();
        collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut webviews);
        for webview in webviews {
            apply_web_security_settings(&webview, settings);
        }
    }
}

fn show_text_window(parent: &ApplicationWindow, title: &str, text: &str) {
    let window = gtk4::Window::new();
    window.set_title(Some(title));
    window.set_transient_for(Some(parent));
    window.set_default_size(820, 620);
    let scroller = ScrolledWindow::new();
    scroller.set_hexpand(true);
    scroller.set_vexpand(true);
    let view = gtk4::TextView::new();
    view.set_editable(false);
    view.set_cursor_visible(false);
    view.set_monospace(true);
    view.set_wrap_mode(gtk4::WrapMode::Char);
    view.buffer().set_text(text);
    scroller.set_child(Some(&view));
    window.set_child(Some(&scroller));
    window.present();
}

fn configure_network_session(session: &NetworkSession, settings: &Settings) {
    if setting_enabled(settings, TRACKER_BLOCKING_KEY, true) {
        if let Some(port) = privacy::ensure_tracker_proxy() {
            let proxy_uri = format!("http://127.0.0.1:{}", port);
            let proxy_settings = NetworkProxySettings::new(
                Some(proxy_uri.as_str()),
                &["localhost", "127.0.0.1", "::1"],
            );
            session.set_proxy_settings(NetworkProxyMode::Custom, Some(&proxy_settings));
        }
    } else {
        session.set_proxy_settings(NetworkProxyMode::Default, None);
    }
    session.set_itp_enabled(setting_enabled(settings, ITP_ENABLED_KEY, true));
    if let Some(cookie_manager) = session.cookie_manager() {
        let policy = if setting_enabled(settings, BLOCK_THIRD_PARTY_COOKIES_KEY, true) {
            CookieAcceptPolicy::NoThirdParty
        } else {
            CookieAcceptPolicy::Always
        };
        cookie_manager.set_accept_policy(policy);
    }
}

fn permission_info(request: &PermissionRequest) -> Option<(&'static str, &'static str, &'static str)> {
    if request
        .downcast_ref::<GeolocationPermissionRequest>()
        .is_some()
    {
        return Some(("geolocation", "геолокации", "location"));
    }
    if request
        .downcast_ref::<NotificationPermissionRequest>()
        .is_some()
    {
        return Some(("notifications", "уведомлениям", "notifications"));
    }
    if request
        .downcast_ref::<UserMediaPermissionRequest>()
        .is_some()
    {
        return Some(("media", "камере и микрофону", "camera and microphone"));
    }
    if request
        .downcast_ref::<PointerLockPermissionRequest>()
        .is_some()
    {
        return Some(("pointer", "захвату указателя", "pointer lock"));
    }
    None
}

fn attach_permission_handler(
    webview: &WebView,
    window: &ApplicationWindow,
    settings: Rc<Settings>,
    is_private: bool,
) {
    let window = window.clone();
    webview.connect_permission_request(move |wv, request| {
        let Some((kind, ru, en)) = permission_info(request) else {
            return false;
        };
        if kind == "geolocation"
            && !setting_enabled(&settings, GEOLOCATION_ALLOWED_KEY, false)
        {
            request.deny();
            return true;
        }
        let host = wv
            .uri()
            .and_then(|uri| url::Url::parse(&uri.to_string()).ok())
            .and_then(|parsed| parsed.host_str().map(|h| h.to_string()))
            .unwrap_or_default();
        if host.is_empty() {
            request.deny();
            return true;
        }
        let key = format!("perm:{}:{}", kind, host);
        if !is_private {
            match settings.get(&key, "").as_str() {
                "allow" => {
                    request.allow();
                    return true;
                }
                "deny" => {
                    request.deny();
                    return true;
                }
                _ => {}
            }
        }
        let prompt = format!(
            "{} {}: {}?",
            tr("Запрос разрешения для", "Permission request from"),
            host,
            tr(ru, en)
        );
        let dialog = MessageDialog::new(
            Some(&window),
            DialogFlags::MODAL,
            MessageType::Question,
            ButtonsType::YesNo,
            prompt.as_str(),
        );
        dialog.set_title(Some(tr("Разрешение сайта", "Site Permission")));
        let req = request.clone();
        let settings_dialog = settings.clone();
        let key_dialog = key.clone();
        let remember = !is_private;
        dialog.connect_response(move |dialog, response| {
            let allow = response == ResponseType::Yes;
            if allow {
                req.allow();
            } else {
                req.deny();
            }
            if remember {
                settings_dialog.set(&key_dialog, if allow { "allow" } else { "deny" });
            }
            dialog.close();
        });
        dialog.present();
        true
    });
}

fn apply_tracker_filter(manager: &webkit6::UserContentManager, _settings: &Settings) {
    // Трекеры блокируются на сетевом уровне локальным прокси, чтобы запросы
    // не доходили до трекера и при этом могли быть посчитаны в WebView.
    manager.remove_filter_by_id(TRACKER_FILTER_ID);
}

fn refresh_security_settings(app: Option<&Application>, settings: &Settings) {
    let Some(app) = app else {
        return;
    };
    for window in app.windows() {
        let mut webviews = Vec::new();
        collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut webviews);
        for webview in webviews {
            apply_web_security_settings(&webview, settings);
            if let Some(session) = webview.network_session() {
                configure_network_session(&session, settings);
            }
            if let Some(manager) = webview.user_content_manager() {
                apply_tracker_filter(&manager, settings);
            }
        }
    }
}

fn init_tracker_filter(settings: Rc<Settings>, window: ApplicationWindow) {
    let path = user_data_dir().join("content-filters");
    let _ = std::fs::create_dir_all(&path);
    let path = path.to_string_lossy().to_string();
    let store = UserContentFilterStore::new(&path);
    let bytes = glib::Bytes::from_static(TRACKER_RULES.as_bytes());
    let weak_window = window.downgrade();
    store.save(
        TRACKER_FILTER_ID,
        &bytes,
        None::<&gio::Cancellable>,
        move |result| {
            if let Ok(filter) = result {
                TRACKER_FILTER.with(|cell| {
                    *cell.borrow_mut() = Some(filter);
                });
                if let Some(window) = weak_window.upgrade() {
                    let mut webviews = Vec::new();
                    collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut webviews);
                    for webview in webviews {
                        if let Some(manager) = webview.user_content_manager() {
                            apply_tracker_filter(&manager, &settings);
                        }
                    }
                }
            }
        },
    );
}

fn clear_session_data(session: &NetworkSession) {
    if let Some(data_manager) = session.website_data_manager() {
        data_manager.clear(
            WebsiteDataTypes::ALL,
            glib::TimeSpan(0),
            None::<&gio::Cancellable>,
            |_| {},
        );
    }
}

fn is_tls_warning_page(uri: &str) -> bool {
    uri.starts_with("serengeti://tls-warning")
}

fn site_host_from_uri(uri: &str) -> Option<String> {
    url::Url::parse(uri)
        .ok()
        .and_then(|parsed| parsed.host_str().map(|host| host.to_string()))
}

fn find_widget_by_class(widget: &gtk4::Widget, class: &str) -> Option<gtk4::Widget> {
    if widget.has_css_class(class) {
        return Some(widget.clone());
    }
    let mut child = widget.first_child();
    while let Some(current) = child {
        if let Some(found) = find_widget_by_class(&current, class) {
            return Some(found);
        }
        child = current.next_sibling();
    }
    None
}

fn update_url_reload_button(button: &Button, uri: Option<&str>) {
    let show = uri
        .map(|uri| {
            !uri.is_empty()
                && uri != "about:blank"
                && !is_internal_page(uri)
                && !is_tls_warning_page(uri)
        })
        .unwrap_or(false);
    button.set_visible(show);
}

fn update_site_security_indicator(widget: Option<&gtk4::Widget>, uri: Option<&str>) {
    let Some(widget) = widget else {
        return;
    };
    let Some(button) = widget.downcast_ref::<Button>() else {
        return;
    };
    let Some(uri) = uri else {
        button.set_visible(false);
        return;
    };
    if is_internal_page(uri) && !is_tls_warning_page(uri) {
        button.set_visible(false);
        return;
    }
    let (icon_name, tooltip, state_class) = if is_tls_warning_page(uri) {
        (
            "dialog-error-symbolic",
            tr("Ошибка сертификата", "Certificate Error"),
            "security-danger",
        )
    } else if let Ok(parsed) = url::Url::parse(uri) {
        match parsed.scheme() {
            "https" => (
                "changes-prevent-symbolic",
                tr("Защищённое соединение (HTTPS)", "Secure connection (HTTPS)"),
                "security-secure",
            ),
            "http" => (
                "dialog-warning-symbolic",
                tr("Соединение не защищено (HTTP)", "Not secure (HTTP)"),
                "security-insecure",
            ),
            _ => {
                button.set_visible(false);
                return;
            }
        }
    } else {
        button.set_visible(false);
        return;
    };
    for class in ["security-secure", "security-insecure", "security-danger"] {
        button.remove_css_class(class);
    }
    button.add_css_class(state_class);
    button.set_child(Some(&symbolic_icon(icon_name, 14)));
    button.set_tooltip_text(Some(tooltip));
    button.set_visible(true);
}

fn permission_kind_label(kind: &str) -> &'static str {
    match kind {
        "geolocation" => tr("геолокация", "location"),
        "notifications" => tr("уведомления", "notifications"),
        "media" => tr("камера и микрофон", "camera and microphone"),
        "pointer" => tr("захват указателя", "pointer lock"),
        _ => tr("разрешение", "permission"),
    }
}

fn site_permissions_summary(settings: &Settings, host: &str) -> String {
    let mut items = Vec::new();
    for (key, value) in settings.list_prefix("perm:") {
        let Some(rest) = key.strip_prefix("perm:") else {
            continue;
        };
        let Some((kind, key_host)) = rest.split_once(':') else {
            continue;
        };
        if key_host == host {
            let state = if value == "allow" {
                tr("разрешено", "allowed")
            } else {
                tr("запрещено", "blocked")
            };
            items.push(format!("{} — {}", permission_kind_label(kind), state));
        }
    }
    if items.is_empty() {
        tr("Разрешения не выдавались", "No permissions granted").to_string()
    } else {
        items.sort();
        items.join(", ")
    }
}

fn clear_site_data_for_host(session: &NetworkSession, host: &str) {
    let Some(data_manager) = session.website_data_manager() else {
        return;
    };
    let host_owned = host.to_string();
    let manager_for_fetch = data_manager.clone();
    data_manager.fetch(
        WebsiteDataTypes::ALL,
        None::<&gio::Cancellable>,
        move |result| {
            let Ok(entries) = result else {
                return;
            };
            let suffix = format!(".{}", host_owned);
            let matching: Vec<webkit6::WebsiteData> = entries
                .into_iter()
                .filter(|entry| {
                    entry
                        .name()
                        .map(|name| {
                            let name = name.to_string();
                            name == host_owned || name.ends_with(&suffix)
                        })
                        .unwrap_or(false)
                })
                .collect();
            if matching.is_empty() {
                return;
            }
            let refs: Vec<&webkit6::WebsiteData> = matching.iter().collect();
            manager_for_fetch.remove(
                WebsiteDataTypes::ALL,
                &refs,
                None::<&gio::Cancellable>,
                |_| {},
            );
        },
    );
}

fn fill_site_panel(
    content: &GtkBox,
    popover: &Popover,
    window: &Window,
    notebook: &Notebook,
    settings: &Rc<Settings>,
) {
    clear_container(content);
    let Some(webview) = get_current_webview(notebook) else {
        return;
    };
    let Some(uri) = webview.uri().map(|uri| uri.to_string()) else {
        return;
    };
    let host = site_host_from_uri(&uri).unwrap_or_else(|| tr("Сайт", "Site").to_string());
    let is_tls = is_tls_warning_page(&uri);
    let is_https = uri.starts_with("https://");
    let is_http = uri.starts_with("http://");

    let title = Label::new(Some(&host));
    title.add_css_class("site-panel-title");
    title.set_xalign(0.0);
    content.append(&title);

    let status_text = if is_tls {
        tr("Сертификат недействителен", "Certificate is not valid")
    } else if is_https {
        tr("Защищённое соединение (HTTPS)", "Secure connection (HTTPS)")
    } else if is_http {
        tr("Соединение не защищено (HTTP)", "Connection is not secure (HTTP)")
    } else {
        tr("Внутренняя страница", "Internal page")
    };
    let status = Label::new(Some(status_text));
    status.add_css_class("site-panel-status");
    status.set_xalign(0.0);
    content.append(&status);

    let uri_label = Label::new(Some(&uri));
    uri_label.add_css_class("site-panel-uri");
    uri_label.set_xalign(0.0);
    uri_label.set_ellipsize(EllipsizeMode::End);
    uri_label.set_max_width_chars(38);
    content.append(&uri_label);

    content.append(&Separator::new(Orientation::Horizontal));

    let permissions_text = format!(
        "{}: {}",
        tr("Разрешения сайта", "Site permissions"),
        site_permissions_summary(settings.as_ref(), &host)
    );
    let permissions_label = Label::new(Some(&permissions_text));
    permissions_label.add_css_class("site-panel-detail");
    permissions_label.set_xalign(0.0);
    permissions_label.set_wrap(true);
    permissions_label.set_max_width_chars(40);
    content.append(&permissions_label);

    let clear_data = Button::with_label(tr("Очистить данные сайта", "Clear Site Data"));
    clear_data.add_css_class("site-panel-button");
    {
        let popover = popover.clone();
        let host = host.clone();
        let session = webview.network_session();
        clear_data.connect_clicked(move |_| {
            if let Some(session) = session.as_ref() {
                clear_site_data_for_host(session, &host);
            }
            popover.popdown();
        });
    }
    content.append(&clear_data);

    let clear_permissions = Button::with_label(tr("Очистить разрешения", "Clear Permissions"));
    clear_permissions.add_css_class("site-panel-button");
    {
        let popover = popover.clone();
        let host = host.clone();
        let settings = settings.clone();
        clear_permissions.connect_clicked(move |_| {
            let suffix = format!(":{}", host);
            for (key, _) in settings.list_prefix("perm:") {
                if key.ends_with(&suffix) {
                    settings.remove(&key);
                }
            }
            popover.popdown();
        });
    }
    content.append(&clear_permissions);
    let _ = window;
}

fn tls_warning_html(host: &str, uri: &str) -> String {
    let title = html_escape(tr("Соединение не защищено", "Connection Is Not Private"));
    let heading = html_escape(tr(
        "Не удалось проверить сертификат сайта",
        "This site's certificate could not be verified",
    ));
    let body = html_escape(tr(
        "Сайт предъявил недействительный сертификат. Данные, которые вы вводите на этой странице, могут быть перехвачены. Не продолжайте, если не доверяете этому сайту.",
        "This site presented an invalid certificate. Information you enter on this page could be intercepted. Do not continue if you do not trust this site.",
    ));
    let back = html_escape(tr("Назад", "Go Back"));
    let proceed = html_escape(tr(
        "Перейти в любом случае",
        "Continue Anyway",
    ));
    let host = html_escape(host);
    let uri = html_escape(uri);
    let css = r#"<style>
body{margin:0;font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif;background:#f2f2f7;color:#1d1d1f}
main{max-width:620px;margin:70px auto;padding:32px;background:#fff;border:1px solid rgba(0,0,0,.08);border-radius:16px;box-shadow:0 2px 10px rgba(0,0,0,.06)}
h1{margin:0 0 12px;font-size:24px;line-height:1.2}
p{margin:0 0 14px;font-size:14px;line-height:1.5}
.host{font-weight:600;font-size:15px}
.uri{font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:12px;color:#6e6e73;word-break:break-all}
.actions{display:flex;gap:10px;margin-top:24px;flex-wrap:wrap}
button{appearance:none;border:1px solid rgba(0,0,0,.16);border-radius:8px;padding:9px 14px;background:#fff;color:#1d1d1f;font:inherit;font-size:13px;font-weight:600;cursor:pointer}
button.primary{background:#007aff;border-color:#007aff;color:#fff}
@media(prefers-color-scheme:dark){body{background:#1c1c1e;color:#f5f5f7}main{background:#2c2c2e;border-color:rgba(255,255,255,.12)}.uri{color:#a1a1a6}button{background:#3a3a3c;border-color:rgba(255,255,255,.18);color:#f5f5f7}button.primary{background:#0a84ff;border-color:#0a84ff;color:#fff}}
</style>"#;
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>{title}</title>{css}</head><body><main><h1>{heading}</h1><p>{body}</p><p class="host">{host}</p><p class="uri">{uri}</p><div class="actions"><button id="back">{back}</button><button id="proceed" class="primary">{proceed}</button></div></main><script>function send(message){{try{{if(window.webkit&&window.webkit.messageHandlers&&window.webkit.messageHandlers.serengeti){{window.webkit.messageHandlers.serengeti.postMessage(message);}}}}catch(e){{}}}}document.getElementById('back').addEventListener('click',function(){{send('tls-back');}});document.getElementById('proceed').addEventListener('click',function(){{send('tls-proceed');}});</script></body></html>"#
    )
}

fn transform_selection_script(mode: &str) -> String {
    r#"(() => {
  const mode = '__MODE__';
  const transform = (text) => {
    if (mode === 'upper') return text.toLocaleUpperCase();
    if (mode === 'lower') return text.toLocaleLowerCase();
    return text.toLocaleLowerCase().replace(/(^|[^\p{L}\p{N}_])(\p{L})/gu, (m, sep, ch) => sep + ch.toLocaleUpperCase());
  };
  const notify = (el) => { try { el.dispatchEvent(new Event('input', { bubbles: true })); } catch (e) {} };
  const active = document.activeElement;
  if (active && (active.tagName === 'INPUT' || active.tagName === 'TEXTAREA')) {
    const start = active.selectionStart;
    const end = active.selectionEnd;
    if (typeof start !== 'number' || typeof end !== 'number' || start === end) return;
    const value = active.value;
    const selected = value.slice(start, end);
    const changed = transform(selected);
    if (changed === selected) return;
    const next = value.slice(0, start) + changed + value.slice(end);
    const proto = active.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
    if (setter) setter.call(active, next); else active.value = next;
    try { active.setSelectionRange(start, start + changed.length); } catch (e) {}
    notify(active);
    return;
  }
  const selection = window.getSelection();
  if (!selection || selection.rangeCount === 0 || selection.isCollapsed) return;
  const range = selection.getRangeAt(0);
  const container = range.commonAncestorContainer;
  const element = container.nodeType === 1 ? container : container.parentElement;
  if (!(document.designMode === 'on' || (element && element.isContentEditable))) return;
  const selected = range.toString();
  const changed = transform(selected);
  if (changed === selected) return;
  range.deleteContents();
  const textNode = document.createTextNode(changed);
  range.insertNode(textNode);
  range.setStart(textNode, textNode.length);
  range.collapse(true);
  selection.removeAllRanges();
  selection.addRange(range);
  if (element && element.dispatchEvent) notify(element);
})();"#
        .replace("__MODE__", mode)
}

fn js_string_literal(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn parse_text_replacements(raw: &str) -> Vec<(String, String)> {
    raw.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let pair = line
                .split_once("->")
                .or_else(|| line.split_once("=>"))
                .or_else(|| line.split_once('='));
            let (from, to) = pair?;
            let from = from.trim();
            if from.is_empty() {
                return None;
            }
            Some((from.to_string(), to.trim().to_string()))
        })
        .collect()
}

fn substitutions_config_js(settings: &Settings) -> String {
    let smart_quotes = setting_enabled(settings, SMART_QUOTES_KEY, true);
    let smart_dashes = setting_enabled(settings, SMART_DASHES_KEY, true);
    let replacements = parse_text_replacements(&settings.get(TEXT_REPLACEMENTS_KEY, ""));
    let mut items = String::new();
    for (index, (from, to)) in replacements.iter().enumerate() {
        if index > 0 {
            items.push(',');
        }
        items.push('[');
        items.push_str(&js_string_literal(from));
        items.push(',');
        items.push_str(&js_string_literal(to));
        items.push(']');
    }
    format!(
        "{{ smartQuotes: {}, smartDashes: {}, replacements: [{}] }}",
        smart_quotes, smart_dashes, items
    )
}

fn substitutions_script(settings: &Settings) -> String {
    let template = r#"(() => {
  const initialConfig = __CONFIG__;
  window.__serengetiSubstitutionsConfig = initialConfig;
  if (window.__serengetiSubstitutionsInstalled) {
    if (window.__serengetiSetSubstitutions) window.__serengetiSetSubstitutions(initialConfig);
    return;
  }
  window.__serengetiSubstitutionsInstalled = true;
  let config = initialConfig;
  let applying = false;
  window.__serengetiSetSubstitutions = (next) => {
    config = Object.assign({ smartQuotes: true, smartDashes: true, replacements: [] }, next || {});
  };

  const isRussianDocument = () => /^ru/i.test((document.documentElement && document.documentElement.lang) || navigator.language || '');
  const smartQuote = (prev, russian) => {
    const opening = !prev || /[\s([{<—–\-«„“"']/.test(prev);
    if (russian) return opening ? '«' : '»';
    return opening ? '“' : '”';
  };

  const replaceTrailing = (prefix, russian) => {
    let next = prefix;
    if (config.smartDashes) {
      if (next.endsWith('...')) {
        next = next.slice(0, -3) + '…';
      } else if (next.endsWith('--')) {
        next = next.slice(0, -2) + '—';
      }
    }
    if (config.smartQuotes && next.endsWith('"')) {
      const prev = next.length >= 2 ? next.charAt(next.length - 2) : '';
      if (prev !== '\\') next = next.slice(0, -1) + smartQuote(prev, russian);
    }
    const pairs = Array.isArray(config.replacements) ? config.replacements : [];
    for (let i = 0; i < pairs.length; i++) {
      const from = String(pairs[i][0] || '');
      const to = String(pairs[i][1] || '');
      if (from && next.endsWith(from)) {
        next = next.slice(0, -from.length) + to;
        break;
      }
    }
    return next;
  };

  const handleInput = (event) => {
    if (applying || event.isComposing) return;
    const inputType = event.inputType || '';
    if (/^delete|^history/.test(inputType)) return;
    const target = event.target;
    if (!target) return;
    const tag = target.tagName;
    const contentEditable = target.isContentEditable && tag !== 'INPUT' && tag !== 'TEXTAREA';
    if (tag !== 'INPUT' && tag !== 'TEXTAREA' && !contentEditable) return;
    const russian = isRussianDocument();

    if (tag === 'INPUT' || tag === 'TEXTAREA') {
      if (target.type === 'password' || target.disabled || target.readOnly) return;
      const caret = target.selectionStart;
      if (typeof caret !== 'number' || caret <= 0) return;
      const before = target.value.slice(0, caret);
      const changed = replaceTrailing(before, russian);
      if (changed === before) return;
      applying = true;
      try {
        const nextValue = changed + target.value.slice(caret);
        const proto = tag === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
        const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
        if (setter) setter.call(target, nextValue); else target.value = nextValue;
        const nextCaret = changed.length;
        try { target.setSelectionRange(nextCaret, nextCaret); } catch (e) {}
        target.dispatchEvent(new Event('input', { bubbles: true }));
      } finally {
        applying = false;
      }
      return;
    }

    const selection = window.getSelection();
    if (!selection || selection.rangeCount === 0 || selection.isCollapsed) return;
    const range = selection.getRangeAt(0);
    if (range.startContainer.nodeType !== 3) return;
    const node = range.startContainer;
    const offset = range.startOffset;
    if (offset <= 0) return;
    const before = node.nodeValue.slice(0, offset);
    const changed = replaceTrailing(before, russian);
    if (changed === before) return;
    applying = true;
    try {
      node.nodeValue = changed + node.nodeValue.slice(offset);
      const nextOffset = changed.length;
      range.setStart(node, nextOffset);
      range.collapse(true);
      selection.removeAllRanges();
      selection.addRange(range);
    } finally {
      applying = false;
    }
  };

  document.addEventListener('input', handleInput, true);
})();"#;
    template.replace("__CONFIG__", &substitutions_config_js(settings))
}

fn refresh_substitutions(app: &Application, settings: &Settings) {
    let config = substitutions_config_js(settings);
    let script = format!(
        "if (window.__serengetiSetSubstitutions) window.__serengetiSetSubstitutions({});",
        config
    );
    for window in app.windows() {
        let mut webviews = Vec::new();
        collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut webviews);
        for webview in webviews {
            webview.evaluate_javascript(
                script.as_str(),
                None,
                None,
                None::<&gio::Cancellable>,
                |_| {},
            );
        }
    }
}

fn show_text_replacements_dialog(
    window: &ApplicationWindow,
    settings: &Rc<Settings>,
    app: &Application,
) {
    let dialog = Window::builder()
        .title(tr("Текстовые замены", "Text Replacements"))
        .modal(true)
        .default_width(420)
        .default_height(360)
        .build();
    dialog.set_transient_for(Some(window));

    let content = GtkBox::new(Orientation::Vertical, 10);
    content.set_margin_top(18);
    content.set_margin_bottom(18);
    content.set_margin_start(18);
    content.set_margin_end(18);

    let heading = Label::new(Some(tr("Текстовые замены", "Text Replacements")));
    heading.add_css_class("title-4");
    heading.set_xalign(0.0);
    content.append(&heading);

    let hint = Label::new(Some(tr(
        "Каждая строка: что -> на что. Например: привет -> здравствуйте",
        "One rule per line: what -> with. For example: teh -> the",
    )));
    hint.add_css_class("dim-label");
    hint.set_xalign(0.0);
    hint.set_wrap(true);
    hint.set_max_width_chars(50);
    content.append(&hint);

    let scroller = ScrolledWindow::new();
    scroller.set_vexpand(true);
    scroller.set_min_content_height(190);
    let view = gtk4::TextView::new();
    view.set_wrap_mode(gtk4::WrapMode::WordChar);
    view.set_left_margin(8);
    view.set_right_margin(8);
    view.set_top_margin(8);
    view.set_bottom_margin(8);
    view.buffer().set_text(&settings.get(TEXT_REPLACEMENTS_KEY, ""));
    scroller.set_child(Some(&view));
    content.append(&scroller);

    let buttons = GtkBox::new(Orientation::Horizontal, 8);
    buttons.set_halign(Align::End);
    let cancel_button = Button::with_label(tr("Отмена", "Cancel"));
    let save_button = Button::with_label(tr("Сохранить", "Save"));
    save_button.add_css_class("suggested-action");
    buttons.append(&cancel_button);
    buttons.append(&save_button);
    content.append(&buttons);
    dialog.set_child(Some(&content));

    {
        let d = dialog.clone();
        cancel_button.connect_clicked(move |_| d.close());
    }
    {
        let d = dialog.clone();
        let settings = settings.clone();
        let app = app.clone();
        let view = view.clone();
        save_button.connect_clicked(move |_| {
            let buffer = view.buffer();
            let (start, end) = buffer.bounds();
            let raw = buffer.text(&start, &end, true).to_string();
            settings.set(TEXT_REPLACEMENTS_KEY, &raw);
            refresh_substitutions(&app, &settings);
            d.close();
        });
    }

    dialog.present();
}

fn autofill_script(name: &str, email: &str, phone: &str, address: &str) -> String {
    let template = r#"(() => {
  const profile = { name: __NAME__, email: __EMAIL__, phone: __PHONE__, address: __ADDRESS__ };
  const fields = Array.from(document.querySelectorAll('input, textarea'));
  const isVisible = (el) => !el.disabled && !el.readOnly && el.type !== 'hidden' && el.getClientRects().length > 0;
  const descriptor = (el) => [
    el.name || '', el.id || '', el.placeholder || '', el.getAttribute('aria-label') || '',
    el.getAttribute('autocomplete') || '', el.type || ''
  ].join(' ').toLowerCase();
  const pick = (el) => {
    if (!isVisible(el)) return '';
    const type = (el.type || '').toLowerCase();
    if (['password', 'checkbox', 'radio', 'hidden', 'file', 'submit', 'button', 'reset'].includes(type)) return '';
    const text = descriptor(el);
    const autocomplete = (el.getAttribute('autocomplete') || '').toLowerCase();
    if (profile.email && (type === 'email' || autocomplete.includes('email') || /e-?mail|mail|почт/.test(text))) return profile.email;
    if (profile.phone && (type === 'tel' || autocomplete.includes('tel') || /phone|mobile|tel|телефон|тел\./.test(text))) return profile.phone;
    if (profile.address && (autocomplete.includes('address') || /address|street|адрес|улиц/.test(text))) return profile.address;
    if (profile.name && (autocomplete === 'name' || /(^|[^a-zа-я])(name|fullname|fio|имя|фио|фамилия)([^a-zа-я]|$)/.test(text))) return profile.name;
    return '';
  };
  const setValue = (el, value) => {
    const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
    if (setter) setter.call(el, value); else el.value = value;
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  };
  let filled = 0;
  for (const el of fields) {
    const value = pick(el);
    if (!value || !String(value).trim()) continue;
    setValue(el, value);
    filled++;
  }
  return filled;
})();"#;
    template
        .replace("__NAME__", &js_string_literal(name))
        .replace("__EMAIL__", &js_string_literal(email))
        .replace("__PHONE__", &js_string_literal(phone))
        .replace("__ADDRESS__", &js_string_literal(address))
}

fn is_risky_download(filename: &str) -> bool {
    let lower = filename.to_lowercase();
    [
        ".exe", ".msi", ".bat", ".cmd", ".com", ".scr", ".ps1", ".sh", ".appimage", ".dmg",
        ".pkg", ".deb", ".rpm", ".apk", ".jar", ".zip", ".rar", ".7z",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

fn start_download_save(
    download: webkit6::Download,
    suggested_filename: String,
    window: ApplicationWindow,
    downloads_signal: Rc<RefCell<Downloads>>,
    settings_for_downloads: Rc<Settings>,
    app_for_downloads: Application,
) {
    // Спрашиваем пользователя, куда сохранить файл (как «Сохранить как…» в Safari).
    let dialog = FileDialog::new();
    dialog.set_title(tr("Сохранить файл", "Save File"));
    dialog.set_modal(true);
    dialog.set_initial_name(Some(&suggested_filename));
    let initial_folder = gio::File::for_path(downloads::downloads_dir());
    dialog.set_initial_folder(Some(&initial_folder));

    dialog.save(
        Some(&window),
        None::<&gio::Cancellable>,
        move |result| {
            let file = match result {
                Ok(file) => file,
                Err(_) => {
                    download.cancel();
                    return;
                }
            };
            let Some(path) = file.path() else {
                download.cancel();
                return;
            };
            let filename = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("download")
                .to_string();

            download.set_allow_overwrite(true);
            download.set_destination(&path.to_string_lossy());

            let id = downloads_signal.borrow_mut().add(filename, path);
            write_downloads_page(&settings_for_downloads, &downloads_signal.borrow());
            refresh_downloads_tabs(Some(&app_for_downloads), &downloads_signal);

            let downloads_progress = downloads_signal.clone();
            let app_progress = app_for_downloads.clone();
            download.connect_received_data(move |d, _length| {
                let progress = d.estimated_progress();
                downloads_progress
                    .borrow_mut()
                    .update_progress(id, progress);
                refresh_downloads_tabs(Some(&app_progress), &downloads_progress);
            });

            let downloads_finished = downloads_signal.clone();
            let settings_finished = settings_for_downloads.clone();
            let app_finished = app_for_downloads.clone();
            download.connect_finished(move |_d| {
                downloads_finished.borrow_mut().mark_finished(id);
                write_downloads_page(&settings_finished, &downloads_finished.borrow());
                refresh_downloads_tabs(Some(&app_finished), &downloads_finished);
            });

            let downloads_failed = downloads_signal.clone();
            let settings_failed = settings_for_downloads.clone();
            let app_failed = app_for_downloads.clone();
            download.connect_failed(move |_d, _err| {
                downloads_failed.borrow_mut().mark_failed(id);
                write_downloads_page(&settings_failed, &downloads_failed.borrow());
                refresh_downloads_tabs(Some(&app_failed), &downloads_failed);
            });
        },
    );
}

fn theme_preference(settings: &Settings) -> String {
    match settings.get(THEME_SETTING_KEY, "auto").as_str() {
        "dark" => "dark".to_string(),
        "light" => "light".to_string(),
        _ => "auto".to_string(),
    }
}

fn theme_prefers_dark(settings: &Settings) -> bool {
    match theme_preference(settings).as_str() {
        "dark" => true,
        "light" => false,
        _ => system_prefers_dark(),
    }
}

const LANGUAGE_SETTING_KEY: &str = "language";
static UI_LANGUAGE: AtomicU8 = AtomicU8::new(0);

fn apply_language_from_settings(settings: &Settings) {
    let en = settings.get(LANGUAGE_SETTING_KEY, "ru") == "en";
    UI_LANGUAGE.store(if en { 1 } else { 0 }, Ordering::Relaxed);
}

fn tr(ru: &'static str, en: &'static str) -> &'static str {
    if UI_LANGUAGE.load(Ordering::Relaxed) == 1 { en } else { ru }
}

fn language_code(settings: &Settings) -> &'static str {
    if settings.get(LANGUAGE_SETTING_KEY, "ru") == "en" { "en" } else { "ru" }
}

thread_local! {
    static LANGUAGE_REFRESHERS: RefCell<Vec<(usize, Rc<dyn Fn()>)>> =
        const { RefCell::new(Vec::new()) };
    static NEXT_LANGUAGE_REFRESHER_ID: Cell<usize> = const { Cell::new(1) };
}

fn register_language_refresher(refresher: Rc<dyn Fn()>) -> usize {
    let id = NEXT_LANGUAGE_REFRESHER_ID.with(|next| {
        let id = next.get();
        next.set(id + 1);
        id
    });
    LANGUAGE_REFRESHERS.with(|list| list.borrow_mut().push((id, refresher)));
    id
}

fn unregister_language_refresher(id: usize) {
    LANGUAGE_REFRESHERS.with(|list| {
        list.borrow_mut().retain(|(item_id, _)| *item_id != id);
    });
}

fn refresh_language_ui() {
    let refreshers: Vec<Rc<dyn Fn()>> = LANGUAGE_REFRESHERS.with(|list| {
        list.borrow().iter().map(|(_, f)| f.clone()).collect()
    });
    for refresher in refreshers {
        refresher();
    }
}

fn start_page_output_path() -> std::path::PathBuf {
    user_data_file("start_page.html")
}

fn start_page_uri() -> &'static str {
    static START_PAGE: OnceLock<String> = OnceLock::new();
    START_PAGE.get_or_init(|| {
        let path = start_page_output_path();
        url::Url::from_file_path(&path)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| "about:blank".to_string())
    })
}

fn is_start_page(uri: &str) -> bool {
    uri == start_page_uri()
}

fn settings_page_output_path() -> std::path::PathBuf {
    let mut path = start_page_output_path();
    path.set_file_name("settings.html");
    path
}

fn settings_page_uri() -> &'static str {
    static SETTINGS_PAGE: OnceLock<String> = OnceLock::new();
    SETTINGS_PAGE.get_or_init(|| {
        let path = settings_page_output_path();
        url::Url::from_file_path(&path)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| "about:blank".to_string())
    })
}

fn is_settings_page(uri: &str) -> bool {
    uri == settings_page_uri()
}

fn downloads_page_output_path() -> std::path::PathBuf {
    let mut path = start_page_output_path();
    path.set_file_name("downloads.html");
    path
}

fn downloads_page_uri() -> &'static str {
    static DOWNLOADS_PAGE: OnceLock<String> = OnceLock::new();
    DOWNLOADS_PAGE.get_or_init(|| {
        let path = downloads_page_output_path();
        url::Url::from_file_path(&path)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| "about:blank".to_string())
    })
}

fn is_downloads_page(uri: &str) -> bool {
    uri == downloads_page_uri()
}

fn bookmarks_page_output_path() -> std::path::PathBuf {
    let mut path = start_page_output_path();
    path.set_file_name("bookmarks.html");
    path
}

fn bookmarks_page_uri() -> &'static str {
    static BOOKMARKS_PAGE: OnceLock<String> = OnceLock::new();
    BOOKMARKS_PAGE.get_or_init(|| {
        let path = bookmarks_page_output_path();
        url::Url::from_file_path(&path)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| "about:blank".to_string())
    })
}

fn is_bookmarks_page(uri: &str) -> bool {
    uri == bookmarks_page_uri()
}

fn history_page_output_path() -> std::path::PathBuf {
    let mut path = start_page_output_path();
    path.set_file_name("history.html");
    path
}

fn history_page_uri() -> &'static str {
    static HISTORY_PAGE: OnceLock<String> = OnceLock::new();
    HISTORY_PAGE.get_or_init(|| {
        let path = history_page_output_path();
        url::Url::from_file_path(&path)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| "about:blank".to_string())
    })
}

fn is_history_page(uri: &str) -> bool {
    uri == history_page_uri()
}

fn is_internal_page(uri: &str) -> bool {
    is_start_page(uri)
        || is_settings_page(uri)
        || is_downloads_page(uri)
        || is_bookmarks_page(uri)
        || is_history_page(uri)
}

/// Определяет расширение изображения по расширению файла или сигнатуре.
fn image_extension(path: &std::path::Path) -> Option<String> {
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let ext = ext.to_ascii_lowercase();
        let known = match ext.as_str() {
            "jpg" | "jpeg" => Some("jpg"),
            "png" => Some("png"),
            "gif" => Some("gif"),
            "webp" => Some("webp"),
            "bmp" => Some("bmp"),
            "svg" => Some("svg"),
            "avif" => Some("avif"),
            _ => None,
        };
        if let Some(known) = known {
            return Some(known.to_string());
        }
    }

    let mut file = std::fs::File::open(path).ok()?;
    let mut buf = [0u8; 64];
    let n = std::io::Read::read(&mut file, &mut buf).ok()?;
    let b = &buf[..n];
    if b.len() >= 3 && b[0] == 0xFF && b[1] == 0xD8 && b[2] == 0xFF {
        Some("jpg".to_string())
    } else if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png".to_string())
    } else if b.starts_with(b"GIF8") {
        Some("gif".to_string())
    } else if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("webp".to_string())
    } else if b.starts_with(b"BM") {
        Some("bmp".to_string())
    } else if b.starts_with(b"<svg") || b.windows(4).any(|w| w == b"<svg") {
        Some("svg".to_string())
    } else if b.len() >= 12
        && &b[4..8] == b"ftyp"
        && (&b[8..12] == b"avif" || &b[8..12] == b"avis")
    {
        Some("avif".to_string())
    } else {
        None
    }
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn wallpaper_mime(path: &std::path::Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("svg") => "image/svg+xml",
        Some("avif") => "image/avif",
        _ => "image/jpeg",
    }
}

fn stock_wallpapers_dir() -> std::path::PathBuf {
    project_file("backgrounds")
}

fn stock_wallpaper_name(value: &str) -> Option<String> {
    let name = value.trim();
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
    {
        return None;
    }
    Some(name.to_string())
}

fn stock_wallpaper_path(name: &str) -> Option<std::path::PathBuf> {
    let name = stock_wallpaper_name(name)?;
    let path = stock_wallpapers_dir().join(&name);
    path.is_file().then_some(path)
}

fn stock_wallpapers() -> Vec<(String, std::path::PathBuf)> {
    let Ok(entries) = std::fs::read_dir(stock_wallpapers_dir()) else {
        return Vec::new();
    };
    let mut items: Vec<(String, std::path::PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".jpg")
                || lower.ends_with(".jpeg")
                || lower.ends_with(".png")
                || lower.ends_with(".webp")
            {
                Some((name, entry.path()))
            } else {
                None
            }
        })
        .collect();

    let parse_num = |name: &str| -> Option<u64> {
        std::path::Path::new(name)
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse::<u64>().ok())
    };
    items.sort_by(|(a, _), (b, _)| match (parse_num(a), parse_num(b)) {
        (Some(na), Some(nb)) => na.cmp(&nb).then_with(|| a.cmp(b)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        _ => a.cmp(b),
    });
    items
}

fn stock_wallpaper_thumbnail_data(path: &std::path::Path) -> Option<String> {
    let thumb = stock_wallpapers_dir()
        .join("thumbs")
        .join(path.file_name()?);
    let source = if thumb.is_file() { thumb } else { path.to_path_buf() };
    let bytes = std::fs::read(&source).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(format!(
        "data:{};base64,{}",
        wallpaper_mime(&source),
        base64_encode(&bytes)
    ))
}

fn clear_start_page_wallpaper(settings: &Settings) {
    let old = settings.get(WALLPAPER_SETTING_KEY, "");
    if !old.trim().is_empty() {
        let old_path = std::path::Path::new(&old);
        if let Some(dir) = start_page_output_path().parent() {
            if old_path.parent() == Some(dir) {
                let _ = std::fs::remove_file(old_path);
            }
        }
    }
    settings.set(WALLPAPER_SETTING_KEY, "");
}

/// Копирует выбранное изображение в папку данных браузера и сохраняет путь
/// к копии в настройках (settings.db).
fn save_start_page_wallpaper(settings: &Settings, source: &std::path::Path) -> Result<(), String> {
    if !source.is_file() {
        return Err("файл не найден".to_string());
    }
    let Some(ext) = image_extension(source) else {
        return Err("формат изображения не поддерживается".to_string());
    };
    let Some(dir) = start_page_output_path().parent().map(|p| p.to_path_buf()) else {
        return Err("не удалось определить папку данных".to_string());
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dest = dir.join(format!("start_page_wallpaper_{}.{}", stamp, ext));
    std::fs::copy(source, &dest).map_err(|e| e.to_string())?;

    let old = settings.get(WALLPAPER_SETTING_KEY, "");
    if !old.trim().is_empty() {
        let old_path = std::path::Path::new(&old);
        if old_path.parent() == Some(dir.as_path()) && old_path != dest.as_path() {
            let _ = std::fs::remove_file(old_path);
        }
    }

    settings.set(WALLPAPER_SETTING_KEY, &dest.to_string_lossy());
    Ok(())
}

/// Перезагружает открытые стартовые страницы после смены обоев.
fn reload_start_pages(app: Option<&Application>) {
    let Some(app) = app else {
        return;
    };
    for window in app.windows() {
        let mut webviews = Vec::new();
        collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut webviews);
        for webview in webviews {
            if webview
                .uri()
                .map(|uri| is_start_page(&uri))
                .unwrap_or(false)
            {
                webview.reload_bypass_cache();
            }
        }
    }
}

fn reload_settings_pages(app: Option<&Application>) {
    let Some(app) = app else {
        return;
    };
    for window in app.windows() {
        let mut webviews = Vec::new();
        collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut webviews);
        for webview in webviews {
            if webview
                .uri()
                .map(|uri| is_settings_page(&uri))
                .unwrap_or(false)
            {
                webview.reload_bypass_cache();
            }
        }
    }
}

fn reload_downloads_pages(app: Option<&Application>) {
    reload_pages_matching(app, is_downloads_page);
}

fn reload_bookmarks_pages(app: Option<&Application>) {
    reload_pages_matching(app, is_bookmarks_page);
}

fn reload_history_pages(app: Option<&Application>) {
    reload_pages_matching(app, is_history_page);
}

fn reload_pages_matching(app: Option<&Application>, predicate: fn(&str) -> bool) {
    let Some(app) = app else {
        return;
    };
    for window in app.windows() {
        let mut webviews = Vec::new();
        collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut webviews);
        for webview in webviews {
            if webview
                .uri()
                .map(|uri| predicate(&uri))
                .unwrap_or(false)
            {
                webview.reload_bypass_cache();
            }
        }
    }
}

fn choose_start_page_wallpaper(
    window: &ApplicationWindow,
    settings: &Rc<Settings>,
    history: &Rc<History>,
    bookmarks: &Rc<Bookmarks>,
    reading_list: &Rc<ReadingList>,
) {
    let dialog = FileDialog::new();
    dialog.set_title(tr("Выбрать обои для домашней страницы", "Choose Homepage Wallpaper"));
    dialog.set_modal(true);

    let filter = gtk4::FileFilter::new();
    filter.set_name(Some(tr("Изображения", "Images")));
    filter.add_mime_type("image/*");
    let filters = gio::ListStore::new::<gtk4::FileFilter>();
    filters.append(&filter);
    dialog.set_filters(Some(&filters));
    dialog.set_default_filter(Some(&filter));

    let settings = settings.clone();
    let history = history.clone();
    let bookmarks = bookmarks.clone();
    let reading_list = reading_list.clone();
    let window_for_cb = window.clone();
    dialog.open(Some(window), None::<&gio::Cancellable>, move |result| {
        let Ok(file) = result else {
            return;
        };
        let Some(path) = file.path() else {
            return;
        };
        match save_start_page_wallpaper(&settings, &path) {
            Ok(()) => {
                write_start_page(&history, &bookmarks, &reading_list, &settings);
                reload_start_pages(window_for_cb.application().as_ref());
            }
            Err(err) => eprintln!("Не удалось сохранить обои: {}", err),
        }
    });
}

fn html_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn site_host(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_string()))
        .unwrap_or_default()
}

fn site_label(title: Option<&str>, host: &str) -> String {
    match title {
        Some(t) if !t.trim().is_empty() => t.trim().to_string(),
        _ => host.trim_start_matches("www.").to_string(),
    }
}

fn site_letter(label: &str, host: &str) -> String {
    label
        .chars()
        .find(|c| c.is_alphanumeric())
        .or_else(|| host.chars().find(|c| c.is_alphanumeric()))
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "•".to_string())
}

fn site_color(host: &str) -> &'static str {
    let sum: usize = host.bytes().map(|b| b as usize).sum();
    FALLBACK_COLORS[sum % FALLBACK_COLORS.len()]
}

fn favicon_url(host: &str) -> String {
    format!("https://www.google.com/s2/favicons?domain={}&sz=64", host)
}

fn start_page_tile(url: &str, title: Option<&str>) -> String {
    let host = site_host(url);
    let label = site_label(title, &host);
    let letter = site_letter(&label, &host);
    let color = site_color(&host);
    let favicon = favicon_url(&host);
    format!(
        r#"<a class="tile" href="{href}" title="{title}"><span class="icon" style="--c:{color}"><span class="letter">{letter}</span><img src="{favicon}" alt="" loading="lazy" onerror="this.parentNode.classList.add('no-img')"></span><span class="tile-title">{label}</span></a>"#,
        href = html_escape(url),
        title = html_escape(&label),
        color = color,
        letter = html_escape(&letter),
        favicon = html_escape(&favicon),
        label = html_escape(&label),
    )
}

fn remember_closed_tab(settings: &Settings, webview: &WebView, is_private: bool) {
    if is_private {
        return;
    }
    let Some(uri) = webview.uri().map(|u| u.to_string()) else {
        return;
    };
    if uri.trim().is_empty() || is_internal_page(&uri) || uri == "about:blank" {
        return;
    }
    let title = webview.title().map(|t| t.to_string());
    settings.add_closed_tab(&uri, title.as_deref());
}

fn start_page_recent_card(url: &str, title: Option<&str>) -> String {
    let host = site_host(url);
    let label = site_label(title, &host);
    let letter = site_letter(&label, &host);
    let color = site_color(&host);
    let favicon = favicon_url(&host);
    format!(
        r#"<a class="rc-card" href="{href}" title="{title}"><span class="icon rc-icon" style="--c:{color}"><span class="letter">{letter}</span><img src="{favicon}" alt="" loading="lazy" onerror="this.parentNode.classList.add('no-img')"></span><span class="rc-title">{label}</span></a>"#,
        href = html_escape(url),
        title = html_escape(&label),
        label = html_escape(&label),
        color = color,
        letter = html_escape(&letter),
        favicon = html_escape(&favicon),
    )
}

fn start_page_reading_card(url: &str, title: Option<&str>) -> String {
    let host = site_host(url);
    let label = site_label(title, &host);
    let letter = site_letter(&label, &host);
    let color = site_color(&host);
    let favicon = favicon_url(&host);
    let host_label = host.trim_start_matches("www.").to_string();
    format!(
        r#"<a class="rl-card" href="{href}" title="{title}"><span class="rl-text"><span class="rl-title">{label}</span><span class="rl-host">{host}</span></span><span class="icon rl-thumb" style="--c:{color}"><span class="letter">{letter}</span><img src="{favicon}" alt="" loading="lazy" onerror="this.parentNode.classList.add('no-img')"></span></a>"#,
        href = html_escape(url),
        title = html_escape(&label),
        label = html_escape(&label),
        host = html_escape(&host_label),
        color = color,
        letter = html_escape(&letter),
        favicon = html_escape(&favicon),
    )
}

/// Генерирует стартовую страницу (в стиле Safari) из закладок, истории
/// и списка для чтения в data/start_page.html внутри папки проекта.
fn write_start_page(
    history: &History,
    bookmarks: &Bookmarks,
    reading_list: &ReadingList,
    settings: &Settings,
) {
    let template_path = project_file("start_page.html");
    let Ok(template) = std::fs::read_to_string(&template_path) else {
        return;
    };
    apply_language_from_settings(settings);

    let mut favorites = bookmarks.list_all();
    if favorites.is_empty() {
        favorites = DEFAULT_FAVORITES
            .iter()
            .map(|(url, title)| (url.to_string(), Some(title.to_string())))
            .collect();
    }

    let favorite_hosts: HashSet<String> = favorites
        .iter()
        .map(|(url, _)| site_host(url))
        .filter(|h| !h.is_empty())
        .collect();

    let favorite_tiles: String = favorites
        .iter()
        .filter(|(url, _)| !url.trim().is_empty())
        .map(|(url, title)| start_page_tile(url, title.as_deref()))
        .collect::<Vec<_>>()
        .join("");

    let frequent_tiles: String = history
        .top_sites(12)
        .into_iter()
        .filter(|(url, _)| !favorite_hosts.contains(&site_host(url)))
        .take(12)
        .map(|(url, title)| start_page_tile(&url, title.as_deref()))
        .collect::<Vec<_>>()
        .join("");

    let recent_cards: String = settings
        .list_closed_tabs(6)
        .into_iter()
        .map(|(url, title)| start_page_recent_card(&url, title.as_deref()))
        .collect::<Vec<_>>()
        .join("");

    let reading_cards: String = reading_list
        .list_all()
        .iter()
        .filter(|(url, _)| !url.trim().is_empty())
        .map(|(url, title)| start_page_reading_card(url, title.as_deref()))
        .collect::<Vec<_>>()
        .join("");

    let favorites_section = if favorite_tiles.is_empty() {
        String::new()
    } else {
        format!(
            r#"<section id="sec-favorites"><h2>{}</h2><div class="grid">{}</div></section>"#,
            tr("Избранное", "Favorites"),
            favorite_tiles
        )
    };
    let frequent_section = if frequent_tiles.is_empty() {
        String::new()
    } else {
        format!(
            r#"<section id="sec-frequent"><h2>{}</h2><div class="grid">{}</div></section>"#,
            tr("Часто посещаемые", "Frequently Visited"),
            frequent_tiles
        )
    };
    let recent_section = if recent_cards.is_empty() {
        String::new()
    } else {
        format!(
            r#"<section id="sec-recently-closed"><div class="section-head"><h2>{}</h2><button type="button" class="rc-clear" id="rc-clear">{} <span class="rc-clear-x">×</span></button></div><div class="rc-row">{}</div></section>"#,
            tr("Недавно закрытые вкладки", "Recently Closed Tabs"),
            tr("Очистить всё", "Clear All"),
            recent_cards
        )
    };
    let reading_section = if reading_cards.is_empty() {
        String::new()
    } else {
        format!(
            r#"<section id="sec-reading"><h2>{}</h2><div class="rl-row">{}</div></section>"#,
            tr("Список для чтения", "Reading List"),
            reading_cards
        )
    };

    let theme_mode = theme_preference(settings);
    let theme_dark = match theme_mode.as_str() {
        "dark" => true,
        "light" => false,
        _ => system_prefers_dark(),
    };
    let theme = if theme_dark { "dark" } else { "light" };

    let wallpaper_setting = settings.get(WALLPAPER_SETTING_KEY, "");
    let selected_stock = wallpaper_setting.strip_prefix("stock:").and_then(|name| {
        stock_wallpaper_path(name).and_then(|_| stock_wallpaper_name(name))
    });
    let wallpaper_path = if selected_stock.is_some() {
        selected_stock.as_deref().and_then(stock_wallpaper_path)
    } else if wallpaper_setting.trim().is_empty() {
        None
    } else {
        Some(std::path::PathBuf::from(&wallpaper_setting))
    };
    let wallpaper_url = wallpaper_path.and_then(|p| {
        std::fs::read(&p).ok().and_then(|bytes| {
            if bytes.is_empty() {
                None
            } else {
                Some(format!(
                    "data:{};base64,{}",
                    wallpaper_mime(&p),
                    base64_encode(&bytes)
                ))
            }
        })
    });
    let (body_class, wallpaper_flag, wallpaper_style) = match wallpaper_url {
        Some(url) => (
            "has-wallpaper",
            "1",
            format!(
                r#"<style>html[data-theme] body.has-wallpaper {{ background-image: linear-gradient(rgba(0, 0, 0, 0.264), rgba(0, 0, 0, 0.384)), url("{}"); }}</style>"#,
                url
            ),
        ),
        None => ("", "0", String::new()),
    };

    let stock_wallpaper_picker = {
        let add_wallpaper_title =
            html_escape(&tr("Выбрать обои на компьютере", "Choose Wallpaper on Computer"));
        let mut html = format!(
            r#"<div class="stock-block"><div class="stock-label" data-i18n="stockWallpapers">{}</div><div class="stock-scroll" id="stock-scroll"><button type="button" class="stock-thumb stock-add" id="stock-add" title="{}" aria-label="{}"><span class="stock-add-icon">+</span></button>"#,
            tr("Обои", "Wallpapers"),
            add_wallpaper_title,
            add_wallpaper_title
        );
        for (name, path) in stock_wallpapers() {
            let Some(thumb) = stock_wallpaper_thumbnail_data(&path) else {
                continue;
            };
            let active = if selected_stock.as_deref() == Some(name.as_str()) {
                " is-active"
            } else {
                ""
            };
            let safe_name = html_escape(&name);
            html.push_str(&format!(
                r#"<button type="button" class="stock-thumb{}" data-stock-wallpaper="{}" title="{}" aria-label="{}" style="background-image:url('{}')"></button>"#,
                active, safe_name, safe_name, safe_name, thumb
            ));
        }
        html.push_str("</div></div>");
        html
    };

    let privacy_summary = privacy::summary_last_days(30);
    let tracker_protection = setting_enabled(settings, TRACKER_BLOCKING_KEY, true);
    let english = language_code(settings) == "en";
    let privacy_text = if tracker_protection {
        if privacy_summary.blocked > 0 {
            if english {
                format!(
                    "Serengeti blocked {} tracker requests in the last 30 days. Known trackers are blocked at the network level, so they do not receive your IP address.",
                    privacy_summary.blocked
                )
            } else {
                format!(
                    "Serengeti заблокировал {} запросов к трекерам за последние 30 дней. Известные трекеры блокируются на сетевом уровне и не получают ваш IP-адрес.",
                    privacy_summary.blocked
                )
            }
        } else if english {
            "Serengeti has not encountered known trackers in the last 30 days. Requests to known trackers are blocked at the network level, so they do not receive your IP address.".to_string()
        } else {
            "Serengeti не обнаружил известных трекеров за последние 30 дней. Запросы к известным трекерам блокируются на сетевом уровне и не получают ваш IP-адрес.".to_string()
        }
    } else if english {
        "Tracking protection is disabled. Serengeti does not hide your IP address from trackers.".to_string()
    } else {
        "Защита от трекинга выключена. Serengeti не скрывает ваш IP-адрес от трекеров.".to_string()
    };
    let privacy_top = privacy_summary.top_tracker.clone().unwrap_or_else(|| {
        if english {
            "None".to_string()
        } else {
            "Нет".to_string()
        }
    });
    let privacy_percent = format!("{}%", privacy_summary.percent);

    let html = template
        .replace("__LANG__", language_code(settings))
        .replace("__PAGE_TITLE__", tr("Новая вкладка", "New Tab"))
        .replace("__THEME__", theme)
        .replace(
            "__TRANSPARENCY__",
            if transparency_enabled(settings) { "on" } else { "off" },
        )
        .replace("__THEME_MODE__", &theme_mode)
        .replace("__BODY_CLASS__", body_class)
        .replace("__WALLPAPER_FLAG__", wallpaper_flag)
        .replace("<!--WALLPAPER_STYLE-->", &wallpaper_style)
        .replace("<!--STOCK_WALLPAPER_PICKER-->", &stock_wallpaper_picker)
        .replace("<!--FAVORITES_SECTION-->", &favorites_section)
        .replace("<!--FREQUENT_SECTION-->", &frequent_section)
        .replace("<!--RECENTLY_CLOSED_SECTION-->", &recent_section)
        .replace("<!--READING_LIST_SECTION-->", &reading_section)
        .replace("__PRIVACY_TEXT__", &html_escape(&privacy_text))
        .replace("__PRIVACY_BLOCKED__", &privacy_summary.blocked.to_string())
        .replace("__PRIVACY_PERCENT__", &privacy_percent)
        .replace("__PRIVACY_TOP__", &html_escape(&privacy_top));

    let output_path = start_page_output_path();
    if let Some(parent) = output_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(output_path, html);
}

/// Генерирует внутреннюю страницу настроек data/settings.html внутри папки проекта.
fn write_settings_page(settings: &Settings) {
    let template_path = project_file("settings.html");
    let Ok(template) = std::fs::read_to_string(&template_path) else {
        return;
    };
    apply_language_from_settings(settings);

    let theme_mode = theme_preference(settings);
    let theme_dark = match theme_mode.as_str() {
        "dark" => true,
        "light" => false,
        _ => system_prefers_dark(),
    };
    let theme = if theme_dark { "dark" } else { "light" };
    let lang = if settings.get(LANGUAGE_SETTING_KEY, "ru") == "en" { "en" } else { "ru" };

    let home_page = settings.get("home_page", "");
    let search_engine = settings.get("search_engine", "google");
    let font_size = settings.get_int("font_size", 16).clamp(8, 32);
    let autofill_name = settings.get(AUTOFILL_NAME_KEY, "");
    let autofill_email = settings.get(AUTOFILL_EMAIL_KEY, "");
    let autofill_phone = settings.get(AUTOFILL_PHONE_KEY, "");
    let autofill_address = settings.get(AUTOFILL_ADDRESS_KEY, "");
    let selected = |on: bool| if on { "selected" } else { "" };
    let checked = |on: bool| if on { "checked" } else { "" };
    let permissions_count = settings.list_prefix("perm:").len();
    let reader_font_size = settings.get_int("reader_font_size", 18).clamp(14, 28);
    let reader_theme = settings.get("reader_theme", "auto");
    let reader_width = settings.get("reader_width", "medium");

    let html = template
        .replace("__LANG__", lang)
        .replace("__PAGE_TITLE__", tr("Настройки", "Settings"))
        .replace("__THEME__", theme)
        .replace(
            "__TRANSPARENCY__",
            if transparency_enabled(settings) { "on" } else { "off" },
        )
        .replace("__HOME_PAGE__", &html_escape(&home_page))
        .replace("__AUTOFILL_NAME__", &html_escape(&autofill_name))
        .replace("__AUTOFILL_EMAIL__", &html_escape(&autofill_email))
        .replace("__AUTOFILL_PHONE__", &html_escape(&autofill_phone))
        .replace("__AUTOFILL_ADDRESS__", &html_escape(&autofill_address))
        .replace("__FONT_SIZE__", &font_size.to_string())
        .replace("__SEL_GOOGLE__", selected(search_engine == "google"))
        .replace("__SEL_DUCKDUCKGO__", selected(search_engine == "duckduckgo"))
        .replace("__SEL_YANDEX__", selected(search_engine == "yandex"))
        .replace("__SEL_BING__", selected(search_engine == "bing"))
        .replace("__SEL_LANG_RU__", selected(lang != "en"))
        .replace("__SEL_LANG_EN__", selected(lang == "en"))
        .replace("__SEL_THEME_AUTO__", selected(theme_mode == "auto"))
        .replace("__SEL_THEME_LIGHT__", selected(theme_mode == "light"))
        .replace("__SEL_THEME_DARK__", selected(theme_mode == "dark"))
        .replace(
            "__CHK_HTTPS_FIRST__",
            checked(setting_enabled(settings, HTTPS_FIRST_KEY, true)),
        )
        .replace(
            "__CHK_BLOCK_THIRD_PARTY_COOKIES__",
            checked(setting_enabled(settings, BLOCK_THIRD_PARTY_COOKIES_KEY, true)),
        )
        .replace(
            "__CHK_ITP_ENABLED__",
            checked(setting_enabled(settings, ITP_ENABLED_KEY, true)),
        )
        .replace(
            "__CHK_BLOCK_WEBRTC__",
            checked(setting_enabled(settings, BLOCK_WEBRTC_KEY, true)),
        )
        .replace(
            "__CHK_RESTRICT_CLIPBOARD__",
            checked(setting_enabled(settings, RESTRICT_CLIPBOARD_KEY, true)),
        )
        .replace(
            "__CHK_TRACKER_BLOCKING__",
            checked(setting_enabled(settings, TRACKER_BLOCKING_KEY, true)),
        )
        .replace(
            "__CHK_ALLOW_GEOLOCATION__",
            checked(setting_enabled(settings, GEOLOCATION_ALLOWED_KEY, false)),
        )
        .replace(
            "__CHK_CLEAR_ON_EXIT__",
            checked(setting_enabled(settings, CLEAR_ON_EXIT_KEY, false)),
        )
        .replace(
            "__CHK_TRANSPARENCY__",
            checked(transparency_enabled(settings)),
        )
        .replace(
            "__CHK_TOOLBAR_READER__",
            checked(toolbar_item_enabled(settings, "reader")),
        )
        .replace(
            "__CHK_TOOLBAR_BOOKMARKS__",
            checked(toolbar_item_enabled(settings, "bookmarks")),
        )
        .replace(
            "__CHK_TOOLBAR_READING_LIST__",
            checked(toolbar_item_enabled(settings, "reading_list")),
        )
        .replace(
            "__CHK_TOOLBAR_SEARCH__",
            checked(toolbar_item_enabled(settings, "search")),
        )
        .replace(
            "__CHK_TOOLBAR_DOWNLOADS__",
            checked(toolbar_item_enabled(settings, "downloads")),
        )
        .replace(
            "__CHK_TOOLBAR_SETTINGS__",
            checked(toolbar_item_enabled(settings, "settings")),
        )
        .replace(
            "__CHK_TOOLBAR_PRIVATE__",
            checked(toolbar_item_enabled(settings, "private")),
        )
        .replace(
            "__CHK_TOOLBAR_SIDEBAR__",
            checked(toolbar_item_enabled(settings, "sidebar")),
        )
        .replace("__PERMISSIONS_COUNT__", &permissions_count.to_string())
        .replace("__READER_FONT_SIZE__", &reader_font_size.to_string())
        .replace("__SEL_READER_AUTO__", selected(reader_theme == "auto"))
        .replace("__SEL_READER_LIGHT__", selected(reader_theme == "light"))
        .replace("__SEL_READER_SEPIA__", selected(reader_theme == "sepia"))
        .replace("__SEL_READER_DARK__", selected(reader_theme == "dark"))
        .replace("__SEL_WIDTH_NARROW__", selected(reader_width == "narrow"))
        .replace("__SEL_WIDTH_MEDIUM__", selected(reader_width == "medium"))
        .replace("__SEL_WIDTH_WIDE__", selected(reader_width == "wide"))
        .replace("__HISTORY_URI__", history_page_uri())
        .replace("__BOOKMARKS_URI__", bookmarks_page_uri())
        .replace("__DOWNLOADS_URI__", downloads_page_uri());

    let output_path = settings_page_output_path();
    if let Some(parent) = output_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(output_path, html);
}

fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn downloads_json(downloads: &Downloads) -> String {
    let mut out = String::from("[");
    for (index, item) in downloads.items.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let status = match item.status {
            DownloadStatus::InProgress => "in_progress",
            DownloadStatus::Completed => "completed",
            DownloadStatus::Failed => "failed",
        };
        out.push_str(&format!("{{\"id\":{},\"filename\":", item.id));
        out.push_str(&json_string(&item.filename));
        out.push_str(",\"path\":");
        out.push_str(&json_string(&item.path.to_string_lossy()));
        out.push_str(",\"progress\":");
        out.push_str(&format!("{:.4}", item.progress.clamp(0.0, 1.0)));
        out.push_str(",\"status\":");
        out.push_str(&json_string(status));
        out.push('}');
    }
    out.push(']');
    out
}

/// Генерирует внутреннюю страницу загрузок data/downloads.html внутри папки проекта.
fn write_downloads_page(settings: &Settings, downloads: &Downloads) {
    let template_path = project_file("downloads.html");
    let Ok(template) = std::fs::read_to_string(&template_path) else {
        return;
    };
    apply_language_from_settings(settings);
    let theme_mode = theme_preference(settings);
    let theme_dark = match theme_mode.as_str() {
        "dark" => true,
        "light" => false,
        _ => system_prefers_dark(),
    };
    let theme = if theme_dark { "dark" } else { "light" };

    let html = template
        .replace("__LANG__", language_code(settings))
        .replace("__PAGE_TITLE__", tr("Загрузки", "Downloads"))
        .replace("__THEME__", theme)
        .replace(
            "__TRANSPARENCY__",
            if transparency_enabled(settings) { "on" } else { "off" },
        )
        .replace("__DOWNLOADS_JSON__", &downloads_json(downloads));

    let output_path = downloads_page_output_path();
    if let Some(parent) = output_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(output_path, html);
}

fn parse_form_fields(raw: &str) -> HashMap<String, String> {
    url::form_urlencoded::parse(raw.as_bytes())
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect()
}

fn bookmarks_json(bookmarks: &Bookmarks) -> String {
    let mut out = String::from("{\"bookmarks\":[");
    for (index, rec) in bookmarks.list_records().iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        out.push_str(&rec.id.to_string());
        out.push_str(",\"url\":");
        out.push_str(&json_string(&rec.url));
        out.push_str(",\"title\":");
        match &rec.title {
            Some(title) => out.push_str(&json_string(title)),
            None => out.push_str("null"),
        }
        out.push_str(",\"folder\":");
        out.push_str(&json_string(&rec.folder));
        out.push('}');
    }
    out.push_str("],\"folders\":[");
    for (index, folder) in bookmarks.list_folders().iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&json_string(folder));
    }
    out.push_str("]}");
    out
}

fn history_json(history: &History) -> String {
    let mut out = String::from("[");
    for (index, (id, url, title, visited_at)) in history.recent_records(1000).iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        out.push_str(&id.to_string());
        out.push_str(",\"url\":");
        out.push_str(&json_string(url));
        out.push_str(",\"title\":");
        match title {
            Some(title) => out.push_str(&json_string(title)),
            None => out.push_str("null"),
        }
        out.push_str(",\"visited_at\":");
        out.push_str(&json_string(visited_at));
        out.push('}');
    }
    out.push(']');
    out
}

fn page_theme(settings: &Settings) -> &'static str {
    let theme_mode = theme_preference(settings);
    let dark = match theme_mode.as_str() {
        "dark" => true,
        "light" => false,
        _ => system_prefers_dark(),
    };
    if dark { "dark" } else { "light" }
}

/// Генерирует внутреннюю страницу менеджера закладок data/bookmarks.html внутри папки проекта.
fn write_bookmarks_page(settings: &Settings, bookmarks: &Bookmarks) {
    let template_path = project_file("bookmarks.html");
    let Ok(template) = std::fs::read_to_string(&template_path) else {
        return;
    };
    apply_language_from_settings(settings);
    let html = template
        .replace("__LANG__", language_code(settings))
        .replace("__PAGE_TITLE__", tr("Закладки", "Bookmarks"))
        .replace("__THEME__", page_theme(settings))
        .replace("__BOOKMARKS_DATA__", &bookmarks_json(bookmarks));
    let output_path = bookmarks_page_output_path();
    if let Some(parent) = output_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(output_path, html);
}

/// Генерирует внутреннюю страницу истории data/history.html внутри папки проекта.
fn write_history_page(settings: &Settings, history: &History) {
    let template_path = project_file("history.html");
    let Ok(template) = std::fs::read_to_string(&template_path) else {
        return;
    };
    apply_language_from_settings(settings);
    let html = template
        .replace("__LANG__", language_code(settings))
        .replace("__PAGE_TITLE__", tr("История", "History"))
        .replace("__THEME__", page_theme(settings))
        .replace("__HISTORY_DATA__", &history_json(history));
    let output_path = history_page_output_path();
    if let Some(parent) = output_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(output_path, html);
}

/// Обновляет открытые вкладки «Загрузки» без перезагрузки страницы.
fn refresh_downloads_tabs(app: Option<&Application>, downloads: &Rc<RefCell<Downloads>>) {
    let Some(app) = app else {
        return;
    };
    let json = downloads_json(&downloads.borrow());
    let script = format!(
        "window.serengetiUpdateDownloads && window.serengetiUpdateDownloads({});",
        json
    );
    for window in app.windows() {
        let mut webviews = Vec::new();
        collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut webviews);
        for webview in webviews {
            if webview
                .uri()
                .map(|uri| is_downloads_page(&uri))
                .unwrap_or(false)
            {
                webview.evaluate_javascript(
                    &script,
                    None,
                    None,
                    None::<&gio::Cancellable>,
                    |_| {},
                );
            }
        }
    }
}

fn get_current_webview(notebook: &Notebook) -> Option<WebView> {
    notebook
        .current_page()
        .and_then(|page_num| notebook.nth_page(Some(page_num)))
        .and_then(|w| w.downcast::<WebView>().ok())
}

fn latin_keyval(keycode: u32) -> Option<Key> {
    let display = gdk::Display::default()?;
    let entries = display.map_keycode(keycode)?;
    for (key, keyval) in entries {
        if key.group() == 0 {
            return Some(keyval);
        }
    }
    None
}

fn initial_tab_url(settings: &Settings) -> String {
    let home = settings.get("home_page", "");
    if home.trim().is_empty() {
        start_page_uri().to_string()
    } else {
        home
    }
}

fn url_from_input(input: &str, search_engine: &str) -> String {
    let input = input.trim();
    if input.is_empty() {
        return String::new();
    }
    if input.contains("://") {
        return input.to_string();
    }
    if input.contains('.') && !input.contains(' ') {
        return format!("https://{}", input);
    }
    let encoded: String = url::form_urlencoded::byte_serialize(input.as_bytes()).collect();
    match search_engine {
        "duckduckgo" => format!("https://duckduckgo.com/?q={}", encoded),
        "yandex" => format!("https://yandex.ru/search/?text={}", encoded),
        "bing" => format!("https://www.bing.com/search?q={}", encoded),
        _ => format!("https://www.google.com/search?q={}", encoded),
    }
}

fn symbolic_icon(icon_name: &str, pixel_size: i32) -> Image {
    let image = Image::new();
    image.set_icon_name(Some(icon_name));
    image.set_pixel_size(pixel_size);
    image
}

fn share_icon_file(dark: bool) -> std::path::PathBuf {
    let name = if dark {
        "share-up-dark.svg"
    } else {
        "share-up.svg"
    };
    project_file("icons").join(name)
}

fn share_icon(dark: bool) -> Image {
    let image = gtk4::Image::from_file(&share_icon_file(dark));
    image.set_pixel_size(16);
    image.add_css_class("share-icon");
    image
}

fn share_button(dark: bool) -> Button {
    let button = Button::new();
    button.add_css_class("flat");
    button.set_child(Some(&share_icon(dark)));
    button
}

fn update_share_icons(window: &Window, dark: bool) {
    let texture = gdk::Texture::from_filename(&share_icon_file(dark)).ok();
    let mut stack = vec![window.clone().upcast::<gtk4::Widget>()];
    while let Some(widget) = stack.pop() {
        if widget.has_css_class("share-icon") {
            if let Some(image) = widget.downcast_ref::<Image>() {
                match texture.as_ref() {
                    Some(texture) => image.set_paintable(Some(texture)),
                    None => image.set_paintable(None::<&gdk::Texture>),
                }
            }
        }
        let mut child = widget.first_child();
        while let Some(current) = child {
            stack.push(current.clone());
            child = current.next_sibling();
        }
    }
}

fn crop_transparent_texture(source: &gdk::Texture) -> Option<gdk::Texture> {
    let sw = source.width() as usize;
    let sh = source.height() as usize;
    if sw == 0 || sh == 0 {
        return None;
    }
    let mut data = vec![0u8; sw * sh * 4];
    source.download(&mut data, sw * 4);
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (sw, sh, 0usize, 0usize);
    let mut found = false;
    for y in 0..sh {
        for x in 0..sw {
            if data[(y * sw + x) * 4 + 3] > 8 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                found = true;
            }
        }
    }
    if !found || (min_x == 0 && min_y == 0 && max_x + 1 == sw && max_y + 1 == sh) {
        return None;
    }
    let cw = max_x - min_x + 1;
    let ch = max_y - min_y + 1;
    let mut out = vec![0u8; cw * ch * 4];
    for y in 0..ch {
        let src_start = ((min_y + y) * sw + min_x) * 4;
        out[y * cw * 4..(y + 1) * cw * 4]
            .copy_from_slice(&data[src_start..src_start + cw * 4]);
    }
    let bytes = glib::Bytes::from_owned(out);
    let texture = gdk::MemoryTexture::new(
        cw as i32,
        ch as i32,
        source.format(),
        &bytes,
        cw * 4,
    );
    Some(texture.upcast())
}

fn menubar_logo() -> ScrolledWindow {
    let path = project_file("logo").join("white-logo.png");
    let picture = Picture::new();
    if let Ok(texture) = gdk::Texture::from_filename(&path) {
        let texture = crop_transparent_texture(&texture).unwrap_or(texture);
        picture.set_paintable(Some(&texture));
    }
    picture.set_content_fit(gtk4::ContentFit::Contain);
    picture.set_can_shrink(true);
    picture.set_halign(Align::Fill);
    picture.set_valign(Align::Fill);
    picture.set_hexpand(true);
    picture.set_vexpand(true);

    let scroller = ScrolledWindow::new();
    scroller.set_policy(PolicyType::Never, PolicyType::Never);
    scroller.set_min_content_width(22);
    scroller.set_max_content_width(22);
    scroller.set_min_content_height(18);
    scroller.set_max_content_height(18);
    scroller.set_propagate_natural_width(false);
    scroller.set_propagate_natural_height(false);
    scroller.set_size_request(22, 18);
    scroller.set_halign(Align::Center);
    scroller.set_valign(Align::Center);
    scroller.set_hexpand(false);
    scroller.set_vexpand(false);
    scroller.set_can_target(false);
    scroller.set_can_focus(false);
    scroller.set_child(Some(&picture));
    scroller.add_css_class("menubar-logo");
    scroller
}

fn icon_button(icon_name: &str) -> Button {
    let button = Button::new();
    button.add_css_class("flat");
    button.set_child(Some(&symbolic_icon(icon_name, 16)));
    button
}

type MenuAction = Rc<dyn Fn()>;

struct OpenMenubarMenu {
    menu_id: usize,
    popover: Popover,
}

type MenubarOpenState = Rc<RefCell<Option<OpenMenubarMenu>>>;

fn next_menubar_menu_id() -> usize {
    static NEXT_MENUBAR_MENU_ID: AtomicUsize = AtomicUsize::new(1);
    NEXT_MENUBAR_MENU_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone)]
struct MenubarItem {
    label: String,
    action: Option<MenuAction>,
    shortcut: Option<String>,
    submenu: bool,
    checked: Option<Rc<dyn Fn() -> bool>>,
    children: Option<Rc<dyn Fn() -> Vec<MenubarItem>>>,
}

fn menu_item(
    label: &str,
    action: Option<MenuAction>,
    shortcut: Option<&str>,
    submenu: bool,
) -> MenubarItem {
    MenubarItem {
        label: label.to_string(),
        action,
        shortcut: shortcut.map(|s| s.to_string()),
        submenu,
        checked: None,
        children: None,
    }
}

fn menu_checked(
    label: &str,
    checked: Rc<dyn Fn() -> bool>,
    action: Option<MenuAction>,
) -> MenubarItem {
    MenubarItem {
        label: label.to_string(),
        action,
        shortcut: None,
        submenu: false,
        checked: Some(checked),
        children: None,
    }
}

fn menu_checked_with_shortcut(
    label: &str,
    checked: Rc<dyn Fn() -> bool>,
    action: Option<MenuAction>,
    shortcut: &str,
) -> MenubarItem {
    let mut item = menu_checked(label, checked, action);
    item.shortcut = Some(shortcut.to_string());
    item
}

fn menu_submenu(label: &str, children: Rc<dyn Fn() -> Vec<MenubarItem>>) -> MenubarItem {
    MenubarItem {
        label: label.to_string(),
        action: None,
        shortcut: None,
        submenu: true,
        checked: None,
        children: Some(children),
    }
}

fn menu_separator() -> MenubarItem {
    MenubarItem {
        label: "-".to_string(),
        action: None,
        shortcut: None,
        submenu: false,
        checked: None,
        children: None,
    }
}

fn add_menubar_menu(
    menubar: &GtkBox,
    open_state: &MenubarOpenState,
    title: &str,
    is_app_menu: bool,
    items: Vec<(&str, Option<MenuAction>)>,
) -> Button {
    let entries = items
        .into_iter()
        .map(|(label, action)| MenubarItem {
            label: label.to_string(),
            action,
            shortcut: None,
            submenu: false,
            checked: None,
            children: None,
        })
        .collect();
    add_menubar_menu_items(menubar, open_state, title, is_app_menu, entries)
}

fn build_menubar_row(item: &MenubarItem) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 0);
    if let Some(checked) = &item.checked {
        let is_checked = checked();
        let mark = Label::new(Some(if is_checked { "✓" } else { " " }));
        mark.add_css_class("menubar-check");
        mark.set_xalign(0.0);
        mark.set_visible(is_checked);
        row.append(&mark);
    }
    let label_widget = Label::new(Some(&item.label));
    label_widget.set_xalign(0.0);
    label_widget.set_hexpand(true);
    row.append(&label_widget);
    if let Some(shortcut) = &item.shortcut {
        let shortcut_label = Label::new(Some(shortcut));
        shortcut_label.add_css_class("menubar-shortcut");
        shortcut_label.set_xalign(1.0);
        row.append(&shortcut_label);
    } else if item.submenu || item.children.is_some() {
        let arrow = Label::new(Some("›"));
        arrow.add_css_class("menubar-arrow");
        arrow.set_xalign(1.0);
        row.append(&arrow);
    }
    row
}

fn populate_submenu(
    content: &GtkBox,
    submenu_popover: &Popover,
    parent_popover: &Popover,
    items: Vec<MenubarItem>,
) {
    clear_container(content);
    for item in items {
        if item.label == "-" {
            let separator = Separator::new(Orientation::Horizontal);
            separator.add_css_class("menubar-separator");
            content.append(&separator);
            continue;
        }
        let item_button = Button::new();
        item_button.add_css_class("flat");
        item_button.add_css_class("menubar-item");
        item_button.set_halign(Align::Fill);
        let row = build_menubar_row(&item);
        item_button.set_child(Some(&row));
        match item.action {
            Some(action) => {
                let sub_pop = submenu_popover.clone();
                let parent_pop = parent_popover.clone();
                item_button.connect_clicked(move |_| {
                    sub_pop.popdown();
                    parent_pop.popdown();
                    action();
                });
            }
            None => item_button.set_sensitive(false),
        }
        content.append(&item_button);
    }
}

fn add_menubar_menu_items(
    menubar: &GtkBox,
    open_state: &MenubarOpenState,
    title: &str,
    is_app_menu: bool,
    items: Vec<MenubarItem>,
) -> Button {
    let menu_button = Button::new();
    menu_button.add_css_class("flat");
    menu_button.add_css_class("menubar-button");
    if is_app_menu {
        menu_button.add_css_class("app-menu");
    }
    let title_label = Label::new(Some(title));
    menu_button.set_child(Some(&title_label));
    let menu_id = next_menubar_menu_id();

    let (popover, overlay, picture) = create_frosted_popover(&menu_button, "frosted-popover");
    // Меню раскрывается от левого края кнопки и остаётся внутри окна,
    // чтобы фон под ним целиком попадал в снимок окна для размытия.
    popover.set_halign(Align::Start);
    let content = GtkBox::new(Orientation::Vertical, 0);
    content.add_css_class("menubar-popover-box");
    let open_submenu_state: Rc<RefCell<Option<(usize, Popover)>>> =
        Rc::new(RefCell::new(None));
    let mut check_marks_vec: Vec<(glib::WeakRef<Label>, Rc<dyn Fn() -> bool>)> =
        Vec::new();

    for (item_index, item) in items.into_iter().enumerate() {
        if item.label == "-" {
            let separator = Separator::new(Orientation::Horizontal);
            separator.add_css_class("menubar-separator");
            content.append(&separator);
            continue;
        }
        let item_button = Button::new();
        item_button.add_css_class("flat");
        item_button.add_css_class("menubar-item");
        item_button.set_halign(Align::Fill);
        let row = build_menubar_row(&item);
        if let Some(checked) = item.checked.clone() {
            if let Some(mark) = row
                .first_child()
                .and_then(|child| child.downcast::<Label>().ok())
            {
                check_marks_vec.push((mark.downgrade(), checked));
            }
        }
        item_button.set_child(Some(&row));
        if let Some(children_factory) = item.children.clone() {
            let (sub_popover, sub_overlay, sub_picture) =
                create_frosted_popover(&item_button, "frosted-popover");
            sub_popover.set_position(PositionType::Right);
            sub_popover.set_halign(Align::Start);
            let sub_content = GtkBox::new(Orientation::Vertical, 0);
            sub_content.add_css_class("menubar-popover-box");
            sub_overlay.add_overlay(&sub_content);
            let state_for_sub = open_submenu_state.clone();
            sub_popover.connect_closed(move |_| {
                let matches = {
                    let state = state_for_sub.borrow();
                    state
                        .as_ref()
                        .map(|(idx, _)| *idx == item_index)
                        .unwrap_or(false)
                };
                if matches {
                    let _ = state_for_sub.borrow_mut().take();
                }
            });
            let open_submenu: Rc<dyn Fn()> = {
                let state = open_submenu_state.clone();
                let sub_popover = sub_popover.clone();
                let sub_content = sub_content.clone();
                let sub_picture = sub_picture.clone();
                let item_button = item_button.clone();
                let parent_popover = popover.clone();
                let children_factory = children_factory.clone();
                Rc::new(move || {
                    let already_open = {
                        let state_ref = state.borrow();
                        state_ref
                            .as_ref()
                            .map(|(idx, p)| *idx == item_index && p.is_visible())
                            .unwrap_or(false)
                    };
                    if already_open {
                        return;
                    }
                    let previous = state.borrow_mut().take();
                    if let Some((_, prev_popover)) = previous {
                        prev_popover.popdown();
                    }
                    let children = children_factory();
                    populate_submenu(
                        &sub_content,
                        &sub_popover,
                        &parent_popover,
                        children,
                    );
                    *state.borrow_mut() = Some((item_index, sub_popover.clone()));
                    if let Some(root) = item_button.root() {
                        if let Ok(window) = root.downcast::<Window>() {
                            show_frosted_context_menu(
                                &sub_popover,
                                &sub_content,
                                &sub_picture,
                                &window,
                                None,
                            );
                        }
                    }
                })
            };
            let open_for_motion = open_submenu.clone();
            let motion = EventControllerMotion::new();
            motion.connect_enter(move |_, _, _| open_for_motion());
            item_button.add_controller(motion);
            let open_for_click = open_submenu.clone();
            item_button.connect_clicked(move |_| open_for_click());
        } else {
            let state_for_motion = open_submenu_state.clone();
            let motion = EventControllerMotion::new();
            motion.connect_enter(move |_, _, _| {
                let previous = state_for_motion.borrow_mut().take();
                if let Some((_, prev_popover)) = previous {
                    prev_popover.popdown();
                }
            });
            item_button.add_controller(motion);
            match item.action {
                Some(action) => {
                    let pop = popover.clone();
                    item_button.connect_clicked(move |_| {
                        pop.popdown();
                        action();
                    });
                }
                None => item_button.set_sensitive(false),
            }
        }
        content.append(&item_button);
    }
    overlay.add_overlay(&content);
    let check_marks: Rc<Vec<(glib::WeakRef<Label>, Rc<dyn Fn() -> bool>)>> =
        Rc::new(check_marks_vec);

    let state_for_parent_closed = open_submenu_state.clone();
    popover.connect_closed(move |_| {
        let previous = state_for_parent_closed.borrow_mut().take();
        if let Some((_, sub_popover)) = previous {
            sub_popover.popdown();
        }
    });
    let state_for_closed = open_state.clone();
    popover.connect_closed(move |_| {
        let mut state = state_for_closed.borrow_mut();
        if state.as_ref().map(|open| open.menu_id) == Some(menu_id) {
            *state = None;
        }
    });

    let open_this_menu: Rc<dyn Fn()> = {
        let state = open_state.clone();
        let button = menu_button.clone();
        let popover = popover.clone();
        let content = content.clone();
        let picture = picture.clone();
        let check_marks = check_marks.clone();
        Rc::new(move || {
            for (mark, checked) in check_marks.iter() {
                if let Some(mark) = mark.upgrade() {
                    let is_checked = checked();
                    mark.set_text(if is_checked { "✓" } else { " " });
                    mark.set_visible(is_checked);
                }
            }
            let previous = state.borrow_mut().take();
            if let Some(previous) = previous {
                if previous.menu_id == menu_id {
                    *state.borrow_mut() = Some(previous);
                    return;
                }
                previous.popover.popdown();
            }
            *state.borrow_mut() = Some(OpenMenubarMenu {
                menu_id,
                popover: popover.clone(),
            });
            if let Some(root) = button.root() {
                if let Ok(window) = root.downcast::<Window>() {
                    show_frosted_context_menu(
                        &popover,
                        &content,
                        &picture,
                        &window,
                        None,
                    );
                }
            }
        })
    };

    let motion = EventControllerMotion::new();
    let state_for_motion = open_state.clone();
    let open_for_motion = open_this_menu.clone();
    motion.connect_enter(move |_controller, _x, _y| {
        let should_switch = {
            let state = state_for_motion.borrow();
            state
                .as_ref()
                .map(|open| open.menu_id != menu_id)
                .unwrap_or(false)
        };
        if should_switch {
            open_for_motion();
        }
    });
    menu_button.add_controller(motion);

    let pop_for_click = popover.clone();
    let open_for_click = open_this_menu.clone();
    menu_button.connect_clicked(move |_btn| {
        if pop_for_click.is_visible() {
            pop_for_click.popdown();
            return;
        }
        open_for_click();
    });

    menubar.append(&menu_button);
    menu_button
}

fn set_button_icon(button: &Button, icon_name: &str) {
    if let Some(child) = button.child() {
        if let Some(image) = child.downcast_ref::<Image>() {
            image.set_icon_name(Some(icon_name));
            return;
        }
    }
    button.set_child(Some(&symbolic_icon(icon_name, 16)));
}

fn update_bookmark_button(button: &Button, uri: Option<&str>, bookmarks: &Bookmarks) {
    match uri {
        Some(u) if !u.is_empty() && !is_internal_page(u) && bookmarks.is_bookmarked(u) => {
            set_button_icon(button, "starred-symbolic");
            button.set_tooltip_text(Some(tr("Удалить из закладок (Ctrl+D)", "Remove Bookmark (Ctrl+D)")));
        }
        _ => {
            set_button_icon(button, "non-starred-symbolic");
            button.set_tooltip_text(Some(tr("Добавить в закладки (Ctrl+D)", "Add Bookmark (Ctrl+D)")));
        }
    }
}

fn update_reading_list_button(button: &Button, uri: Option<&str>, reading_list: &ReadingList) {
    set_button_icon(button, "user-bookmarks-symbolic");
    match uri {
        Some(u) if !u.is_empty() && !is_internal_page(u) && reading_list.is_in_list(u) => {
            button.add_css_class("active");
            button.set_tooltip_text(Some(tr("Удалить из списка для чтения (Ctrl+Shift+L)", "Remove from Reading List (Ctrl+Shift+L)")));
        }
        _ => {
            button.remove_css_class("active");
            button.set_tooltip_text(Some(tr("Добавить в список для чтения (Ctrl+Shift+L)", "Add to Reading List (Ctrl+Shift+L)")));
        }
    }
}

fn copy_text_to_clipboard(text: &str) {
    if let Some(display) = gdk::Display::default() {
        display.clipboard().set_text(text);
    }
}

fn copy_image_to_clipboard(uri: &str) {
    let file = gio::File::for_uri(uri);
    file.load_bytes_async(None::<&gio::Cancellable>, move |result| {
        let Ok((bytes, _etag)) = result else {
            return;
        };
        if let Ok(texture) = gdk::Texture::from_bytes(&bytes) {
            if let Some(display) = gdk::Display::default() {
                display.clipboard().set_texture(&texture);
            }
        }
    });
}

fn clear_container(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn add_context_item<F: Fn() + 'static>(
    menu_box: &GtkBox,
    popover: &Popover,
    label: &str,
    enabled: bool,
    action: F,
) -> Button {
    let button = Button::new();
    button.add_css_class("flat");
    button.add_css_class("menubar-item");
    button.set_halign(Align::Fill);
    button.set_hexpand(true);
    button.set_can_focus(false);
    button.set_sensitive(enabled);

    let label_widget = Label::new(Some(label));
    label_widget.set_xalign(0.0);
    label_widget.set_hexpand(true);
    button.set_child(Some(&label_widget));

    let popover_clone = popover.clone();
    button.connect_clicked(move |_| {
        popover_clone.popdown();
        action();
    });

    menu_box.append(&button);
    button
}

fn set_context_item_label(button: &Button, text: &str) {
    if let Some(child) = button.child() {
        if let Some(label) = child.downcast_ref::<Label>() {
            label.set_text(text);
        }
    }
}

fn add_context_separator(menu_box: &GtkBox) {
    let separator = Separator::new(Orientation::Horizontal);
    separator.add_css_class("menubar-separator");
    menu_box.append(&separator);
}

/// Пункт меню «Поделиться» с иконкой слева, как в меню Safari.
fn add_share_item<F: Fn() + 'static>(
    menu_box: &GtkBox,
    popover: &Popover,
    icon_name: &str,
    label: &str,
    enabled: bool,
    action: F,
) -> Button {
    let button = Button::new();
    button.add_css_class("flat");
    button.add_css_class("menubar-item");
    button.add_css_class("share-item");
    button.set_halign(Align::Fill);
    button.set_hexpand(true);
    button.set_can_focus(false);
    button.set_sensitive(enabled);

    let row = GtkBox::new(Orientation::Horizontal, 10);
    row.set_valign(Align::Center);
    let icon = symbolic_icon(icon_name, 16);
    icon.add_css_class("share-item-icon");
    row.append(&icon);
    let label_widget = Label::new(Some(label));
    label_widget.set_xalign(0.0);
    label_widget.set_hexpand(true);
    label_widget.set_ellipsize(EllipsizeMode::End);
    row.append(&label_widget);
    button.set_child(Some(&row));

    let popover_clone = popover.clone();
    button.connect_clicked(move |_| {
        popover_clone.popdown();
        action();
    });

    menu_box.append(&button);
    button
}

fn percent_encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{:02X}", byte)),
        }
    }
    out
}

fn open_mailto(subject: &str, body: &str) {
    let uri = format!(
        "mailto:?subject={}&body={}",
        percent_encode_uri_component(subject),
        percent_encode_uri_component(body)
    );
    let _ = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>);
}

fn sanitize_filename(name: &str, fallback: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim().to_string();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}

/// Локализованное имя виртуального принтера «Print to File» из GTK 4.
fn print_to_file_printer_name() -> String {
    use std::ffi::{CStr, c_char};
    unsafe extern "C" {
        fn dgettext(domain: *const c_char, msgid: *const c_char) -> *mut c_char;
    }
    let translated = unsafe {
        dgettext(
            b"gtk40\0".as_ptr() as *const c_char,
            b"Print to File\0".as_ptr() as *const c_char,
        )
    };
    if translated.is_null() {
        "Print to File".to_string()
    } else {
        unsafe { CStr::from_ptr(translated) }
            .to_string_lossy()
            .to_string()
    }
}

fn page_suggested_filename(webview: &WebView, extension: &str) -> String {
    let title = webview
        .title()
        .map(|t| t.to_string())
        .unwrap_or_default();
    let host = webview
        .uri()
        .and_then(|uri| site_host_from_uri(&uri.to_string()))
        .unwrap_or_default();
    let base = if !title.trim().is_empty() {
        title
    } else if !host.is_empty() {
        host
    } else {
        "page".to_string()
    };
    format!("{}.{}", sanitize_filename(&base, "page"), extension)
}

fn rounded_corner_alpha(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let cx = if x < r {
        r
    } else if x > w - r {
        w - r
    } else {
        x
    };
    let cy = if y < r {
        r
    } else if y > h - r {
        h - r
    } else {
        y
    };
    let dx = x - cx;
    let dy = y - cy;
    let dist = (dx * dx + dy * dy).sqrt();
    (r - dist + 0.5).clamp(0.0, 1.0)
}

fn box_blur_horizontal(src: &[u8], dst: &mut [u8], w: usize, h: usize, radius: usize) {
    let window = (radius * 2 + 1) as u32;
    let wi = w as isize;
    for y in 0..h {
        let row = y * w * 4;
        let mut sums = [0u32; 4];
        for i in -(radius as isize)..=(radius as isize) {
            let x = i.clamp(0, wi - 1) as usize;
            let idx = row + x * 4;
            for c in 0..4 {
                sums[c] += src[idx + c] as u32;
            }
        }
        for x in 0..w {
            let d = row + x * 4;
            for c in 0..4 {
                dst[d + c] = (sums[c] / window) as u8;
            }
            let out_x = (x as isize - radius as isize).clamp(0, wi - 1) as usize;
            let in_x = (x as isize + radius as isize + 1).clamp(0, wi - 1) as usize;
            let io = row + out_x * 4;
            let ii = row + in_x * 4;
            for c in 0..4 {
                sums[c] = sums[c].saturating_sub(src[io + c] as u32) + src[ii + c] as u32;
            }
        }
    }
}

fn box_blur_vertical(src: &[u8], dst: &mut [u8], w: usize, h: usize, radius: usize) {
    let window = (radius * 2 + 1) as u32;
    let hi = h as isize;
    for x in 0..w {
        let mut sums = [0u32; 4];
        for i in -(radius as isize)..=(radius as isize) {
            let y = i.clamp(0, hi - 1) as usize;
            let idx = (y * w + x) * 4;
            for c in 0..4 {
                sums[c] += src[idx + c] as u32;
            }
        }
        for y in 0..h {
            let d = (y * w + x) * 4;
            for c in 0..4 {
                dst[d + c] = (sums[c] / window) as u8;
            }
            let out_y = (y as isize - radius as isize).clamp(0, hi - 1) as usize;
            let in_y = (y as isize + radius as isize + 1).clamp(0, hi - 1) as usize;
            let io = (out_y * w + x) * 4;
            let ii = (in_y * w + x) * 4;
            for c in 0..4 {
                sums[c] = sums[c].saturating_sub(src[io + c] as u32) + src[ii + c] as u32;
            }
        }
    }
}

/// Во сколько раз уменьшается область под меню перед размытием.
const FROSTED_DOWNSAMPLE: f64 = 3.0;
/// Радиус box-blur в пикселях уменьшенной текстуры (≈18 px в исходном масштабе).
const FROSTED_BLUR_RADIUS: usize = 7;
/// Двух проходов при уменьшении достаточно для визуально близкого к трём проходам результата.
const FROSTED_BLUR_PASSES: usize = 2;

/// Создаёт размытую и тонированную текстуру уменьшенной области под меню.
fn make_frosted_texture(
    source: &gdk::Texture,
    out_w: i32,
    out_h: i32,
    dark: bool,
) -> Option<gdk::Texture> {
    let w = source.width() as usize;
    let h = source.height() as usize;
    if w == 0 || h == 0 || out_w <= 1 || out_h <= 1 {
        return None;
    }

    let mut img = vec![0u8; w * h * 4];
    source.download(&mut img, w * 4);

    // Меньшее разрешение области меню + два прохода вместо трёх.
    let mut tmp = vec![0u8; w * h * 4];
    for _ in 0..FROSTED_BLUR_PASSES {
        box_blur_horizontal(&img, &mut tmp, w, h, FROSTED_BLUR_RADIUS);
        box_blur_vertical(&tmp, &mut img, w, h, FROSTED_BLUR_RADIUS);
    }

    // Safari-стекло: повышенная насыщенность (vibrancy) и лёгкая тонировка.
    let (tb, tg, tr, ta): (f32, f32, f32, f32) = if dark {
        (34.0, 34.0, 37.0, 0.744)
    } else {
        (248.0, 249.0, 252.0, 0.672)
    };
    let saturation = 1.85f32;
    let scale_x = w as f32 / out_w as f32;
    let scale_y = h as f32 / out_h as f32;
    let corner_radius = 12.0 * ((scale_x + scale_y) * 0.5);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let mut b = img[i] as f32;
            let mut g = img[i + 1] as f32;
            let mut r = img[i + 2] as f32;
            // Насыщенность вокруг яркости — цвета из-под стекла становятся живее.
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            r = (luma + (r - luma) * saturation).clamp(0.0, 255.0);
            g = (luma + (g - luma) * saturation).clamp(0.0, 255.0);
            b = (luma + (b - luma) * saturation).clamp(0.0, 255.0);
            let b = b * (1.0 - ta) + tb * ta;
            let g = g * (1.0 - ta) + tg * ta;
            let r = r * (1.0 - ta) + tr * ta;
            let a = img[i + 3] as f32 * (1.0 - ta) + 255.0 * ta;
            let mask = rounded_corner_alpha(
                x as f32 + 0.5,
                y as f32 + 0.5,
                w as f32,
                h as f32,
                corner_radius,
            );
            img[i] = (b * mask).round().clamp(0.0, 255.0) as u8;
            img[i + 1] = (g * mask).round().clamp(0.0, 255.0) as u8;
            img[i + 2] = (r * mask).round().clamp(0.0, 255.0) as u8;
            img[i + 3] = (a * mask).round().clamp(0.0, 255.0) as u8;
        }
    }

    let bytes = glib::Bytes::from_owned(img);
    let texture = gdk::MemoryTexture::new(
        w as i32,
        h as i32,
        gdk::MemoryFormat::B8g8r8a8Premultiplied,
        &bytes,
        w * 4,
    );
    Some(texture.upcast())
}

/// Создаёт непрозрачную текстуру поповера для режима без прозрачности.
fn make_opaque_popover_texture(out_w: i32, out_h: i32, dark: bool) -> Option<gdk::Texture> {
    if out_w <= 1 || out_h <= 1 {
        return None;
    }
    let w = out_w as usize;
    let h = out_h as usize;
    let (tb, tg, tr): (f32, f32, f32) = if dark {
        (34.0, 34.0, 37.0)
    } else {
        (248.0, 249.0, 252.0)
    };
    let corner_radius = 12.0f32;
    let mut img = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let mask = rounded_corner_alpha(
                x as f32 + 0.5,
                y as f32 + 0.5,
                w as f32,
                h as f32,
                corner_radius,
            );
            img[i] = (tb * mask).round().clamp(0.0, 255.0) as u8;
            img[i + 1] = (tg * mask).round().clamp(0.0, 255.0) as u8;
            img[i + 2] = (tr * mask).round().clamp(0.0, 255.0) as u8;
            img[i + 3] = (255.0 * mask).round().clamp(0.0, 255.0) as u8;
        }
    }
    let bytes = glib::Bytes::from_owned(img);
    let texture = gdk::MemoryTexture::new(
        out_w,
        out_h,
        gdk::MemoryFormat::B8g8r8a8Premultiplied,
        &bytes,
        w * 4,
    );
    Some(texture.upcast())
}

fn apply_opaque_background(popover: &Popover, picture: &Picture, dark: bool) -> bool {
    let out_w = picture.width();
    let out_h = picture.height();
    if out_w <= 1 || out_h <= 1 {
        return false;
    }
    let Some(texture) = make_opaque_popover_texture(out_w, out_h, dark) else {
        return false;
    };
    popover.add_css_class("frosted-popover");
    picture.set_paintable(Some(&texture));
    true
}

#[derive(Clone)]
struct FrostedCapture {
    texture: gdk::Texture,
    region_x: f64,
    region_y: f64,
    region_w: f64,
    region_h: f64,
}

/// Координаты области под меню в системе координат содержимого окна.
fn frosted_content_region(
    popover: &Popover,
    picture: &Picture,
    window: &Window,
) -> Option<(f64, f64, f64, f64)> {
    let out_w = picture.width();
    let out_h = picture.height();
    if out_w <= 1 || out_h <= 1 {
        return None;
    }
    let surface = popover.surface()?;
    let popup = surface.downcast_ref::<gdk::Popup>()?;
    let pic_pos = picture.compute_point(popover, &gtk4::graphene::Point::new(0.0, 0.0))?;
    let content = window.child()?;
    let origin = content.compute_point(window, &gtk4::graphene::Point::new(0.0, 0.0))?;
    Some((
        popup.position_x() as f64 + pic_pos.x() as f64 - origin.x() as f64,
        popup.position_y() as f64 + pic_pos.y() as f64 - origin.y() as f64,
        out_w as f64,
        out_h as f64,
    ))
}

/// Снимает только область под меню и сразу в уменьшенном разрешении.
fn capture_content_region(
    window: &Window,
    region_x: f64,
    region_y: f64,
    region_w: f64,
    region_h: f64,
) -> Option<FrostedCapture> {
    let content = window.child()?;
    let width = content.width();
    let height = content.height();
    if width <= 0 || height <= 0 || region_w <= 0.0 || region_h <= 0.0 {
        return None;
    }
    let dark = Settings::new()
        .map(|s| theme_prefers_dark(&s))
        .unwrap_or_else(|_| system_prefers_dark());
    let (bg_r, bg_g, bg_b) = if dark {
        (31.0, 32.0, 35.0)
    } else {
        (233.0, 235.0, 239.0)
    };
    let background = gdk::RGBA::new(bg_r / 255.0, bg_g / 255.0, bg_b / 255.0, 1.0);
    let paintable = gtk4::WidgetPaintable::new(Some(&content));
    let snapshot = gtk4::Snapshot::new();
    snapshot.save();
    let inv = (1.0 / FROSTED_DOWNSAMPLE) as f32;
    snapshot.scale(inv, inv);
    snapshot.append_color(
        &background,
        &gtk4::graphene::Rect::new(0.0, 0.0, width as f32, height as f32),
    );
    paintable.snapshot(&snapshot, width as f64, height as f64);
    snapshot.restore();
    let node = snapshot.to_node()?;
    let renderer = content.native()?.renderer()?;
    let viewport = gtk4::graphene::Rect::new(
        (region_x / FROSTED_DOWNSAMPLE) as f32,
        (region_y / FROSTED_DOWNSAMPLE) as f32,
        (region_w / FROSTED_DOWNSAMPLE) as f32,
        (region_h / FROSTED_DOWNSAMPLE) as f32,
    );
    let texture = renderer.render_texture(&node, Some(&viewport));
    Some(FrostedCapture {
        texture,
        region_x,
        region_y,
        region_w,
        region_h,
    })
}

fn apply_frosted_background(
    popover: &Popover,
    picture: &Picture,
    capture: &FrostedCapture,
) -> bool {
    let out_w = picture.width();
    let out_h = picture.height();
    if out_w <= 1 || out_h <= 1 || popover.surface().is_none() {
        return false;
    }
    let dark = Settings::new()
        .map(|s| theme_prefers_dark(&s))
        .unwrap_or_else(|_| system_prefers_dark());
    let Some(texture) = make_frosted_texture(&capture.texture, out_w, out_h, dark) else {
        return false;
    };
    picture.set_paintable(Some(&texture));
    true
}

fn schedule_frosted_background(
    popover: Popover,
    picture: Picture,
    window: Window,
    captured: Option<FrostedCapture>,
    attempt: u32,
) {
    let delay = if attempt == 0 { 0 } else { 16 };
    glib::timeout_add_local_once(
        std::time::Duration::from_millis(delay),
        move || {
            let ready = popover.is_visible()
                && picture.width() > 1
                && picture.height() > 1
                && popover.surface().is_some();
            if !ready {
                if attempt < 40 {
                    schedule_frosted_background(popover, picture, window, captured, attempt + 1);
                }
                return;
            }
            let settings = Settings::new().ok();
            let transparency = settings
                .as_ref()
                .map(transparency_enabled)
                .unwrap_or(true);
            if !transparency {
                let dark = settings
                    .as_ref()
                    .map(theme_prefers_dark)
                    .unwrap_or_else(system_prefers_dark);
                if apply_opaque_background(&popover, &picture, dark) {
                    return;
                }
                if attempt < 40 {
                    schedule_frosted_background(popover, picture, window, captured, attempt + 1);
                }
                return;
            }
            let capture = match captured {
                Some(capture) => capture,
                None => {
                    let Some((rx, ry, rw, rh)) =
                        frosted_content_region(&popover, &picture, &window)
                    else {
                        if attempt < 40 {
                            schedule_frosted_background(popover, picture, window, None, attempt + 1);
                        }
                        return;
                    };
                    let Some(base) = capture_content_region(&window, rx, ry, rw, rh) else {
                        if attempt < 40 {
                            schedule_frosted_background(popover, picture, window, None, attempt + 1);
                        }
                        return;
                    };
                    if apply_frosted_background(&popover, &picture, &base) {
                        schedule_page_frosted_background(
                            popover.clone(),
                            picture.clone(),
                            window.clone(),
                            base,
                        );
                        return;
                    }
                    if attempt < 40 {
                        schedule_frosted_background(
                            popover,
                            picture,
                            window,
                            Some(base),
                            attempt + 1,
                        );
                    }
                    return;
                }
            };
            if apply_frosted_background(&popover, &picture, &capture) {
                return;
            }
            if attempt < 40 {
                schedule_frosted_background(
                    popover,
                    picture,
                    window,
                    Some(capture),
                    attempt + 1,
                );
            }
        },
    );
}

fn compose_page_into_capture(
    base: &FrostedCapture,
    window: &Window,
    wv_x: f64,
    wv_y: f64,
    wv_w: f64,
    wv_h: f64,
    page: &gdk::Texture,
) -> Option<FrostedCapture> {
    let bw = base.texture.width();
    let bh = base.texture.height();
    if bw <= 0 || bh <= 0 || base.region_w <= 0.0 || base.region_h <= 0.0 || wv_w <= 0.0 || wv_h <= 0.0 {
        return None;
    }
    let sx = bw as f64 / base.region_w;
    let sy = bh as f64 / base.region_h;
    let page_x = ((wv_x - base.region_x) * sx) as f32;
    let page_y = ((wv_y - base.region_y) * sy) as f32;
    let page_w = (wv_w * sx) as f32;
    let page_h = (wv_h * sy) as f32;

    let snapshot = gtk4::Snapshot::new();
    let bounds = gtk4::graphene::Rect::new(0.0, 0.0, bw as f32, bh as f32);
    snapshot.push_clip(&bounds);
    snapshot.append_texture(&base.texture, &bounds);
    snapshot.append_texture(
        page,
        &gtk4::graphene::Rect::new(page_x, page_y, page_w, page_h),
    );
    snapshot.pop();
    let node = snapshot.to_node()?;
    let content = window.child()?;
    let renderer = content.native()?.renderer()?;
    let texture = renderer.render_texture(&node, None);
    Some(FrostedCapture {
        texture,
        region_x: base.region_x,
        region_y: base.region_y,
        region_w: base.region_w,
        region_h: base.region_h,
    })
}

fn schedule_page_frosted_background(
    popover: Popover,
    picture: Picture,
    window: Window,
    base_capture: FrostedCapture,
) {
    let mut webviews = Vec::new();
    collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut webviews);
    let Some(webview) = webviews
        .into_iter()
        .find(|wv| wv.is_mapped() && wv.width() > 0 && wv.height() > 0)
    else {
        return;
    };
    let Some(content) = window.child() else {
        return;
    };
    let Some(origin) = webview.compute_point(
        &content,
        &gtk4::graphene::Point::new(0.0, 0.0),
    ) else {
        return;
    };
    let wv_x = origin.x() as f64;
    let wv_y = origin.y() as f64;
    let wv_w = webview.width() as f64;
    let wv_h = webview.height() as f64;
    let overlaps = base_capture.region_x < wv_x + wv_w
        && base_capture.region_x + base_capture.region_w > wv_x
        && base_capture.region_y < wv_y + wv_h
        && base_capture.region_y + base_capture.region_h > wv_y;
    if !overlaps {
        return;
    }

    webview.snapshot(
        SnapshotRegion::Visible,
        SnapshotOptions::NONE,
        None::<&gio::Cancellable>,
        move |result| {
            let Ok(page_texture) = result else {
                return;
            };
            if !popover.is_visible() {
                return;
            }
            let Some(composed) = compose_page_into_capture(
                &base_capture,
                &window,
                wv_x,
                wv_y,
                wv_w,
                wv_h,
                &page_texture,
            ) else {
                return;
            };
            schedule_frosted_background(
                popover.clone(),
                picture.clone(),
                window.clone(),
                Some(composed),
                0,
            );
        },
    );
}

fn create_frosted_popover(
    anchor: &impl IsA<gtk4::Widget>,
    css_class: &str,
) -> (Popover, gtk4::Overlay, Picture) {
    let popover = Popover::new();
    popover.set_parent(anchor);
    popover.set_has_arrow(false);
    popover.set_autohide(true);
    popover.set_position(PositionType::Bottom);
    popover.add_css_class(css_class);

    let overlay = gtk4::Overlay::new();
    overlay.set_overflow(gtk4::Overflow::Hidden);

    let picture = Picture::new();
    picture.set_content_fit(gtk4::ContentFit::Fill);
    picture.set_can_shrink(true);
    picture.set_hexpand(true);
    picture.set_vexpand(true);
    picture.set_halign(Align::Fill);
    picture.set_valign(Align::Fill);
    picture.set_can_target(false);
    overlay.set_child(Some(&picture));
    popover.set_child(Some(&overlay));
    (popover, overlay, picture)
}

fn create_frosted_context_menu(
    anchor: &impl IsA<gtk4::Widget>,
) -> (Popover, GtkBox, Picture) {
    let (popover, overlay, picture) = create_frosted_popover(anchor, "context-menu");
    // Контекстное меню использует то же стекло, рамку и тень, что и меню Serengeti.
    popover.add_css_class("frosted-popover");

    let menu_box = GtkBox::new(Orientation::Vertical, 0);
    menu_box.add_css_class("menubar-popover-box");
    menu_box.set_halign(Align::Fill);
    menu_box.set_valign(Align::Fill);
    overlay.add_overlay(&menu_box);

    (popover, menu_box, picture)
}

fn show_frosted_context_menu(
    popover: &Popover,
    content: &impl IsA<gtk4::Widget>,
    picture: &Picture,
    window: &Window,
    rect: Option<&gdk::Rectangle>,
) {
    let widget = content.upcast_ref::<gtk4::Widget>();
    let (_, nat_w, _, _) = widget.measure(Orientation::Horizontal, -1);
    let (_, nat_h, _, _) = widget.measure(Orientation::Vertical, nat_w.max(1));
    picture.set_size_request(nat_w.max(1), nat_h.max(1));

    if let Some(rect) = rect {
        popover.set_pointing_to(Some(rect));
    }
    popover.popup();
    schedule_frosted_background(
        popover.clone(),
        picture.clone(),
        window.clone(),
        None,
        0,
    );
}

fn editable_selection<E: IsA<gtk4::Editable>>(editable: &E) -> Option<(i32, i32, String)> {
    let (start, end) = editable.selection_bounds()?;
    if start == end {
        return None;
    }
    let (s, e) = if start < end { (start, end) } else { (end, start) };
    let text = editable.text();
    let len = text.chars().count() as i32;
    let s = s.clamp(0, len);
    let e = e.clamp(0, len);
    if s == e {
        return None;
    }
    let selected: String = text
        .chars()
        .skip(s as usize)
        .take((e - s) as usize)
        .collect();
    Some((s, e, selected))
}

/// Контекстное меню ПКМ для полей ввода: стандартное меню GTK не умеет
/// размывать фон, поэтому используем собственное матовое меню.
fn attach_frosted_edit_menu<E>(editable: &E, window: &Window)
where
    E: IsA<gtk4::Editable> + IsA<gtk4::Widget> + Clone + 'static,
{
    let (popover, menu_box, picture) = create_frosted_context_menu(editable);

    let cut_button = {
        let ed = editable.clone();
        add_context_item(
            &menu_box,
            &popover,
            tr("Вырезать", "Cut"),
            true,
            move || {
                if let Some((start, end, text)) = editable_selection(&ed) {
                    copy_text_to_clipboard(&text);
                    ed.delete_text(start, end);
                }
            },
        )
    };
    let copy_button = {
        let ed = editable.clone();
        add_context_item(
            &menu_box,
            &popover,
            tr("Копировать", "Copy"),
            true,
            move || {
                if let Some((_, _, text)) = editable_selection(&ed) {
                    copy_text_to_clipboard(&text);
                }
            },
        )
    };
    let paste_button = {
        let ed = editable.clone();
        add_context_item(
            &menu_box,
            &popover,
            tr("Вставить", "Paste"),
            true,
            move || {
                let ed2 = ed.clone();
                let clipboard = ed.clipboard();
                clipboard.read_text_async(None::<&gio::Cancellable>, move |res| {
                    if let Ok(Some(text)) = res {
                        let mut pos = if let Some((start, end, _)) = editable_selection(&ed2) {
                            ed2.delete_text(start, end);
                            start
                        } else {
                            ed2.position()
                        };
                        ed2.insert_text(text.as_str(), &mut pos);
                    }
                });
            },
        )
    };
    add_context_separator(&menu_box);
    let select_button = {
        let ed = editable.clone();
        add_context_item(
            &menu_box,
            &popover,
            tr("Выделить всё", "Select All"),
            true,
            move || {
                let len = ed.text().chars().count() as i32;
                ed.select_region(0, len);
            },
        )
    };

    let gesture = GestureClick::new();
    gesture.set_button(3);
    gesture.set_propagation_phase(PropagationPhase::Capture);
    let pm = popover.clone();
    let box_ref = menu_box.clone();
    let pic = picture.clone();
    let win = window.clone();
    let ed_focus = editable.clone();
    gesture.connect_pressed(move |gesture, _n, x, y| {
        gesture.set_state(gtk4::EventSequenceState::Claimed);
        ed_focus.grab_focus();
        set_context_item_label(&cut_button, tr("Вырезать", "Cut"));
        set_context_item_label(&copy_button, tr("Копировать", "Copy"));
        set_context_item_label(&paste_button, tr("Вставить", "Paste"));
        set_context_item_label(&select_button, tr("Выделить всё", "Select All"));
        let rect = gdk::Rectangle::new(x as i32, y as i32, 1, 1);
        show_frosted_context_menu(&pm, &box_ref, &pic, &win, Some(&rect));
    });
    editable.add_controller(gesture);
}

/// Включает стандартные элементы управления у видео/аудио под курсором
/// (или у первого медиаэлемента на странице, если под курсором его нет).
fn show_media_controls(webview: &WebView, x: f64, y: f64) {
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

fn toggle_reader(webview: &WebView, settings: &Settings) {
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

fn get_suggestions(query: &str, bookmarks: &Bookmarks, history: &History) -> Vec<(String, String)> {
    let q = query.to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut results: Vec<(String, String)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for (url, title) in bookmarks.list_all() {
        if seen.contains(&url) {
            continue;
        }
        let url_lc = url.to_lowercase();
        let title_lc = title.as_deref().unwrap_or("").to_lowercase();
        if url_lc.contains(&q) || title_lc.contains(&q) {
            let display = title.unwrap_or_else(|| url.clone());
            results.push((url.clone(), display));
            seen.insert(url);
        }
    }

    for (url, title, _) in history.recent(200) {
        if seen.contains(&url) {
            continue;
        }
        let url_lc = url.to_lowercase();
        let title_lc = title.as_deref().unwrap_or("").to_lowercase();
        if url_lc.contains(&q) || title_lc.contains(&q) {
            let display = title.unwrap_or_else(|| url.clone());
            results.push((url.clone(), display));
            seen.insert(url);
        }
    }

    results.truncate(8);
    results
}

fn make_suggestion_button(
    url: &str,
    title: &str,
    popover: &Popover,
    url_entry: &Entry,
    suppress: Rc<Cell<bool>>,
    notebook: &Notebook,
) -> Button {
    let btn = Button::new();
    btn.add_css_class("flat");
    btn.set_halign(Align::Fill);
    btn.set_hexpand(true);
    btn.set_size_request(500, -1);
    btn.set_can_focus(false);

    let inner = GtkBox::new(Orientation::Vertical, 2);
    inner.set_margin_top(6);
    inner.set_margin_bottom(6);
    inner.set_margin_start(8);
    inner.set_margin_end(8);
    inner.set_hexpand(true);

    let title_label = Label::new(Some(title));
    title_label.set_xalign(0.0);
    title_label.set_ellipsize(EllipsizeMode::End);
    title_label.set_hexpand(true);
    inner.append(&title_label);

    let url_label = Label::new(Some(url));
    url_label.set_xalign(0.0);
    url_label.set_ellipsize(EllipsizeMode::End);
    url_label.add_css_class("dim-label");
    url_label.set_hexpand(true);
    inner.append(&url_label);

    btn.set_child(Some(&inner));

    let popover_clone = popover.clone();
    let url_entry_clone = url_entry.clone();
    let url_str = url.to_string();
    let suppress_clone = suppress;
    let notebook_clone = notebook.clone();

    btn.connect_clicked(move |_| {
        popover_clone.popdown();
        suppress_clone.set(true);
        url_entry_clone.set_text(&url_str);
        suppress_clone.set(false);
        if let Some(wv) = get_current_webview(&notebook_clone) {
            wv.load_uri(&url_str);
        }
    });

    btn
}

fn fill_sidebar_list(
    listbox: &ListBox,
    rows: &[(String, Option<String>)],
    filter_text: &str,
    empty_text: &str,
    empty_filtered_text: &str,
    notebook: &Notebook,
    remove_fn: Rc<dyn Fn(&str)>,
    remove_menu_label: &str,
    create_tab_fn: Rc<dyn Fn(&str)>,
    refresh_fn: Rc<dyn Fn()>,
) {
    while let Some(child) = listbox.first_child() {
        listbox.remove(&child);
    }

    let filtered: Vec<&(String, Option<String>)> = if filter_text.is_empty() {
        rows.iter().collect()
    } else {
        rows.iter()
            .filter(|(url, title)| {
                url.to_lowercase().contains(filter_text)
                    || title
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(filter_text)
            })
            .collect()
    };

    if filtered.is_empty() {
        let empty = Label::new(Some(if filter_text.is_empty() {
            empty_text
        } else {
            empty_filtered_text
        }));
        empty.add_css_class("dim-label");
        empty.set_margin_top(8);
        empty.set_margin_bottom(8);
        empty.set_margin_start(8);
        listbox.append(&empty);
        return;
    }

    for (url, title) in filtered {
        let label_text = title.clone().unwrap_or_else(|| url.clone());

        let label = Label::new(Some(&label_text));
        label.set_xalign(0.0);
        label.set_hexpand(true);
        label.set_ellipsize(EllipsizeMode::End);

        let btn = Button::new();
        btn.set_child(Some(&label));
        btn.add_css_class("flat");
        btn.set_halign(Align::Fill);
        btn.set_hexpand(true);

        let (popover_menu, context_box, context_picture) = create_frosted_context_menu(&btn);
        {
            let url_c = url.clone();
            let ctf = create_tab_fn.clone();
            add_context_item(
                &context_box,
                &popover_menu,
                tr("Открыть в новой вкладке", "Open in New Tab"),
                true,
                move || ctf(&url_c),
            );
        }
        {
            let url_c = url.clone();
            let rmf = remove_fn.clone();
            let rf = refresh_fn.clone();
            add_context_item(
                &context_box,
                &popover_menu,
                remove_menu_label,
                true,
                move || {
                    rmf(&url_c);
                    rf();
                },
            );
        }

        let gesture = GestureClick::new();
        gesture.set_button(3);
        let pm = popover_menu.clone();
        let pic = context_picture.clone();
        let nb_menu = notebook.clone();
        gesture.connect_pressed(move |_, x, y, _| {
            if let Some(win) = nb_menu
                .root()
                .and_then(|root| root.downcast::<ApplicationWindow>().ok())
            {
                let rect = gdk::Rectangle::new(x as i32, y as i32, 1, 1);
                show_frosted_context_menu(&pm, &context_box, &pic, win.upcast_ref::<Window>(), Some(&rect));
            } else {
                pm.popup();
            }
        });
        btn.add_controller(gesture);

        let url_clone = url.clone();
        let notebook_clone = notebook.clone();
        btn.connect_clicked(move |_| {
            if let Some(wv) = get_current_webview(&notebook_clone) {
                wv.load_uri(&url_clone);
            }
        });

        listbox.append(&btn);
    }
}

fn refresh_sidebar(
    bookmarks_list: &ListBox,
    reading_list_box: &ListBox,
    search: &Entry,
    bookmarks: Rc<Bookmarks>,
    reading_list: Rc<ReadingList>,
    notebook: &Notebook,
    create_tab_fn: Rc<dyn Fn(&str)>,
    refresh_fn: Rc<dyn Fn()>,
) {
    let filter_text = search.text().to_string().to_lowercase();

    let remove_bookmark_fn: Rc<dyn Fn(&str)> = {
        let b = bookmarks.clone();
        Rc::new(move |url: &str| b.remove(url))
    };
    fill_sidebar_list(
        bookmarks_list,
        &bookmarks.list_all(),
        &filter_text,
        tr("Закладок пока нет", "No bookmarks yet"),
        tr(tr("Ничего не найдено", "Nothing found"), "Nothing found"),
        notebook,
        remove_bookmark_fn,
        tr("Удалить из закладок", "Remove Bookmark"),
        create_tab_fn.clone(),
        refresh_fn.clone(),
    );

    let remove_reading_fn: Rc<dyn Fn(&str)> = {
        let r = reading_list.clone();
        Rc::new(move |url: &str| r.remove(url))
    };
    fill_sidebar_list(
        reading_list_box,
        &reading_list.list_all(),
        &filter_text,
        tr("Список для чтения пуст", "Reading list is empty"),
        tr("Ничего не найдено", "Nothing found"),
        notebook,
        remove_reading_fn,
        tr("Удалить из списка для чтения", "Remove from Reading List"),
        create_tab_fn,
        refresh_fn,
    );
}

fn render_history_list(
    listbox: &ListBox,
    all_rows: &[(String, Option<String>, String)],
    filter: &str,
    notebook: &Notebook,
    dialog: &Window,
) {
    while let Some(child) = listbox.first_child() {
        listbox.remove(&child);
    }

    let f = filter.trim().to_lowercase();
    let filtered: Vec<&(String, Option<String>, String)> = if f.is_empty() {
        all_rows.iter().collect()
    } else {
        all_rows
            .iter()
            .filter(|(url, title, _)| {
                url.to_lowercase().contains(f.as_str())
                    || title
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(f.as_str())
            })
            .collect()
    };

    if filtered.is_empty() {
        let empty = Label::new(Some(if f.is_empty() {
            tr("История пуста", "History is empty")
        } else {
            tr("Ничего не найдено", "Nothing found")
        }));
        empty.set_margin_top(20);
        empty.set_margin_bottom(20);
        listbox.append(&empty);
        return;
    }

    for (url, title, _visited_at) in filtered {
        let label_text = format!("{} — {}", title.as_deref().unwrap_or(tr("Без названия", "Untitled")), url);
        let row_button = Button::with_label(&label_text);
        row_button.add_css_class("flat");
        row_button.set_halign(Align::Start);

        let url_clone = url.clone();
        let notebook_clone = notebook.clone();
        let dialog_clone = dialog.clone();
        row_button.connect_clicked(move |_| {
            if let Some(wv) = get_current_webview(&notebook_clone) {
                wv.load_uri(&url_clone);
            }
            dialog_clone.close();
        });

        listbox.append(&row_button);
    }
}

fn show_history(parent: &ApplicationWindow, notebook: &Notebook, history: &History) {
    let dialog = Window::new();
    dialog.set_title(Some(tr("История посещений", "History")));
    dialog.set_default_size(700, 500);
    dialog.set_transient_for(Some(parent));
    dialog.set_modal(true);

    let vbox = GtkBox::new(Orientation::Vertical, 0);
    dialog.set_child(Some(&vbox));

    let search_entry = Entry::new();
    attach_frosted_edit_menu(&search_entry, &dialog);
    search_entry.set_placeholder_text(Some(tr("Поиск по истории…", "Search history…")));
    search_entry.set_margin_top(8);
    search_entry.set_margin_bottom(8);
    search_entry.set_margin_start(8);
    search_entry.set_margin_end(8);
    vbox.append(&search_entry);

    let scrolled = ScrolledWindow::new();
    scrolled.set_vexpand(true);
    scrolled.set_hexpand(true);
    vbox.append(&scrolled);

    let listbox = ListBox::new();
    listbox.set_selection_mode(SelectionMode::None);
    scrolled.set_child(Some(&listbox));

    let all_rows = history.recent(200);
    render_history_list(&listbox, &all_rows, "", notebook, &dialog);

    let listbox_clone = listbox.clone();
    let all_rows_clone = all_rows.clone();
    let notebook_clone = notebook.clone();
    let dialog_clone = dialog.clone();
    search_entry.connect_changed(move |entry| {
        render_history_list(
            &listbox_clone,
            &all_rows_clone,
            &entry.text().to_string(),
            &notebook_clone,
            &dialog_clone,
        );
    });

    dialog.present();
}

#[allow(clippy::too_many_arguments)]
fn create_tab(
    notebook: &Notebook,
    back_button: &Button,
    forward_button: &Button,
    spinner: &Spinner,
    url_entry: &Entry,
    bookmark_button: &Button,
    reading_list_button: &Button,
    window: &ApplicationWindow,
    history: Rc<History>,
    bookmarks: Rc<Bookmarks>,
    reading_list: Rc<ReadingList>,
    downloads: Rc<RefCell<Downloads>>,
    settings: Rc<Settings>,
    session_opt: Rc<Option<NetworkSession>>,
    is_private: bool,
    suppress_suggestions: Rc<Cell<bool>>,
    url: &str,
    related_view: Option<&WebView>,
) -> WebView {
    if is_start_page(url) {
        write_start_page(&history, &bookmarks, &reading_list, &settings);
    } else if is_settings_page(url) {
        write_settings_page(&settings);
    } else if is_downloads_page(url) {
        write_downloads_page(&settings, &downloads.borrow());
    } else if is_bookmarks_page(url) {
        write_bookmarks_page(&settings, &bookmarks);
    } else if is_history_page(url) {
        write_history_page(&settings, &history);
    }

    let webview = match related_view {
        Some(related) => WebView::builder().related_view(related).build(),
        None => match session_opt.as_ref() {
            Some(session) => WebView::builder().network_session(session).build(),
            None => WebView::builder()
                .network_session(&default_network_session())
                .build(),
        },
    };
    webview.set_vexpand(true);
    apply_web_security_settings(&webview, &settings);
    if let Some(status_label) = find_status_label(window) {
        let status_label_weak = status_label.downgrade();
        webview.connect_mouse_target_changed(move |_webview, hit, _modifiers| {
            if let Some(label) = status_label_weak.upgrade() {
                if let Some(uri) = hit.link_uri() {
                    label.set_text(uri.as_str());
                } else {
                    label.set_text("");
                }
            }
        });
    }
    if let Some(session) = webview.network_session() {
        configure_network_session(&session, &settings);
    }
    attach_permission_handler(&webview, window, settings.clone(), is_private);
    let privacy_private = is_private;
    let privacy_settings = settings.clone();
    webview.connect_resource_load_started(move |wv, _resource, request| {
        if privacy_private || !setting_enabled(&privacy_settings, TRACKER_BLOCKING_KEY, true) {
            return;
        }
        let Some(request_uri) = request.uri().map(|uri| uri.to_string()) else {
            return;
        };
        let Some(tracker) = privacy::tracker_host_from_uri(&request_uri) else {
            return;
        };
        let site = wv
            .uri()
            .and_then(|uri| url::Url::parse(&uri.to_string()).ok())
            .and_then(|parsed| parsed.host_str().map(|host| host.to_string()))
            .unwrap_or_default();
        if site.is_empty() || site.eq_ignore_ascii_case(&tracker) {
            return;
        }
        privacy::record_tracker_hit(&site, &tracker);
    });
    let tls_warning_state: Rc<RefCell<Option<(String, gio::TlsCertificate)>>> =
        Rc::new(RefCell::new(None));

    // Сообщения со стартовой страницы и страницы настроек приходят из JS сюда.
    if let Some(manager) = webview.user_content_manager() {
        apply_tracker_filter(&manager, &settings);
        let substitutions = UserScript::new(
            &substitutions_script(&settings),
            UserContentInjectedFrames::AllFrames,
            UserScriptInjectionTime::Start,
            &[],
            &[],
        );
        manager.add_script(&substitutions);
        manager.register_script_message_handler("serengeti", None);
        let window_signal = window.clone();
        let settings_signal = settings.clone();
        let session_signal = session_opt.clone();
        let history_signal = history.clone();
        let bookmarks_signal = bookmarks.clone();
        let reading_list_signal = reading_list.clone();
        let downloads_signal = downloads.clone();
        let tls_state_messages = tls_warning_state.clone();
        let webview_weak = webview.downgrade();
        manager.connect_script_message_received(Some("serengeti"), move |_manager, value| {
            let Some(wv) = webview_weak.upgrade() else {
                return;
            };
            let uri_string = wv.uri().map(|uri| uri.to_string()).unwrap_or_default();
            let is_start = is_start_page(&uri_string);
            let is_settings = is_settings_page(&uri_string);
            let is_downloads = is_downloads_page(&uri_string);
            let is_bookmarks = is_bookmarks_page(&uri_string);
            let is_history = is_history_page(&uri_string);
            let is_tls = is_tls_warning_page(&uri_string);
            let message = value.to_str().to_string();
            if message == "reader-enter" || message == "reader-exit" {
                set_reader_mode_active_key(
                    tab_thumbnail_key(&wv),
                    message == "reader-enter",
                );
                return;
            }
            if !is_start && !is_settings && !is_downloads && !is_bookmarks && !is_history && !is_tls {
                return;
            }
            if is_tls {
                if message == "tls-proceed" {
                    let pending = tls_state_messages.borrow_mut().take();
                    if let Some((failed_uri, certificate)) = pending {
                        let host = site_host_from_uri(&failed_uri).unwrap_or_default();
                        if let Some(session) = wv.network_session() {
                            if !host.is_empty() {
                                session.allow_tls_certificate_for_host(&certificate, &host);
                            }
                        }
                        wv.load_uri(&failed_uri);
                    }
                } else if message == "tls-back" {
                    *tls_state_messages.borrow_mut() = None;
                    if wv.can_go_back() {
                        wv.go_back();
                    } else {
                        let fallback = initial_tab_url(settings_signal.as_ref());
                        wv.load_uri(&fallback);
                    }
                }
                return;
            }
            if is_downloads {
                if message == "clear-downloads" {
                    downloads_signal.borrow_mut().items.clear();
                    write_downloads_page(&settings_signal, &downloads_signal.borrow());
                    refresh_downloads_tabs(window_signal.application().as_ref(), &downloads_signal);
                    return;
                }
                if message == "clear-finished-downloads" {
                    downloads_signal.borrow_mut().clear_finished();
                    write_downloads_page(&settings_signal, &downloads_signal.borrow());
                    refresh_downloads_tabs(window_signal.application().as_ref(), &downloads_signal);
                    return;
                }
                let download_command = message
                    .strip_prefix("open-download:")
                    .or_else(|| message.strip_prefix("reveal-download:"))
                    .or_else(|| message.strip_prefix("remove-download:"));
                if let Some(raw) = download_command {
                    let fields = parse_form_fields(raw);
                    let id = fields.get("id").and_then(|v| v.parse::<usize>().ok());
                    if let Some(id) = id {
                        if message.starts_with("remove-download:") {
                            downloads_signal.borrow_mut().remove(id);
                            write_downloads_page(&settings_signal, &downloads_signal.borrow());
                            refresh_downloads_tabs(
                                window_signal.application().as_ref(),
                                &downloads_signal,
                            );
                        } else {
                            let path = downloads_signal.borrow().get(id).map(|item| item.path.clone());
                            if let Some(path) = path {
                                let target = if message.starts_with("reveal-download:") {
                                    path.parent().map(|p| p.to_path_buf())
                                } else {
                                    Some(path)
                                };
                                if let Some(target) = target {
                                    if let Ok(uri) = url::Url::from_file_path(&target) {
                                        let _ = gio::AppInfo::launch_default_for_uri(
                                            &uri.to_string(),
                                            None::<&gio::AppLaunchContext>,
                                        );
                                    }
                                }
                            }
                        }
                    }
                    return;
                }
                return;
            }
            if is_bookmarks {
                if message == "bookmarks-export" {
                    let dialog = FileDialog::new();
                    dialog.set_title(tr("Экспорт закладок", "Export Bookmarks"));
                    dialog.set_modal(true);
                    dialog.set_initial_name(Some("bookmarks.html"));
                    let bookmarks_export = bookmarks_signal.clone();
                    let window_export = window_signal.clone();
                    dialog.save(
                        Some(&window_export),
                        None::<&gio::Cancellable>,
                        move |result| {
                            let Ok(file) = result else { return };
                            let Some(path) = file.path() else { return };
                            let html = bookmarks_export.export_html();
                            if let Err(err) = std::fs::write(&path, html) {
                                eprintln!("Не удалось экспортировать закладки: {}", err);
                            }
                        },
                    );
                    return;
                }
                if message == "bookmarks-import" {
                    let dialog = FileDialog::new();
                    dialog.set_title(tr("Импорт закладок", "Import Bookmarks"));
                    dialog.set_modal(true);
                    let bookmarks_import = bookmarks_signal.clone();
                    let settings_import = settings_signal.clone();
                    let window_import = window_signal.clone();
                    let window_import_parent = window_import.clone();
                    dialog.open(
                        Some(&window_import_parent),
                        None::<&gio::Cancellable>,
                        move |result| {
                            let Ok(file) = result else { return };
                            let Some(path) = file.path() else { return };
                            let Ok(html) = std::fs::read_to_string(&path) else {
                                return;
                            };
                            let _ = bookmarks_import.import_html(&html);
                            write_bookmarks_page(&settings_import, &bookmarks_import);
                            let app = window_import.application();
                            reload_bookmarks_pages(app.as_ref());
                            reload_start_pages(app.as_ref());
                        },
                    );
                    return;
                }
                if let Some(raw) = message.strip_prefix("bookmark-add:") {
                    let fields = parse_form_fields(raw);
                    let url_text = fields.get("url").cloned().unwrap_or_default();
                    let title_text = fields.get("title").cloned().unwrap_or_default();
                    let folder = fields.get("folder").cloned().unwrap_or_default();
                    let title = if title_text.trim().is_empty() {
                        None
                    } else {
                        Some(title_text.trim())
                    };
                    if bookmarks_signal.add_record(&url_text, title, &folder) {
                        if !folder.trim().is_empty() {
                            let _ = bookmarks_signal.add_folder(&folder);
                        }
                        write_bookmarks_page(&settings_signal, &bookmarks_signal);
                        let app = window_signal.application();
                        reload_bookmarks_pages(app.as_ref());
                        reload_start_pages(app.as_ref());
                    }
                    return;
                }
                if let Some(raw) = message.strip_prefix("bookmark-update:") {
                    let fields = parse_form_fields(raw);
                    if let Some(id) = fields.get("id").and_then(|v| v.parse::<i64>().ok()) {
                        let url_text = fields.get("url").cloned().unwrap_or_default();
                        let title_text = fields.get("title").cloned().unwrap_or_default();
                        let folder = fields.get("folder").cloned().unwrap_or_default();
                        let title = if title_text.trim().is_empty() {
                            None
                        } else {
                            Some(title_text.trim())
                        };
                        if bookmarks_signal.update_record(id, &url_text, title, &folder) {
                            if !folder.trim().is_empty() {
                                let _ = bookmarks_signal.add_folder(&folder);
                            }
                            write_bookmarks_page(&settings_signal, &bookmarks_signal);
                            let app = window_signal.application();
                            reload_bookmarks_pages(app.as_ref());
                            reload_start_pages(app.as_ref());
                        }
                    }
                    return;
                }
                if let Some(raw) = message.strip_prefix("bookmark-delete:") {
                    let fields = parse_form_fields(raw);
                    if let Some(id) = fields.get("id").and_then(|v| v.parse::<i64>().ok()) {
                        bookmarks_signal.remove_id(id);
                        write_bookmarks_page(&settings_signal, &bookmarks_signal);
                        let app = window_signal.application();
                        reload_bookmarks_pages(app.as_ref());
                        reload_start_pages(app.as_ref());
                    }
                    return;
                }
                if let Some(raw) = message.strip_prefix("folder-add:") {
                    let fields = parse_form_fields(raw);
                    if let Some(name) = fields.get("name") {
                        bookmarks_signal.add_folder(name);
                        write_bookmarks_page(&settings_signal, &bookmarks_signal);
                        reload_bookmarks_pages(window_signal.application().as_ref());
                    }
                    return;
                }
                if let Some(raw) = message.strip_prefix("folder-rename:") {
                    let fields = parse_form_fields(raw);
                    if let (Some(old), Some(new)) = (fields.get("old"), fields.get("new")) {
                        bookmarks_signal.rename_folder(old, new);
                        write_bookmarks_page(&settings_signal, &bookmarks_signal);
                        let app = window_signal.application();
                        reload_bookmarks_pages(app.as_ref());
                        reload_start_pages(app.as_ref());
                    }
                    return;
                }
                if let Some(raw) = message.strip_prefix("folder-delete:") {
                    let fields = parse_form_fields(raw);
                    if let Some(folder) = fields.get("folder") {
                        bookmarks_signal.delete_folder(folder);
                        write_bookmarks_page(&settings_signal, &bookmarks_signal);
                        let app = window_signal.application();
                        reload_bookmarks_pages(app.as_ref());
                        reload_start_pages(app.as_ref());
                    }
                    return;
                }
                return;
            }
            if is_history {
                if message == "history-clear" {
                    history_signal.clear();
                    settings_signal.clear_closed_tabs();
                    write_history_page(&settings_signal, &history_signal);
                    if let (Ok(h), Ok(b), Ok(r)) =
                        (History::new(), Bookmarks::new(), ReadingList::new())
                    {
                        write_start_page(&h, &b, &r, &settings_signal);
                    }
                    let app = window_signal.application();
                    reload_history_pages(app.as_ref());
                    reload_start_pages(app.as_ref());
                    return;
                }
                if let Some(raw) = message.strip_prefix("history-delete:") {
                    let fields = parse_form_fields(raw);
                    if let Some(id) = fields.get("id").and_then(|v| v.parse::<i64>().ok()) {
                        history_signal.remove_id(id);
                        write_history_page(&settings_signal, &history_signal);
                        reload_history_pages(window_signal.application().as_ref());
                    }
                    return;
                }
                return;
            }
            if is_settings {
                if let Some(value) = message.strip_prefix("set-transparency:") {
                    settings_signal.set(
                        TRANSPARENCY_SETTING_KEY,
                        if value == "1" || value == "true" { "1" } else { "0" },
                    );
                    write_settings_page(&settings_signal);
                    if let (Ok(h), Ok(b), Ok(r)) =
                        (History::new(), Bookmarks::new(), ReadingList::new())
                    {
                        write_start_page(&h, &b, &r, &settings_signal);
                    }
                    write_downloads_page(&settings_signal, &downloads_signal.borrow());
                    refresh_transparency(window_signal.application().as_ref());
                    return;
                }
                if let Some(value) = message.strip_prefix("set-toolbar:") {
                    let mut parts = value.splitn(2, ':');
                    let id = parts.next().unwrap_or("");
                    let on = matches!(parts.next(), Some("1") | Some("true"));
                    if TOOLBAR_ITEMS.iter().any(|(known, _, _)| *known == id) {
                        toolbar_set_item_visible(&settings_signal, id, on);
                        refresh_toolbar_buttons();
                        write_settings_page(&settings_signal);
                    }
                    return;
                }
                if let Some(raw) = message.strip_prefix("copy-text:") {
                    let fields = parse_form_fields(raw);
                    if let Some(text) = fields.get("text") {
                        copy_text_to_clipboard(text);
                    }
                    return;
                }
                if message == "clear-site-data" {
                    if let Some(session) = session_signal
                        .as_ref()
                        .clone()
                        .or_else(|| Some(default_network_session()))
                    {
                        clear_session_data(&session);
                    }
                    write_settings_page(&settings_signal);
                    reload_settings_pages(window_signal.application().as_ref());
                    return;
                }
                if message == "clear-history" {
                    if let Ok(history_clear) = History::new() {
                        history_clear.clear();
                    }
                    settings_signal.clear_closed_tabs();
                    if let (Ok(h), Ok(b), Ok(r)) =
                        (History::new(), Bookmarks::new(), ReadingList::new())
                    {
                        write_start_page(&h, &b, &r, &settings_signal);
                    }
                    write_settings_page(&settings_signal);
                    write_history_page(
                        &settings_signal,
                        history_signal.as_ref(),
                    );
                    reload_start_pages(window_signal.application().as_ref());
                    reload_settings_pages(window_signal.application().as_ref());
                    reload_history_pages(window_signal.application().as_ref());
                    return;
                }
                if message == "clear-closed-tabs" {
                    settings_signal.clear_closed_tabs();
                    if let (Ok(h), Ok(b), Ok(r)) =
                        (History::new(), Bookmarks::new(), ReadingList::new())
                    {
                        write_start_page(&h, &b, &r, &settings_signal);
                    }
                    reload_start_pages(window_signal.application().as_ref());
                    return;
                }
                if message == "clear-permissions" {
                    settings_signal.remove_prefix("perm:");
                    write_settings_page(&settings_signal);
                    reload_settings_pages(window_signal.application().as_ref());
                    return;
                }
                if let Some(raw) = message.strip_prefix("save-settings:") {
                    let mut home_page = None;
                    let mut search_engine = None;
                    let mut font_size = None;
                    let mut language = None;
                    let mut theme = None;
                    let mut https_first = None;
                    let mut block_third_party_cookies = None;
                    let mut itp_enabled = None;
                    let mut block_webrtc = None;
                    let mut restrict_clipboard = None;
                    let mut clear_on_exit = None;
                    let mut tracker_blocking = None;
                    let mut allow_geolocation = None;
                    let mut reader_font_size = None;
    let mut reader_theme = None;
    let mut reader_width = None;
    let mut transparency = None;
    let mut toolbar_reader = None;
    let mut toolbar_bookmarks = None;
    let mut toolbar_reading_list = None;
    let mut toolbar_search = None;
    let mut toolbar_downloads = None;
    let mut toolbar_settings = None;
                    let mut toolbar_private = None;
                    let mut toolbar_sidebar = None;
                    let mut autofill_name = None;
                    let mut autofill_email = None;
                    let mut autofill_phone = None;
                    let mut autofill_address = None;
                    for (key, val) in url::form_urlencoded::parse(raw.as_bytes()) {
                        match key.as_ref() {
                            "home_page" => home_page = Some(val.into_owned()),
                            "search_engine" => search_engine = Some(val.into_owned()),
                            "font_size" => font_size = Some(val.into_owned()),
                            "language" => language = Some(val.into_owned()),
                            "theme" => theme = Some(val.into_owned()),
                            "https_first" => https_first = Some(val.into_owned()),
                            "block_third_party_cookies" => {
                                block_third_party_cookies = Some(val.into_owned())
                            }
                            "itp_enabled" => itp_enabled = Some(val.into_owned()),
                            "block_webrtc" => block_webrtc = Some(val.into_owned()),
                            "restrict_clipboard" => restrict_clipboard = Some(val.into_owned()),
                            "clear_on_exit" => clear_on_exit = Some(val.into_owned()),
                            "tracker_blocking" => tracker_blocking = Some(val.into_owned()),
                            "allow_geolocation" => allow_geolocation = Some(val.into_owned()),
                            "reader_font_size" => reader_font_size = Some(val.into_owned()),
                            "reader_theme" => reader_theme = Some(val.into_owned()),
                            "reader_width" => reader_width = Some(val.into_owned()),
                            "transparency" => transparency = Some(val.into_owned()),
                            "toolbar_show_reader" => toolbar_reader = Some(val.into_owned()),
                            "toolbar_show_bookmarks" => toolbar_bookmarks = Some(val.into_owned()),
                            "toolbar_show_reading_list" => {
                                toolbar_reading_list = Some(val.into_owned())
                            }
                            "toolbar_show_search" => toolbar_search = Some(val.into_owned()),
                            "toolbar_show_downloads" => toolbar_downloads = Some(val.into_owned()),
                            "toolbar_show_settings" => toolbar_settings = Some(val.into_owned()),
                            "toolbar_show_private" => toolbar_private = Some(val.into_owned()),
                            "toolbar_show_sidebar" => toolbar_sidebar = Some(val.into_owned()),
                            "autofill_name" => autofill_name = Some(val.into_owned()),
                            "autofill_email" => autofill_email = Some(val.into_owned()),
                            "autofill_phone" => autofill_phone = Some(val.into_owned()),
                            "autofill_address" => autofill_address = Some(val.into_owned()),
                            _ => {}
                        }
                    }
                    if let Some(val) = home_page {
                        settings_signal.set("home_page", &val);
                    }
                    if let Some(val) = search_engine {
                        let engine = match val.as_str() {
                            "duckduckgo" | "yandex" | "bing" => val.as_str(),
                            _ => "google",
                        };
                        settings_signal.set("search_engine", engine);
                    }
                    if let Some(val) = font_size {
                        if let Ok(parsed) = val.parse::<i32>() {
                            settings_signal.set_int("font_size", parsed.clamp(8, 32));
                        }
                    }
                    if let Some(val) = autofill_name {
                        settings_signal.set(AUTOFILL_NAME_KEY, &val);
                    }
                    if let Some(val) = autofill_email {
                        settings_signal.set(AUTOFILL_EMAIL_KEY, &val);
                    }
                    if let Some(val) = autofill_phone {
                        settings_signal.set(AUTOFILL_PHONE_KEY, &val);
                    }
                    if let Some(val) = autofill_address {
                        settings_signal.set(AUTOFILL_ADDRESS_KEY, &val);
                    }
                    if let Some(val) = language {
                        settings_signal.set(
                            LANGUAGE_SETTING_KEY,
                            if val == "en" { "en" } else { "ru" },
                        );
                    }
                    if let Some(val) = theme {
                        let value = match val.as_str() {
                            "dark" => "dark",
                            "light" => "light",
                            _ => "auto",
                        };
                        settings_signal.set(THEME_SETTING_KEY, value);
                    }
                    if let Some(val) = reader_font_size {
                        if let Ok(parsed) = val.parse::<i32>() {
                            settings_signal.set_int("reader_font_size", parsed.clamp(14, 28));
                        }
                    }
                    if let Some(val) = reader_theme {
                        let value = match val.as_str() {
                            "light" | "sepia" | "dark" => val.as_str(),
                            _ => "auto",
                        };
                        settings_signal.set("reader_theme", value);
                    }
                    if let Some(val) = reader_width {
                        let value = match val.as_str() {
                            "narrow" | "wide" => val.as_str(),
                            _ => "medium",
                        };
                        settings_signal.set("reader_width", value);
                    }
                    let set_bool = |key: &str, value: Option<String>| {
                        if let Some(v) = value {
                            settings_signal.set(key, if v == "1" || v == "true" { "1" } else { "0" });
                        }
                    };
                    set_bool(HTTPS_FIRST_KEY, https_first);
                    set_bool(BLOCK_THIRD_PARTY_COOKIES_KEY, block_third_party_cookies);
                    set_bool(ITP_ENABLED_KEY, itp_enabled);
                    set_bool(BLOCK_WEBRTC_KEY, block_webrtc);
                    set_bool(RESTRICT_CLIPBOARD_KEY, restrict_clipboard);
                    set_bool(CLEAR_ON_EXIT_KEY, clear_on_exit);
                    set_bool(TRACKER_BLOCKING_KEY, tracker_blocking);
                    set_bool(GEOLOCATION_ALLOWED_KEY, allow_geolocation);
                    set_bool(TRANSPARENCY_SETTING_KEY, transparency);
                    set_bool("toolbar_show_reader", toolbar_reader.clone());
                    set_bool("toolbar_show_bookmarks", toolbar_bookmarks.clone());
                    set_bool("toolbar_show_reading_list", toolbar_reading_list.clone());
                    set_bool("toolbar_show_search", toolbar_search.clone());
                    set_bool("toolbar_show_downloads", toolbar_downloads.clone());
                    set_bool("toolbar_show_settings", toolbar_settings.clone());
                    set_bool("toolbar_show_private", toolbar_private.clone());
                    set_bool("toolbar_show_sidebar", toolbar_sidebar.clone());
                    let mut toolbar_layout_value = toolbar_layout(&settings_signal);
                    let mut toolbar_layout_changed = false;
                    for (id, value) in [
                        ("reader", toolbar_reader.as_deref()),
                        ("bookmarks", toolbar_bookmarks.as_deref()),
                        ("reading_list", toolbar_reading_list.as_deref()),
                        ("search", toolbar_search.as_deref()),
                        ("downloads", toolbar_downloads.as_deref()),
                        ("settings", toolbar_settings.as_deref()),
                        ("private", toolbar_private.as_deref()),
                        ("sidebar", toolbar_sidebar.as_deref()),
                    ] {
                        if let Some(value) = value {
                            let visible = value == "1" || value == "true";
                            if toolbar_layout_value.set_membership(id, visible) {
                                toolbar_layout_changed = true;
                            }
                        }
                    }
                    if toolbar_layout_changed {
                        save_toolbar_layout(&settings_signal, &toolbar_layout_value);
                    }
                    refresh_toolbar_buttons();
                    apply_language_from_settings(&settings_signal);
                    if let (Ok(h), Ok(b), Ok(r)) =
                        (History::new(), Bookmarks::new(), ReadingList::new())
                    {
                        write_start_page(&h, &b, &r, &settings_signal);
                    }
                    write_settings_page(&settings_signal);
                    write_downloads_page(&settings_signal, &downloads_signal.borrow());
                    write_bookmarks_page(&settings_signal, &bookmarks_signal);
                    write_history_page(&settings_signal, &history_signal);
                    refresh_language_ui();
                    reload_start_pages(window_signal.application().as_ref());
                    reload_settings_pages(window_signal.application().as_ref());
                    reload_downloads_pages(window_signal.application().as_ref());
                    reload_bookmarks_pages(window_signal.application().as_ref());
                    reload_history_pages(window_signal.application().as_ref());
                    refresh_theme(window_signal.application().as_ref());
                    refresh_transparency(window_signal.application().as_ref());
                    refresh_security_settings(window_signal.application().as_ref(), &settings_signal);
                }
                return;
            }
            match message.as_str() {
                "choose-wallpaper" => {
                    choose_start_page_wallpaper(
                        &window_signal,
                        &settings_signal,
                        &history_signal,
                        &bookmarks_signal,
                        &reading_list_signal,
                    );
                }
                "clear-closed-tabs" => {
                    settings_signal.clear_closed_tabs();
                    write_start_page(
                        &history_signal,
                        &bookmarks_signal,
                        &reading_list_signal,
                        &settings_signal,
                    );
                    reload_start_pages(window_signal.application().as_ref());
                }
                "reset-wallpaper" => {
                    clear_start_page_wallpaper(&settings_signal);
                    write_start_page(
                        &history_signal,
                        &bookmarks_signal,
                        &reading_list_signal,
                        &settings_signal,
                    );
                    reload_start_pages(window_signal.application().as_ref());
                }
                other if other.starts_with("select-stock-wallpaper:") => {
                    let name = other.strip_prefix("select-stock-wallpaper:").unwrap_or("");
                    if stock_wallpaper_path(name).is_some() {
                        if let Some(file_name) = stock_wallpaper_name(name) {
                            clear_start_page_wallpaper(&settings_signal);
                            settings_signal
                                .set(WALLPAPER_SETTING_KEY, &format!("stock:{}", file_name));
                            write_start_page(
                                &history_signal,
                                &bookmarks_signal,
                                &reading_list_signal,
                                &settings_signal,
                            );
                            reload_start_pages(window_signal.application().as_ref());
                        }
                    }
                }
                other if other.starts_with("set-theme:") => {
                    let value = match other.strip_prefix("set-theme:").unwrap_or("auto") {
                        "dark" => "dark",
                        "light" => "light",
                        _ => "auto",
                    };
                    settings_signal.set(THEME_SETTING_KEY, value);
                    refresh_theme(window_signal.application().as_ref());
                }
                _ => {}
            }
        });
    }

    let font_size = settings.get_int("font_size", 16).max(0) as u32;
    if let Some(web_settings) = webkit6::prelude::WebViewExt::settings(&webview) {
        web_settings.set_default_font_size(font_size);
    }

    if let Some(session) = webview.network_session() {
        if let Some(data_manager) = session.website_data_manager() {
            data_manager.set_favicons_enabled(true);
        }
    }

    webview.connect_load_failed(move |_wv, _event, _uri, error| {
        let is_cancelled = error.matches(NetworkError::Cancelled);
        if is_cancelled {
            eprintln!("[DEBUG] Load cancelled (normal for redirects/HSTS)");
            return true;
        }
        eprintln!("[DEBUG] Real load error: {:?}", error);
        false
    });

    let tls_state_error = tls_warning_state.clone();
    webview.connect_load_failed_with_tls_errors(move |wv, uri, certificate, _errors| {
        let uri_text = uri.to_string();
        eprintln!("[DEBUG] TLS error for URI: {}", uri_text);
        *tls_state_error.borrow_mut() = Some((uri_text.clone(), certificate.clone()));
        let host = site_host_from_uri(&uri_text).unwrap_or_else(|| uri_text.clone());
        let html = tls_warning_html(&host, &uri_text);
        let wv_clone = wv.clone();
        glib::idle_add_local_once(move || {
            wv_clone.load_alternate_html(&html, "serengeti://tls-warning", None);
        });
        true
    });

    let tab_box = GtkBox::new(Orientation::Horizontal, 4);
    tab_box.set_hexpand(true);

    let favicon = Image::new();
    favicon.set_pixel_size(16);
    favicon.set_size_request(16, 16);
    favicon.set_visible(true);
    favicon.set_opacity(0.0);
    tab_box.append(&favicon);

    let title_label = Label::new(Some(tr("Новая вкладка", "New Tab")));
    title_label.set_width_chars(1);
    title_label.set_max_width_chars(1);
    title_label.set_ellipsize(EllipsizeMode::End);
    title_label.set_xalign(0.0);
    title_label.set_hexpand(true);
    tab_box.append(&title_label);

    let close_button = Button::with_label("×");
    close_button.add_css_class("flat");
    close_button.set_valign(Align::Center);
    close_button.set_halign(Align::End);
    tab_box.append(&close_button);

    let page_num = notebook.append_page(&webview, Some(&tab_box));
    notebook.set_tab_reorderable(&webview, true);
    notebook.set_current_page(Some(page_num));
    update_tab_bar_visibility(notebook, &settings);

    let action_group = gio::SimpleActionGroup::new();

    let close_action = gio::SimpleAction::new("close", None);
    {
        let nb = notebook.clone();
        let wv = webview.clone();
        let win = window.clone();
        let st = settings.clone();
        close_action.connect_activate(move |_, _| {
            if let Some(pn) = nb.page_num(&wv) {
                remember_closed_tab(&st, &wv, is_private);
                wv.terminate_web_process();
                nb.remove_page(Some(pn));
                refresh_tab_bar_visibility(&nb);
                if nb.n_pages() == 0 {
                    win.close();
                }
            }
        });
    }
    action_group.add_action(&close_action);

    let close_other_action = gio::SimpleAction::new("close-other", None);
    {
        let nb = notebook.clone();
        let wv = webview.clone();
        let win = window.clone();
        let st = settings.clone();
        close_other_action.connect_activate(move |_, _| {
            let this_widget_ptr = wv.upcast_ref::<gtk4::Widget>().as_ptr();
            let mut to_remove = Vec::new();
            let n = nb.n_pages();
            for i in 0..n {
                if let Some(page) = nb.nth_page(Some(i)) {
                    if page.as_ptr() != this_widget_ptr {
                        if let Ok(w) = page.clone().downcast::<WebView>() {
                            remember_closed_tab(&st, &w, is_private);
                            w.terminate_web_process();
                        }
                        to_remove.push(i);
                    }
                }
            }
            for i in to_remove.iter().rev() {
                nb.remove_page(Some(*i));
            }
            refresh_tab_bar_visibility(&nb);
            if nb.n_pages() == 0 {
                win.close();
            }
        });
    }
    action_group.add_action(&close_other_action);

    let close_right_action = gio::SimpleAction::new("close-right", None);
    {
        let nb = notebook.clone();
        let wv = webview.clone();
        let st = settings.clone();
        close_right_action.connect_activate(move |_, _| {
            if let Some(my_num) = nb.page_num(&wv) {
                let n = nb.n_pages();
                for i in (my_num + 1..n).rev() {
                    if let Some(page) = nb.nth_page(Some(i)) {
                        if let Ok(w) = page.clone().downcast::<WebView>() {
                            remember_closed_tab(&st, &w, is_private);
                            w.terminate_web_process();
                        }
                    }
                    nb.remove_page(Some(i));
                }
                refresh_tab_bar_visibility(&nb);
            }
        });
    }
    action_group.add_action(&close_right_action);

    let reload_action = gio::SimpleAction::new("reload", None);
    {
        let wv = webview.clone();
        reload_action.connect_activate(move |_, _| {
            wv.reload();
        });
    }
    action_group.add_action(&reload_action);

    tab_box.insert_action_group("tab", Some(&action_group));

    let (popover_menu, context_box, context_picture) = create_frosted_context_menu(&tab_box);
    let close_tab_item = {
        let ag = action_group.clone();
        add_context_item(
            &context_box,
            &popover_menu,
            tr("Закрыть вкладку", "Close Tab"),
            true,
            move || {
                ag.activate_action("close", None);
            },
        )
    };
    let close_other_item = {
        let ag = action_group.clone();
        add_context_item(
            &context_box,
            &popover_menu,
            tr("Закрыть другие вкладки", "Close Other Tabs"),
            true,
            move || {
                ag.activate_action("close-other", None);
            },
        )
    };
    let close_right_item = {
        let ag = action_group.clone();
        add_context_item(
            &context_box,
            &popover_menu,
            tr("Закрыть вкладки справа", "Close Tabs to the Right"),
            true,
            move || {
                ag.activate_action("close-right", None);
            },
        )
    };
    let reload_item = {
        let ag = action_group.clone();
        add_context_item(
            &context_box,
            &popover_menu,
            tr("Обновить", "Reload"),
            true,
            move || {
                ag.activate_action("reload", None);
            },
        )
    };

    let gesture = GestureClick::new();
    gesture.set_button(3);
    let pm = popover_menu.clone();
    let pic = context_picture.clone();
    let win_menu = window.clone();
    gesture.connect_pressed(move |_, x, y, _| {
        set_context_item_label(&close_tab_item, tr("Закрыть вкладку", "Close Tab"));
        set_context_item_label(&close_other_item, tr("Закрыть другие вкладки", "Close Other Tabs"));
        set_context_item_label(&close_right_item, tr("Закрыть вкладки справа", "Close Tabs to the Right"));
        set_context_item_label(&reload_item, tr("Обновить", "Reload"));
        let rect = gdk::Rectangle::new(x as i32, y as i32, 1, 1);
        show_frosted_context_menu(&pm, &context_box, &pic, win_menu.upcast_ref::<Window>(), Some(&rect));
    });
    tab_box.add_controller(gesture);

    let title_label_clone = title_label.clone();
    webview.connect_title_notify(move |wv| {
        if let Some(title) = wv.title() {
            title_label_clone.set_text(&title);
        }
    });

    let favicon_clone = favicon.clone();
    webview.connect_favicon_notify(move |wv| {
        if let Some(texture) = wv.favicon() {
            favicon_clone.set_paintable(Some(&texture));
            favicon_clone.set_opacity(1.0);
        } else {
            favicon_clone.set_paintable(None::<&gdk::Texture>);
            favicon_clone.set_opacity(0.0);
        }
    });
    if let Some(texture) = webview.favicon() {
        favicon.set_paintable(Some(&texture));
        favicon.set_opacity(1.0);
    }

    let notebook_close = notebook.clone();
    let webview_close = webview.clone();
    let window_close = window.clone();
    let settings_close = settings.clone();
    close_button.connect_clicked(move |_| {
        if let Some(page_num) = notebook_close.page_num(&webview_close) {
            remember_closed_tab(&settings_close, &webview_close, is_private);
            webview_close.terminate_web_process();
            notebook_close.remove_page(Some(page_num));
            refresh_tab_bar_visibility(&notebook_close);
            if notebook_close.n_pages() == 0 {
                window_close.close();
            }
        }
    });

    let back_clone = back_button.clone();
    let forward_clone = forward_button.clone();
    let spinner_clone = spinner.clone();
    let notebook_load = notebook.clone();
    let history_for_load = history.clone();
    webview.connect_load_changed(move |wv, event| {
        if event == LoadEvent::Finished && !is_private {
            if let Some(uri) = wv.uri() {
                let uri_string = uri.to_string();
                let title_string = wv.title().map(|t| t.to_string());
                history_for_load.add(&uri_string, title_string.as_deref());
                if let Ok(parsed) = url::Url::parse(&uri_string) {
                    if matches!(parsed.scheme(), "http" | "https") {
                        if let Some(host) = parsed.host_str() {
                            privacy::record_site_visit(host);
                        }
                    }
                }
            }
        }

        let is_current = get_current_webview(&notebook_load)
            .map(|cwv| cwv.as_ptr() == wv.as_ptr())
            .unwrap_or(false);
        if !is_current {
            return;
        }
        if event == LoadEvent::Finished {
            capture_tab_thumbnail(wv);
        }
        back_clone.set_sensitive(wv.can_go_back());
        forward_clone.set_sensitive(wv.can_go_forward());
        match event {
            LoadEvent::Started => {
                set_reader_mode_active_key(tab_thumbnail_key(wv), false);
                spinner_clone.set_visible(true);
                spinner_clone.start();
            }
            LoadEvent::Committed | LoadEvent::Finished => {
                spinner_clone.stop();
                spinner_clone.set_visible(false);
            }
            _ => {}
        }
    });

    let url_entry_clone = url_entry.clone();
    let notebook_uri = notebook.clone();
    let bookmark_button_uri = bookmark_button.clone();
    let bookmarks_for_uri = bookmarks.clone();
    let reading_list_button_uri = reading_list_button.clone();
    let reading_list_for_uri = reading_list.clone();
    let suppress_uri = suppress_suggestions.clone();
    let security_button_ui = url_entry
        .parent()
        .and_then(|parent| find_widget_by_class(&parent, "site-security-button"));
    let reload_button_ui = url_entry
        .parent()
        .and_then(|parent| find_widget_by_class(&parent, "url-reload-button"))
        .and_then(|widget| widget.downcast::<Button>().ok());
    let search_icon_ui = url_entry
        .parent()
        .and_then(|parent| find_widget_by_class(&parent, "url-search-icon"));
    webview.connect_uri_notify(move |wv| {
        let is_current = get_current_webview(&notebook_uri)
            .map(|cwv| cwv.as_ptr() == wv.as_ptr())
            .unwrap_or(false);
        if is_current {
            let uri_opt = wv.uri().map(|s| s.to_string());
            if let Some(uri) = uri_opt.as_deref() {
                suppress_uri.set(true);
                if is_internal_page(uri) || is_tls_warning_page(uri) {
                    url_entry_clone.set_text("");
                } else {
                    url_entry_clone.set_text(uri);
                }
                suppress_uri.set(false);
            }
            update_site_security_indicator(security_button_ui.as_ref(), uri_opt.as_deref());
            if let Some(button) = reload_button_ui.as_ref() {
                update_url_reload_button(button, uri_opt.as_deref());
            }
            if let Some(icon) = search_icon_ui.as_ref() {
                let show_search = uri_opt
                    .as_deref()
                    .map(|uri| uri.is_empty() || (is_internal_page(uri) && !is_tls_warning_page(uri)))
                    .unwrap_or(true);
                icon.set_visible(show_search);
            }
            if !is_private {
                update_bookmark_button(
                    &bookmark_button_uri,
                    uri_opt.as_deref(),
                    bookmarks_for_uri.as_ref(),
                );
                update_reading_list_button(
                    &reading_list_button_uri,
                    uri_opt.as_deref(),
                    reading_list_for_uri.as_ref(),
                );
            }
        }
    });

    // target=_blank, window.open() и пункты контекстного меню «Открыть … в новом окне»
    // приходят сюда: WebKit просит создать новый WebView. Открываем новую вкладку.
    let create_notebook = notebook.clone();
    let create_back = back_button.clone();
    let create_forward = forward_button.clone();
    let create_spinner = spinner.clone();
    let create_url_entry = url_entry.clone();
    let create_bookmark_button = bookmark_button.clone();
    let create_reading_list_button = reading_list_button.clone();
    let create_window = window.clone();
    let create_history = history.clone();
    let create_bookmarks = bookmarks.clone();
    let create_reading_list = reading_list.clone();
    let create_downloads = downloads.clone();
    let create_settings = settings.clone();
    let create_session = session_opt.clone();
    let create_suppress = suppress_suggestions.clone();
    webview.connect_create(move |source_view, _action| {
        // related_view обязателен: новый WebView наследует сессию и настройки,
        // а WebKit сам загрузит в него запрошенный адрес.
        let new_webview = create_tab(
            &create_notebook,
            &create_back,
            &create_forward,
            &create_spinner,
            &create_url_entry,
            &create_bookmark_button,
            &create_reading_list_button,
            &create_window,
            create_history.clone(),
            create_bookmarks.clone(),
            create_reading_list.clone(),
            create_downloads.clone(),
            create_settings.clone(),
            create_session.clone(),
            is_private,
            create_suppress.clone(),
            "",
            Some(source_view),
        );
        Some(new_webview.upcast())
    });

    // --- Собственное контекстное меню в стиле Safari ---
    let pointer_pos: Rc<Cell<(f64, f64)>> = Rc::new(Cell::new((0.0, 0.0)));
    let motion_controller = EventControllerMotion::new();
    motion_controller.set_propagation_phase(PropagationPhase::Capture);
    {
        let pos = pointer_pos.clone();
        motion_controller.connect_motion(move |_ctrl, x, y| pos.set((x, y)));
    }
    webview.add_controller(motion_controller);

    // В Safari «Открыть в новой вкладке» открывает вкладку в фоне.
    // Второй параметр: true — переключиться на новую вкладку.
    let open_in_new_tab: Rc<dyn Fn(&str, bool)> = {
        let nb = notebook.clone();
        let bb = back_button.clone();
        let fb = forward_button.clone();
        let sp = spinner.clone();
        let ue = url_entry.clone();
        let bmb = bookmark_button.clone();
        let rlb = reading_list_button.clone();
        let w = window.clone();
        let h = history.clone();
        let bm = bookmarks.clone();
        let rl = reading_list.clone();
        let dl = downloads.clone();
        let st = settings.clone();
        let so = session_opt.clone();
        let ss = suppress_suggestions.clone();
        Rc::new(move |url: &str, switch_to: bool| {
            let previous_page = nb.current_page();
            create_tab(
                &nb,
                &bb,
                &fb,
                &sp,
                &ue,
                &bmb,
                &rlb,
                &w,
                h.clone(),
                bm.clone(),
                rl.clone(),
                dl.clone(),
                st.clone(),
                so.clone(),
                is_private,
                ss.clone(),
                url,
                None,
            );
            if !switch_to {
                if let Some(page) = previous_page {
                    nb.set_current_page(Some(page));
                }
            }
        })
    };

    // Открытие ссылки в новой вкладке по модифицированному клику:
    //   Ctrl/Cmd+клик и Shift+клик — новая вкладка на переднем плане;
    //   средняя кнопка мыши      — новая вкладка в фоне.
    let open_tab_for_click = open_in_new_tab.clone();
    let settings_policy = settings.clone();
    webview.connect_decide_policy(move |webview, decision, decision_type| {
        if decision_type == PolicyDecisionType::NavigationAction {
            if let Some(nav_decision) = decision.downcast_ref::<NavigationPolicyDecision>() {
                if let Some(action) = nav_decision.navigation_action() {
                    if setting_enabled(&settings_policy, HTTPS_FIRST_KEY, true) {
                        if let Some(uri) = action.request().and_then(|request| request.uri()) {
                            let uri_text = uri.to_string();
                            if let Ok(mut https_url) = url::Url::parse(&uri_text) {
                                if https_url.scheme() == "http" {
                                    let host = https_url.host_str().unwrap_or_default().to_string();
                                    let local = host == "localhost"
                                        || host.ends_with(".local")
                                        || host.parse::<std::net::IpAddr>().is_ok();
                                    if !local && https_url.set_scheme("https").is_ok() {
                                        let https_text = https_url.to_string();
                                        if https_text != uri_text {
                                            decision.ignore();
                                            webview.load_uri(&https_text);
                                            return true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if action.navigation_type() == NavigationType::LinkClicked {
                        let mods = gdk::ModifierType::from_bits_truncate(action.modifiers());
                        let ctrl_or_cmd = mods.contains(gdk::ModifierType::CONTROL_MASK)
                            || mods.contains(gdk::ModifierType::META_MASK);
                        let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
                        let button = action.mouse_button();

                        let (open_new_tab, switch_to) = if button == 2 {
                            // Средняя кнопка мыши — в фоновую вкладку.
                            (true, false)
                        } else if button == 1 && (ctrl_or_cmd || shift) {
                            // Ctrl/Cmd+клик или Shift+клик — в новую вкладку сразу.
                            (true, true)
                        } else {
                            (false, false)
                        };

                        if open_new_tab {
                            if let Some(uri) = action.request().and_then(|r| r.uri()) {
                                open_tab_for_click(&uri.to_string(), switch_to);
                                decision.ignore();
                                return true;
                            }
                        }
                    }
                }
            }
        }
        false
    });

    let app_for_menu = window.application();
    {
        let pointer_pos = pointer_pos.clone();
        let open_new_tab = open_in_new_tab.clone();
        let app = app_for_menu.clone();
        let window_for_menu = window.clone();
        webview.connect_context_menu(move |webview, _menu, hit_test| {
            // Пока открыто меню, не даём WebKit показать подсказку поверх него.
            webview.set_has_tooltip(false);
            let (popover, menu_box, menu_picture) = create_frosted_context_menu(webview);
            {
                let menu_box_cleanup = menu_box.clone();
                let webview_cleanup = webview.clone();
                popover.connect_closed(move |pop| {
                    webview_cleanup.set_has_tooltip(true);
                    let pop = pop.clone();
                    let menu_box = menu_box_cleanup.clone();
                    glib::idle_add_local_once(move || {
                        clear_container(&menu_box);
                        pop.unparent();
                    });
                });
            }

            let link_uri = if hit_test.context_is_link() {
                hit_test.link_uri().map(|s| s.to_string())
            } else {
                None
            };
            let image_uri = if hit_test.context_is_image() {
                hit_test.image_uri().map(|s| s.to_string())
            } else {
                None
            };
            let media_uri = if hit_test.context_is_media() {
                hit_test.media_uri().map(|s| s.to_string())
            } else {
                None
            };
            let is_editable = hit_test.context_is_editable();
            let is_selection = hit_test.context_is_selection();
            let (pointer_x, pointer_y) = pointer_pos.get();

            let mut need_separator = false;

            if is_editable {
                let wv_cut = webview.clone();
                add_context_item(&menu_box, &popover, tr("Вырезать", "Cut"), true, move || {
                    wv_cut.execute_editing_command("Cut");
                });
                let wv_copy = webview.clone();
                add_context_item(&menu_box, &popover, tr("Копировать", "Copy"), true, move || {
                    wv_copy.execute_editing_command("Copy");
                });
                let wv_paste = webview.clone();
                add_context_item(&menu_box, &popover, tr("Вставить", "Paste"), true, move || {
                    wv_paste.execute_editing_command("Paste");
                });
                add_context_separator(&menu_box);
                let wv_all = webview.clone();
                add_context_item(&menu_box, &popover, tr("Выделить всё", "Select All"), true, move || {
                    wv_all.execute_editing_command("SelectAll");
                });
                need_separator = true;
            } else if is_selection {
                let wv_copy = webview.clone();
                add_context_item(&menu_box, &popover, tr("Копировать", "Copy"), true, move || {
                    wv_copy.execute_editing_command("Copy");
                });
                let wv_search = webview.clone();
                let open_tab = open_new_tab.clone();
                add_context_item(&menu_box, &popover, tr("Найти в Google", "Search Google for"), true, move || {
                    let open_tab = open_tab.clone();
                    wv_search.evaluate_javascript(
                        "window.getSelection().toString()",
                        None,
                        None,
                        None::<&gio::Cancellable>,
                        move |result| {
                            let text = result
                                .ok()
                                .map(|v| v.to_str().trim().to_string())
                                .unwrap_or_default();
                            if text.is_empty() {
                                return;
                            }
                            let encoded: String =
                                url::form_urlencoded::byte_serialize(text.as_bytes()).collect();
                            let search_url =
                                format!("https://www.google.com/search?q={}", encoded);
                            open_tab(&search_url, true);
                        },
                    );
                });
                need_separator = true;
            }

            if let Some(uri) = link_uri.clone() {
                if need_separator {
                    add_context_separator(&menu_box);
                }

                let wv_open = webview.clone();
                let uri_open = uri.clone();
                add_context_item(&menu_box, &popover, tr("Открыть ссылку", "Open Link"), true, move || {
                    wv_open.load_uri(&uri_open);
                });

                let open_tab = open_new_tab.clone();
                let uri_tab = uri.clone();
                add_context_item(
                    &menu_box,
                    &popover,
                    tr("Открыть ссылку в новой вкладке", "Open Link in New Tab"),
                    true,
                    move || {
                        open_tab(&uri_tab, false);
                    },
                );

                let app_window = app.clone();
                let uri_window = uri.clone();
                add_context_item(
                    &menu_box,
                    &popover,
                    tr("Открыть ссылку в новом окне", "Open Link in New Window"),
                    app_window.is_some(),
                    move || {
                        if let Some(app) = app_window.clone() {
                                            build_window_with_url(
                                                &app,
                                                is_private,
                                                Some(uri_window.clone()),
                                                None,
                                            );
                        }
                    },
                );

                add_context_separator(&menu_box);

                let wv_dl = webview.clone();
                let uri_dl = uri.clone();
                add_context_item(
                    &menu_box,
                    &popover,
                    tr("Скачать связанный файл", "Download Linked File"),
                    true,
                    move || {
                        wv_dl.download_uri(&uri_dl);
                    },
                );

                let uri_copy = uri.clone();
                add_context_item(&menu_box, &popover, tr("Копировать ссылку", "Copy Link"), true, move || {
                    copy_text_to_clipboard(&uri_copy);
                });

                need_separator = true;
            }

            if let Some(uri) = image_uri.clone() {
                if need_separator {
                    add_context_separator(&menu_box);
                }

                let open_tab = open_new_tab.clone();
                let uri_tab = uri.clone();
                add_context_item(
                    &menu_box,
                    &popover,
                    tr("Открыть изображение в новой вкладке", "Open Image in New Tab"),
                    true,
                    move || {
                        open_tab(&uri_tab, false);
                    },
                );

                let app_window = app.clone();
                let uri_window = uri.clone();
                add_context_item(
                    &menu_box,
                    &popover,
                    tr("Открыть изображение в новом окне", "Open Image in New Window"),
                    app_window.is_some(),
                    move || {
                        if let Some(app) = app_window.clone() {
                                            build_window_with_url(
                                                &app,
                                                is_private,
                                                Some(uri_window.clone()),
                                                None,
                                            );
                        }
                    },
                );

                add_context_separator(&menu_box);

                let wv_dl = webview.clone();
                let uri_dl = uri.clone();
                add_context_item(
                    &menu_box,
                    &popover,
                    tr("Сохранить изображение…", "Save Image As…"),
                    true,
                    move || {
                        wv_dl.download_uri(&uri_dl);
                    },
                );

                let uri_img_copy = uri.clone();
                add_context_item(
                    &menu_box,
                    &popover,
                    tr("Копировать изображение", "Copy Image"),
                    true,
                    move || copy_image_to_clipboard(&uri_img_copy),
                );

                let uri_img_addr = uri.clone();
                add_context_item(
                    &menu_box,
                    &popover,
                    tr("Копировать адрес изображения", "Copy Image Address"),
                    true,
                    move || copy_text_to_clipboard(&uri_img_addr),
                );

                need_separator = true;
            }

            if let Some(uri) = media_uri.clone() {
                if need_separator {
                    add_context_separator(&menu_box);
                }

                let wv_controls = webview.clone();
                add_context_item(
                    &menu_box,
                    &popover,
                    tr("Показать элементы управления", "Show Controls"),
                    true,
                    move || show_media_controls(&wv_controls, pointer_x, pointer_y),
                );

                let wv_dl = webview.clone();
                let uri_dl = uri.clone();
                add_context_item(&menu_box, &popover, tr("Сохранить видео…", "Save Video As…"), true, move || {
                    wv_dl.download_uri(&uri_dl);
                });
            }

            if !is_editable
                && !is_selection
                && link_uri.is_none()
                && image_uri.is_none()
                && media_uri.is_none()
            {
                let wv_back = webview.clone();
                add_context_item(
                    &menu_box,
                    &popover,
                    tr("Назад", "Back"),
                    webview.can_go_back(),
                    move || wv_back.go_back(),
                );
                let wv_forward = webview.clone();
                add_context_item(
                    &menu_box,
                    &popover,
                    tr("Вперёд", "Forward"),
                    webview.can_go_forward(),
                    move || wv_forward.go_forward(),
                );
                let wv_reload = webview.clone();
                add_context_item(&menu_box, &popover, tr("Обновить", "Reload"), true, move || {
                    wv_reload.reload();
                });
                if let Some(page_uri) = webview.uri() {
                    let page_uri = page_uri.to_string();
                    add_context_separator(&menu_box);
                    add_context_item(
                        &menu_box,
                        &popover,
                        tr("Копировать адрес страницы", "Copy Page Address"),
                        true,
                        move || copy_text_to_clipboard(&page_uri),
                    );
                }
            }

            if menu_box.first_child().is_some() {
                let rect = gdk::Rectangle::new(
                    pointer_x as i32,
                    pointer_y as i32,
                    1,
                    1,
                );
                show_frosted_context_menu(
                    &popover,
                    &menu_box,
                    &menu_picture,
                    window_for_menu.upcast_ref::<Window>(),
                    Some(&rect),
                );
            }

            true
        });
    }

    if !url.is_empty() {
        webview.load_uri(url);
    }

    webview
}

fn build_window(app: &Application, private: bool) {
    build_window_with_url(app, private, None, None);
}

fn build_window_with_url(
    app: &Application,
    private: bool,
    start_url: Option<String>,
    session_state: Option<glib::Bytes>,
) {
    let window = ApplicationWindow::builder()
        .application(app)
        .title(if private {
            tr("Serengeti — Приватный режим", "Serengeti — Private Mode")
        } else {
            "Serengeti"
        })
        .default_width(1200)
        .default_height(800)
        .build();

    let history = Rc::new(History::new().expect("Не удалось открыть БД истории"));
    let bookmarks = Rc::new(Bookmarks::new().expect("Не удалось открыть БД закладок"));
    let reading_list =
        Rc::new(ReadingList::new().expect("Не удалось открыть БД списка для чтения"));
    let settings = Rc::new(Settings::new().expect("Не удалось открыть БД настроек"));
    apply_language_from_settings(settings.as_ref());
    apply_spell_checking(settings.as_ref());
    let downloads = Rc::new(RefCell::new(Downloads::new()));

    let session_opt: Rc<Option<NetworkSession>> = Rc::new(Some(if private {
        NetworkSession::new_ephemeral()
    } else {
        default_network_session()
    }));
    init_tracker_filter(settings.clone(), window.clone());

    let suppress_suggestions: Rc<Cell<bool>> = Rc::new(Cell::new(false));

    let root = GtkBox::new(Orientation::Vertical, 0);
    window.set_child(Some(&root));

    let toolbar = CenterBox::new();
    toolbar.add_css_class("safari-toolbar");
    toolbar.set_margin_top(8);
    toolbar.set_margin_bottom(6);
    toolbar.set_margin_start(12);
    toolbar.set_margin_end(12);
    root.append(&toolbar);

    FULLSCREEN_TOOLBARS.with(|list| {
        list.borrow_mut()
            .push((window.downgrade(), toolbar.downgrade()));
    });

    let favorites_bar = ScrolledWindow::new();
    favorites_bar.add_css_class("favorites-bar");
    favorites_bar.set_policy(PolicyType::Automatic, PolicyType::Never);
    favorites_bar.set_vexpand(false);
    favorites_bar.set_hexpand(true);
    favorites_bar.set_visible(false);
    let favorites_content = GtkBox::new(Orientation::Horizontal, 4);
    favorites_content.add_css_class("favorites-bar-content");
    favorites_bar.set_child(Some(&favorites_content));
    root.append(&favorites_bar);

    let left_box = GtkBox::new(Orientation::Horizontal, 6);
    left_box.set_valign(Align::Center);
    toolbar.set_start_widget(Some(&left_box));

    let groups_pill = GtkBox::new(Orientation::Horizontal, 0);
    groups_pill.add_css_class("toolbar-pill");
    groups_pill.set_valign(Align::Center);

    let groups_button = Button::new();
    groups_button.add_css_class("flat");
    let groups_button_box = GtkBox::new(Orientation::Horizontal, 3);
    groups_button_box.set_valign(Align::Center);
    groups_button_box.append(&symbolic_icon("view-dual-symbolic", 16));
    groups_button_box.append(&symbolic_icon("pan-down-symbolic", 9));
    groups_button.set_child(Some(&groups_button_box));
    groups_button.set_tooltip_text(Some(tr("Группы вкладок", "Tab Groups")));
    groups_pill.append(&groups_button);
    left_box.append(&groups_pill);

    let left_items_box = GtkBox::new(Orientation::Horizontal, 4);
    left_items_box.set_valign(Align::Center);
    left_box.append(&left_items_box);

    let right_box = GtkBox::new(Orientation::Horizontal, 4);
    right_box.set_valign(Align::Center);
    toolbar.set_end_widget(Some(&right_box));
    let right_items_box = GtkBox::new(Orientation::Horizontal, 2);
    right_items_box.add_css_class("toolbar-group");
    right_items_box.set_valign(Align::Center);
    right_box.append(&right_items_box);

    let toolbar_state = Rc::new(RefCell::new(ToolbarWindowState {
        left_box: left_items_box.downgrade(),
        right_box: right_items_box.downgrade(),
        private_window: private,
        items: Vec::new(),
    }));
    TOOLBAR_WINDOWS.with(|list| {
        list.borrow_mut().push(toolbar_state.clone());
    });

    let sidebar_button = icon_button("sidebar-show-symbolic");
    sidebar_button.set_tooltip_text(Some(tr("Боковая панель (Ctrl+B)", "Sidebar (Ctrl+B)")));
    register_toolbar_button(&toolbar_state, "sidebar", &sidebar_button);

    let nav_group = GtkBox::new(Orientation::Horizontal, 0);
    nav_group.add_css_class("nav-group");
    nav_group.set_valign(Align::Center);

    let back_button = icon_button("go-previous-symbolic");
    nav_group.append(&back_button);

    let forward_button = icon_button("go-next-symbolic");
    nav_group.append(&forward_button);
    left_box.append(&nav_group);

    let url_entry = Entry::new();
    attach_frosted_edit_menu(&url_entry, window.upcast_ref::<Window>());
    url_entry.add_css_class("url-entry");
    url_entry.set_width_request(520);
    url_entry.set_hexpand(false);
    url_entry.set_valign(Align::Center);
    url_entry.set_placeholder_text(Some(tr("Поиск или введите адрес сайта", "Search or enter website name")));

    let url_overlay = Overlay::new();
    url_overlay.set_valign(Align::Center);
    let url_search_icon = symbolic_icon("system-search-symbolic", 14);
    url_search_icon.set_halign(Align::Start);
    url_search_icon.set_valign(Align::Center);
    url_search_icon.set_margin_start(14);
    url_search_icon.set_can_target(false);
    url_search_icon.add_css_class("url-search-icon");
    url_overlay.set_child(Some(&url_entry));
    url_overlay.add_overlay(&url_search_icon);

    let security_button = Button::new();
    security_button.add_css_class("flat");
    security_button.add_css_class("site-security-button");
    security_button.set_valign(Align::Center);
    security_button.set_halign(Align::Start);
    security_button.set_margin_start(8);
    security_button.set_child(Some(&symbolic_icon("changes-prevent-symbolic", 14)));
    security_button.set_tooltip_text(Some(tr("Сведения о сайте", "Site Info")));
    security_button.set_visible(false);
    url_overlay.add_overlay(&security_button);

    let url_right_box = GtkBox::new(Orientation::Horizontal, 4);
    url_right_box.set_valign(Align::Center);
    url_right_box.set_halign(Align::End);
    url_right_box.set_margin_end(8);

    let spinner = Spinner::new();
    spinner.set_visible(false);
    spinner.add_css_class("url-spinner");
    spinner.set_valign(Align::Center);
    url_right_box.append(&spinner);

    let reload_button = icon_button("view-refresh-symbolic");
    reload_button.add_css_class("url-reload-button");
    reload_button.set_valign(Align::Center);
    reload_button.set_tooltip_text(Some(tr("Обновить страницу (Ctrl+R)", "Reload Page (Ctrl+R)")));
    reload_button.set_visible(false);
    url_right_box.append(&reload_button);
    url_overlay.add_overlay(&url_right_box);
    toolbar.set_center_widget(Some(&url_overlay));

    let reader_button = icon_button("x-office-document-symbolic");
    reader_button.set_tooltip_text(Some(tr("Режим чтения (Ctrl+Shift+R)", "Reader Mode (Ctrl+Shift+R)")));
    register_toolbar_button(&toolbar_state, "reader", &reader_button);

    let bookmark_button = icon_button("non-starred-symbolic");
    bookmark_button.set_tooltip_text(Some(tr("Добавить в закладки (Ctrl+D)", "Add Bookmark (Ctrl+D)")));
    register_toolbar_button(&toolbar_state, "bookmarks", &bookmark_button);

    let reading_list_button = icon_button("user-bookmarks-symbolic");
    reading_list_button.set_tooltip_text(Some(tr("Добавить в список для чтения (Ctrl+Shift+L)", "Add to Reading List (Ctrl+Shift+L)")));
    register_toolbar_button(&toolbar_state, "reading_list", &reading_list_button);

    let go_button = Button::with_label("Go");
    go_button.set_visible(false);
    right_box.append(&go_button);

    let page_search_button = icon_button("edit-find-symbolic");
    page_search_button.set_tooltip_text(Some(tr("Поиск по странице (Ctrl+F)", "Find on Page (Ctrl+F)")));
    register_toolbar_button(&toolbar_state, "search", &page_search_button);

    let downloads_button = icon_button("folder-download-symbolic");
    downloads_button.set_tooltip_text(Some(tr("Загрузки", "Downloads")));
    register_toolbar_button(&toolbar_state, "downloads", &downloads_button);

    let settings_button = icon_button("preferences-system-symbolic");
    settings_button.set_tooltip_text(Some(tr("Настройки (Ctrl+,)", "Settings (Ctrl+,)")));
    register_toolbar_button(&toolbar_state, "settings", &settings_button);

    let private_button = icon_button("view-conceal-symbolic");
    private_button.set_tooltip_text(Some(tr("Новое приватное окно (Ctrl+Shift+P)", "New Private Window (Ctrl+Shift+P)")));
    register_toolbar_button(&toolbar_state, "private", &private_button);

    let share_button = share_button(theme_prefers_dark(settings.as_ref()));
    share_button.set_tooltip_text(Some(tr("Поделиться", "Share")));
    register_toolbar_button(&toolbar_state, "share", &share_button);

    let new_tab_button = icon_button("list-add-symbolic");
    new_tab_button.add_css_class("new-tab-button");
    register_toolbar_button(&toolbar_state, "new_tab", &new_tab_button);

    let tab_overview_button = icon_button("view-grid-symbolic");
    tab_overview_button.set_tooltip_text(Some(tr("Обзор вкладок", "Show All Tabs")));
    register_toolbar_button(&toolbar_state, "tab_overview", &tab_overview_button);

    let paned = Paned::new(Orientation::Horizontal);
    paned.set_vexpand(true);
    paned.set_resize_start_child(false);
    paned.set_shrink_start_child(false);
    root.append(&paned);

    let sidebar = GtkBox::new(Orientation::Vertical, 0);
    sidebar.set_size_request(240, -1);

    let bookmarks_search = Entry::new();
    attach_frosted_edit_menu(&bookmarks_search, window.upcast_ref::<Window>());
    bookmarks_search.set_placeholder_text(Some(tr("Поиск по закладкам…", "Search bookmarks…")));
    bookmarks_search.set_margin_top(8);
    bookmarks_search.set_margin_start(8);
    bookmarks_search.set_margin_end(8);
    bookmarks_search.set_margin_bottom(8);
    sidebar.append(&bookmarks_search);

    let sidebar_scrolled = ScrolledWindow::new();
    sidebar_scrolled.set_vexpand(true);
    sidebar_scrolled.set_hexpand(true);
    sidebar.append(&sidebar_scrolled);

    let sidebar_inner = GtkBox::new(Orientation::Vertical, 0);
    sidebar_scrolled.set_child(Some(&sidebar_inner));

    let bookmarks_header = Label::new(Some(tr("Закладки", "Bookmarks")));
    bookmarks_header.add_css_class("title-4");
    bookmarks_header.set_xalign(0.0);
    bookmarks_header.set_margin_top(8);
    bookmarks_header.set_margin_bottom(4);
    bookmarks_header.set_margin_start(12);
    bookmarks_header.set_margin_end(12);
    sidebar_inner.append(&bookmarks_header);

    let bookmarks_import_button = Button::new();
    bookmarks_import_button.add_css_class("flat");
    bookmarks_import_button.add_css_class("sidebar-import-button");
    bookmarks_import_button.set_halign(Align::Start);
    bookmarks_import_button.set_margin_start(8);
    bookmarks_import_button.set_margin_end(8);
    bookmarks_import_button.set_margin_bottom(6);
    let bookmarks_import_box = GtkBox::new(Orientation::Horizontal, 6);
    bookmarks_import_box.append(&symbolic_icon("folder-download-symbolic", 14));
    let bookmarks_import_label = Label::new(Some(tr("Импорт закладок", "Import Bookmarks")));
    bookmarks_import_box.append(&bookmarks_import_label);
    bookmarks_import_button.set_child(Some(&bookmarks_import_box));
    bookmarks_import_button.set_tooltip_text(Some(tr(
        "Импортировать закладки из HTML-файла",
        "Import bookmarks from an HTML file",
    )));
    sidebar_inner.append(&bookmarks_import_button);

    let bookmarks_manager_button = Button::new();
    bookmarks_manager_button.add_css_class("flat");
    bookmarks_manager_button.add_css_class("sidebar-import-button");
    bookmarks_manager_button.set_halign(Align::Start);
    bookmarks_manager_button.set_margin_start(8);
    bookmarks_manager_button.set_margin_end(8);
    bookmarks_manager_button.set_margin_bottom(4);
    let bookmarks_manager_box = GtkBox::new(Orientation::Horizontal, 6);
    bookmarks_manager_box.append(&symbolic_icon("view-grid-symbolic", 14));
    let bookmarks_manager_label = Label::new(Some(tr("Все закладки", "All Bookmarks")));
    bookmarks_manager_box.append(&bookmarks_manager_label);
    bookmarks_manager_button.set_child(Some(&bookmarks_manager_box));
    bookmarks_manager_button.set_tooltip_text(Some(tr(
        "Открыть менеджер закладок",
        "Open Bookmarks Manager",
    )));
    sidebar_inner.append(&bookmarks_manager_button);

    let history_nav_button = Button::new();
    history_nav_button.add_css_class("flat");
    history_nav_button.add_css_class("sidebar-import-button");
    history_nav_button.set_halign(Align::Start);
    history_nav_button.set_margin_start(8);
    history_nav_button.set_margin_end(8);
    history_nav_button.set_margin_bottom(6);
    let history_nav_box = GtkBox::new(Orientation::Horizontal, 6);
    history_nav_box.append(&symbolic_icon("document-open-recent-symbolic", 14));
    let history_nav_label = Label::new(Some(tr("История", "History")));
    history_nav_box.append(&history_nav_label);
    history_nav_button.set_child(Some(&history_nav_box));
    history_nav_button.set_tooltip_text(Some(tr(
        "Открыть историю посещений",
        "Open Browsing History",
    )));
    sidebar_inner.append(&history_nav_button);

    let bookmarks_list = ListBox::new();
    bookmarks_list.set_selection_mode(SelectionMode::None);
    sidebar_inner.append(&bookmarks_list);

    let reading_list_header = Label::new(Some(tr("Список для чтения", "Reading List")));
    reading_list_header.add_css_class("title-4");
    reading_list_header.set_xalign(0.0);
    reading_list_header.set_margin_top(16);
    reading_list_header.set_margin_bottom(4);
    reading_list_header.set_margin_start(12);
    reading_list_header.set_margin_end(12);
    sidebar_inner.append(&reading_list_header);

    let reading_list_box = ListBox::new();
    reading_list_box.set_selection_mode(SelectionMode::None);
    sidebar_inner.append(&reading_list_box);

    let sidebar_revealer = Revealer::new();
    sidebar_revealer.set_transition_type(RevealerTransitionType::SlideRight);
    sidebar_revealer.set_transition_duration(180);
    sidebar_revealer.set_reveal_child(false);
    sidebar_revealer.set_child(Some(&sidebar));
    paned.set_start_child(Some(&sidebar_revealer));
    let sidebar_mode: Rc<Cell<&'static str>> = Rc::new(Cell::new("all"));

    let notebook = Notebook::new();
    notebook.set_vexpand(true);
    notebook.set_hexpand(true);
    notebook.set_scrollable(true);
    paned.set_end_child(Some(&notebook));

    TAB_NOTEBOOKS.with(|list| {
        list.borrow_mut().push(notebook.downgrade());
    });
    FAVORITES_BARS.with(|list| {
        list.borrow_mut().push((
            favorites_bar.downgrade(),
            favorites_content.downgrade(),
            notebook.downgrade(),
        ));
    });

    let (site_popover, site_overlay, site_picture) =
        create_frosted_popover(&security_button, "site-info-popover");
    let site_box = GtkBox::new(Orientation::Vertical, 6);
    site_box.add_css_class("site-panel-box");
    site_box.set_size_request(300, -1);
    site_box.set_halign(Align::Fill);
    site_box.set_valign(Align::Fill);
    site_overlay.add_overlay(&site_box);
    {
        let pop = site_popover.clone();
        let box_ref = site_box.clone();
        let pic_ref = site_picture.clone();
        let win_ref = window.clone().upcast::<Window>();
        let nb_ref = notebook.clone();
        let st_ref = settings.clone();
        security_button.connect_clicked(move |_| {
            fill_site_panel(&box_ref, &pop, &win_ref, &nb_ref, &st_ref);
            show_frosted_context_menu(&pop, &box_ref, &pic_ref, &win_ref, None);
        });
    }

    let search_bar = GtkBox::new(Orientation::Horizontal, 6);
    search_bar.set_margin_top(6);
    search_bar.set_margin_bottom(6);
    search_bar.set_margin_start(6);
    search_bar.set_margin_end(6);
    search_bar.set_visible(false);
    root.append(&search_bar);

    let status_bar = GtkBox::new(Orientation::Horizontal, 0);
    status_bar.add_css_class("browser-status-bar");
    status_bar.set_visible(false);
    let status_label = Label::new(Some(""));
    status_label.set_widget_name("browser-status-label");
    status_label.add_css_class("browser-status-label");
    status_label.set_xalign(0.0);
    status_label.set_hexpand(true);
    status_label.set_ellipsize(EllipsizeMode::End);
    status_bar.append(&status_label);
    root.append(&status_bar);
    STATUS_BARS.with(|list| {
        list.borrow_mut().push(status_bar.downgrade());
    });

    let page_search_entry = Entry::new();
    page_search_entry.set_placeholder_text(Some(tr("Найти на странице…", "Find on page…")));
    page_search_entry.set_hexpand(true);
    search_bar.append(&page_search_entry);

    let search_close_button = Button::with_label("×");
    search_close_button.add_css_class("flat");
    search_bar.append(&search_close_button);

    let notebook_search = notebook.clone();
    page_search_entry.connect_changed(move |entry| {
        if let Some(wv) = get_current_webview(&notebook_search) {
            if let Some(fc) = wv.find_controller() {
                let text = entry.text().to_string();
                if text.is_empty() {
                    fc.search_finish();
                } else {
                    let options = (FindOptions::CASE_INSENSITIVE | FindOptions::WRAP_AROUND).bits();
                    fc.search(&text, options, 0);
                }
            }
        }
    });

    let search_entry_key = EventControllerKey::new();
    let search_bar_for_key = search_bar.clone();
    let notebook_for_key = notebook.clone();
    search_entry_key.connect_key_pressed(move |_ctrl, keyval, _keycode, state| {
        if keyval == Key::Return || keyval == Key::KP_Enter {
            if let Some(wv) = get_current_webview(&notebook_for_key) {
                if let Some(fc) = wv.find_controller() {
                    if state.contains(gdk::ModifierType::SHIFT_MASK) {
                        fc.search_previous();
                    } else {
                        fc.search_next();
                    }
                }
            }
            return glib::Propagation::Stop;
        }
        if keyval == Key::Escape {
            search_bar_for_key.set_visible(false);
            if let Some(wv) = get_current_webview(&notebook_for_key) {
                if let Some(fc) = wv.find_controller() {
                    fc.search_finish();
                }
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    page_search_entry.add_controller(search_entry_key);

    let search_bar_for_close = search_bar.clone();
    let notebook_for_close = notebook.clone();
    search_close_button.connect_clicked(move |_| {
        search_bar_for_close.set_visible(false);
        if let Some(wv) = get_current_webview(&notebook_for_close) {
            if let Some(fc) = wv.find_controller() {
                fc.search_finish();
            }
        }
    });

    let search_bar_for_button = search_bar.clone();
    let page_search_entry_for_button = page_search_entry.clone();
    page_search_button.connect_clicked(move |_| {
        search_bar_for_button.set_visible(true);
        page_search_entry_for_button.grab_focus();
        page_search_entry_for_button.select_region(0, -1);
    });

    // --- Подключаем сигнал начала загрузки ---
    let session_for_downloads = match session_opt.as_ref() {
        Some(s) => s.clone(),
        None => default_network_session(),
    };
    let downloads_signal = downloads.clone();
    let window_for_downloads = window.clone();
    let settings_for_downloads = settings.clone();
    let app_for_downloads = app.clone();
    session_for_downloads.connect_download_started(move |_session, download| {
        let downloads_signal = downloads_signal.clone();
        let window_for_downloads = window_for_downloads.clone();
        let settings_for_downloads = settings_for_downloads.clone();
        let app_for_downloads = app_for_downloads.clone();
        download.connect_decide_destination(move |download, suggested_filename| {
            let filename = suggested_filename.to_string();
            let download_save = download.clone();
            let downloads_save = downloads_signal.clone();
            let settings_save = settings_for_downloads.clone();
            let app_save = app_for_downloads.clone();
            if is_risky_download(&filename) {
                let prompt = format!(
                    "{} «{}»?",
                    tr(
                        "Файл может быть опасен. Всё равно сохранить",
                        "This file may be dangerous. Save anyway"
                    ),
                    filename
                );
                let warning = MessageDialog::new(
                    Some(&window_for_downloads),
                    DialogFlags::MODAL,
                    MessageType::Warning,
                    ButtonsType::YesNo,
                    prompt.as_str(),
                );
                warning.set_title(Some(tr("Опасная загрузка", "Dangerous Download")));
                let window_save = window_for_downloads.clone();
                warning.connect_response(move |dialog, response| {
                    if response == ResponseType::Yes {
                        start_download_save(
                            download_save.clone(),
                            filename.clone(),
                            window_save.clone(),
                            downloads_save.clone(),
                            settings_save.clone(),
                            app_save.clone(),
                        );
                    } else {
                        download_save.cancel();
                    }
                    dialog.close();
                });
                warning.present();
            } else {
                start_download_save(
                    download_save,
                    filename,
                    window_for_downloads.clone(),
                    downloads_save,
                    settings_save,
                    app_save,
                );
            }

            // TRUE — обрабатываем асинхронно: WebKit ждёт set_destination() или cancel().
            true
        });
    });

    // create_tab_fn
    let create_tab_fn: Rc<dyn Fn(&str)> = {
        let nb = notebook.clone();
        let bb = back_button.clone();
        let fb = forward_button.clone();
        let sp = spinner.clone();
        let ue = url_entry.clone();
        let bmb = bookmark_button.clone();
        let rlb = reading_list_button.clone();
        let w = window.clone();
        let h = history.clone();
        let bm = bookmarks.clone();
        let rl = reading_list.clone();
        let dl = downloads.clone();
        let st = settings.clone();
        let so = session_opt.clone();
        let ss = suppress_suggestions.clone();
        Rc::new(move |url: &str| {
            create_tab(
                &nb,
                &bb,
                &fb,
                &sp,
                &ue,
                &bmb,
                &rlb,
                &w,
                h.clone(),
                bm.clone(),
                rl.clone(),
                dl.clone(),
                st.clone(),
                so.clone(),
                private,
                ss.clone(),
                url,
                None,
            );
        })
    };

    // Открытие вкладки «Настройки» (повторный вызов переключает на уже открытую).
    let open_settings_tab: Rc<dyn Fn()> = {
        let nb = notebook.clone();
        let ctf = create_tab_fn.clone();
        let st = settings.clone();
        Rc::new(move || {
            let settings_uri = settings_page_uri();
            for i in 0..nb.n_pages() {
                if let Some(page) = nb.nth_page(Some(i)) {
                    if let Some(wv) = page.downcast_ref::<WebView>() {
                        if wv.uri().map(|u| is_settings_page(&u)).unwrap_or(false) {
                            nb.set_current_page(Some(i));
                            write_settings_page(&st);
                            wv.reload();
                            return;
                        }
                    }
                }
            }
            write_settings_page(&st);
            ctf(settings_uri);
        })
    };

    // Открытие вкладки «Загрузки» (повторный вызов переключает на уже открытую).
    let open_downloads_tab: Rc<dyn Fn()> = {
        let nb = notebook.clone();
        let ctf = create_tab_fn.clone();
        let st = settings.clone();
        let dl = downloads.clone();
        Rc::new(move || {
            let downloads_uri = downloads_page_uri();
            for i in 0..nb.n_pages() {
                if let Some(page) = nb.nth_page(Some(i)) {
                    if let Some(wv) = page.downcast_ref::<WebView>() {
                        if wv.uri().map(|u| is_downloads_page(&u)).unwrap_or(false) {
                            nb.set_current_page(Some(i));
                            write_downloads_page(&st, &dl.borrow());
                            wv.reload();
                            return;
                        }
                    }
                }
            }
            write_downloads_page(&st, &dl.borrow());
            ctf(downloads_uri);
        })
    };

    // Открытие вкладки «Закладки» (менеджер закладок).
    let open_bookmarks_tab: Rc<dyn Fn()> = {
        let nb = notebook.clone();
        let ctf = create_tab_fn.clone();
        let st = settings.clone();
        let bm = bookmarks.clone();
        Rc::new(move || {
            let bookmarks_uri = bookmarks_page_uri();
            for i in 0..nb.n_pages() {
                if let Some(page) = nb.nth_page(Some(i)) {
                    if let Some(wv) = page.downcast_ref::<WebView>() {
                        if wv.uri().map(|u| is_bookmarks_page(&u)).unwrap_or(false) {
                            nb.set_current_page(Some(i));
                            write_bookmarks_page(&st, &bm);
                            wv.reload();
                            return;
                        }
                    }
                }
            }
            write_bookmarks_page(&st, &bm);
            ctf(bookmarks_uri);
        })
    };

    // Открытие вкладки «История».
    let open_history_tab: Rc<dyn Fn()> = {
        let nb = notebook.clone();
        let ctf = create_tab_fn.clone();
        let st = settings.clone();
        let hist = history.clone();
        Rc::new(move || {
            let history_uri = history_page_uri();
            for i in 0..nb.n_pages() {
                if let Some(page) = nb.nth_page(Some(i)) {
                    if let Some(wv) = page.downcast_ref::<WebView>() {
                        if wv.uri().map(|u| is_history_page(&u)).unwrap_or(false) {
                            nb.set_current_page(Some(i));
                            write_history_page(&st, &hist);
                            wv.reload();
                            return;
                        }
                    }
                }
            }
            write_history_page(&st, &hist);
            ctf(history_uri);
        })
    };

    let open_downloads_for_button = open_downloads_tab.clone();
    downloads_button.connect_clicked(move |_| {
        open_downloads_for_button();
    });
    {
        let open_bookmarks_for_button = open_bookmarks_tab.clone();
        bookmarks_manager_button.connect_clicked(move |_| {
            open_bookmarks_for_button();
        });
        let open_history_for_button = open_history_tab.clone();
        history_nav_button.connect_clicked(move |_| {
            open_history_for_button();
        });
    }

    // --- Группы вкладок (Start Page / New Empty Tab Group) ---
    let tab_groups: Rc<RefCell<HashMap<String, Vec<(gtk4::Widget, gtk4::Widget)>>>> =
        Rc::new(RefCell::new(HashMap::new()));
    let active_tab_group: Rc<RefCell<String>> = Rc::new(RefCell::new("Start Page".to_string()));
    let switch_tab_group: Rc<dyn Fn(&str)> = {
        let nb = notebook.clone();
        let groups = tab_groups.clone();
        let active = active_tab_group.clone();
        let ctf = create_tab_fn.clone();
        let settings_switch = settings.clone();
        Rc::new(move |target: &str| {
            let current = active.borrow().clone();
            if current == target {
                return;
            }
            let mut saved = Vec::new();
            let n = nb.n_pages();
            for _ in 0..n {
                if let Some(page) = nb.nth_page(Some(0)) {
                    let label = nb.tab_label(&page);
                    nb.remove_page(Some(0));
                    if let Some(label) = label {
                        saved.push((page, label));
                    }
                }
            }
            refresh_tab_bar_visibility(&nb);
            groups.borrow_mut().insert(current, saved);
            *active.borrow_mut() = target.to_string();

            let mut restore = groups.borrow_mut().remove(target).unwrap_or_default();
            if restore.is_empty() {
                let url = initial_tab_url(settings_switch.as_ref());
                ctf(&url);
            } else {
                for (page, label) in restore.drain(..) {
                    nb.append_page(&page, Some(&label));
                    nb.set_tab_reorderable(&page, true);
                }
                nb.set_current_page(Some(0));
                refresh_tab_bar_visibility(&nb);
            }
        })
    };

    let (groups_popover, groups_overlay, groups_picture) =
        create_frosted_popover(&groups_button, "tab-groups-menu");
    let groups_box = GtkBox::new(Orientation::Vertical, 2);
    groups_box.add_css_class("tab-groups-box");
    groups_box.set_halign(Align::Fill);
    groups_box.set_valign(Align::Fill);
    groups_overlay.add_overlay(&groups_box);

    let build_group_row = |title: &str, icon_text: &str, new_icon: bool| -> (Button, Label, Label) {
        let button = Button::new();
        button.add_css_class("tab-group-item");
        button.set_halign(Align::Fill);
        let row = GtkBox::new(Orientation::Horizontal, 10);
        let icon = Label::new(Some(icon_text));
        icon.add_css_class("tab-group-icon");
        if new_icon {
            icon.add_css_class("tab-group-new-icon");
        }
        row.append(&icon);
        let label = Label::new(Some(title));
        label.set_xalign(0.0);
        label.set_hexpand(true);
        row.append(&label);
        let check = Label::new(Some("✓"));
        check.add_css_class("tab-group-check");
        row.append(&check);
        button.set_child(Some(&row));
        (button, check, label)
    };

    let (row_start, check_start, label_start) =
        build_group_row(tr("Стартовая страница", "Start Page"), "▦", false);
    let (row_new, check_new, label_new) = build_group_row(
        tr("Новая пустая группа вкладок", "New Empty Tab Group"),
        "＋",
        true,
    );
    groups_box.append(&row_start);
    groups_box.append(&row_new);

    let group_checks: Rc<RefCell<HashMap<String, Label>>> =
        Rc::new(RefCell::new(HashMap::new()));
    let group_rows: Rc<RefCell<HashMap<String, Button>>> =
        Rc::new(RefCell::new(HashMap::new()));
    group_checks
        .borrow_mut()
        .insert("Start Page".to_string(), check_start.clone());
    group_checks
        .borrow_mut()
        .insert("New Empty Tab Group".to_string(), check_new.clone());

    let update_group_checks: Rc<dyn Fn()> = {
        let active = active_tab_group.clone();
        let checks = group_checks.clone();
        Rc::new(move || {
            let current = active.borrow().clone();
            for (name, check) in checks.borrow().iter() {
                check.set_visible(*name == current);
            }
        })
    };
    update_group_checks();

    {
        let pop = groups_popover.clone();
        let sw = switch_tab_group.clone();
        let upd = update_group_checks.clone();
        row_start.connect_clicked(move |_| {
            pop.popdown();
            sw("Start Page");
            upd();
        });
    }
    {
        let pop = groups_popover.clone();
        let sw = switch_tab_group.clone();
        let upd = update_group_checks.clone();
        row_new.connect_clicked(move |_| {
            pop.popdown();
            sw("New Empty Tab Group");
            upd();
        });
    }
    {
        let pop = groups_popover.clone();
        let upd = update_group_checks.clone();
        let box_ref = groups_box.clone();
        let pic_ref = groups_picture.clone();
        let win_ref = window.clone().upcast::<Window>();
        groups_button.connect_clicked(move |_| {
            upd();
            show_frosted_context_menu(&pop, &box_ref, &pic_ref, &win_ref, None);
        });
    }

    // Общая ячейка для функции обновления боковой панели (определяется ниже).
    let refresh_fn_holder: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    // Кнопка «Поделиться» открывает матовое меню в стиле Safari:
    // шапка с иконкой и адресом сайта, действия и «Изменить дополнения…».
    {
        let nb = notebook.clone();
        let button_ref = share_button.clone();
        let win_ref = window.clone().upcast::<Window>();
        let bookmarks_ref = bookmarks.clone();
        let reading_list_ref = reading_list.clone();
        let bookmark_button_ref = bookmark_button.clone();
        let reading_list_button_ref = reading_list_button.clone();
        let open_settings_ref = open_settings_tab.clone();
        let refresh_holder = refresh_fn_holder.clone();
        share_button.connect_clicked(move |_| {
            let wv_opt = get_current_webview(&nb);
            let uri = wv_opt
                .as_ref()
                .and_then(|wv| wv.uri())
                .map(|u| u.to_string())
                .unwrap_or_default();
            let host = site_host_from_uri(&uri)
                .map(|h| h.trim_start_matches("www.").to_string())
                .unwrap_or_default();
            let title = wv_opt
                .as_ref()
                .and_then(|wv| wv.title())
                .map(|t| t.to_string())
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| {
                    if host.is_empty() {
                        tr("Страница", "Page").to_string()
                    } else {
                        host.clone()
                    }
                });
            let shareable =
                !uri.is_empty() && !is_internal_page(&uri) && !is_tls_warning_page(&uri);

            let (pop, overlay, pic_ref) =
                create_frosted_popover(&button_ref, "frosted-popover");
            let content = GtkBox::new(Orientation::Vertical, 0);
            content.add_css_class("share-popover-box");
            content.set_halign(Align::Fill);
            content.set_valign(Align::Fill);
            overlay.add_overlay(&content);

            // Шапка: значок сайта, название страницы и домен.
            let header = GtkBox::new(Orientation::Horizontal, 12);
            header.add_css_class("share-header");
            header.set_valign(Align::Center);
            let favicon_tile = GtkBox::new(Orientation::Vertical, 0);
            favicon_tile.add_css_class("share-favicon-tile");
            favicon_tile.set_halign(Align::Start);
            favicon_tile.set_valign(Align::Center);
            favicon_tile.set_size_request(40, 40);
            if let Some(texture) = wv_opt.as_ref().and_then(|wv| wv.favicon()) {
                let favicon_image = Image::new();
                favicon_image.set_paintable(Some(&texture));
                favicon_image.set_pixel_size(26);
                favicon_image.set_halign(Align::Center);
                favicon_image.set_valign(Align::Center);
                favicon_image.set_vexpand(true);
                favicon_tile.append(&favicon_image);
            } else {
                let fallback_icon = symbolic_icon("web-browser-symbolic", 22);
                fallback_icon.set_halign(Align::Center);
                fallback_icon.set_valign(Align::Center);
                fallback_icon.set_vexpand(true);
                fallback_icon.add_css_class("share-favicon-fallback");
                favicon_tile.append(&fallback_icon);
            }
            header.append(&favicon_tile);

            let header_text = GtkBox::new(Orientation::Vertical, 2);
            header_text.set_valign(Align::Center);
            header_text.set_hexpand(true);
            let title_label = Label::new(Some(&title));
            title_label.add_css_class("share-title");
            title_label.set_xalign(0.0);
            title_label.set_hexpand(true);
            title_label.set_ellipsize(EllipsizeMode::End);
            title_label.set_max_width_chars(30);
            header_text.append(&title_label);
            if !host.is_empty() {
                let host_label = Label::new(Some(&host));
                host_label.add_css_class("share-host");
                host_label.set_xalign(0.0);
                host_label.set_hexpand(true);
                host_label.set_ellipsize(EllipsizeMode::End);
                host_label.set_max_width_chars(30);
                header_text.append(&host_label);
            }
            header.append(&header_text);
            content.append(&header);
            add_context_separator(&content);

            let in_reading_list = shareable && reading_list_ref.is_in_list(&uri);
            {
                let rl = reading_list_ref.clone();
                let rl_button = reading_list_button_ref.clone();
                let refresh = refresh_holder.clone();
                let nb_click = nb.clone();
                add_share_item(
                    &content,
                    &pop,
                    "user-bookmarks-symbolic",
                    if in_reading_list {
                        tr("Удалить из списка для чтения", "Remove from Reading List")
                    } else {
                        tr("Добавить в список для чтения", "Add to Reading List")
                    },
                    shareable,
                    move || {
                        if let Some(wv) = get_current_webview(&nb_click) {
                            if let Some(uri) = wv.uri() {
                                let uri_string = uri.to_string();
                                if is_internal_page(&uri_string) {
                                    return;
                                }
                                if rl.is_in_list(&uri_string) {
                                    rl.remove(&uri_string);
                                } else {
                                    let title_string = wv.title().map(|t| t.to_string());
                                    rl.add(&uri_string, title_string.as_deref());
                                }
                                update_reading_list_button(
                                    &rl_button,
                                    Some(&uri_string),
                                    rl.as_ref(),
                                );
                                if let Some(refresh) = refresh.borrow().as_ref() {
                                    refresh();
                                }
                            }
                        }
                    },
                );
            }

            let bookmarked = shareable && bookmarks_ref.is_bookmarked(&uri);
            {
                let bm = bookmarks_ref.clone();
                let bm_button = bookmark_button_ref.clone();
                let refresh = refresh_holder.clone();
                let nb_click = nb.clone();
                add_share_item(
                    &content,
                    &pop,
                    if bookmarked {
                        "starred-symbolic"
                    } else {
                        "non-starred-symbolic"
                    },
                    if bookmarked {
                        tr("Удалить из закладок", "Remove Bookmark")
                    } else {
                        tr("Добавить закладку", "Add Bookmark")
                    },
                    shareable,
                    move || {
                        if let Some(wv) = get_current_webview(&nb_click) {
                            if let Some(uri) = wv.uri() {
                                let uri_string = uri.to_string();
                                if is_internal_page(&uri_string) {
                                    return;
                                }
                                if bm.is_bookmarked(&uri_string) {
                                    bm.remove(&uri_string);
                                } else {
                                    let title_string = wv.title().map(|t| t.to_string());
                                    bm.add(&uri_string, title_string.as_deref());
                                }
                                update_bookmark_button(
                                    &bm_button,
                                    Some(&uri_string),
                                    bm.as_ref(),
                                );
                                if let Some(refresh) = refresh.borrow().as_ref() {
                                    refresh();
                                }
                            }
                        }
                    },
                );
            }

            {
                let uri_copy = uri.clone();
                add_share_item(
                    &content,
                    &pop,
                    "edit-copy-symbolic",
                    tr("Копировать ссылку", "Copy Link"),
                    !uri.is_empty(),
                    move || {
                        copy_text_to_clipboard(&uri_copy);
                    },
                );
            }

            {
                let uri_email = uri.clone();
                let title_email = title.clone();
                let nb_email = nb.clone();
                add_share_item(
                    &content,
                    &pop,
                    "mail-send-symbolic",
                    tr("Отправить страницу по почте", "Email This Page"),
                    shareable,
                    move || {
                        let Some(wv) = get_current_webview(&nb_email) else {
                            return;
                        };
                        let uri = uri_email.clone();
                        let title = title_email.clone();
                        wv.evaluate_javascript(
                            "document.body ? document.body.innerText.slice(0, 1200) : ''",
                            None,
                            None,
                            None::<&gio::Cancellable>,
                            move |result| {
                                let text = result
                                    .ok()
                                    .map(|v| v.to_str().trim().to_string())
                                    .unwrap_or_default();
                                let mut body = uri.clone();
                                if !text.is_empty() {
                                    body.push_str("\n\n");
                                    body.push_str(&text);
                                }
                                open_mailto(&title, &body);
                            },
                        );
                    },
                );
            }

            {
                let uri_link = uri.clone();
                let title_link = title.clone();
                add_share_item(
                    &content,
                    &pop,
                    "internet-mail-symbolic",
                    tr("Отправить ссылку по почте", "Email Link to This Page"),
                    shareable,
                    move || {
                        open_mailto(&title_link, &uri_link);
                    },
                );
            }

            add_context_separator(&content);
            {
                let open_settings_click = open_settings_ref.clone();
                let nb_settings = nb.clone();
                add_share_item(
                    &content,
                    &pop,
                    "extensions-symbolic",
                    tr("Изменить дополнения…", "Edit Extensions…"),
                    true,
                    move || {
                        open_settings_click();
                        let Some(wv) = get_current_webview(&nb_settings) else {
                            return;
                        };
                        if !wv
                            .uri()
                            .map(|u| is_settings_page(&u.to_string()))
                            .unwrap_or(false)
                        {
                            return;
                        }
                        let click_addons =
                            "var b=document.querySelector('[data-panel=\"addons\"]'); if (b) b.click();";
                        if wv.is_loading() {
                            let applied = Rc::new(Cell::new(false));
                            wv.connect_load_changed(move |webview, event| {
                                if event == LoadEvent::Finished && !applied.replace(true) {
                                    webview.evaluate_javascript(
                                        click_addons,
                                        None,
                                        None,
                                        None::<&gio::Cancellable>,
                                        |_| {},
                                    );
                                }
                            });
                        } else {
                            wv.evaluate_javascript(
                                click_addons,
                                None,
                                None,
                                None::<&gio::Cancellable>,
                                |_| {},
                            );
                        }
                    },
                );
            }

            let pop_cleanup = pop.clone();
            pop.connect_closed(move |pop| {
                let pop = pop.clone();
                glib::idle_add_local_once(move || {
                    pop.unparent();
                });
            });
            show_frosted_context_menu(&pop, &content, &pic_ref, &win_ref, None);
        });
    }

    // Поповер обзора вкладок: сетка миниатюр в стиле Safari.
    let tab_overview_open = Rc::new(Cell::new(false));
    {
        let nb = notebook.clone();
        let button_ref = tab_overview_button.clone();
        let win_ref = window.clone().upcast::<Window>();
        let st_ref = settings.clone();
        let private_ref = private;
        let tab_overview_open_click = tab_overview_open.clone();
        tab_overview_button.connect_clicked(move |_| {
            tab_overview_open_click.set(true);
            let (pop, overlay, pic_ref) =
                create_frosted_popover(&button_ref, "tab-overview-popover");
            let scroll = ScrolledWindow::new();
            scroll.add_css_class("tab-overview-scroll");
            scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
            scroll.set_max_content_width(656);
            scroll.set_max_content_height(480);
            scroll.set_propagate_natural_height(true);
            scroll.set_propagate_natural_width(true);
            scroll.set_min_content_width(0);
            scroll.set_halign(Align::Center);
            scroll.set_valign(Align::Fill);
            overlay.add_overlay(&scroll);
            let grid = gtk4::Grid::new();
            grid.add_css_class("tab-overview-grid");
            grid.set_column_spacing(14);
            grid.set_row_spacing(14);
            grid.set_column_homogeneous(true);
            grid.set_halign(Align::Center);
            grid.set_valign(Align::Start);
            let n = nb.n_pages();
            if n == 0 {
                let empty = Label::new(Some(tr("Нет открытых вкладок", "No Open Tabs")));
                empty.add_css_class("dim-label");
                empty.set_margin_top(24);
                empty.set_margin_bottom(24);
                grid.attach(&empty, 0, 0, 1, 1);
            }
            let current = nb.current_page().unwrap_or(0);
            for i in 0..n {
                let Some(page) = nb.nth_page(Some(i)) else {
                    continue;
                };
                let Some(page_wv) = page.downcast_ref::<WebView>().cloned() else {
                    continue;
                };
                let title = page_wv
                    .title()
                    .map(|t| t.to_string())
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| tr("Новая вкладка", "New Tab").to_string());
                let uri = page_wv.uri().map(|u| u.to_string()).unwrap_or_default();
                let host = site_host_from_uri(&uri).unwrap_or_default();

                let tile = GtkBox::new(Orientation::Vertical, 6);
                tile.add_css_class("tab-overview-tile");
                if i == current {
                    tile.add_css_class("current");
                }
                tile.set_size_request(190, -1);

                let preview = Button::new();
                preview.add_css_class("flat");
                preview.add_css_class("tab-overview-preview");
                preview.set_halign(Align::Fill);
                preview.set_valign(Align::Start);
                let thumb_overlay = Overlay::new();
                thumb_overlay.add_css_class("tab-overview-thumb");
                thumb_overlay.set_overflow(gtk4::Overflow::Hidden);
                thumb_overlay.set_size_request(184, 112);

                let placeholder = GtkBox::new(Orientation::Vertical, 4);
                placeholder.add_css_class("tab-overview-placeholder");
                placeholder.set_halign(Align::Center);
                placeholder.set_valign(Align::Center);
                placeholder.append(&symbolic_icon("web-browser-symbolic", 22));
                let ph_label = Label::new(Some(if host.is_empty() {
                    &title
                } else {
                    &host
                }));
                ph_label.set_max_width_chars(20);
                ph_label.set_ellipsize(EllipsizeMode::End);
                placeholder.append(&ph_label);
                thumb_overlay.set_child(Some(&placeholder));

                let thumb = Picture::new();
                thumb.add_css_class("tab-overview-picture");
                thumb.set_content_fit(gtk4::ContentFit::Cover);
                thumb.set_can_shrink(true);
                thumb.set_hexpand(true);
                thumb.set_vexpand(true);
                thumb.set_size_request(184, 112);
                if let Some(texture) = cached_tab_thumbnail(&page_wv) {
                    thumb.set_paintable(Some(&texture));
                    thumb.set_visible(true);
                    placeholder.set_visible(false);
                } else {
                    thumb.set_visible(false);
                    capture_tab_thumbnail(&page_wv);
                }
                thumb_overlay.add_overlay(&thumb);
                preview.set_child(Some(&thumb_overlay));
                tile.append(&preview);

                let footer = GtkBox::new(Orientation::Horizontal, 6);
                let text_box = GtkBox::new(Orientation::Vertical, 1);
                text_box.set_hexpand(true);
                let title_label = Label::new(Some(&title));
                title_label.add_css_class("tab-overview-title");
                title_label.set_xalign(0.0);
                title_label.set_ellipsize(EllipsizeMode::End);
                title_label.set_max_width_chars(20);
                text_box.append(&title_label);
                if !host.is_empty() {
                    let host_label = Label::new(Some(&host));
                    host_label.add_css_class("tab-overview-host");
                    host_label.set_xalign(0.0);
                    host_label.set_ellipsize(EllipsizeMode::End);
                    host_label.set_max_width_chars(20);
                    text_box.append(&host_label);
                }
                footer.append(&text_box);

                let close_button = Button::with_label("×");
                close_button.add_css_class("flat");
                close_button.add_css_class("tab-overview-close");
                close_button.set_valign(Align::Center);
                close_button.set_tooltip_text(Some(tr("Закрыть вкладку", "Close Tab")));
                footer.append(&close_button);
                tile.append(&footer);

                {
                    let nb2 = nb.clone();
                    let pop2 = pop.clone();
                    preview.connect_clicked(move |_| {
                        nb2.set_current_page(Some(i));
                        pop2.popdown();
                    });
                }
                {
                    let nb_close = nb.clone();
                    let pop_close = pop.clone();
                    let win_close = win_ref.clone();
                    let st_close = st_ref.clone();
                    let page_close = page_wv.clone();
                    let private_close = private_ref;
                    close_button.connect_clicked(move |_| {
                        if let Some(pos) = nb_close.page_num(&page_close) {
                            if !private_close {
                                remember_closed_tab(&st_close, &page_close, false);
                            }
                            page_close.terminate_web_process();
                            nb_close.remove_page(Some(pos));
                            refresh_tab_bar_visibility(&nb_close);
                            if nb_close.n_pages() == 0 {
                                win_close.close();
                            }
                        }
                        pop_close.popdown();
                    });
                }

                let row = (i / 3) as i32;
                let col = (i % 3) as i32;
                grid.attach(&tile, col, row, 1, 1);
            }
            scroll.set_child(Some(&grid));
            let pop_cleanup = pop.clone();
            let tab_overview_open_closed = tab_overview_open_click.clone();
            pop.connect_closed(move |pop| {
                tab_overview_open_closed.set(false);
                let pop = pop.clone();
                glib::idle_add_local_once(move || {
                    pop.unparent();
                });
            });
            show_frosted_context_menu(&pop, &scroll, &pic_ref, &win_ref, None);
        });
    }

    // refresh_fn
    let refresh_fn: Rc<dyn Fn()> = {
        let bl = bookmarks_list.clone();
        let rl = reading_list_box.clone();
        let bs = bookmarks_search.clone();
        let b = bookmarks.clone();
        let r = reading_list.clone();
        let nb = notebook.clone();
        let ctf = create_tab_fn.clone();
        let holder = refresh_fn_holder.clone();
        let fav_content = favorites_content.clone();
        Rc::new(move || {
            if let Some(inner) = holder.borrow().as_ref() {
                refresh_sidebar(
                    &bl,
                    &rl,
                    &bs,
                    b.clone(),
                    r.clone(),
                    &nb,
                    ctf.clone(),
                    inner.clone(),
                );
            }
            rebuild_favorites_bar(&fav_content, &nb);
        })
    };
    *refresh_fn_holder.borrow_mut() = Some(refresh_fn.clone());

    write_bookmarks_page(&settings, &bookmarks);
    write_history_page(&settings, &history);
    refresh_fn();

    {
        let dialog_window = window.clone();
        let bookmarks_import = bookmarks.clone();
        let refresh_import = refresh_fn.clone();
        let app_import = app.clone();
        bookmarks_import_button.connect_clicked(move |_| {
            let dialog = FileDialog::new();
            dialog.set_title(tr("Импорт закладок", "Import Bookmarks"));
            dialog.set_modal(true);
            let bookmarks_dialog = bookmarks_import.clone();
            let refresh_dialog = refresh_import.clone();
            let app_dialog = app_import.clone();
            let window_dialog = dialog_window.clone();
            let dialog_parent = window_dialog.clone();
            dialog.open(
                Some(&dialog_parent),
                None::<&gio::Cancellable>,
                move |result| {
                    let Ok(file) = result else {
                        return;
                    };
                    let Some(path) = file.path() else {
                        return;
                    };
                    let html = match std::fs::read_to_string(&path) {
                        Ok(html) => html,
                        Err(_) => {
                            let error = MessageDialog::new(
                                Some(&window_dialog),
                                DialogFlags::MODAL,
                                MessageType::Error,
                                ButtonsType::Ok,
                                tr(
                                    "Не удалось прочитать HTML-файл закладок",
                                    "Could not read the bookmarks HTML file",
                                ),
                            );
                            error.set_title(Some(tr("Импорт закладок", "Import Bookmarks")));
                            error.connect_response(|dialog, _| dialog.close());
                            error.present();
                            return;
                        }
                    };
                    let imported = bookmarks_dialog.import_html(&html);
                    refresh_dialog();
                    reload_start_pages(Some(&app_dialog));
                    let message = format!(
                        "{}: {}",
                        tr("Импортировано закладок", "Bookmarks imported"),
                        imported
                    );
                    let done = MessageDialog::new(
                        Some(&window_dialog),
                        DialogFlags::MODAL,
                        MessageType::Info,
                        ButtonsType::Ok,
                        message.as_str(),
                    );
                    done.set_title(Some(tr("Импорт закладок", "Import Bookmarks")));
                    done.connect_response(|dialog, _| dialog.close());
                    done.present();
                },
            );
        });
    }

    // Popover с подсказками
    let (suggestion_popover, suggestion_overlay, suggestion_picture) =
        create_frosted_popover(&url_entry, "frosted-popover");
    suggestion_popover.set_autohide(false);
    suggestion_popover.set_size_request(560, -1);

    let suggestion_scrolled = ScrolledWindow::new();
    suggestion_scrolled.add_css_class("frosted-popover-content");
    suggestion_scrolled.set_policy(PolicyType::Never, PolicyType::Automatic);
    suggestion_scrolled.set_max_content_height(400);
    suggestion_scrolled.set_propagate_natural_height(true);
    suggestion_scrolled.set_min_content_width(500);
    suggestion_scrolled.set_hexpand(true);

    let suggestion_box = GtkBox::new(Orientation::Vertical, 0);
    suggestion_box.set_hexpand(true);
    suggestion_scrolled.set_child(Some(&suggestion_box));
    suggestion_overlay.add_overlay(&suggestion_scrolled);

    let entry_key_ctrl = EventControllerKey::new();
    let popover_for_esc = suggestion_popover.clone();
    entry_key_ctrl.connect_key_pressed(move |_ctrl, keyval, _keycode, _state| {
        if keyval == Key::Escape {
            popover_for_esc.popdown();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    url_entry.add_controller(entry_key_ctrl);

    if !private {
        let popover_changed = suggestion_popover.clone();
        let popover_pic_changed = suggestion_picture.clone();
        let popover_scrolled_changed = suggestion_scrolled.clone();
        let popover_window_changed = window.clone().upcast::<Window>();
        let box_changed = suggestion_box.clone();
        let entry_changed = url_entry.clone();
        let bookmarks_changed = bookmarks.clone();
        let history_changed = history.clone();
        let suppress_changed = suppress_suggestions.clone();
        let notebook_changed = notebook.clone();

        url_entry.connect_changed(move |entry| {
            if suppress_changed.get() {
                return;
            }
            let query = entry.text().to_string().trim().to_string();
            if query.is_empty() {
                popover_changed.popdown();
                return;
            }
            let suggestions =
                get_suggestions(&query, bookmarks_changed.as_ref(), history_changed.as_ref());
            if suggestions.is_empty() {
                popover_changed.popdown();
                return;
            }

            while let Some(child) = box_changed.first_child() {
                box_changed.remove(&child);
            }

            for (url, title) in suggestions {
                let btn = make_suggestion_button(
                    &url,
                    &title,
                    &popover_changed,
                    &entry_changed,
                    suppress_changed.clone(),
                    &notebook_changed,
                );
                box_changed.append(&btn);
            }

            show_frosted_context_menu(
                &popover_changed,
                &popover_scrolled_changed,
                &popover_pic_changed,
                &popover_window_changed,
                None,
            );
            entry_changed.grab_focus_without_selecting();
        });
    }

    let sidebar_for_toggle = sidebar_revealer.clone();
    sidebar_button.connect_clicked(move |_| {
        sidebar_for_toggle.set_reveal_child(!sidebar_for_toggle.reveals_child());
    });

    let refresh_fn_for_search = refresh_fn.clone();
    bookmarks_search.connect_changed(move |_entry| {
        refresh_fn_for_search();
    });

    // Кнопки навигации
    let notebook_back = notebook.clone();
    back_button.connect_clicked(move |_| {
        if let Some(wv) = get_current_webview(&notebook_back) {
            wv.go_back();
        }
    });

    let notebook_forward = notebook.clone();
    forward_button.connect_clicked(move |_| {
        if let Some(wv) = get_current_webview(&notebook_forward) {
            wv.go_forward();
        }
    });

    let notebook_reload = notebook.clone();
    reload_button.connect_clicked(move |_| {
        if let Some(wv) = get_current_webview(&notebook_reload) {
            wv.reload();
        }
    });

    let notebook_reader = notebook.clone();
    let settings_reader = settings.clone();
    reader_button.connect_clicked(move |_| {
        if let Some(wv) = get_current_webview(&notebook_reader) {
            toggle_reader(&wv, settings_reader.as_ref());
        }
    });

    let notebook_bm = notebook.clone();
    let bookmark_button_bm = bookmark_button.clone();
    let bookmarks_bm = bookmarks.clone();
    let refresh_fn_bm = refresh_fn.clone();
    bookmark_button.connect_clicked(move |_| {
        if let Some(wv) = get_current_webview(&notebook_bm) {
            if let Some(uri) = wv.uri() {
                let uri_string = uri.to_string();
                if is_internal_page(&uri_string) {
                    return;
                }
                if bookmarks_bm.is_bookmarked(&uri_string) {
                    bookmarks_bm.remove(&uri_string);
                } else {
                    let title_string = wv.title().map(|t| t.to_string());
                    bookmarks_bm.add(&uri_string, title_string.as_deref());
                }
                update_bookmark_button(
                    &bookmark_button_bm,
                    Some(&uri_string),
                    bookmarks_bm.as_ref(),
                );
                refresh_fn_bm();
            }
        }
    });

    let notebook_rl = notebook.clone();
    let reading_list_button_rl = reading_list_button.clone();
    let reading_list_rl = reading_list.clone();
    let refresh_fn_rl = refresh_fn.clone();
    reading_list_button.connect_clicked(move |_| {
        if let Some(wv) = get_current_webview(&notebook_rl) {
            if let Some(uri) = wv.uri() {
                let uri_string = uri.to_string();
                if is_internal_page(&uri_string) {
                    return;
                }
                if reading_list_rl.is_in_list(&uri_string) {
                    reading_list_rl.remove(&uri_string);
                } else {
                    let title_string = wv.title().map(|t| t.to_string());
                    reading_list_rl.add(&uri_string, title_string.as_deref());
                }
                update_reading_list_button(
                    &reading_list_button_rl,
                    Some(&uri_string),
                    reading_list_rl.as_ref(),
                );
                refresh_fn_rl();
            }
        }
    });

    let open_settings_for_button = open_settings_tab.clone();
    settings_button.connect_clicked(move |_| {
        open_settings_for_button();
    });

    let app_for_private = app.clone();
    private_button.connect_clicked(move |_| {
        build_window(&app_for_private, true);
    });

    let notebook_entry = notebook.clone();
    let popover_entry = suggestion_popover.clone();
    let settings_entry = settings.clone();
    url_entry.connect_activate(move |entry| {
        popover_entry.popdown();
        let engine = settings_entry.get("search_engine", "google");
        let url = url_from_input(&entry.text().to_string(), &engine);
        if url.is_empty() {
            return;
        }
        if let Some(wv) = get_current_webview(&notebook_entry) {
            wv.load_uri(&url);
        }
    });

    let notebook_go = notebook.clone();
    let entry_go = url_entry.clone();
    let popover_go = suggestion_popover.clone();
    let settings_go = settings.clone();
    go_button.connect_clicked(move |_| {
        popover_go.popdown();
        let engine = settings_go.get("search_engine", "google");
        let url = url_from_input(&entry_go.text().to_string(), &engine);
        if url.is_empty() {
            return;
        }
        if let Some(wv) = get_current_webview(&notebook_go) {
            wv.load_uri(&url);
        }
    });

    let notebook_plus = notebook.clone();
    let back_plus = back_button.clone();
    let forward_plus = forward_button.clone();
    let spinner_plus = spinner.clone();
    let url_entry_plus = url_entry.clone();
    let bookmark_button_plus = bookmark_button.clone();
    let reading_list_button_plus = reading_list_button.clone();
    let window_plus = window.clone();
    let history_plus = history.clone();
    let bookmarks_plus = bookmarks.clone();
    let reading_list_plus = reading_list.clone();
    let downloads_plus = downloads.clone();
    let settings_plus = settings.clone();
    let session_plus = session_opt.clone();
    let suppress_plus = suppress_suggestions.clone();
    new_tab_button.connect_clicked(move |_| {
        let url = initial_tab_url(settings_plus.as_ref());
        create_tab(
            &notebook_plus,
            &back_plus,
            &forward_plus,
            &spinner_plus,
            &url_entry_plus,
            &bookmark_button_plus,
            &reading_list_button_plus,
            &window_plus,
            history_plus.clone(),
            bookmarks_plus.clone(),
            reading_list_plus.clone(),
            downloads_plus.clone(),
            settings_plus.clone(),
            session_plus.clone(),
            private,
            suppress_plus.clone(),
            &url,
            None,
        );
    });

    let url_entry_switch = url_entry.clone();
    let back_switch = back_button.clone();
    let forward_switch = forward_button.clone();
    let spinner_switch = spinner.clone();
    let bookmark_button_switch = bookmark_button.clone();
    let reading_list_button_switch = reading_list_button.clone();
    let reload_button_switch = reload_button.clone();
    let bookmarks_switch = bookmarks.clone();
    let reading_list_switch = reading_list.clone();
    let suppress_switch = suppress_suggestions.clone();
    let search_bar_for_switch = search_bar.clone();
    let status_label_switch = status_label.clone();
    notebook.connect_switch_page(move |_notebook, page, _page_num| {
        search_bar_for_switch.set_visible(false);
        status_label_switch.set_text("");

        if let Some(webview) = page.downcast_ref::<WebView>() {
            let uri_opt = webview.uri().map(|s| s.to_string());
            if let Some(uri) = uri_opt.as_deref() {
                suppress_switch.set(true);
                if is_internal_page(uri) {
                    url_entry_switch.set_text("");
                } else {
                    url_entry_switch.set_text(uri);
                }
                suppress_switch.set(false);
            }
            if !private {
                update_bookmark_button(
                    &bookmark_button_switch,
                    uri_opt.as_deref(),
                    bookmarks_switch.as_ref(),
                );
                update_reading_list_button(
                    &reading_list_button_switch,
                    uri_opt.as_deref(),
                    reading_list_switch.as_ref(),
                );
            }
            update_url_reload_button(&reload_button_switch, uri_opt.as_deref());
            back_switch.set_sensitive(webview.can_go_back());
            forward_switch.set_sensitive(webview.can_go_forward());
            if webview.is_loading() {
                spinner_switch.set_visible(true);
                spinner_switch.start();
            } else {
                spinner_switch.stop();
                spinner_switch.set_visible(false);
            }
        }
    });

    // ГОРЯЧИЕ КЛАВИШИ
    let key_controller = EventControllerKey::new();
    key_controller.set_propagation_phase(PropagationPhase::Capture);

    let notebook_k = notebook.clone();
    let url_entry_k = url_entry.clone();
    let back_k = back_button.clone();
    let forward_k = forward_button.clone();
    let spinner_k = spinner.clone();
    let bookmark_button_k = bookmark_button.clone();
    let reading_list_button_k = reading_list_button.clone();
    let window_k = window.clone();
    let history_k = history.clone();
    let bookmarks_k = bookmarks.clone();
    let reading_list_k = reading_list.clone();
    let downloads_k = downloads.clone();
    let settings_k = settings.clone();
    let sidebar_k = sidebar_revealer.clone();
    let session_k = session_opt.clone();
    let app_k = app.clone();
    let suppress_k = suppress_suggestions.clone();
    let search_bar_k = search_bar.clone();
    let page_search_entry_k = page_search_entry.clone();
    let refresh_fn_k = refresh_fn.clone();
    let open_settings_tab_k = open_settings_tab.clone();
    let open_history_tab_k = open_history_tab.clone();

    key_controller.connect_key_pressed(move |_ctrl, keyval, keycode, state| {
        if !state.contains(gdk::ModifierType::CONTROL_MASK) {
            return glib::Propagation::Proceed;
        }

        let latin = latin_keyval(keycode);
        let matches_key = |target: Key| -> bool { keyval == target || latin == Some(target) };

        let t_key = Key::from_name("t").unwrap();
        let w_key = Key::from_name("w").unwrap();
        let r_key = Key::from_name("r").unwrap();
        let l_key = Key::from_name("l").unwrap();
        let h_key = Key::from_name("h").unwrap();
        let d_key = Key::from_name("d").unwrap();
        let b_key = Key::from_name("b").unwrap();
        let p_key = Key::from_name("p").unwrap();
        let f_key = Key::from_name("f").unwrap();
        let equal_key = Key::from_name("equal").unwrap();
        let plus_key = Key::from_name("plus").unwrap();
        let minus_key = Key::from_name("minus").unwrap();
        let zero_key = Key::from_name("0").unwrap();

        if matches_key(f_key) {
            search_bar_k.set_visible(true);
            page_search_entry_k.grab_focus();
            page_search_entry_k.select_region(0, -1);
            return glib::Propagation::Stop;
        }

        if matches_key(equal_key) || matches_key(plus_key) {
            if let Some(wv) = get_current_webview(&notebook_k) {
                let current = wv.zoom_level();
                wv.set_zoom_level((current * 1.1).min(5.0));
            }
            return glib::Propagation::Stop;
        }

        if matches_key(minus_key) {
            if let Some(wv) = get_current_webview(&notebook_k) {
                let current = wv.zoom_level();
                wv.set_zoom_level((current / 1.1).max(0.25));
            }
            return glib::Propagation::Stop;
        }

        if matches_key(zero_key) {
            if let Some(wv) = get_current_webview(&notebook_k) {
                wv.set_zoom_level(1.0);
            }
            return glib::Propagation::Stop;
        }

        if matches_key(Key::comma) {
            open_settings_tab_k();
            return glib::Propagation::Stop;
        }

        if matches_key(t_key) {
            let url = initial_tab_url(settings_k.as_ref());
            create_tab(
                &notebook_k,
                &back_k,
                &forward_k,
                &spinner_k,
                &url_entry_k,
                &bookmark_button_k,
                &reading_list_button_k,
                &window_k,
                history_k.clone(),
                bookmarks_k.clone(),
                reading_list_k.clone(),
                downloads_k.clone(),
                settings_k.clone(),
                session_k.clone(),
                private,
                suppress_k.clone(),
                &url,
                None,
            );
            return glib::Propagation::Stop;
        }

        if matches_key(w_key) {
            if let Some(wv) = get_current_webview(&notebook_k) {
                if let Some(page_num) = notebook_k.page_num(&wv) {
                    remember_closed_tab(&settings_k, &wv, private);
                    wv.terminate_web_process();
                    notebook_k.remove_page(Some(page_num));
                    refresh_tab_bar_visibility(&notebook_k);
                    if notebook_k.n_pages() == 0 {
                        window_k.close();
                    }
                }
            }
            return glib::Propagation::Stop;
        }

        if matches_key(r_key) {
            if state.contains(gdk::ModifierType::SHIFT_MASK) {
                if let Some(wv) = get_current_webview(&notebook_k) {
                    toggle_reader(&wv, settings_k.as_ref());
                }
            } else {
                if let Some(wv) = get_current_webview(&notebook_k) {
                    wv.reload();
                }
            }
            return glib::Propagation::Stop;
        }

        if matches_key(l_key) && state.contains(gdk::ModifierType::SHIFT_MASK) && !private {
            if let Some(wv) = get_current_webview(&notebook_k) {
                if let Some(uri) = wv.uri() {
                    let uri_string = uri.to_string();
                    if is_internal_page(&uri_string) {
                        return glib::Propagation::Stop;
                    }
                    if reading_list_k.is_in_list(&uri_string) {
                        reading_list_k.remove(&uri_string);
                    } else {
                        let title_string = wv.title().map(|t| t.to_string());
                        reading_list_k.add(&uri_string, title_string.as_deref());
                    }
                    update_reading_list_button(
                        &reading_list_button_k,
                        Some(&uri_string),
                        reading_list_k.as_ref(),
                    );
                    refresh_fn_k();
                }
            }
            return glib::Propagation::Stop;
        }

        if matches_key(l_key) {
            url_entry_k.grab_focus_without_selecting();
            return glib::Propagation::Stop;
        }

        if matches_key(h_key) {
            if private {
                show_history(&window_k, &notebook_k, history_k.as_ref());
            } else {
                open_history_tab_k();
            }
            return glib::Propagation::Stop;
        }

        if matches_key(b_key) && !private {
            sidebar_k.set_reveal_child(!sidebar_k.reveals_child());
            return glib::Propagation::Stop;
        }

        if matches_key(d_key) && !private {
            if let Some(wv) = get_current_webview(&notebook_k) {
                if let Some(uri) = wv.uri() {
                    let uri_string = uri.to_string();
                    if is_internal_page(&uri_string) {
                        return glib::Propagation::Stop;
                    }
                    if bookmarks_k.is_bookmarked(&uri_string) {
                        bookmarks_k.remove(&uri_string);
                    } else {
                        let title_string = wv.title().map(|t| t.to_string());
                        bookmarks_k.add(&uri_string, title_string.as_deref());
                    }
                    update_bookmark_button(
                        &bookmark_button_k,
                        Some(&uri_string),
                        bookmarks_k.as_ref(),
                    );
                    refresh_fn_k();
                }
            }
            return glib::Propagation::Stop;
        }

        if matches_key(p_key) && state.contains(gdk::ModifierType::SHIFT_MASK) {
            build_window(&app_k, true);
            return glib::Propagation::Stop;
        }

        glib::Propagation::Proceed
    });

    window.add_controller(key_controller);

    // --- Отрыв вкладки за пределы окна → новое окно ---
    // Слушаем сырые события указателя на окне: при отпускании левой кнопки
    // за пределами окна открываем вкладку в новом окне и закрываем её здесь.
    let dragged_tab: Rc<RefCell<Option<WebView>>> = Rc::new(RefCell::new(None));
    let drag_controller = EventControllerLegacy::new();
    drag_controller.set_propagation_phase(PropagationPhase::Capture);
    {
        let nb = notebook.clone();
        let win = window.clone();
        let app = window.application();
        let dragged_tab = dragged_tab.clone();
        drag_controller.connect_event(move |_controller, event| {
            match event.event_type() {
                gdk::EventType::ButtonPress => {
                    if let Some(btn) = event.downcast_ref::<gdk::ButtonEvent>() {
                        if btn.button() == 1 {
                            if let Some((x, y)) = event.position() {
                                let mut found: Option<WebView> = None;
                                let mut current = win.pick(x, y, PickFlags::DEFAULT);
                                while let Some(widget) = current {
                                    for i in 0..nb.n_pages() {
                                        if let Some(page) = nb.nth_page(Some(i)) {
                                            if let Some(tab_label) = nb.tab_label(&page) {
                                                if tab_label == widget {
                                                    found = page.downcast::<WebView>().ok();
                                                    break;
                                                }
                                            }
                                        }
                                    }
                                    if found.is_some() {
                                        break;
                                    }
                                    current = widget.parent();
                                }
                                *dragged_tab.borrow_mut() = found;
                            }
                        }
                    }
                }
                gdk::EventType::ButtonRelease => {
                    if let Some(btn) = event.downcast_ref::<gdk::ButtonEvent>() {
                        if btn.button() == 1 {
                            let page_wv = dragged_tab.borrow_mut().take();
                            if let Some(page_wv) = page_wv {
                                if let Some((x, y)) = event.position() {
                                    let outside = x < 0.0
                                        || y < 0.0
                                        || x >= win.width() as f64
                                        || y >= win.height() as f64;
                                    if outside {
                                        let app = app.clone();
                                        let nb = nb.clone();
                                        let win = win.clone();
                                        glib::idle_add_local_once(move || {
                                            // Сохраняем историю навигации и состояние
                                            // текущей страницы (включая прокрутку)
                                            // до закрытия старого WebView.
                                            let state = page_wv
                                                .session_state()
                                                .and_then(|s| s.serialize());
                                            if let Some(app) = app {
                                                if state.is_some() {
                                                    build_window_with_url(
                                                        &app,
                                                        private,
                                                        None,
                                                        state,
                                                    );
                                                } else if let Some(uri) =
                                                    page_wv.uri().map(|u| u.to_string())
                                                {
                                                    build_window_with_url(
                                                        &app,
                                                        private,
                                                        Some(uri),
                                                        None,
                                                    );
                                                }
                                            }
                                            if let Some(page_num) = nb.page_num(&page_wv) {
                                                page_wv.terminate_web_process();
                                                nb.remove_page(Some(page_num));
                                                refresh_tab_bar_visibility(&nb);
                                            }
                                            if nb.n_pages() == 0 {
                                                win.close();
                                            }
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(drag_controller);

    // При восстановлении состояния (отрыв вкладки) не грузим URL отдельно —
    // WebKit восстановит историю и сам откроет текущую страницу с её состоянием.
    let initial_url = if session_state.is_some() {
        String::new()
    } else {
        start_url.unwrap_or_else(|| initial_tab_url(settings.as_ref()))
    };
    let initial_webview = create_tab(
        &notebook,
        &back_button,
        &forward_button,
        &spinner,
        &url_entry,
        &bookmark_button,
        &reading_list_button,
        &window,
        history.clone(),
        bookmarks.clone(),
        reading_list.clone(),
        downloads.clone(),
        settings.clone(),
        session_opt.clone(),
        private,
        suppress_suggestions.clone(),
        &initial_url,
        None,
    );

    if let Some(state_bytes) = session_state {
        let state = WebViewSessionState::new(&state_bytes);
        initial_webview.restore_session_state(&state);
        // restore_session_state только восстанавливает список истории и не
        // открывает страницу — переходим к восстановленному текущему элементу.
        if let Some(bf_list) = initial_webview.back_forward_list() {
            if let Some(current) = bf_list.current_item() {
                initial_webview.go_to_back_forward_list_item(&current);
            }
        }
    }

    // Обновление подписей и подсказок окна при смене языка без перезапуска.
    let language_refresher: Rc<dyn Fn()> = {
        let window_r = window.clone();
        let groups_button_r = groups_button.clone();
        let sidebar_button_r = sidebar_button.clone();
        let url_entry_r = url_entry.clone();
        let reader_button_r = reader_button.clone();
        let bookmark_button_r = bookmark_button.clone();
        let reading_list_button_r = reading_list_button.clone();
        let page_search_button_r = page_search_button.clone();
        let downloads_button_r = downloads_button.clone();
        let settings_button_r = settings_button.clone();
        let private_button_r = private_button.clone();
        let share_button_r = share_button.clone();
        let tab_overview_button_r = tab_overview_button.clone();
        let bookmarks_search_r = bookmarks_search.clone();
        let page_search_entry_r = page_search_entry.clone();
        let bookmarks_header_r = bookmarks_header.clone();
        let bookmarks_import_label_r = bookmarks_import_label.clone();
        let bookmarks_import_button_r = bookmarks_import_button.clone();
        let reading_list_header_r = reading_list_header.clone();
        let label_start_r = label_start.clone();
        let label_new_r = label_new.clone();
        let refresh_fn_r = refresh_fn.clone();
        let notebook_r = notebook.clone();
        let bookmarks_r = bookmarks.clone();
        let reading_list_r = reading_list.clone();
        Rc::new(move || {
            window_r.set_title(Some(if private {
                tr("Serengeti — Приватный режим", "Serengeti — Private Mode")
            } else {
                "Serengeti"
            }));
            groups_button_r.set_tooltip_text(Some(tr("Группы вкладок", "Tab Groups")));
            sidebar_button_r.set_tooltip_text(Some(tr(
                "Боковая панель (Ctrl+B)",
                "Sidebar (Ctrl+B)",
            )));
            url_entry_r.set_placeholder_text(Some(tr(
                "Поиск или введите адрес сайта",
                "Search or enter website name",
            )));
            reader_button_r.set_tooltip_text(Some(tr(
                "Режим чтения (Ctrl+Shift+R)",
                "Reader Mode (Ctrl+Shift+R)",
            )));
            page_search_button_r.set_tooltip_text(Some(tr(
                "Поиск по странице (Ctrl+F)",
                "Find on Page (Ctrl+F)",
            )));
            downloads_button_r.set_tooltip_text(Some(tr("Загрузки", "Downloads")));
            settings_button_r.set_tooltip_text(Some(tr(
                "Настройки (Ctrl+,)",
                "Settings (Ctrl+,)",
            )));
            private_button_r.set_tooltip_text(Some(tr(
                "Новое приватное окно (Ctrl+Shift+P)",
                "New Private Window (Ctrl+Shift+P)",
            )));
            share_button_r.set_tooltip_text(Some(tr("Поделиться", "Share")));
            tab_overview_button_r.set_tooltip_text(Some(tr(
                "Обзор вкладок",
                "Show All Tabs",
            )));
            bookmarks_search_r.set_placeholder_text(Some(tr(
                "Поиск по закладкам…",
                "Search bookmarks…",
            )));
            page_search_entry_r.set_placeholder_text(Some(tr(
                "Найти на странице…",
                "Find on page…",
            )));
            bookmarks_header_r.set_text(tr("Закладки", "Bookmarks"));
            bookmarks_import_label_r.set_text(tr("Импорт закладок", "Import Bookmarks"));
            bookmarks_import_button_r.set_tooltip_text(Some(tr(
                "Импортировать закладки из HTML-файла",
                "Import bookmarks from an HTML file",
            )));
            reading_list_header_r.set_text(tr("Список для чтения", "Reading List"));
            label_start_r.set_text(tr("Стартовая страница", "Start Page"));
            label_new_r.set_text(tr("Новая пустая группа вкладок", "New Empty Tab Group"));

            let current_uri = get_current_webview(&notebook_r)
                .and_then(|wv| wv.uri().map(|uri| uri.to_string()));
            update_bookmark_button(
                &bookmark_button_r,
                current_uri.as_deref(),
                bookmarks_r.as_ref(),
            );
            update_reading_list_button(
                &reading_list_button_r,
                current_uri.as_deref(),
                reading_list_r.as_ref(),
            );
            refresh_fn_r();
        })
    };
    let language_refresher_id = register_language_refresher(language_refresher);
    window.connect_close_request(move |_| {
        unregister_language_refresher(language_refresher_id);
        glib::Propagation::Proceed
    });

    let settings_exit = settings.clone();
    let session_exit = session_opt.clone();
    let private_exit = private;
    window.connect_close_request(move |_| {
        if !private_exit && setting_enabled(&settings_exit, CLEAR_ON_EXIT_KEY, false) {
            if let Ok(history_clear) = History::new() {
                history_clear.clear();
            }
            settings_exit.clear_closed_tabs();
            if let Some(session) = session_exit
                .as_ref()
                .clone()
                .or_else(|| Some(default_network_session()))
            {
                clear_session_data(&session);
            }
        }
        glib::Propagation::Proceed
    });

    // --- Верхняя панель в стиле Safari: меню слева, кнопки окна справа ---
    let menubar = GtkBox::new(Orientation::Horizontal, 0);
    menubar.add_css_class("menubar");
    menubar.set_valign(Align::Center);
    let menubar_open_state: MenubarOpenState = Rc::new(RefCell::new(None));
    menubar.append(&menubar_logo());

    let open_about: MenuAction = {
        let open = open_settings_tab.clone();
        let nb = notebook.clone();
        Rc::new(move || {
            open();
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            if !wv
                .uri()
                .map(|u| is_settings_page(&u.to_string()))
                .unwrap_or(false)
            {
                return;
            }
            let click_about = "var b=document.querySelector('[data-panel=\"about\"]'); if (b) b.click();";
            if wv.is_loading() {
                let applied = Rc::new(Cell::new(false));
                wv.connect_load_changed(move |webview, event| {
                    if event == LoadEvent::Finished && !applied.replace(true) {
                        webview.evaluate_javascript(
                            click_about,
                            None,
                            None,
                            None::<&gio::Cancellable>,
                            |_| {},
                        );
                    }
                });
            } else {
                wv.evaluate_javascript(
                    click_about,
                    None,
                    None,
                    None::<&gio::Cancellable>,
                    |_| {},
                );
            }
        })
    };
    let open_settings_action: MenuAction = open_settings_tab.clone();
    let open_downloads_action: MenuAction = open_downloads_tab.clone();
    let open_bookmarks_action: MenuAction = open_bookmarks_tab.clone();
    let open_history_action: MenuAction = open_history_tab.clone();

    let new_tab_action: MenuAction = {
        let b = new_tab_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let private_action: MenuAction = {
        let b = private_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let close_window_action: MenuAction = {
        let win = window.clone();
        Rc::new(move || win.close())
    };
    let close_tab_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        let st = settings.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                if let Some(page_num) = nb.page_num(&wv) {
                    remember_closed_tab(&st, &wv, private);
                    wv.terminate_web_process();
                    nb.remove_page(Some(page_num));
                    refresh_tab_bar_visibility(&nb);
                    if nb.n_pages() == 0 {
                        win.close();
                    }
                }
            }
        })
    };
    let editing_action = |command: &'static str| -> MenuAction {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                wv.execute_editing_command(command);
            }
        })
    };
    let undo_action = editing_action("Undo");
    let redo_action = editing_action("Redo");
    let cut_action = editing_action("Cut");
    let copy_action = editing_action("Copy");
    let paste_action = editing_action("Paste");
    let paste_and_match_style_action = editing_action("PasteAndMatchStyle");
    let delete_action = editing_action("Delete");
    let select_all_action = editing_action("SelectAll");
    let transform_text_action = |mode: &'static str| -> MenuAction {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                let script = transform_selection_script(mode);
                wv.evaluate_javascript(
                    script.as_str(),
                    None,
                    None,
                    None::<&gio::Cancellable>,
                    |_| {},
                );
            }
        })
    };
    let transform_upper_action = transform_text_action("upper");
    let transform_lower_action = transform_text_action("lower");
    let transform_capitalize_action = transform_text_action("capitalize");
    let transform_submenu_items: Rc<dyn Fn() -> Vec<MenubarItem>> = {
        let upper = transform_upper_action.clone();
        let lower = transform_lower_action.clone();
        let capitalize = transform_capitalize_action.clone();
        Rc::new(move || {
            vec![
                menu_item(
                    tr(
                        "Сделать текст прописными",
                        "Make Upper Case",
                    ),
                    Some(upper.clone()),
                    None,
                    false,
                ),
                menu_item(
                    tr("Сделать текст строчными", "Make Lower Case"),
                    Some(lower.clone()),
                    None,
                    false,
                ),
                menu_item(
                    tr(
                        "Сделать текст с заглавными буквами",
                        "Capitalize",
                    ),
                    Some(capitalize.clone()),
                    None,
                    false,
                ),
            ]
        })
    };
    let placeholder_action: MenuAction = Rc::new(|| {});
    let view_setting_checked = |key: &'static str, default: bool| -> Rc<dyn Fn() -> bool> {
        let st = settings.clone();
        Rc::new(move || setting_enabled(&st, key, default))
    };
    let view_setting_toggle = |key: &'static str, default: bool| -> MenuAction {
        let st = settings.clone();
        Rc::new(move || {
            let next = !setting_enabled(&st, key, default);
            st.set(key, if next { "1" } else { "0" });
            refresh_view_chrome();
        })
    };
    let fullscreen_toolbar_checked =
        view_setting_checked(VIEW_ALWAYS_SHOW_TOOLBAR_FULLSCREEN_KEY, true);
    let fullscreen_toolbar_toggle =
        view_setting_toggle(VIEW_ALWAYS_SHOW_TOOLBAR_FULLSCREEN_KEY, true);
    let tab_bar_checked = view_setting_checked(VIEW_ALWAYS_SHOW_TAB_BAR_KEY, true);
    let tab_bar_toggle = view_setting_toggle(VIEW_ALWAYS_SHOW_TAB_BAR_KEY, true);
    let favorites_bar_checked = view_setting_checked(VIEW_SHOW_FAVORITES_BAR_KEY, false);
    let favorites_bar_toggle = view_setting_toggle(VIEW_SHOW_FAVORITES_BAR_KEY, false);
    let status_bar_checked = view_setting_checked(VIEW_SHOW_STATUS_BAR_KEY, false);
    let status_bar_toggle = view_setting_toggle(VIEW_SHOW_STATUS_BAR_KEY, false);
    let stop_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                wv.stop_loading();
            }
        })
    };
    let reload_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                wv.reload();
            }
        })
    };
    let reader_action: MenuAction = {
        let b = reader_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let sidebar_action: MenuAction = {
        let b = sidebar_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let customize_toolbar_action: MenuAction = {
        let win = window.clone();
        let st = settings.clone();
        Rc::new(move || show_toolbar_customizer(&win, st.clone()))
    };
    let bookmarks_sidebar_action: MenuAction = {
        let revealer = sidebar_revealer.clone();
        let mode = sidebar_mode.clone();
        let search = bookmarks_search.clone();
        let header = bookmarks_header.clone();
        let import = bookmarks_import_button.clone();
        let manager = bookmarks_manager_button.clone();
        let history_button = history_nav_button.clone();
        let list = bookmarks_list.clone();
        let reading_header = reading_list_header.clone();
        let reading_box = reading_list_box.clone();
        Rc::new(move || {
            search.set_visible(true);
            header.set_visible(true);
            import.set_visible(true);
            manager.set_visible(true);
            history_button.set_visible(true);
            list.set_visible(true);
            reading_header.set_visible(false);
            reading_box.set_visible(false);
            mode.set("bookmarks");
            revealer.set_reveal_child(true);
        })
    };
    let reading_list_sidebar_action: MenuAction = {
        let revealer = sidebar_revealer.clone();
        let mode = sidebar_mode.clone();
        let search = bookmarks_search.clone();
        let header = bookmarks_header.clone();
        let import = bookmarks_import_button.clone();
        let manager = bookmarks_manager_button.clone();
        let history_button = history_nav_button.clone();
        let list = bookmarks_list.clone();
        let reading_header = reading_list_header.clone();
        let reading_box = reading_list_box.clone();
        Rc::new(move || {
            if !search.text().is_empty() {
                search.set_text("");
            }
            search.set_visible(false);
            header.set_visible(false);
            import.set_visible(false);
            manager.set_visible(false);
            history_button.set_visible(false);
            list.set_visible(false);
            reading_header.set_visible(true);
            reading_box.set_visible(true);
            mode.set("reading_list");
            revealer.set_reveal_child(true);
        })
    };
    let sidebar_checked: Rc<dyn Fn() -> bool> = {
        let revealer = sidebar_revealer.clone();
        Rc::new(move || revealer.reveals_child())
    };
    let bookmarks_sidebar_checked: Rc<dyn Fn() -> bool> = {
        let revealer = sidebar_revealer.clone();
        let mode = sidebar_mode.clone();
        Rc::new(move || revealer.reveals_child() && mode.get() == "bookmarks")
    };
    let reading_list_sidebar_checked: Rc<dyn Fn() -> bool> = {
        let revealer = sidebar_revealer.clone();
        let mode = sidebar_mode.clone();
        Rc::new(move || revealer.reveals_child() && mode.get() == "reading_list")
    };
    let reader_mode_checked: Rc<dyn Fn() -> bool> = {
        let nb = notebook.clone();
        Rc::new(move || {
            get_current_webview(&nb)
                .map(|webview| reader_mode_active(&webview))
                .unwrap_or(false)
        })
    };
    let tab_overview_checked: Rc<dyn Fn() -> bool> = {
        let open = tab_overview_open.clone();
        Rc::new(move || open.get())
    };
    let downloads_checked: Rc<dyn Fn() -> bool> = {
        let nb = notebook.clone();
        Rc::new(move || {
            get_current_webview(&nb)
                .and_then(|webview| webview.uri().map(|uri| uri.to_string()))
                .map(|uri| is_downloads_page(&uri))
                .unwrap_or(false)
        })
    };
    let encoding_submenu_items: Rc<dyn Fn() -> Vec<MenubarItem>> = {
        let nb = notebook.clone();
        Rc::new(move || {
            let encodings: [(Option<&str>, &str, &str); 8] = [
                (None, "Авто (по умолчанию)", "Auto (Default)"),
                (Some("UTF-8"), "Unicode (UTF-8)", "Unicode (UTF-8)"),
                (
                    Some("windows-1251"),
                    "Кириллица (Windows-1251)",
                    "Cyrillic (Windows-1251)",
                ),
                (
                    Some("KOI8-R"),
                    "Кириллица (KOI8-R)",
                    "Cyrillic (KOI8-R)",
                ),
                (
                    Some("windows-1252"),
                    "Западноевропейская (Windows-1252)",
                    "Western (Windows-1252)",
                ),
                (
                    Some("ISO-8859-1"),
                    "Западноевропейская (ISO-8859-1)",
                    "Western (ISO-8859-1)",
                ),
                (
                    Some("GBK"),
                    "Китайская упрощённая (GBK)",
                    "Chinese Simplified (GBK)",
                ),
                (
                    Some("Shift_JIS"),
                    "Японская (Shift_JIS)",
                    "Japanese (Shift_JIS)",
                ),
            ];
            encodings
                .into_iter()
                .map(|(charset, ru, en)| {
                    let checked_value = charset.map(|value| value.to_ascii_lowercase());
                    let nb_checked = nb.clone();
                    let checked: Rc<dyn Fn() -> bool> = Rc::new(move || {
                        let current = get_current_webview(&nb_checked)
                            .and_then(|webview| webview.custom_charset())
                            .map(|value| value.to_string().to_ascii_lowercase());
                        match &checked_value {
                            Some(value) => current.as_deref() == Some(value.as_str()),
                            None => current.is_none(),
                        }
                    });
                    let action_value = charset.map(str::to_string);
                    let nb_action = nb.clone();
                    let action: MenuAction = Rc::new(move || {
                        if let Some(webview) = get_current_webview(&nb_action) {
                            webview.set_custom_charset(action_value.as_deref());
                        }
                    });
                    menu_checked(tr(ru, en), checked, Some(action))
                })
                .collect()
        })
    };
    let page_search_action: MenuAction = {
        let b = page_search_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let spell_submenu_items: Rc<dyn Fn() -> Vec<MenubarItem>> = {
        let st = settings.clone();
        Rc::new(move || {
            let st_enabled = st.clone();
            let enabled_checked: Rc<dyn Fn() -> bool> =
                Rc::new(move || spell_checking_enabled(&st_enabled));
            let st_toggle = st.clone();
            let toggle_action: MenuAction = Rc::new(move || {
                let current = spell_checking_enabled(&st_toggle);
                st_toggle.set(SPELL_CHECKING_KEY, if current { "0" } else { "1" });
                apply_spell_checking(&st_toggle);
            });
            let mut items = vec![
                menu_checked(
                    tr(
                        "Проверять орфографию при вводе",
                        "Check Spelling While Typing",
                    ),
                    enabled_checked,
                    Some(toggle_action),
                ),
                menu_separator(),
            ];
            for (code, label_ru, label_en) in [
                ("ru_RU", "Русский", "Russian"),
                ("en_US", "Английский", "English"),
            ] {
                let st_checked = st.clone();
                let code_for_checked = code.to_string();
                let checked: Rc<dyn Fn() -> bool> = Rc::new(move || {
                    spell_languages(&st_checked)
                        .iter()
                        .any(|language| language == &code_for_checked)
                });
                let st_for_toggle = st.clone();
                let code_for_toggle = code.to_string();
                let action: MenuAction = Rc::new(move || {
                    toggle_spell_language(&st_for_toggle, &code_for_toggle);
                });
                items.push(menu_checked(
                    tr(label_ru, label_en),
                    checked,
                    Some(action),
                ));
            }
            items
        })
    };
    let substitutions_submenu_items: Rc<dyn Fn() -> Vec<MenubarItem>> = {
        let st = settings.clone();
        let app_for_subs = app.clone();
        let win_for_subs = window.clone();
        Rc::new(move || {
            let st_quotes_checked = st.clone();
            let quotes_checked: Rc<dyn Fn() -> bool> =
                Rc::new(move || setting_enabled(&st_quotes_checked, SMART_QUOTES_KEY, true));
            let st_quotes_toggle = st.clone();
            let app_quotes = app_for_subs.clone();
            let quotes_toggle: MenuAction = Rc::new(move || {
                let next = !setting_enabled(&st_quotes_toggle, SMART_QUOTES_KEY, true);
                st_quotes_toggle.set(SMART_QUOTES_KEY, if next { "1" } else { "0" });
                refresh_substitutions(&app_quotes, &st_quotes_toggle);
            });

            let st_dashes_checked = st.clone();
            let dashes_checked: Rc<dyn Fn() -> bool> =
                Rc::new(move || setting_enabled(&st_dashes_checked, SMART_DASHES_KEY, true));
            let st_dashes_toggle = st.clone();
            let app_dashes = app_for_subs.clone();
            let dashes_toggle: MenuAction = Rc::new(move || {
                let next = !setting_enabled(&st_dashes_toggle, SMART_DASHES_KEY, true);
                st_dashes_toggle.set(SMART_DASHES_KEY, if next { "1" } else { "0" });
                refresh_substitutions(&app_dashes, &st_dashes_toggle);
            });

            let st_dialog = st.clone();
            let app_dialog = app_for_subs.clone();
            let win_dialog = win_for_subs.clone();
            let replacements_dialog: MenuAction = Rc::new(move || {
                show_text_replacements_dialog(&win_dialog, &st_dialog, &app_dialog);
            });

            vec![
                menu_checked(
                    tr("Умные кавычки", "Smart Quotes"),
                    quotes_checked,
                    Some(quotes_toggle),
                ),
                menu_checked(
                    tr("Умные тире", "Smart Dashes"),
                    dashes_checked,
                    Some(dashes_toggle),
                ),
                menu_separator(),
                menu_item(
                    tr(
                        "Настроить текстовые замены…",
                        "Text Replacements…",
                    ),
                    Some(replacements_dialog),
                    None,
                    false,
                ),
            ]
        })
    };
    let autofill_form_action: MenuAction = {
        let nb = notebook.clone();
        let st = settings.clone();
        let win = window.clone();
        Rc::new(move || {
            let name = st.get(AUTOFILL_NAME_KEY, "");
            let email = st.get(AUTOFILL_EMAIL_KEY, "");
            let phone = st.get(AUTOFILL_PHONE_KEY, "");
            let address = st.get(AUTOFILL_ADDRESS_KEY, "");
            if [name.trim(), email.trim(), phone.trim(), address.trim()]
                .iter()
                .all(|value| value.is_empty())
            {
                let dialog = MessageDialog::new(
                    Some(&win),
                    DialogFlags::MODAL,
                    MessageType::Info,
                    ButtonsType::Ok,
                    tr(
                        "Заполните профиль в настройках: Автозаполнение.",
                        "Fill in your profile in Settings: AutoFill.",
                    ),
                );
                dialog.connect_response(|dialog, _| dialog.close());
                dialog.present();
                return;
            }
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let script = autofill_script(&name, &email, &phone, &address);
            wv.evaluate_javascript(
                script.as_str(),
                None,
                None,
                None::<&gio::Cancellable>,
                |_| {},
            );
        })
    };
    let autofill_submenu_items: Rc<dyn Fn() -> Vec<MenubarItem>> = {
        let fill = autofill_form_action.clone();
        let open_settings = open_settings_action.clone();
        Rc::new(move || {
            vec![
                menu_item(
                    tr("Заполнить форму", "Fill Form"),
                    Some(fill.clone()),
                    None,
                    false,
                ),
                menu_item(
                    tr("Настройки автозаполнения…", "AutoFill Settings…"),
                    Some(open_settings.clone()),
                    None,
                    false,
                ),
            ]
        })
    };
    let emoji_action: MenuAction = {
        let root_for_emoji = root.clone();
        let nb_for_emoji = notebook.clone();
        let chooser_cell: Rc<RefCell<Option<gtk4::EmojiChooser>>> =
            Rc::new(RefCell::new(None));
        Rc::new(move || {
            let chooser = {
                let mut slot = chooser_cell.borrow_mut();
                if slot.is_none() {
                    let chooser = gtk4::EmojiChooser::new();
                    chooser.set_parent(&root_for_emoji);
                    chooser.set_has_arrow(false);
                    chooser.set_position(PositionType::Bottom);
                    chooser.set_halign(Align::End);
                    chooser.set_valign(Align::Start);
                    let nb_emoji = nb_for_emoji.clone();
                    chooser.connect_emoji_picked(move |_chooser, emoji| {
                        let emoji = emoji.to_string();
                        if let Some(wv) = get_current_webview(&nb_emoji) {
                            wv.grab_focus();
                            let wv_after = wv.clone();
                            glib::timeout_add_local_once(
                                std::time::Duration::from_millis(0),
                                move || {
                                    wv_after.execute_editing_command_with_argument(
                                        "InsertText",
                                        &emoji,
                                    );
                                },
                            );
                        }
                    });
                    *slot = Some(chooser);
                }
                slot.as_ref().unwrap().clone()
            };
            if chooser.is_visible() {
                chooser.popdown();
            } else {
                chooser.popup();
            }
        })
    };
    let inspector_action: MenuAction = {
        let nb = notebook.clone();
        let st = settings.clone();
        let win = window.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                if !setting_enabled(&st, DEVELOPER_EXTRAS_KEY, false) {
                    st.set(DEVELOPER_EXTRAS_KEY, "1");
                }
                refresh_webview_settings(win.application().as_ref(), &st);
                if let Some(inspector) = wv.inspector() {
                    inspector.show();
                }
            }
        })
    };
    let page_source_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let win_c = win.clone();
            wv.evaluate_javascript(
                "(document.documentElement ? document.documentElement.outerHTML : '')",
                None,
                None,
                None::<&gio::Cancellable>,
                move |result| {
                    if let Ok(value) = result {
                        show_text_window(
                            &win_c,
                            tr("Исходный код страницы", "Page Source"),
                            &value.to_str(),
                        );
                    }
                },
            );
        })
    };
    let page_resources_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let win_c = win.clone();
            let script = r#"performance.getEntriesByType('resource').map(function(e){return e.initiatorType + '\t' + e.name + '\t' + Math.round(e.duration) + ' ms';}).join('\n')"#;
            wv.evaluate_javascript(
                script,
                None,
                None,
                None::<&gio::Cancellable>,
                move |result| {
                    if let Ok(value) = result {
                        show_text_window(
                            &win_c,
                            tr("Ресурсы страницы", "Page Resources"),
                            &value.to_str(),
                        );
                    }
                },
            );
        })
    };
    let empty_caches_action: MenuAction = Rc::new(|| {
        let session = default_network_session();
        if let Some(manager) = session.website_data_manager() {
            manager.clear(
                WebsiteDataTypes::MEMORY_CACHE
                    | WebsiteDataTypes::DISK_CACHE
                    | WebsiteDataTypes::HSTS_CACHE
                    | WebsiteDataTypes::DOM_CACHE,
                glib::TimeSpan(0),
                None::<&gio::Cancellable>,
                |_| {},
            );
        }
    });
    let user_agent_items: Rc<dyn Fn() -> Vec<MenubarItem>> = {
        let st = settings.clone();
        let win = window.clone();
        Rc::new(move || {
            let presets: [(&'static str, &'static str, &'static str); 5] = [
                ("", "По умолчанию", "Default"),
                (
                    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15",
                    "Safari (macOS)",
                    "Safari (macOS)",
                ),
                (
                    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1",
                    "Safari (iPhone)",
                    "Safari (iPhone)",
                ),
                (
                    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Mobile Safari/537.36",
                    "Chrome (Android)",
                    "Chrome (Android)",
                ),
                (
                    "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
                    "Googlebot",
                    "Googlebot",
                ),
            ];
            presets
                .into_iter()
                .map(|(ua, ru, en)| {
                    let st_c = st.clone();
                    let value = ua.to_string();
                    let checked: Rc<dyn Fn() -> bool> =
                        Rc::new(move || st_c.get(USER_AGENT_KEY, "") == value);
                    let st_a = st.clone();
                    let win_a = win.clone();
                    let ua_value = ua.to_string();
                    let action: MenuAction = Rc::new(move || {
                        st_a.set(USER_AGENT_KEY, &ua_value);
                        refresh_webview_settings(win_a.application().as_ref(), &st_a);
                    });
                    menu_checked(tr(ru, en), checked, Some(action))
                })
                .collect()
        })
    };
    let developer_settings_action: MenuAction = {
        let win = window.clone();
        let st = settings.clone();
        Rc::new(move || {
            let dialog = gtk4::Window::new();
            dialog.set_title(Some(tr("Настройки разработчика", "Developer Settings")));
            dialog.set_transient_for(Some(&win));
            dialog.set_default_size(360, 130);
            let content = GtkBox::new(Orientation::Vertical, 6);
            content.set_margin_top(14);
            content.set_margin_bottom(14);
            content.set_margin_start(14);
            content.set_margin_end(14);
            let check = gtk4::CheckButton::with_label(tr(
                "Включить Web Inspector",
                "Enable Web Inspector",
            ));
            check.set_active(setting_enabled(&st, DEVELOPER_EXTRAS_KEY, false));
            let st_t = st.clone();
            let win_t = win.clone();
            check.connect_toggled(move |btn| {
                st_t.set(
                    DEVELOPER_EXTRAS_KEY,
                    if btn.is_active() { "1" } else { "0" },
                );
                refresh_webview_settings(win_t.application().as_ref(), &st_t);
            });
            content.append(&check);
            dialog.set_child(Some(&content));
            dialog.present();
        })
    };
    let feature_flags_action: MenuAction = {
        let win = window.clone();
        let nb = notebook.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let Some(current) = webkit6::prelude::WebViewExt::settings(&wv) else {
                return;
            };
            let Some(features) = webkit6::Settings::experimental_features() else {
                return;
            };
            let dialog = gtk4::Window::new();
            dialog.set_title(Some(tr("Экспериментальные функции", "Feature Flags")));
            dialog.set_transient_for(Some(&win));
            dialog.set_default_size(520, 620);
            let scroller = ScrolledWindow::new();
            scroller.set_hexpand(true);
            scroller.set_vexpand(true);
            let list = GtkBox::new(Orientation::Vertical, 4);
            list.set_margin_top(10);
            list.set_margin_bottom(10);
            list.set_margin_start(14);
            list.set_margin_end(14);
            for index in 0..features.length() {
                let Some(feature) = features.get(index) else {
                    continue;
                };
                let Some(feature_name) = feature.name() else {
                    continue;
                };
                let name_text = feature_name.to_string();
                let check = gtk4::CheckButton::with_label(&name_text);
                check.set_active(current.is_feature_enabled(&feature));
                let feature_c = feature.clone();
                let win_c = win.clone();
                check.connect_toggled(move |btn| {
                    if let Some(app) = win_c.application() {
                        for window in app.windows() {
                            let mut wvs = Vec::new();
                            collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut wvs);
                            for w in wvs {
                                if let Some(ws) = webkit6::prelude::WebViewExt::settings(&w) {
                                    ws.set_feature_enabled(&feature_c, btn.is_active());
                                }
                            }
                        }
                    }
                });
                list.append(&check);
            }
            scroller.set_child(Some(&list));
            dialog.set_child(Some(&scroller));
            dialog.present();
        })
    };
    let open_page_with_items: Rc<dyn Fn() -> Vec<MenubarItem>> = {
        let nb = notebook.clone();
        Rc::new(move || {
            let Some(uri) = get_current_webview(&nb).and_then(|wv| wv.uri().map(|u| u.to_string())) else {
                return vec![menu_item(tr("Нет открытой страницы", "No Page Open"), None, None, false)];
            };
            let mut items = Vec::new();
            let uri_default = uri.clone();
            items.push(menu_item(
                tr("Браузер по умолчанию", "Default Browser"),
                Some(Rc::new(move || {
                    let _ = gio::AppInfo::launch_default_for_uri(
                        &uri_default,
                        None::<&gio::AppLaunchContext>,
                    );
                })),
                None,
                false,
            ));
            for app in gio::AppInfo::all_for_type("x-scheme-handler/http") {
                let name = app.name().to_string();
                let app_c = app.clone();
                let uri_c = uri.clone();
                items.push(menu_item(
                    &name,
                    Some(Rc::new(move || {
                        let _ = app_c.launch_uris(&[uri_c.as_str()], None::<&gio::AppLaunchContext>);
                    })),
                    None,
                    false,
                ));
            }
            items
        })
    };
    let element_selection_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let script = r#"(function(){
                if (window.__serengetiElementSelection) { window.__serengetiElementSelection(); return; }
                var style=document.createElement('style');
                style.textContent='.__sg-hover{outline:2px solid #0a84ff !important;outline-offset:1px !important;background:rgba(10,132,255,.15)!important;}';
                document.documentElement.appendChild(style);
                var current=null;
                function selector(el){
                    if(!el||el.nodeType!==1) return '';
                    if(el.id) return '#'+CSS.escape(el.id);
                    var path=[]; while(el&&el.nodeType===1&&path.length<5){
                        var n=el.tagName.toLowerCase();
                        if(el.id){n+='#'+CSS.escape(el.id);path.unshift(n);break;}
                        var sib=1,s=el; while((s=s.previousElementSibling)){if(s.tagName===el.tagName)sib++;}
                        n+=':nth-of-type('+sib+')'; path.unshift(n); el=el.parentElement;
                    }
                    return path.join(' > ');
                }
                function cleanup(){
                    document.querySelectorAll('.__sg-hover').forEach(function(e){e.classList.remove('__sg-hover');});
                    document.removeEventListener('mousemove', onMove, true);
                    document.removeEventListener('click', onClick, true);
                    document.removeEventListener('keydown', onKey, true);
                    if(style) style.remove();
                    window.__serengetiElementSelection=null;
                }
                function onMove(ev){var el=ev.target;if(current===el)return;if(current)current.classList.remove('__sg-hover');current=el;if(current&&current.classList)current.classList.add('__sg-hover');}
                function onClick(ev){ev.preventDefault();ev.stopPropagation();var el=ev.target;var info='Selector: '+selector(el)+'\n\n'+el.outerHTML.slice(0,1500);cleanup();window.alert(info);}
                function onKey(ev){if(ev.key==='Escape')cleanup();}
                document.addEventListener('mousemove', onMove, true);
                document.addEventListener('click', onClick, true);
                document.addEventListener('keydown', onKey, true);
                window.__serengetiElementSelection=cleanup;
            })();"#;
            wv.evaluate_javascript(script, None, None, None::<&gio::Cancellable>, |_| {});
        })
    };
    let service_workers_action: MenuAction = Rc::new(|| {
        let session = default_network_session();
        if let Some(manager) = session.website_data_manager() {
            manager.clear(
                WebsiteDataTypes::SERVICE_WORKER_REGISTRATIONS,
                glib::TimeSpan(0),
                None::<&gio::Cancellable>,
                |_| {},
            );
        }
    });
    let service_workers_items: Rc<dyn Fn() -> Vec<MenubarItem>> = Rc::new(move || {
        vec![menu_item(
            tr("Очистить данные Service Workers", "Clear Service Worker Data"),
            Some(service_workers_action.clone()),
            None,
            false,
        )]
    });
    let responsive_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        let st = settings.clone();
        Rc::new(move || {
            let Some(source) = get_current_webview(&nb) else {
                return;
            };
            let Some(uri) = source.uri().map(|u| u.to_string()) else {
                return;
            };
            let preview = ApplicationWindow::builder()
                .title(tr("Режим адаптивной вёрстки", "Responsive Design Mode"))
                .default_width(390)
                .default_height(844)
                .build();
            preview.set_transient_for(Some(&win));
            let wv = WebView::builder()
                .network_session(&default_network_session())
                .build();
            apply_web_security_settings(&wv, &st);
            wv.load_uri(&uri);
            preview.set_child(Some(&wv));
            preview.present();
        })
    };
    let zoom_action = |factor: f64| -> MenuAction {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                let current = wv.zoom_level();
                wv.set_zoom_level((current * factor).clamp(0.25, 5.0));
            }
        })
    };
    let zoom_in_action = zoom_action(1.1);
    let zoom_out_action = zoom_action(1.0 / 1.1);
    let zoom_reset_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                wv.set_zoom_level(1.0);
            }
        })
    };
    let fullscreen_action: MenuAction = {
        let win = window.clone();
        Rc::new(move || {
            if win.is_fullscreen() {
                win.unfullscreen();
            } else {
                win.fullscreen();
            }
        })
    };
    let back_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                if wv.can_go_back() {
                    wv.go_back();
                }
            }
        })
    };
    let forward_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                if wv.can_go_forward() {
                    wv.go_forward();
                }
            }
        })
    };
    let home_action: MenuAction = {
        let nb = notebook.clone();
        let st = settings.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                let target = initial_tab_url(&st);
                if !target.trim().is_empty() {
                    wv.load_uri(&target);
                }
            }
        })
    };
    let show_start_page_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                wv.load_uri(start_page_uri());
            }
        })
    };
    let bookmark_action: MenuAction = {
        let b = bookmark_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let reading_list_action: MenuAction = {
        let b = reading_list_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let security_action: MenuAction = {
        let b = security_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let tab_overview_action: MenuAction = {
        let b = tab_overview_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let groups_action: MenuAction = {
        let b = groups_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let next_tab_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            let total = nb.n_pages();
            if total > 1 {
                let current = nb.current_page().unwrap_or(0);
                nb.set_current_page(Some((current + 1) % total));
            }
        })
    };
    let previous_tab_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            let total = nb.n_pages();
            if total > 1 {
                let current = nb.current_page().unwrap_or(0);
                nb.set_current_page(Some((current + total - 1) % total));
            }
        })
    };

    let site_settings_action: MenuAction = security_action.clone();
    let security_details_action: MenuAction = security_action.clone();
    let open_privacy_report: MenuAction = {
        let ctf = create_tab_fn.clone();
        let hist = history.clone();
        let bm = bookmarks.clone();
        let rl = reading_list.clone();
        let st = settings.clone();
        Rc::new(move || {
            write_start_page(&hist, &bm, &rl, &st);
            ctf(start_page_uri());
        })
    };
    let clear_history_action: MenuAction = {
        let win = window.clone();
        let hist = history.clone();
        let bm = bookmarks.clone();
        let rl = reading_list.clone();
        let st = settings.clone();
        Rc::new(move || {
            let dialog = MessageDialog::new(
                Some(&win),
                DialogFlags::MODAL,
                MessageType::Question,
                ButtonsType::YesNo,
                tr(
                    "Очистить всю историю посещений?",
                    "Clear all browsing history?",
                ),
            );
            dialog.set_title(Some(tr("Очистить историю", "Clear History")));
            let hist_c = hist.clone();
            let bm_c = bm.clone();
            let rl_c = rl.clone();
            let st_c = st.clone();
            let win_c = win.clone();
            dialog.connect_response(move |dialog, response| {
                if response == ResponseType::Yes {
                    hist_c.clear();
                    st_c.clear_closed_tabs();
                    write_start_page(&hist_c, &bm_c, &rl_c, &st_c);
                    let app = win_c.application();
                    reload_start_pages(app.as_ref());
                    reload_history_pages(app.as_ref());
                }
                dialog.close();
            });
            dialog.present();
        })
    };
    let hide_action: MenuAction = {
        let win = window.clone();
        Rc::new(move || win.minimize())
    };
    let hide_others_action: MenuAction = {
        let win = window.clone();
        Rc::new(move || {
            let Some(app) = win.application() else {
                return;
            };
            let current = win.clone().upcast::<Window>();
            HIDDEN_WINDOWS.with(|cell| {
                let mut hidden = cell.borrow_mut();
                for other in app.windows() {
                    if other == current || !other.is_visible() {
                        continue;
                    }
                    other.set_visible(false);
                    if !hidden.iter().any(|item| item == &other) {
                        hidden.push(other);
                    }
                }
            });
        })
    };
    let show_all_action: MenuAction = Rc::new(|| {
        let hidden = HIDDEN_WINDOWS.with(|cell| cell.borrow_mut().split_off(0));
        for other in hidden {
            other.present();
        }
    });
    let zoom_window_action: MenuAction = {
        let win = window.clone();
        Rc::new(move || {
            if win.is_maximized() {
                win.unmaximize();
            } else {
                win.maximize();
            }
        })
    };
    let bring_all_to_front_action: MenuAction = {
        let win = window.clone();
        Rc::new(move || {
            if let Some(app) = win.application() {
                for window in app.windows() {
                    window.present();
                }
            } else {
                win.present();
            }
        })
    };
    let quit_action: MenuAction = {
        let win = window.clone();
        Rc::new(move || {
            if let Some(app) = win.application() {
                app.quit();
            }
        })
    };

    let _ = add_menubar_menu(
        &menubar,
        &menubar_open_state,
        "Serengeti",
        true,
        vec![
            (
                tr("О браузере Serengeti", "About Serengeti"),
                Some(open_about.clone()),
            ),
            ("-", None),
            (
                tr("Настройки…", "Settings…"),
                Some(open_settings_action.clone()),
            ),
            (
                tr("Отчёт о конфиденциальности…", "Privacy Report…"),
                Some(open_privacy_report.clone()),
            ),
            ("-", None),
            (
                tr("Настройки для сайта…", "Settings for This Website…"),
                Some(site_settings_action.clone()),
            ),
            (
                tr(
                    "Сведения о безопасности соединения…",
                    "Connection Security Details…",
                ),
                Some(security_details_action.clone()),
            ),
            ("-", None),
            (
                tr("Очистить историю…", "Clear History…"),
                Some(clear_history_action.clone()),
            ),
            ("-", None),
            (
                tr("Скрыть Serengeti", "Hide Serengeti"),
                Some(hide_action.clone()),
            ),
            (tr("Скрыть остальные", "Hide Others"), Some(hide_others_action.clone())),
            (tr("Показать все", "Show All"), Some(show_all_action.clone())),
            ("-", None),
            (
                tr("Завершить Serengeti", "Quit Serengeti"),
                Some(quit_action.clone()),
            ),
        ],
    );
    let new_window_action: MenuAction = {
        let app_new = app.clone();
        Rc::new(move || build_window(&app_new, false))
    };
    let new_empty_group_action: MenuAction = {
        let sw = switch_tab_group.clone();
        let upd = update_group_checks.clone();
        Rc::new(move || {
            sw("New Empty Tab Group");
            upd();
        })
    };
    let new_group_with_tab_action: MenuAction = {
        let nb = notebook.clone();
        let sw = switch_tab_group.clone();
        let upd = update_group_checks.clone();
        let ctf = create_tab_fn.clone();
        let checks = group_checks.clone();
        let rows = group_rows.clone();
        let gbox = groups_box.clone();
        let gpop = groups_popover.clone();
        let next_group = Rc::new(Cell::new(1usize));
        let build_row = build_group_row;
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let Some(page_num) = nb.page_num(&wv) else {
                return;
            };
            let Some(uri) = wv.uri().map(|u| u.to_string()) else {
                return;
            };
            let n = next_group.get();
            next_group.set(n + 1);
            let name = format!("{} {}", tr("Группа вкладок", "Tab Group"), n);
            wv.terminate_web_process();
            nb.remove_page(Some(page_num));
            refresh_tab_bar_visibility(&nb);
            sw(&name);
            let auto_page = get_current_webview(&nb);
            ctf(&uri);
            if let Some(auto_wv) = auto_page {
                if let Some(auto_num) = nb.page_num(&auto_wv) {
                    auto_wv.terminate_web_process();
                    nb.remove_page(Some(auto_num));
                    refresh_tab_bar_visibility(&nb);
                }
            }
            let (row, check, _label) = build_row(&name, "▦", false);
            gbox.append(&row);
            checks.borrow_mut().insert(name.clone(), check);
            rows.borrow_mut().insert(name.clone(), row.clone());
            let pop = gpop.clone();
            let sw_click = sw.clone();
            let upd_click = upd.clone();
            let name_click = name.clone();
            row.connect_clicked(move |_| {
                pop.popdown();
                sw_click(&name_click);
                upd_click();
            });
            upd();
        })
    };
    let delete_tab_group_action: MenuAction = {
        let active = active_tab_group.clone();
        let groups = tab_groups.clone();
        let rows = group_rows.clone();
        let checks = group_checks.clone();
        let gbox = groups_box.clone();
        let sw = switch_tab_group.clone();
        let upd = update_group_checks.clone();
        let win = window.clone();
        Rc::new(move || {
            let name = active.borrow().clone();
            if name == "Start Page" {
                let dialog = MessageDialog::new(
                    Some(&win),
                    DialogFlags::MODAL,
                    MessageType::Info,
                    ButtonsType::Ok,
                    tr(
                        "Нельзя удалить группу «Стартовая страница».",
                        "The Start Page group cannot be deleted.",
                    ),
                );
                dialog.connect_response(|dialog, _| dialog.close());
                dialog.present();
                return;
            }

            sw("Start Page");
            let removed = groups.borrow_mut().remove(&name).unwrap_or_default();
            for (page, _label) in removed {
                let mut webviews = Vec::new();
                collect_webviews(&page, &mut webviews);
                for webview in webviews {
                    webview.terminate_web_process();
                }
            }
            if name != "New Empty Tab Group" {
                if let Some(row) = rows.borrow_mut().remove(&name) {
                    gbox.remove(&row);
                }
                checks.borrow_mut().remove(&name);
            }
            upd();
        })
    };
    let open_file_action: MenuAction = {
        let win = window.clone();
        let ctf = create_tab_fn.clone();
        Rc::new(move || {
            let dialog = FileDialog::new();
            dialog.set_title(tr("Открыть файл", "Open File"));
            dialog.set_modal(true);
            let ictf = ctf.clone();
            let win_parent = win.clone();
            dialog.open(
                Some(&win_parent),
                None::<&gio::Cancellable>,
                move |result| {
                    let Ok(file) = result else {
                        return;
                    };
                    let Some(path) = file.path() else {
                        return;
                    };
                    let uri = url::Url::from_file_path(&path)
                        .map(|u| u.to_string())
                        .unwrap_or_else(|_| format!("file://{}", path.display()));
                    ictf(&uri);
                },
            );
        })
    };
    let open_location_action: MenuAction = {
        let entry = url_entry.clone();
        Rc::new(move || {
            entry.grab_focus();
            entry.select_region(0, -1);
        })
    };
    let close_all_windows_action: MenuAction = {
        let app_close = app.clone();
        Rc::new(move || {
            for win in app_close.windows() {
                win.close();
            }
        })
    };
    let save_as_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let filename = page_suggested_filename(&wv, "html");
            let dialog = FileDialog::new();
            dialog.set_title(tr("Сохранить как", "Save As"));
            dialog.set_modal(true);
            dialog.set_initial_name(Some(&filename));
            let wv_save = wv.clone();
            let win_parent = win.clone();
            dialog.save(
                Some(&win_parent),
                None::<&gio::Cancellable>,
                move |result| {
                    let Ok(file) = result else {
                        return;
                    };
                    let Some(path) = file.path() else {
                        return;
                    };
                    wv_save.evaluate_javascript(
                        "document.documentElement ? document.documentElement.outerHTML : ''",
                        None,
                        None,
                        None::<&gio::Cancellable>,
                        move |result| {
                            let Ok(value) = result else {
                                return;
                            };
                            let html = value.to_str().to_string();
                            if let Err(err) = std::fs::write(&path, html) {
                                eprintln!("Не удалось сохранить страницу: {}", err);
                            }
                        },
                    );
                },
            );
        })
    };
    let share_action: MenuAction = {
        let b = share_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let export_pdf_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let filename = page_suggested_filename(&wv, "pdf");
            let dialog = FileDialog::new();
            dialog.set_title(tr("Экспортировать как PDF", "Export as PDF"));
            dialog.set_modal(true);
            dialog.set_initial_name(Some(&filename));
            let wv_save = wv.clone();
            let win_parent = win.clone();
            dialog.save(
                Some(&win_parent),
                None::<&gio::Cancellable>,
                move |result| {
                    let Ok(file) = result else {
                        return;
                    };
                    let Some(path) = file.path() else {
                        return;
                    };
                    let Ok(uri) = url::Url::from_file_path(&path) else {
                        return;
                    };
                    let op = webkit6::PrintOperation::new(&wv_save);
                    let print_settings = gtk4::PrintSettings::new();
                    print_settings.set_printer(&print_to_file_printer_name());
                    print_settings.set("output-uri", Some(uri.as_str()));
                    print_settings.set("output-file-format", Some("pdf"));
                    op.set_print_settings(&print_settings);
                    op.connect_failed(|_, err| {
                        eprintln!("Не удалось экспортировать PDF: {}", err);
                    });
                    op.print();
                },
            );
        })
    };
    let add_to_dock_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let uri = wv.uri().map(|u| u.to_string()).unwrap_or_default();
            let valid_url = url::Url::parse(&uri)
                .ok()
                .map(|parsed| matches!(parsed.scheme(), "http" | "https"))
                .unwrap_or(false);
            if !valid_url {
                let dialog = MessageDialog::new(
                    Some(&win),
                    DialogFlags::MODAL,
                    MessageType::Info,
                    ButtonsType::Ok,
                    tr(
                        "Откройте веб-страницу, чтобы добавить её на панель.",
                        "Open a web page to add it to the Dock.",
                    ),
                );
                dialog.connect_response(|dialog, _| dialog.close());
                dialog.present();
                return;
            }
            let host =
                site_host_from_uri(&uri).unwrap_or_else(|| tr("Сайт", "Site").to_string());
            let default_name = wv
                .title()
                .map(|title| title.to_string())
                .filter(|title| !title.trim().is_empty())
                .unwrap_or_else(|| host.clone());

            let dialog = Window::builder()
                .title(tr("Добавить на панель", "Add to Dock"))
                .modal(true)
                .default_width(380)
                .build();
            dialog.set_transient_for(Some(&win));

            let content = GtkBox::new(Orientation::Vertical, 10);
            content.set_margin_top(18);
            content.set_margin_bottom(18);
            content.set_margin_start(18);
            content.set_margin_end(18);

            let heading = Label::new(Some(tr(
                "Добавить сайт на панель",
                "Add Website to Dock",
            )));
            heading.add_css_class("title-4");
            heading.set_xalign(0.0);
            content.append(&heading);

            let hint = Label::new(Some(&host));
            hint.add_css_class("dim-label");
            hint.set_xalign(0.0);
            content.append(&hint);

            let entry = Entry::new();
            entry.set_text(&default_name);
            entry.set_hexpand(true);
            content.append(&entry);

            let buttons = GtkBox::new(Orientation::Horizontal, 8);
            buttons.set_halign(Align::End);
            let cancel_button = Button::with_label(tr("Отмена", "Cancel"));
            let add_button = Button::with_label(tr("Добавить", "Add"));
            add_button.add_css_class("suggested-action");
            buttons.append(&cancel_button);
            buttons.append(&add_button);
            content.append(&buttons);
            dialog.set_child(Some(&content));

            {
                let d = dialog.clone();
                cancel_button.connect_clicked(move |_| d.close());
            }
            {
                let d = dialog.clone();
                let entry_for_add = entry.clone();
                let url_for_add = uri.clone();
                let parent_for_add = win.clone();
                add_button.connect_clicked(move |_| {
                    let name = entry_for_add.text().to_string();
                    match write_dock_shortcut(&url_for_add, &name) {
                        Ok((_project_path, installed_path)) => {
                            d.close();
                            let message = format!(
                                "{}: {}",
                                tr("Сайт добавлен на панель", "Website added to Dock"),
                                installed_path.display()
                            );
                            let info = MessageDialog::new(
                                Some(&parent_for_add),
                                DialogFlags::MODAL,
                                MessageType::Info,
                                ButtonsType::Ok,
                                message.as_str(),
                            );
                            info.set_title(Some(tr("Добавлено на панель", "Added to Dock")));
                            info.connect_response(|dlg, _| dlg.close());
                            info.present();
                        }
                        Err(err) => {
                            let message = format!(
                                "{}: {}",
                                tr("Не удалось добавить на панель", "Could not add to Dock"),
                                err
                            );
                            let error = MessageDialog::new(
                                Some(&d),
                                DialogFlags::MODAL,
                                MessageType::Error,
                                ButtonsType::Ok,
                                message.as_str(),
                            );
                            error.connect_response(|dlg, _| dlg.close());
                            error.present();
                        }
                    }
                });
            }
            {
                let add_click = add_button.clone();
                entry.connect_activate(move |_| add_click.emit_clicked());
            }

            dialog.present();
            entry.grab_focus();
        })
    };
    let import_browsing_data_action: MenuAction = {
        let b = bookmarks_import_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let export_browsing_data_action: MenuAction = {
        let win = window.clone();
        let bm = bookmarks.clone();
        Rc::new(move || {
            let dialog = FileDialog::new();
            dialog.set_title(tr("Экспорт данных просмотра", "Export Browsing Data"));
            dialog.set_modal(true);
            dialog.set_initial_name(Some("serengeti-browsing-data.html"));
            let bm_save = bm.clone();
            let win_parent = win.clone();
            dialog.save(
                Some(&win_parent),
                None::<&gio::Cancellable>,
                move |result| {
                    let Ok(file) = result else {
                        return;
                    };
                    let Some(path) = file.path() else {
                        return;
                    };
                    if let Err(err) = std::fs::write(&path, bm_save.export_html()) {
                        eprintln!("Не удалось экспортировать данные просмотра: {}", err);
                    }
                },
            );
        })
    };
    let print_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let op = webkit6::PrintOperation::new(&wv);
            let response = op.run_dialog(Some(&win));
            if response == webkit6::PrintOperationResponse::Print {
                op.print();
            }
        })
    };

    let _ = add_menubar_menu(
        &menubar,
        &menubar_open_state,
        tr("Файл", "File"),
        false,
        vec![
            (
                tr("Новое окно", "New Window"),
                Some(new_window_action.clone()),
            ),
            (
                tr("Новое приватное окно", "New Private Window"),
                Some(private_action.clone()),
            ),
            (
                tr("Новая вкладка", "New Tab"),
                Some(new_tab_action.clone()),
            ),
            (
                tr("Новая пустая группа вкладок", "New Empty Tab Group"),
                Some(new_empty_group_action.clone()),
            ),
            (
                tr(
                    "Новая группа вкладок с этой вкладкой",
                    "New Tab Group with This Tab",
                ),
                Some(new_group_with_tab_action.clone()),
            ),
            (
                tr("Открыть файл…", "Open File…"),
                Some(open_file_action.clone()),
            ),
            (
                tr("Открыть адрес…", "Open Location…"),
                Some(open_location_action.clone()),
            ),
            ("-", None),
            (
                tr("Закрыть окно", "Close Window"),
                Some(close_window_action.clone()),
            ),
            (
                tr("Закрыть все окна", "Close All Windows"),
                Some(close_all_windows_action.clone()),
            ),
            (
                tr("Закрыть вкладку", "Close Tab"),
                Some(close_tab_action.clone()),
            ),
            (
                tr("Удалить группу вкладок", "Delete Tab Group"),
                Some(delete_tab_group_action.clone()),
            ),
            (
                tr("Сохранить как…", "Save As…"),
                Some(save_as_action.clone()),
            ),
            ("-", None),
            (
                tr("Поделиться…", "Share…"),
                Some(share_action.clone()),
            ),
            (
                tr("Экспортировать как PDF…", "Export as PDF…"),
                Some(export_pdf_action.clone()),
            ),
            (
                tr("Добавить на панель…", "Add to Dock…"),
                Some(add_to_dock_action.clone()),
            ),
            ("-", None),
            (
                tr(
                    "Импорт данных просмотра из файла или папки…",
                    "Import Browsing Data from File or Folder…",
                ),
                Some(import_browsing_data_action.clone()),
            ),
            (
                tr(
                    "Экспорт данных просмотра в файл…",
                    "Export Browsing Data to File…",
                ),
                Some(export_browsing_data_action.clone()),
            ),
            ("-", None),
            (tr("Печать…", "Print…"), Some(print_action.clone())),
        ],
    );
    let _ = add_menubar_menu_items(
        &menubar,
        &menubar_open_state,
        tr("Правка", "Edit"),
        false,
        vec![
            menu_item(
                tr("Отменить", "Undo"),
                Some(undo_action.clone()),
                Some("⌘Z"),
                false,
            ),
            menu_item(
                tr("Повторить", "Redo"),
                Some(redo_action.clone()),
                Some("⇧⌘Z"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Вырезать", "Cut"),
                Some(cut_action.clone()),
                Some("⌘X"),
                false,
            ),
            menu_item(
                tr("Копировать", "Copy"),
                Some(copy_action.clone()),
                Some("⌘C"),
                false,
            ),
            menu_item(
                tr("Вставить", "Paste"),
                Some(paste_action.clone()),
                Some("⌘V"),
                false,
            ),
            menu_item(
                tr("Вставить и сопоставить стиль", "Paste and Match Style"),
                Some(paste_and_match_style_action.clone()),
                Some("⌥⇧⌘V"),
                false,
            ),
            menu_item(
                tr("Удалить", "Delete"),
                Some(delete_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Выделить всё", "Select All"),
                Some(select_all_action.clone()),
                Some("⌘A"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Автозаполнение формы", "AutoFill Form"),
                Some(autofill_form_action.clone()),
                Some("⇧⌘A"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Найти", "Find"),
                Some(page_search_action.clone()),
                None,
                true,
            ),
            menu_submenu(
                tr("Проверка орфографии и грамматики", "Spelling and Grammar"),
                spell_submenu_items.clone(),
            ),
            menu_submenu(
                tr("Замены", "Substitutions"),
                substitutions_submenu_items.clone(),
            ),
            menu_submenu(
                tr("Преобразования", "Transformations"),
                transform_submenu_items.clone(),
            ),
            menu_separator(),
            menu_submenu(
                tr("Автозаполнение", "AutoFill"),
                autofill_submenu_items.clone(),
            ),
            menu_item(
                tr("Эмодзи и символы", "Emoji & Symbols"),
                Some(emoji_action.clone()),
                Some("fn E"),
                false,
            ),
        ],
    );
    let _ = add_menubar_menu_items(
        &menubar,
        &menubar_open_state,
        tr("Вид", "View"),
        false,
        vec![
            menu_checked(
                tr(
                    "Всегда показывать панель инструментов в полноэкранном режиме",
                    "Always Show Toolbar in Full Screen",
                ),
                fullscreen_toolbar_checked.clone(),
                Some(fullscreen_toolbar_toggle.clone()),
            ),
            menu_item(
                tr("Настроить панель инструментов…", "Customize Toolbar…"),
                Some(customize_toolbar_action.clone()),
                None,
                false,
            ),
            menu_separator(),
            menu_checked(
                tr("Всегда показывать панель вкладок", "Always Show Tab Bar"),
                tab_bar_checked.clone(),
                Some(tab_bar_toggle.clone()),
            ),
            menu_checked_with_shortcut(
                tr("Показывать панель избранного", "Show Favorites Bar"),
                favorites_bar_checked.clone(),
                Some(favorites_bar_toggle.clone()),
                "⇧⌘B",
            ),
            menu_checked_with_shortcut(
                tr("Показывать строку состояния", "Show Status Bar"),
                status_bar_checked.clone(),
                Some(status_bar_toggle.clone()),
                "⌘/",
            ),
            menu_separator(),
            menu_checked_with_shortcut(
                tr("Показать боковую панель", "Show Sidebar"),
                sidebar_checked.clone(),
                Some(sidebar_action.clone()),
                "⇧⌘L",
            ),
            menu_checked_with_shortcut(
                tr("Показать боковую панель закладок", "Show Bookmarks Sidebar"),
                bookmarks_sidebar_checked.clone(),
                Some(bookmarks_sidebar_action.clone()),
                "⌃⌘1",
            ),
            menu_checked_with_shortcut(
                tr(
                    "Показать боковую панель списка для чтения",
                    "Show Reading List Sidebar",
                ),
                reading_list_sidebar_checked.clone(),
                Some(reading_list_sidebar_action.clone()),
                "⌃⌘2",
            ),
            menu_separator(),
            menu_checked_with_shortcut(
                tr("Показать режим чтения", "Show Reader"),
                reader_mode_checked.clone(),
                Some(reader_action.clone()),
                "⇧⌘R",
            ),
            menu_checked_with_shortcut(
                tr("Показать обзор вкладок", "Show Tab Overview"),
                tab_overview_checked.clone(),
                Some(tab_overview_action.clone()),
                "⇧⌘\\",
            ),
            menu_checked_with_shortcut(
                tr("Показать загрузки", "Show Downloads"),
                downloads_checked.clone(),
                Some(open_downloads_action.clone()),
                "⌥⌘L",
            ),
            menu_separator(),
            menu_item(
                tr("Остановить", "Stop"),
                Some(stop_action.clone()),
                Some("⌘."),
                false,
            ),
            menu_item(
                tr("Обновить страницу", "Reload Page"),
                Some(reload_action.clone()),
                Some("⌘R"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Фактический размер", "Actual Size"),
                Some(zoom_reset_action.clone()),
                Some("⌘0"),
                false,
            ),
            menu_item(
                tr("Увеличить", "Zoom In"),
                Some(zoom_in_action.clone()),
                Some("⌘+"),
                false,
            ),
            menu_item(
                tr("Уменьшить", "Zoom Out"),
                Some(zoom_out_action.clone()),
                Some("⌘-"),
                false,
            ),
            menu_separator(),
            menu_submenu(
                tr("Кодировка текста", "Text Encoding"),
                encoding_submenu_items.clone(),
            ),
            menu_separator(),
            menu_item(
                tr("Во весь экран", "Enter Full Screen"),
                Some(fullscreen_action.clone()),
                Some("fn F"),
                false,
            ),
        ],
    );
    let _ = add_menubar_menu_items(
        &menubar,
        &menubar_open_state,
        tr("История", "History"),
        false,
        vec![
            menu_item(
                tr("Показать всю историю", "Show All History"),
                Some(open_history_action.clone()),
                Some("⌘Y"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Назад", "Back"),
                Some(back_action.clone()),
                Some("⌘["),
                false,
            ),
            menu_item(
                tr("Вперёд", "Forward"),
                Some(forward_action.clone()),
                Some("⌘]"),
                false,
            ),
            menu_item(
                tr("Домой", "Home"),
                Some(home_action.clone()),
                Some("⇧⌘H"),
                false,
            ),
            menu_item(
                tr("Вернуться к результатам поиска", "Return to Search Results"),
                None,
                Some("⌥⌘S"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Недавно закрытые", "Recently Closed"),
                None,
                None,
                true,
            ),
            menu_item(
                tr(
                    "Открыть последнюю закрытую вкладку или окно",
                    "Reopen Last Closed Window or Tab",
                ),
                None,
                Some("⇧⌘T"),
                false,
            ),
            menu_item(
                tr(
                    "Открыть все окна из прошлого сеанса",
                    "Reopen All Windows from Last Session",
                ),
                None,
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Очистить историю…", "Clear History…"),
                Some(clear_history_action.clone()),
                None,
                false,
            ),
        ],
    );
    let _ = add_menubar_menu_items(
        &menubar,
        &menubar_open_state,
        tr("Закладки", "Bookmarks"),
        false,
        vec![
            menu_item(
                tr("Показать стартовую страницу", "Show Start Page"),
                Some(show_start_page_action.clone()),
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Показать закладки", "Show Bookmarks"),
                Some(open_bookmarks_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Редактировать закладки", "Edit Bookmarks"),
                Some(open_bookmarks_action.clone()),
                Some("⌥⌘B"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Добавить закладку…", "Add Bookmark…"),
                Some(bookmark_action.clone()),
                Some("⌘D"),
                false,
            ),
            menu_item(
                tr(
                    "Добавить закладки для открытых вкладок…",
                    "Add Bookmarks for Open Tabs…",
                ),
                None,
                None,
                false,
            ),
            menu_item(
                tr("Добавить папку закладок", "Add Bookmark Folder"),
                Some(placeholder_action.clone()),
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Добавить в список для чтения", "Add to Reading List"),
                Some(reading_list_action.clone()),
                Some("⇧⌘D"),
                false,
            ),
            menu_item(
                tr(
                    "Добавить открытые вкладки в список для чтения",
                    "Add Open Tabs to Reading List",
                ),
                None,
                None,
                false,
            ),
            menu_item(
                tr(
                    "Выбрать предыдущий пункт списка для чтения",
                    "Select Previous Item in Reading List",
                ),
                None,
                None,
                false,
            ),
            menu_item(
                tr(
                    "Выбрать следующий пункт списка для чтения",
                    "Select Next Item in Reading List",
                ),
                None,
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("☆ Избранное", "☆ Favorites"),
                Some(placeholder_action.clone()),
                None,
                true,
            ),
            menu_item(
                tr("▣ Избранное группы вкладок", "▣ Tab Group Favorites"),
                Some(placeholder_action.clone()),
                None,
                true,
            ),
        ],
    );
    let _ = add_menubar_menu_items(
        &menubar,
        &menubar_open_state,
        tr("Разработка", "Develop"),
        false,
        vec![
            menu_submenu(
                tr("Открыть страницу в…", "Open Page With"),
                open_page_with_items.clone(),
            ),
            menu_submenu(
                tr("Пользовательский агент", "User Agent"),
                user_agent_items.clone(),
            ),
            menu_separator(),
            menu_submenu(
                tr("Сервис-воркеры", "Service Workers"),
                service_workers_items.clone(),
            ),
            menu_item(
                tr("Режим адаптивной вёрстки", "Enter Responsive Design Mode"),
                Some(responsive_action.clone()),
                Some("⌃⌘R"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Показать веб-инспектор", "Show Web Inspector"),
                Some(inspector_action.clone()),
                Some("⌥⌘I"),
                false,
            ),
            menu_item(
                tr("Показать консоль JavaScript", "Show JavaScript Console"),
                Some(inspector_action.clone()),
                Some("⌥⌘C"),
                false,
            ),
            menu_item(
                tr("Показать исходный код страницы", "Show Page Source"),
                Some(page_source_action.clone()),
                Some("⌥⌘U"),
                false,
            ),
            menu_item(
                tr("Показать ресурсы страницы", "Show Page Resources"),
                Some(page_resources_action.clone()),
                Some("⌥⌘A"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Выбрать элемент на странице", "Start Element Selection"),
                Some(element_selection_action.clone()),
                Some("⇧⌘C"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Очистить кэш", "Empty Caches"),
                Some(empty_caches_action.clone()),
                Some("⌥⌘E"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Настройки разработчика…", "Developer Settings…"),
                Some(developer_settings_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Экспериментальные функции…", "Feature Flags…"),
                Some(feature_flags_action.clone()),
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Сведения о сайте", "Site Information"),
                Some(security_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Обзор вкладок", "Show All Tabs"),
                Some(tab_overview_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Группы вкладок", "Tab Groups"),
                Some(groups_action.clone()),
                None,
                false,
            ),
        ],
    );
    let _ = add_menubar_menu_items(
        &menubar,
        &menubar_open_state,
        tr("Окно", "Window"),
        false,
        vec![
            menu_item(
                tr("Свернуть", "Minimize"),
                Some(hide_action.clone()),
                Some("⌘M"),
                false,
            ),
            menu_item(
                tr("Масштабировать", "Zoom"),
                Some(zoom_window_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Заполнить", "Fill"),
                Some(placeholder_action.clone()),
                Some("⌃⌘F"),
                false,
            ),
            menu_item(
                tr("По центру", "Center"),
                Some(placeholder_action.clone()),
                Some("⌃⌘C"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr(
                    "Переместить и изменить размер",
                    "Move & Resize",
                ),
                Some(placeholder_action.clone()),
                None,
                true,
            ),
            menu_item(
                tr("Плитка на весь экран", "Full Screen Tile"),
                Some(placeholder_action.clone()),
                None,
                true,
            ),
            menu_item(
                tr("Убрать окно из набора", "Remove Window from Set"),
                None,
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Упорядочить вкладки по", "Arrange Tabs By"),
                Some(placeholder_action.clone()),
                None,
                true,
            ),
            menu_item(
                tr("Показать предыдущую вкладку", "Show Previous Tab"),
                None,
                Some("⌃⇧⇥"),
                false,
            ),
            menu_item(
                tr("Показать следующую вкладку", "Show Next Tab"),
                None,
                Some("⌃⇥"),
                false,
            ),
            menu_item(
                tr(
                    "Перейти к предыдущей группе вкладок",
                    "Go to Previous Tab Group",
                ),
                None,
                Some("⇧⌘["),
                false,
            ),
            menu_item(
                tr(
                    "Перейти к следующей группе вкладок",
                    "Go to Next Tab Group",
                ),
                None,
                Some("⇧⌘]"),
                false,
            ),
            menu_item(
                tr("Закрепить вкладку", "Pin Tab"),
                Some(placeholder_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Дублировать вкладку", "Duplicate Tab"),
                Some(placeholder_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr(
                    "Переместить вкладку в новое окно",
                    "Move Tab to New Window",
                ),
                None,
                None,
                false,
            ),
            menu_item(
                tr("Объединить все окна", "Merge All Windows"),
                None,
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Выключить звук этой вкладки", "Mute This Tab"),
                Some(placeholder_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Выключить звук других вкладок", "Mute Other Tabs"),
                None,
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Вывести все на передний план", "Bring All to Front"),
                Some(bring_all_to_front_action.clone()),
                None,
                false,
            ),
        ],
    );
    let _ = add_menubar_menu(
        &menubar,
        &menubar_open_state,
        tr("Справка", "Help"),
        false,
        vec![
            (tr("Поиск", "Search"), Some(page_search_action.clone())),
            (tr("О браузере", "About Serengeti"), Some(open_about.clone())),
        ],
    );
    let header_bar = HeaderBar::new();
    header_bar.add_css_class("serengeti-menubar");
    header_bar.set_show_title_buttons(true);
    header_bar.set_decoration_layout(Some(":minimize,maximize,close"));
    let title_spacer = GtkBox::new(Orientation::Horizontal, 0);
    title_spacer.set_hexpand(true);
    header_bar.set_title_widget(Some(&title_spacer));
    header_bar.pack_start(&menubar);
    window.set_titlebar(Some(&header_bar));

    window.connect_fullscreened_notify(|_| {
        refresh_view_chrome();
    });
    refresh_toolbar_buttons_with(settings.as_ref());
    refresh_view_chrome();
    window.present();
}

fn collect_webviews(widget: &gtk4::Widget, out: &mut Vec<WebView>) {
    if let Some(webview) = widget.downcast_ref::<WebView>() {
        out.push(webview.clone());
    }
    let mut child = widget.first_child();
    while let Some(current) = child {
        collect_webviews(&current, out);
        child = current.next_sibling();
    }
}

/// Обновляет тему уже открытых стартовых страниц без перезагрузки вкладки.
fn update_start_pages_theme(window: &Window, dark: bool, mode: &str) {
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

thread_local! {
    static THEME_PROVIDER: RefCell<Option<gtk4::CssProvider>> = RefCell::new(None);
    static TRANSPARENCY_PROVIDER: RefCell<Option<gtk4::CssProvider>> = RefCell::new(None);
}

fn transparency_override_css(dark: bool) -> &'static str {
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

fn refresh_transparency_css(dark: bool) {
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
fn refresh_transparency(app: Option<&Application>) {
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
fn apply_theme(provider: &gtk4::CssProvider, app: Option<&Application>) -> bool {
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
    let css_path = project_file(css_file);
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
fn refresh_theme(app: Option<&Application>) {
    THEME_PROVIDER.with(|cell| {
        if let Some(provider) = cell.borrow().as_ref() {
            apply_theme(provider, app);
        }
    });
}

/// Настраивает провайдер CSS и следит за системной темой.
fn setup_theme(app: &Application) {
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

fn main() {
    let app = Application::builder()
        .application_id("com.ilya.Serengeti")
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    app.connect_startup(|app| {
        setup_theme(app);
    });

    app.connect_activate(|app| {
        build_window(app, false);
    });

    app.connect_open(|app, files, _hint| {
        if files.is_empty() {
            build_window(app, false);
            return;
        }
        for file in files {
            build_window_with_url(app, false, Some(file.uri().to_string()), None);
        }
    });

    app.run();
}
