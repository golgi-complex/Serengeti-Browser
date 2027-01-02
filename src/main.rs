#![allow(dead_code)]

mod backdrop;
mod core;
mod defaults;
mod ipc;
mod net;
mod scene;
mod state;
mod store;

use gtk::prelude::*;
use webkit::prelude::WebViewExt;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use state::{AppState, WindowState};

fn find_project_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("SERENGETI_RESOURCE_DIR") {
        let p = PathBuf::from(dir);
        if p.join("web").join("renderer").join("index.html").exists() {
            return p;
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent().map(|p| p.to_path_buf());
        for _ in 0..6 {
            if let Some(dir) = cur {
                candidates.push(dir.clone());
                cur = dir.parent().map(|p| p.to_path_buf());
            } else {
                break;
            }
        }
    }
    for base in &candidates {
        for rel in ["", "share/serengeti", "../share/serengeti", "../share/Serengeti"] {
            let p = if rel.is_empty() { base.clone() } else { base.join(rel) };
            if p.join("web").join("renderer").join("index.html").exists() {
                return p;
            }
        }
    }
    PathBuf::from(".")
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn config_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("Serengeti");
        }
    }
    home_dir().join(".config").join("Serengeti")
}

fn cache_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("Serengeti");
        }
    }
    home_dir().join(".cache").join("Serengeti")
}

fn downloads_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("SERENGETI_DOWNLOADS_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    home_dir().join("Downloads")
}

fn system_prefers_dark() -> bool {
    if let Some(settings) = gtk::Settings::default() {
        let prefer: bool = settings.property("gtk-application-prefer-dark-theme");
        if prefer {
            return true;
        }
        let theme: String = settings.property("gtk-theme-name");
        if theme.to_lowercase().contains("dark") {
            return true;
        }
    }
    false
}

fn mime_type_for(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "txt" => "text/plain; charset=utf-8",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

fn safe_join(base: &Path, relative: &str) -> Option<PathBuf> {
    let mut path = base.to_path_buf();
    for comp in Path::new(relative).components() {
        match comp {
            Component::Normal(part) => path.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(path)
}

fn respond_bytes(request: &webkit::URISchemeRequest, status: u32, reason: &str, body: Vec<u8>, content_type: &str, cache_control: &str) {
    let len = body.len() as i64;
    let bytes = glib::Bytes::from(&body[..]);
    let stream = gio::MemoryInputStream::from_bytes(&bytes);
    let response = webkit::URISchemeResponse::new(&stream, len);
    response.set_status(status, Some(reason));
    let headers = soup::MessageHeaders::new(soup::MessageHeadersType::Response);
    headers.append("Access-Control-Allow-Origin", "*");
    headers.append("Cache-Control", cache_control);
    let mime = content_type.split(';').next().unwrap_or(content_type);
    headers.append("Content-Type", content_type);
    response.set_http_headers(headers);
    response.set_content_type(mime);
    request.finish_with_response(&response);
}

fn handle_serengeti_request(state: &Rc<AppState>, request: &webkit::URISchemeRequest) {
    let uri = request.uri().map(|s| s.to_string()).unwrap_or_default();
    let parsed = match url::Url::parse(&uri) {
        Ok(u) => u,
        Err(err) => {
            respond_bytes(request, 400, "Bad Request", format!("Bad request: {}", err).into_bytes(), "text/plain; charset=utf-8", "no-cache");
            return;
        }
    };
    let host = parsed.host_str().unwrap_or("").to_string();
    let raw_path = parsed.path().trim_start_matches('/');
    let relative = percent_encoding::percent_decode_str(raw_path)
        .decode_utf8()
        .map(|s| s.to_string())
        .unwrap_or_else(|_| raw_path.to_string());
    let (base_dir, default_file): (PathBuf, &str) = match host.as_str() {
        "shell" => (state.web_dir.join("renderer"), "index.html"),
        "start" => (state.web_dir.join("renderer").join("pages"), "start.html"),
        "error" => (state.web_dir.join("renderer").join("pages"), "error.html"),
        "assets" => (state.project_dir.join("assets"), ""),
        "backgrounds" => (state.config_dir.join("backgrounds"), ""),
        "shared" => (state.web_dir.join("shared"), ""),
        _ => {
            respond_bytes(request, 404, "Not Found", b"Not found".to_vec(), "text/plain; charset=utf-8", "no-cache");
            return;
        }
    };
    let relative = if relative.is_empty() { default_file.to_string() } else { relative };
    let file_path = match safe_join(&base_dir, &relative) {
        Some(p) => p,
        None => {
            respond_bytes(request, 403, "Forbidden", b"Forbidden".to_vec(), "text/plain; charset=utf-8", "no-cache");
            return;
        }
    };
    if !file_path.is_file() {
        respond_bytes(request, 404, "Not Found", b"Not found".to_vec(), "text/plain; charset=utf-8", "no-cache");
        return;
    }
    match std::fs::read(&file_path) {
        Ok(data) => {
            let content_type = mime_type_for(&file_path);
            let ext = file_path
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_lowercase())
                .unwrap_or_default();
            let cache = if ["html", "css", "js", "mjs", "json"].contains(&ext.as_str()) {
                "no-cache"
            } else {
                "public, max-age=3600"
            };
            respond_bytes(request, 200, "OK", data, content_type, cache);
        }
        Err(_) => {
            respond_bytes(request, 404, "Not Found", b"Not found".to_vec(), "text/plain; charset=utf-8", "no-cache");
        }
    }
}

const APP_CSS: &str = r#"
window.serengeti-window { background: transparent; }
.guest-layer { background: transparent; }
.window-bg.light { background-color: #eef0f4; border-radius: 14px; }
.window-bg.dark { background-color: #17171a; border-radius: 14px; }
.window-bg.private { background-color: #1a1520; }
.window-bg.maximized { border-radius: 0; }
.guest-frame { background: transparent; border-radius: 0; }
.guest-frame.fullbleed { border-radius: 14px; }
.guest-frame.below-chrome { border-top-left-radius: 14px; border-top-right-radius: 14px; border-bottom-left-radius: 0; border-bottom-right-radius: 0; }
.guest-frame.maximized { border-radius: 0; }
"#;

fn main() {
    let _ = gtk::init();
    let project_dir = find_project_dir();
    if let Some(display) = gdk::Display::default() {
        let theme = gtk::IconTheme::for_display(&display);
        theme.add_search_path(project_dir.join("assets").join("icons"));
    }
    gtk::Window::set_default_icon_name("com.serengeti.browser");
    let web_dir = project_dir.join("web");
    let cfg = config_dir();
    let cache = cache_dir();
    let downloads = downloads_dir();
    let _ = std::fs::create_dir_all(&cfg);
    let _ = std::fs::create_dir_all(&cache);
    let _ = std::fs::create_dir_all(&downloads);

    let guest_script_base = std::fs::read_to_string(web_dir.join("guest-preload.js"))
        .unwrap_or_else(|_| include_str!("../web/guest-preload.js").to_string());
    let tracker_domains: Vec<String> = defaults::tracker_domains()
        .into_iter()
        .map(String::from)
        .collect();
    let guest_script = format!(
        "window.__SG_TRACKERS = {};\n{}",
        serde_json::to_string(&tracker_domains).unwrap_or_else(|_| "[]".into()),
        guest_script_base
    );

    let app = gtk::Application::builder()
        .application_id("com.serengeti.browser")
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    let store_path = cfg.join("serengeti-data.json");
    let store = store::Store::new(store_path);
    let system_dark = system_prefers_dark();

    let state = Rc::new(AppState {
        app: app.clone(),
        store: RefCell::new(store),
        windows: RefCell::new(HashMap::new()),
        next_window_id: Cell::new(1),
        sessions: RefCell::new(HashMap::new()),
        downloads_active: RefCell::new(HashMap::new()),
        pending_permissions: RefCell::new(HashMap::new()),
        private_privacy: RefCell::new(HashMap::new()),
        private_downloads: RefCell::new(HashMap::new()),
        privacy_timers: RefCell::new(HashSet::new()),
        tracker_filter: RefCell::new(None),
        filter_managers: RefCell::new(Vec::new()),
        monitor_running: Cell::new(false),
        downloads_dir: downloads.clone(),
        config_dir: cfg.clone(),
        cache_dir: cache.clone(),
        web_dir: web_dir.clone(),
        project_dir: project_dir.clone(),
        save_scheduled: Cell::new(false),
        system_dark: Cell::new(system_dark),
        guest_script,
        shell_bridge_ready: RefCell::new(HashSet::new()),
        find_state: RefCell::new(HashMap::new()),
    });
    state::set_current_state(state.clone());

    // Global window/guest CSS.
    let provider = gtk::CssProvider::new();
    provider.load_from_data(APP_CSS);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    // Custom serengeti:// scheme and security flags.
    if let Some(web_context) = webkit::WebContext::default() {
        if let Some(security) = web_context.security_manager() {
            security.register_uri_scheme_as_cors_enabled("serengeti");
            security.register_uri_scheme_as_secure("serengeti");
        }
        let state_scheme = state.clone();
        web_context.register_uri_scheme("serengeti", move |request| {
            handle_serengeti_request(&state_scheme, request);
        });
    }

    // Follow the system appearance when theme is "auto".
    if let Some(settings) = gtk::Settings::default() {
        let state_theme = state.clone();
        settings.connect_gtk_application_prefer_dark_theme_notify(move |_s| {
            let dark = system_prefers_dark();
            if state_theme.system_dark.get() != dark {
                state_theme.system_dark.set(dark);
                let theme = state_theme
                    .settings()
                    .get("theme")
                    .and_then(|v| v.as_str())
                    .unwrap_or("auto")
                    .to_string();
                state_theme.broadcast_all("theme:changed", &serde_json::json!({"dark": dark, "theme": theme}));
                let ids: Vec<u32> = state_theme.windows.borrow().keys().cloned().collect();
                for id in ids {
                    state_theme.apply_window_layout(id);
                }
            }
        });
        let state_theme2 = state.clone();
        settings.connect_gtk_theme_name_notify(move |_s| {
            let dark = system_prefers_dark();
            if state_theme2.system_dark.get() != dark {
                state_theme2.system_dark.set(dark);
                let theme = state_theme2
                    .settings()
                    .get("theme")
                    .and_then(|v| v.as_str())
                    .unwrap_or("auto")
                    .to_string();
                state_theme2.broadcast_all("theme:changed", &serde_json::json!({"dark": dark, "theme": theme}));
                let ids: Vec<u32> = state_theme2.windows.borrow().keys().cloned().collect();
                for id in ids {
                    state_theme2.apply_window_layout(id);
                }
            }
        });
    }

    let started = Rc::new(Cell::new(false));
    let state_activate = state.clone();
    let started_activate = started.clone();
    app.connect_activate(move |_app| {
        if started_activate.replace(true) {
            return;
        }
        net::setup_tracker_filter(&state_activate);
        net::setup_monitor_timers(&state_activate);
        let mut urls: Vec<String> = Vec::new();
        for arg in std::env::args().skip(1) {
            let lower = arg.to_lowercase();
            if lower.starts_with("http://") || lower.starts_with("https://") {
                urls.push(arg);
            }
        }
        urls.truncate(8);
        state_activate.create_window(false, urls, None, None);
    });

    // Open URLs/files passed to an already running instance.
    let state_open = state.clone();
    app.connect_open(move |_app, files, _hint| {
        if state_open.windows.borrow().is_empty() {
            let mut urls: Vec<String> = Vec::new();
            for file in files {
                let uri = file.uri().to_string();
                if uri.starts_with("http://") || uri.starts_with("https://") || uri.starts_with("file://") {
                    urls.push(uri);
                }
            }
            urls.truncate(8);
            state_open.create_window(false, urls, None, None);
            return;
        }
        if !state_open.windows.borrow().is_empty() {
            let target = state_open
                .windows
                .borrow()
                .iter()
                .find(|(_, w)| !w.is_private)
                .map(|(id, w)| (*id, w.window.clone()))
                .or_else(|| state_open.windows.borrow().iter().next().map(|(id, w)| (*id, w.window.clone())));
            if let Some((wid, window)) = target {
                window.present();
                for file in files {
                    let uri = file.uri().to_string();
                    if uri.starts_with("http://") || uri.starts_with("https://") || uri.starts_with("file://") {
                        state_open.send_shell_event(wid, "app:open-url", &serde_json::json!({"url": uri, "newTab": true}));
                    }
                }
            }
        }
    });

    if let Ok(ctl_path) = std::env::var("SERENGETI_CTL") {
        let state_ctl = state.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(60), move || {
            if let Ok(content) = std::fs::read_to_string(&ctl_path) {
                if !content.trim().is_empty() {
                    let _ = std::fs::write(&ctl_path, "");
                    for line in content.lines() {
                        let line = line.trim();
                        if line.is_empty() { continue; }
                        if let Some(js) = line.strip_prefix("shell:") {
                            let windows = state_ctl.windows.borrow();
                            if let Some(w) = windows.values().next() {
                                state::eval_ignore(&w.shell, js);
                            }
                        } else if let Some(js) = line.strip_prefix("shellret:") {
                            let windows = state_ctl.windows.borrow();
                            if let Some(w) = windows.values().next() {
                                let script = js.to_string();
                                w.shell.evaluate_javascript(&script, None, None, None::<&gio::Cancellable>, move |res| {
                                    let out = match res {
                                        Ok(v) => state::jsc_to_json_string(&v).unwrap_or_default(),
                                        Err(e) => format!("ERR: {}", e),
                                    };
                                    let _ = std::fs::write("/tmp/opencode/ret.txt", out);
                                });
                            }
                        } else if let Some(js) = line.strip_prefix("guestret:") {
                            let windows = state_ctl.windows.borrow();
                            if let Some(w) = windows.values().next() {
                                if let Some(gid) = w.active_guest_id {
                                    if let Some(g) = w.guests.get(&gid) {
                                        let script = js.to_string();
                                        g.webview.evaluate_javascript(&script, None, None, None::<&gio::Cancellable>, move |res| {
                                            let out = match res {
                                                Ok(v) => state::jsc_to_json_string(&v).unwrap_or_default(),
                                                Err(e) => format!("ERR: {}", e),
                                            };
                                            let _ = std::fs::write("/tmp/opencode/ret.txt", out);
                                        });
                                    }
                                }
                            }
                        } else if let Some(js) = line.strip_prefix("guest:") {
                            let windows = state_ctl.windows.borrow();
                            if let Some(w) = windows.values().next() {
                                if let Some(gid) = w.active_guest_id {
                                    if let Some(g) = w.guests.get(&gid) {
                                        state::eval_ignore(&g.webview, js);
                                    }
                                }
                            }
                        } else if let Some(js) = line.strip_prefix("allguests:") {
                            let windows = state_ctl.windows.borrow();
                            if let Some(w) = windows.values().next() {
                                for g in w.guests.values() {
                                    state::eval_ignore(&g.webview, js);
                                }
                            }
                        }
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }
    let _ = app.run();
    state.flush_store();
}

// Keep the unused import warning quiet for the type used by main's module graph.
#[allow(dead_code)]
fn _assert_window_state_type(_: Option<WindowState>, _: Option<Value>) {}
