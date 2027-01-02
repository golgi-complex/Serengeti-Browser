//! Application state, window/guest management and WebKit signal handling.

use crate::core;
use crate::defaults;
use crate::store::{fresh_privacy, public_profile_data, Store};
use gtk::prelude::*;
use serde_json::{json, Map, Value};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use webkit::prelude::*;

#[derive(Clone, Debug, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Debug)]
pub struct LayoutInfo {
    pub chrome_bottom: f64,
    pub sidebar_open: bool,
    pub full_bleed: bool,
    pub active_tab_id: Option<String>,
    pub capture_all: bool,
    pub find_bar: Option<Rect>,
    pub full_screen: bool,
    pub maximized: bool,
    pub fullscreen_idle: bool,
    pub viewport_w: f64,
    pub viewport_h: f64,
    pub page_tint: Option<[u8; 3]>,
    pub native_blur: bool,
    /// Set once the active guest acknowledged the in-page glass blur preload.
    pub native_glass: bool,
}

impl LayoutInfo {
    /// True when the top chrome strip on a regular website is blurred inside
    /// the page itself. The Rust host then skips band snapshots unless a
    /// sidebar, find bar or overlay needs a full-page backdrop.
    pub fn native_top_blur_only(&self) -> bool {
        self.native_glass
            && self.full_bleed
            && !self.capture_all
            && !self.sidebar_open
            && self.find_bar.is_none()
            && self.chrome_bottom > 0.0
    }
}

impl Default for LayoutInfo {
    fn default() -> Self {
        LayoutInfo {
            chrome_bottom: 60.0,
            sidebar_open: false,
            full_bleed: true,
            active_tab_id: None,
            capture_all: false,
            find_bar: None,
            full_screen: false,
            maximized: false,
            fullscreen_idle: false,
            viewport_w: 1440.0,
            viewport_h: 920.0,
            page_tint: None,
            native_blur: false,
            native_glass: false,
        }
    }
}

pub struct Guest {
    pub id: u64,
    pub tab_id: String,
    pub webview: webkit::WebView,
    pub wrapper: gtk::Box,
    pub user_content_manager: webkit::UserContentManager,
    pub url: String,
    pub title: String,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub loading: bool,
    pub internal: bool,
    pub error_url: String,
    pub find_text: String,
    pub find_matches: u32,
    pub find_active: u32,
    pub find_forward: bool,
    pub dom_ready_emitted: bool,
    pub internal_data_url: bool,
    pub last_pointer: (f64, f64),
    pub suspended: bool,
    pub native_glass: bool,
    pub inspector_open: bool,
}

pub struct WindowState {
    pub window: gtk::ApplicationWindow,
    pub shell: webkit::WebView,
    pub overlay: webkit::WebView,
    pub menu_frost: crate::scene::MenuFrost,
    pub overlay_ready: bool,
    pub menu_payload: Option<Value>,
    pub menu_mirror_active: bool,
    pub bg: gtk::Box,
    pub guest_box: gtk::Box,
    pub guests: HashMap<u64, Guest>,
    pub active_guest_id: Option<u64>,
    pub layout: LayoutInfo,
    pub profile_id: String,
    pub is_private: bool,
    pub partition: String,
    pub initial_urls: Vec<String>,
    pub restore_session: bool,
    pub private_privacy: Value,
    pub private_downloads: Vec<Value>,
    pub shell_devtools_open: bool,
    pub last_pointer: (f64, f64),
    pub shell_target: bool,
    pub shell_activated: bool,
    pub backdrop_in_flight: bool,
    pub backdrop_pending: bool,
    pub backdrop_retry_scheduled: bool,
    pub backdrop_seq: u64,
    pub backdrop_sent_seq: u64,
    pub backdrop_solid_key: String,
    pub backdrop_last_ms: i64,
    pub scroll_y: f64,
    pub native_glass_notified: bool,
}

pub struct PendingPermission {
    pub window_id: u32,
    pub profile_id: String,
    pub is_private: bool,
    pub permission: String,
    pub host: String,
    pub request: webkit::PermissionRequest,
    pub expires_at: i64,
}

pub struct AppState {
    pub app: gtk::Application,
    pub store: RefCell<Store>,
    pub windows: RefCell<HashMap<u32, WindowState>>,
    pub next_window_id: Cell<u32>,
    pub sessions: RefCell<HashMap<String, webkit::NetworkSession>>,
    pub downloads_active: RefCell<HashMap<String, webkit::Download>>,
    pub pending_permissions: RefCell<HashMap<String, PendingPermission>>,
    pub private_privacy: RefCell<HashMap<u32, Value>>,
    pub private_downloads: RefCell<HashMap<u32, Vec<Value>>>,
    pub privacy_timers: RefCell<HashSet<String>>,
    pub tracker_filter: RefCell<Option<webkit::UserContentFilter>>,
    pub filter_managers: RefCell<Vec<webkit::UserContentManager>>,
    pub monitor_running: Cell<bool>,
    pub downloads_dir: PathBuf,
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub web_dir: PathBuf,
    pub project_dir: PathBuf,
    pub save_scheduled: Cell<bool>,
    pub system_dark: Cell<bool>,
    pub guest_script: String,
    pub shell_bridge_ready: RefCell<HashSet<u32>>,
    pub find_state: RefCell<HashMap<(u32, u64), FindState>>,
}

#[derive(Default)]
pub struct FindState {
    pub text: String,
    pub matches: u32,
    pub active: u32,
    pub forward: bool,
}

fn args_preview(v: &Value) -> String {
    let s = v.to_string();
    s.chars().take(180).collect()
}

pub fn js_json(value: &Value) -> String {
    let s = serde_json::to_string(value).unwrap_or_else(|_| "null".into());
    s.replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}

pub fn js_string(s: &str) -> String {
    js_json(&Value::String(s.to_string()))
}

fn is_youtube_url(url: &str) -> bool {
    if let Ok(parsed) = url::Url::parse(url) {
        if let Some(host) = parsed.host_str() {
            let h = host.to_ascii_lowercase();
            return h == "youtube.com"
                || h.ends_with(".youtube.com")
                || h == "youtu.be"
                || h.ends_with(".youtu.be")
                || h == "youtube-nocookie.com"
                || h.ends_with(".youtube-nocookie.com")
                || h == "googlevideo.com"
                || h.ends_with(".googlevideo.com");
        }
    }
    false
}

fn desired_user_agent(url: &str) -> String {
    if let Ok(ua) = std::env::var("SERENGETI_USER_AGENT") {
        if !ua.is_empty() {
            return ua;
        }
    }
    if is_youtube_url(url) {
        defaults::WEBKIT_LINUX_UA.to_string()
    } else {
        defaults::COMPAT_UA.to_string()
    }
}

pub fn eval_ignore(webview: &webkit::WebView, script: &str) {
    let script = script.to_string();
    webview.evaluate_javascript(
        &script,
        None,
        None,
        None::<&gio::Cancellable>,
        move |_res| {},
    );
}

pub fn jsc_to_json_string(value: &webkit::javascriptcore::Value) -> Option<String> {
    if value.is_string() {
        Some(value.to_str().to_string())
    } else if value.is_undefined() || value.is_null() {
        None
    } else if let Some(json) = value.to_json(0) {
        Some(json.to_string())
    } else {
        Some(value.to_str().to_string())
    }
}

impl AppState {
    pub fn settings(&self) -> Value {
        self.store.borrow().settings()
    }

    pub fn active_profile(&self) -> String {
        self.store.borrow().active_profile()
    }

    pub fn profile_data(&self, profile_id: Option<&str>) -> Value {
        self.store.borrow().profile(profile_id)
    }

    pub fn touch_store(&self) {
        if self.save_scheduled.get() {
            return;
        }
        self.save_scheduled.set(true);
        let state = CURRENT_STATE.with(|s| s.borrow().clone());
        if let Some(state) = state {
            glib::timeout_add_local_once(std::time::Duration::from_millis(140), move || {
                state.save_scheduled.set(false);
                state.flush_store();
            });
        }
    }

    pub fn flush_store(&self) {
        if let Err(err) = self.store.borrow().save() {
            eprintln!("[store] Failed to save: {}", err);
        }
    }

    pub fn dark_mode(&self) -> bool {
        let settings = self.settings();
        match settings.get("theme").and_then(|v| v.as_str()).unwrap_or("auto") {
            "dark" => true,
            "light" => false,
            _ => self.system_dark.get(),
        }
    }

    pub fn set_shell_devtools_open(&self, window_id: u32, open: bool) {
        let changed = {
            let mut windows = self.windows.borrow_mut();
            match windows.get_mut(&window_id) {
                Some(win) if win.shell_devtools_open != open => {
                    win.shell_devtools_open = open;
                    true
                }
                _ => false,
            }
        };
        if changed {
            self.send_shell_event(
                window_id,
                "shell:devtools-state",
                &json!({ "open": open }),
            );
        }
    }

    pub fn set_guest_inspector_open(&self, window_id: u32, guest_id: u64, open: bool) {
        let changed = {
            let mut windows = self.windows.borrow_mut();
            match windows
                .get_mut(&window_id)
                .and_then(|win| win.guests.get_mut(&guest_id))
            {
                Some(guest) if guest.inspector_open != open => {
                    guest.inspector_open = open;
                    true
                }
                _ => false,
            }
        };
        if changed {
            self.emit_guest_event(window_id, guest_id, "devtools-state", json!({ "open": open }));
        }
    }

    pub fn send_shell_event(&self, window_id: u32, channel: &str, payload: &Value) {
        let shell = {
            let windows = self.windows.borrow();
            windows.get(&window_id).map(|w| w.shell.clone())
        };
        if let Some(shell) = shell {
            let script = format!(
                "(function(){{try{{if(window.__sgEmit)window.__sgEmit({}, {});}}catch(e){{console.error(e);}}}})();",
                js_string(channel),
                js_json(payload)
            );
            eval_ignore(&shell, &script);
        }
    }

    pub fn sync_native_glass_notice(&self, window_id: u32, force: bool) {
        let (active, changed) = {
            let mut windows = self.windows.borrow_mut();
            match windows.get_mut(&window_id) {
                Some(win) => {
                    let active = win.layout.native_glass;
                    if force || win.native_glass_notified != active {
                        win.native_glass_notified = active;
                        (active, true)
                    } else {
                        (active, false)
                    }
                }
                None => return,
            }
        };
        if changed {
            self.send_shell_event(
                window_id,
                "shell:native-glass",
                &json!({ "active": active }),
            );
        }
    }

    pub fn broadcast_all(&self, channel: &str, payload: &Value) {
        let ids: Vec<u32> = self.windows.borrow().keys().cloned().collect();
        for id in ids {
            self.send_shell_event(id, channel, payload);
        }
    }

    pub fn broadcast_to_profile(&self, profile_id: &str, channel: &str, payload: &Value) {
        let ids: Vec<u32> = self
            .windows
            .borrow()
            .iter()
            .filter(|(_, w)| w.profile_id == profile_id)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.send_shell_event(id, channel, payload);
        }
    }

    pub fn resolve_shell(&self, window_id: u32, req_id: u64, result: Result<Value, String>) {
        let shell = {
            let windows = self.windows.borrow();
            windows.get(&window_id).map(|w| w.shell.clone())
        };
        if let Some(shell) = shell {
            let script = match result {
                Ok(value) => format!("window.__sgResolve && window.__sgResolve({}, {});", req_id, js_json(&value)),
                Err(message) => format!("window.__sgReject && window.__sgReject({}, {});", req_id, js_string(&message)),
            };
            eval_ignore(&shell, &script);
        }
    }

    pub fn resolve_guest(&self, window_id: u32, guest_id: u64, req_id: u64, result: Result<Value, String>) {
        let webview = {
            let windows = self.windows.borrow();
            windows
                .get(&window_id)
                .and_then(|w| w.guests.get(&guest_id))
                .map(|g| g.webview.clone())
        };
        if let Some(webview) = webview {
            let script = match result {
                Ok(value) => format!("window.__sgPageResolve && window.__sgPageResolve({}, {});", req_id, js_json(&value)),
                Err(message) => format!("window.__sgPageReject && window.__sgPageReject({}, {});", req_id, js_string(&message)),
            };
            eval_ignore(&webview, &script);
        }
    }

    pub fn emit_guest_event(&self, window_id: u32, guest_id: u64, event_type: &str, data: Value) {
        let payload = json!({
            "guestId": guest_id,
            "type": event_type,
            "data": data
        });
        self.send_shell_event(window_id, "bridge:guest-event", &payload);
    }

    pub fn guest_ipc_event(&self, window_id: u32, guest_id: u64, channel: &str, payload: Value) {
        self.emit_guest_event(
            window_id,
            guest_id,
            "ipc-message",
            json!({"channel": channel, "payload": payload}),
        );
    }

    pub fn send_guest_message(&self, window_id: u32, guest_id: u64, channel: &str, payload: &Value) {
        let webview = {
            let windows = self.windows.borrow();
            windows
                .get(&window_id)
                .and_then(|w| w.guests.get(&guest_id))
                .map(|g| g.webview.clone())
        };
        if let Some(webview) = webview {
            let script = format!(
                "(function(){{try{{if(window.__sgReceive)window.__sgReceive({}, {});}}catch(e){{}}}})();",
                js_string(channel),
                js_json(payload)
            );
            eval_ignore(&webview, &script);
        }
    }

    pub fn push_guest_state(&self, window_id: u32, guest_id: u64) {
        let (url, title, back, fwd, loading) = {
            let windows = self.windows.borrow();
            match windows.get(&window_id).and_then(|w| w.guests.get(&guest_id)) {
                Some(g) => (
                    g.url.clone(),
                    g.title.clone(),
                    g.can_go_back,
                    g.can_go_forward,
                    g.loading,
                ),
                None => return,
            }
        };
        self.emit_guest_event(
            window_id,
            guest_id,
            "state",
            json!({
                "url": url,
                "title": title,
                "canGoBack": back,
                "canGoForward": fwd,
                "loading": loading
            }),
        );
    }

    pub fn refresh_guest_nav(&self, window_id: u32, guest_id: u64) {
        let webview = {
            let windows = self.windows.borrow();
            windows
                .get(&window_id)
                .and_then(|w| w.guests.get(&guest_id))
                .map(|g| g.webview.clone())
        };
        if let Some(webview) = webview {
            let back = webview.can_go_back();
            let fwd = webview.can_go_forward();
            let mut windows = self.windows.borrow_mut();
            if let Some(guest) = windows.get_mut(&window_id).and_then(|w| w.guests.get_mut(&guest_id)) {
                guest.can_go_back = back;
                guest.can_go_forward = fwd;
            }
        }
        self.push_guest_state(window_id, guest_id);
    }

    /* ---------------------------------------------------------------------- */
    /* Private data helpers                                                    */
    /* ---------------------------------------------------------------------- */

    pub fn get_private_privacy(&self, window_id: u32) -> Value {
        let mut map = self.private_privacy.borrow_mut();
        map.entry(window_id).or_insert_with(fresh_privacy).clone()
    }

    pub fn get_private_downloads(&self, window_id: u32) -> Vec<Value> {
        let map = self.private_downloads.borrow();
        map.get(&window_id).cloned().unwrap_or_default()
    }

    pub fn downloads_for_window(&self, window_id: u32) -> Vec<Value> {
        let (profile_id, is_private) = {
            let windows = self.windows.borrow();
            match windows.get(&window_id) {
                Some(w) => (w.profile_id.clone(), w.is_private),
                None => return vec![],
            }
        };
        if is_private {
            self.get_private_downloads(window_id)
        } else {
            self.profile_data(Some(&profile_id))
                .get("downloads")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
        }
    }

    pub fn broadcast_downloads(&self, profile_id: &str, only_window_id: Option<u32>) {
        let targets: Vec<(u32, bool)> = self
            .windows
            .borrow()
            .iter()
            .filter(|(id, w)| {
                if let Some(only) = only_window_id {
                    **id == only
                } else {
                    w.profile_id == profile_id
                }
            })
            .map(|(id, w)| (*id, w.is_private))
            .collect();
        for (wid, is_private) in targets {
            let downloads = if is_private {
                self.get_private_downloads(wid)
            } else {
                self.profile_data(Some(profile_id))
                    .get("downloads")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default()
            };
            self.send_shell_event(
                wid,
                "downloads:changed",
                &json!({"profileId": profile_id, "downloads": downloads}),
            );
        }
    }

    /* ---------------------------------------------------------------------- */
    /* Sessions                                                               */
    /* ---------------------------------------------------------------------- */

    pub fn ensure_session(&self, partition: &str) -> webkit::NetworkSession {
        if let Some(session) = self.sessions.borrow().get(partition) {
            return session.clone();
        }
        let session = if partition.starts_with("private-") {
            webkit::NetworkSession::new_ephemeral()
        } else {
            let profile = partition
                .strip_prefix("persist:serengeti-")
                .unwrap_or("personal");
            let data_dir = self.config_dir.join("Partitions").join(profile);
            let cache_dir = self.cache_dir.join("Partitions").join(profile);
            let _ = std::fs::create_dir_all(&data_dir);
            let _ = std::fs::create_dir_all(&cache_dir);
            let session = webkit::NetworkSession::new(
                Some(&data_dir.to_string_lossy()),
                Some(&cache_dir.to_string_lossy()),
            );
            if let Some(cm) = session.cookie_manager() {
                let cookie_file = data_dir.join("cookies.sqlite");
                cm.set_persistent_storage(
                    &cookie_file.to_string_lossy(),
                    webkit::CookiePersistentStorage::Sqlite,
                );
            }
            session
        };
        session.set_itp_enabled(true);
        let state = CURRENT_STATE.with(|s| s.borrow().clone());
        if let Some(state) = state {
            let partition_owned = partition.to_string();
            session.connect_download_started(move |_session, download| {
                state.on_download_started(&partition_owned, download);
            });
        }
        self.sessions
            .borrow_mut()
            .insert(partition.to_string(), session.clone());
        session
    }

    pub fn partition_for(&self, profile_id: &str, is_private: bool, window_id: u32) -> String {
        if is_private {
            let rand = (defaults::now_ms() as u64 ^ (window_id as u64) << 16) % 36_u64.pow(6);
            format!("private-{}-{}", window_id, crate::core::uid("w").chars().rev().take(6).collect::<String>())
                + &format!("{}", rand % 10)
        } else {
            let safe: String = profile_id
                .to_lowercase()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            format!("persist:serengeti-{}", if safe.is_empty() { "personal".to_string() } else { safe })
        }
    }

    pub fn clear_session_data(&self, partition: &str, storages: bool) {
        let session = self.ensure_session(partition);
        if let Some(manager) = session.website_data_manager() {
            let types = if storages {
                webkit::WebsiteDataTypes::ALL
            } else {
                webkit::WebsiteDataTypes::COOKIES
                    | webkit::WebsiteDataTypes::MEMORY_CACHE
                    | webkit::WebsiteDataTypes::DISK_CACHE
            };
            manager.clear(types, glib::TimeSpan::from_microseconds(i64::MAX), None::<&gio::Cancellable>, |_res| {});
        }
    }

    /* ---------------------------------------------------------------------- */
    /* Privacy accounting                                                      */
    /* ---------------------------------------------------------------------- */

    pub fn schedule_privacy_broadcast(&self, profile_id: &str, is_private: bool, window_id: u32) {
        let key = if is_private {
            format!("w{}", window_id)
        } else {
            format!("p{}", profile_id)
        };
        if self.privacy_timers.borrow().contains(&key) {
            return;
        }
        self.privacy_timers.borrow_mut().insert(key.clone());
        let state = CURRENT_STATE.with(|s| s.borrow().clone());
        if let Some(state) = state {
            let profile_owned = profile_id.to_string();
            glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
                state.privacy_timers.borrow_mut().remove(&key);
                if is_private {
                    let privacy = state.get_private_privacy(window_id);
                    state.send_shell_event(
                        window_id,
                        "privacy:changed",
                        &json!({"profileId": profile_owned, "private": true, "privacy": privacy}),
                    );
                } else {
                    let privacy = state
                        .profile_data(Some(&profile_owned))
                        .get("privacy")
                        .cloned()
                        .unwrap_or_else(fresh_privacy);
                    state.broadcast_to_profile(
                        &profile_owned,
                        "privacy:changed",
                        &json!({"profileId": profile_owned, "private": false, "privacy": privacy}),
                    );
                }
            });
        }
    }

    pub fn handle_tracker_blocked(
        &self,
        window_id: u32,
        guest_id: u64,
        domain: &str,
        page_host: &str,
    ) {
        if domain.is_empty() {
            return;
        }
        let (profile_id, is_private, tab_id) = {
            let windows = self.windows.borrow();
            match windows.get(&window_id) {
                Some(w) => {
                    let tab_id = w
                        .guests
                        .get(&guest_id)
                        .map(|g| g.tab_id.clone())
                        .unwrap_or_default();
                    (w.profile_id.clone(), w.is_private, tab_id)
                }
                None => return,
            }
        };
        let _ = tab_id;
        let company = defaults::tracker_company(domain).unwrap_or(domain);
        let day = core::day_key_local(defaults::now_ms());
        if is_private {
            let mut map = self.private_privacy.borrow_mut();
            let privacy = map.entry(window_id).or_insert_with(fresh_privacy);
            let total = privacy.get("total").and_then(|v| v.as_i64()).unwrap_or(0) + 1;
            privacy["total"] = json!(total);
            for (key, field) in [("byDomain", domain), ("byDay", day.as_str()), ("bySite", page_host)] {
                if field.is_empty() && key == "bySite" {
                    continue;
                }
                if !privacy.get(key).map(|v| v.is_object()).unwrap_or(false) {
                    privacy[key] = json!({});
                }
                let cur = privacy[key].get(field).and_then(|v| v.as_i64()).unwrap_or(0);
                privacy[key][field] = json!(cur + 1);
            }
        } else {
            let mut store = self.store.borrow_mut();
            store.update_profile(Some(&profile_id), |data| {
                if !data.get("privacy").map(|p| p.is_object()).unwrap_or(false) {
                    data["privacy"] = fresh_privacy();
                }
                let privacy = &mut data["privacy"];
                let total = privacy.get("total").and_then(|v| v.as_i64()).unwrap_or(0) + 1;
                privacy["total"] = json!(total);
                for (key, field) in [("byDomain", domain), ("byDay", day.as_str()), ("bySite", page_host)] {
                    if field.is_empty() && key == "bySite" {
                        continue;
                    }
                    if !privacy.get(key).map(|v| v.is_object()).unwrap_or(false) {
                        privacy[key] = json!({});
                    }
                    let cur = privacy[key].get(field).and_then(|v| v.as_i64()).unwrap_or(0);
                    privacy[key][field] = json!(cur + 1);
                }
            });
            self.touch_store();
        }
        let _ = company;
        self.schedule_privacy_broadcast(&profile_id, is_private, window_id);
    }

    /* ---------------------------------------------------------------------- */
    /* Windows                                                                */
    /* ---------------------------------------------------------------------- */

    pub fn create_window(self: &Rc<Self>, is_private: bool, urls: Vec<String>, profile_id: Option<String>, restore_session: Option<bool>) {
        let window_id = self.next_window_id.get();
        self.next_window_id.set(window_id + 1);
        let profile = match profile_id {
            Some(p) if self.store.borrow().has_profile(&p) => p,
            _ => self.active_profile(),
        };
        let partition = self.partition_for(&profile, is_private, window_id);
        let session = self.ensure_session(&partition);
        let should_restore = !is_private
            && restore_session.unwrap_or_else(|| self.windows.borrow().is_empty());

        let title = if is_private {
            "Serengeti — Частный доступ"
        } else {
            "Serengeti"
        };
        let window = gtk::ApplicationWindow::builder()
            .application(&self.app)
            .title(title)
            .default_width(1440)
            .default_height(920)
            .decorated(false)
            .icon_name("com.serengeti.browser")
            .build();
        window.set_size_request(900, 580);
        window.add_css_class("serengeti-window");

        let scene_root = gtk::Overlay::new();
        let overlay = gtk::Overlay::new();
        overlay.set_hexpand(true);
        overlay.set_vexpand(true);
        scene_root.set_child(Some(&overlay));
        let bg = gtk::Box::new(gtk::Orientation::Vertical, 0);
        bg.add_css_class("window-bg");
        bg.set_hexpand(true);
        bg.set_vexpand(true);
        overlay.set_child(Some(&bg));

        let guest_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        guest_box.set_hexpand(true);
        guest_box.set_vexpand(true);
        guest_box.add_css_class("guest-layer");
        overlay.add_overlay(&guest_box);

        // Shell WebView (transparent full-window HTML chrome)
        let shell_ucm = webkit::UserContentManager::new();
        shell_ucm.register_script_message_handler("serengeti", None);
        let state_for_msg = self.clone();
        shell_ucm.connect_script_message_received(Some("serengeti"), move |_ucm, value| {
            if let Some(text) = jsc_to_json_string(value) {
                state_for_msg.on_shell_message(window_id, &text);
            }
        });
        let shell_settings = webkit::Settings::new();
        shell_settings.set_enable_javascript(true);
        shell_settings.set_enable_developer_extras(true);
        shell_settings.set_enable_write_console_messages_to_stdout(true);
        shell_settings.set_allow_file_access_from_file_urls(true);
        shell_settings.set_allow_universal_access_from_file_urls(true);
        let web_context = webkit::WebContext::default();
        let mut shell_builder = webkit::WebView::builder()
            .user_content_manager(&shell_ucm)
            .settings(&shell_settings);
        if let Some(ctx) = web_context.as_ref() {
            shell_builder = shell_builder.web_context(ctx);
        }
        let shell = shell_builder.build();
        shell.set_hexpand(true);
        shell.set_vexpand(true);
        shell.set_background_color(&gdk::RGBA::new(0.0, 0.0, 0.0, 0.0));
        overlay.add_overlay(&shell);

        // GPU-blurred backdrop for menus: captures the complete base scene
        // (page + browser chrome), then blurs it under each menu rectangle.
        let menu_frost = crate::scene::MenuFrost::new();
        menu_frost.set_base(&overlay);
        scene_root.add_overlay(&menu_frost);

        // Visual-only overlay WebView that paints the mirrored menu markup
        // above the GSK-blurred scene. Input and state stay in the shell.
        let ov_settings = webkit::Settings::new();
        ov_settings.set_enable_javascript(true);
        ov_settings.set_allow_file_access_from_file_urls(true);
        ov_settings.set_allow_universal_access_from_file_urls(true);
        let mut ov_builder = webkit::WebView::builder().settings(&ov_settings);
        if let Some(ctx) = web_context.as_ref() {
            ov_builder = ov_builder.web_context(ctx);
        }
        let overlay_view = ov_builder.build();
        overlay_view.set_hexpand(true);
        overlay_view.set_vexpand(true);
        overlay_view.set_can_target(false);
        overlay_view.set_can_focus(false);
        overlay_view.set_focusable(false);
        overlay_view.set_background_color(&gdk::RGBA::new(0.0, 0.0, 0.0, 0.0));
        scene_root.add_overlay(&overlay_view);

        window.set_child(Some(&scene_root));

        // Event routing: pointer telemetry on the root scene (capture phase).
        let motion = gtk::EventControllerMotion::new();
        motion.set_propagation_phase(gtk::PropagationPhase::Capture);
        let state_motion = self.clone();
        motion.connect_motion(move |_c, x, y| {
            state_motion.on_pointer_motion(window_id, x, y);
        });
        scene_root.add_controller(motion);

        let state_shell = self.clone();
        shell.connect_decide_policy(move |_wv, decision, decision_type| {
            if decision_type == webkit::PolicyDecisionType::NavigationAction {
                if let Some(nav) = decision.downcast_ref::<webkit::NavigationPolicyDecision>() {
                    if let Some(action) = nav.navigation_action() {
                        if let Some(req) = action.request() {
                            let uri = req.uri().map(|s| s.to_string()).unwrap_or_default();
                            if uri.starts_with("serengeti://shell/") {
                                decision.use_();
                                return true;
                            }
                            let _ = state_shell;
                            decision.ignore();
                            return true;
                        }
                    }
                }
            }
            false
        });
        let state_shell_ctx = self.clone();
        shell.connect_context_menu(move |_wv, _menu, _hit| {
            let _ = &state_shell_ctx;
            true
        });
        let state_shell_create = self.clone();
        shell.connect_create(move |_wv, _action| {
            let _ = &state_shell_create;
            None
        });

        let state_load = self.clone();
        shell.connect_load_changed(move |_wv, event| {
            if event == webkit::LoadEvent::Finished {
                state_load.shell_bridge_ready.borrow_mut().insert(window_id);
                state_load.flush_store();
                state_load.sync_native_glass_notice(window_id, true);
                state_load.kick_backdrop(window_id);
            }
        });
        let state_ov_load = self.clone();
        overlay_view.connect_load_changed(move |_wv, event| {
            if event == webkit::LoadEvent::Finished {
                state_ov_load.on_overlay_ready(window_id);
            }
        });

        let state_state = self.clone();
        window.connect_maximized_notify(move |_w| {
            state_state.on_window_state_changed(window_id);
        });
        let state_fs = self.clone();
        window.connect_fullscreened_notify(move |_w| {
            state_fs.on_window_state_changed(window_id);
        });
        let state_close = self.clone();
        window.connect_close_request(move |_w| {
            state_close.on_window_close(window_id);
            glib::Propagation::Proceed
        });

        let layout = LayoutInfo::default();
        let private_privacy = get_or_create_private_privacy(self, window_id, is_private);

        let win_state = WindowState {
            window: window.clone(),
            shell: shell.clone(),
            overlay: overlay_view.clone(),
            menu_frost,
            overlay_ready: false,
            menu_payload: None,
            menu_mirror_active: false,
            bg,
            guest_box,
            guests: HashMap::new(),
            active_guest_id: None,
            layout,
            profile_id: profile,
            is_private,
            partition: partition.clone(),
            initial_urls: urls,
            restore_session: should_restore,
            private_privacy,
            private_downloads: Vec::new(),
            shell_devtools_open: false,
            last_pointer: (0.0, 0.0),
            shell_target: true,
            shell_activated: false,
            backdrop_in_flight: false,
            backdrop_pending: false,
            backdrop_retry_scheduled: false,
            backdrop_seq: 0,
            backdrop_sent_seq: 0,
            backdrop_solid_key: String::new(),
            backdrop_last_ms: 0,
            scroll_y: 0.0,
            native_glass_notified: false,
        };
        self.windows.borrow_mut().insert(window_id, win_state);
        if let Some(inspector) = shell.inspector() {
            let state_shell_inspector = self.clone();
            inspector.connect_closed(move |_| {
                state_shell_inspector.set_shell_devtools_open(window_id, false);
            });
        }
        let _ = session;
        let url = if is_private {
            "serengeti://shell/index.html?private=1"
        } else {
            "serengeti://shell/index.html"
        };
        shell.load_uri(url);
        overlay_view.load_uri("serengeti://shell/overlay.html");
        window.present();
        self.apply_window_layout(window_id);
        self.update_shell_target(window_id);
    }

    pub fn on_overlay_ready(&self, window_id: u32) {
        {
            let mut windows = self.windows.borrow_mut();
            if let Some(win) = windows.get_mut(&window_id) {
                win.overlay_ready = true;
            } else {
                return;
            }
        }
        self.push_overlay_payload(window_id);
    }

    pub fn push_overlay_payload(&self, window_id: u32) {
        let (overlay, payload) = {
            let windows = self.windows.borrow();
            let Some(win) = windows.get(&window_id) else { return };
            if !win.overlay_ready {
                return;
            }
            (win.overlay.clone(), win.menu_payload.clone())
        };
        let Some(payload) = payload else { return };
        let script = format!(
            "(function(){{try{{if(window.__sgOverlayUpdate)window.__sgOverlayUpdate({});}}catch(e){{console.error(e);}}}})();",
            js_json(&payload)
        );
        eval_ignore(&overlay, &script);
    }

    pub fn update_menu_mirror(&self, window_id: u32, payload: &Value) {
        let rects: Vec<crate::scene::MenuGlassRect> = payload
            .get("rects")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|r| {
                        let x = r.get("x")?.as_f64()?;
                        let y = r.get("y")?.as_f64()?;
                        let w = r.get("w")?.as_f64()?;
                        let h = r.get("h")?.as_f64()?;
                        let radius = r.get("r").and_then(|v| v.as_f64()).unwrap_or(11.0);
                        let blur = r.get("blur").and_then(|v| v.as_f64()).unwrap_or(34.0);
                        Some(crate::scene::MenuGlassRect { x, y, w, h, radius, blur })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let hidden = payload.get("hidden").and_then(|v| v.as_bool()).unwrap_or(true);
        let has_html = payload
            .get("html")
            .and_then(|v| v.as_str())
            .map(|s| !s.is_empty())
            .unwrap_or(false);
        let active = !hidden && has_html && !rects.is_empty();

        let became_active = {
            let mut windows = self.windows.borrow_mut();
            let Some(win) = windows.get_mut(&window_id) else { return };
            let prev_active = win.menu_mirror_active;
            win.menu_mirror_active = active;
            win.menu_payload = Some(payload.clone());
            win.menu_frost.set_rects(rects);
            prev_active != active
        };
        if became_active {
            self.send_shell_event(window_id, "shell:menu-overlay", &json!({ "active": active }));
        }
        self.push_overlay_payload(window_id);
    }

    pub fn on_window_close(&self, window_id: u32) {
        self.flush_store();
        let removed = self.windows.borrow_mut().remove(&window_id);
        self.private_privacy.borrow_mut().remove(&window_id);
        self.private_downloads.borrow_mut().remove(&window_id);
        self.pending_permissions
            .borrow_mut()
            .retain(|_, p| p.window_id != window_id);
        drop(removed);
        if self.windows.borrow().is_empty() {
            self.app.quit();
        }
    }

    pub fn on_window_state_changed(&self, window_id: u32) {
        let (maximized, fullscreen, shell) = {
            let windows = self.windows.borrow();
            match windows.get(&window_id) {
                Some(w) => (
                    w.window.is_maximized(),
                    w.window.is_fullscreen(),
                    w.shell.clone(),
                ),
                None => return,
            }
        };
        let payload = json!({"maximized": maximized, "fullScreen": fullscreen});
        let script = format!(
            "window.__sgEmit && window.__sgEmit(\"window:state\", {});",
            js_json(&payload)
        );
        eval_ignore(&shell, &script);
        self.apply_window_layout(window_id);
        self.update_shell_target(window_id);
    }

    pub fn apply_window_layout(&self, window_id: u32) {
        let settings = self.settings();
        let dark = self.dark_mode();
        let mut windows = self.windows.borrow_mut();
        let Some(win) = windows.get_mut(&window_id) else { return };
        let maximized = win.window.is_maximized() || win.window.is_fullscreen() ||
            win.layout.maximized || win.layout.full_screen;
        let frame = if maximized { 0 } else { 10 };

        // Choose active guest from activeTabId.
        let mut active_id = win.active_guest_id;
        if let Some(tab_id) = win.layout.active_tab_id.as_ref() {
            if let Some((gid, _)) = win.guests.iter().find(|(_, g)| &g.tab_id == tab_id) {
                active_id = Some(*gid);
            }
        }
        if active_id.map(|id| !win.guests.contains_key(&id)).unwrap_or(false) {
            active_id = None;
        }
        if active_id.is_none() && !win.guests.is_empty() && win.layout.active_tab_id.is_none() {
            active_id = win.guests.keys().next().cloned();
        }
        win.active_guest_id = active_id;
        win.layout.native_glass = active_id
            .and_then(|gid| win.guests.get(&gid))
            .map(|g| g.native_glass)
            .unwrap_or(false);

        let left_offset = if win.layout.sidebar_open { 308 } else { 0 };
        let left = frame + left_offset;
        let right = frame;
        let bottom = frame;
        let top = if win.layout.full_bleed {
            frame
        } else {
            frame + win.layout.chrome_bottom.round() as i32
        };

        for (gid, guest) in win.guests.iter() {
            let is_active = active_id == Some(*gid);
            guest.wrapper.set_visible(is_active);
            if is_active {
                guest.wrapper.set_margin_top(top);
                guest.wrapper.set_margin_start(left);
                guest.wrapper.set_margin_end(right);
                guest.wrapper.set_margin_bottom(bottom);
                let classes: Vec<&str> = if win.layout.full_bleed {
                    if maximized { vec!["guest-frame", "fullbleed", "maximized"] } else { vec!["guest-frame", "fullbleed"] }
                } else if maximized {
                    vec!["guest-frame", "below-chrome", "maximized"]
                } else {
                    vec!["guest-frame", "below-chrome"]
                };
                guest.wrapper.set_css_classes(&classes);
            }
        }

        // Background layer: fills the window frame area behind native pages.
        win.bg.set_margin_top(frame);
        win.bg.set_margin_start(frame);
        win.bg.set_margin_end(frame);
        win.bg.set_margin_bottom(frame);
        let mut bg_classes = vec!["window-bg"];
        bg_classes.push(if dark { "dark" } else { "light" });
        if win.is_private {
            bg_classes.push("private");
        }
        if maximized {
            bg_classes.push("maximized");
        }
        win.bg.set_css_classes(&bg_classes);
        let _ = settings;
        drop(windows);
        self.sync_native_glass_notice(window_id, false);
        self.kick_backdrop(window_id);
    }

    pub fn on_pointer_motion(&self, window_id: u32, x: f64, y: f64) {
        if std::env::var_os("SERENGETI_DEBUG").is_some() { eprintln!("[dbg] motion window={} x={:.0} y={:.0}", window_id, x, y); }
        {
            let mut windows = self.windows.borrow_mut();
            if let Some(win) = windows.get_mut(&window_id) {
                win.last_pointer = (x, y);
            } else {
                return;
            }
        }
        self.update_shell_target(window_id);
    }

    pub fn on_pointer_press(&self, window_id: u32) {
        self.update_shell_target(window_id);
    }

    pub fn update_shell_target(&self, window_id: u32) {
        let (interactive, previous, shell) = {
            let mut windows = self.windows.borrow_mut();
            let Some(win) = windows.get_mut(&window_id) else { return };
            let (px, py) = win.last_pointer;
            let maximized = win.window.is_maximized() || win.window.is_fullscreen() ||
                win.layout.maximized || win.layout.full_screen;
            let frame = if maximized { 0.0 } else { 10.0 };
            let mut interactive = false;
            if win.layout.capture_all {
                interactive = true;
            } else if win.layout.fullscreen_idle {
                interactive = py <= 10.0;
            } else {
                if py <= frame + win.layout.chrome_bottom + 2.0 {
                    interactive = true;
                }
                if !interactive && win.layout.sidebar_open && px <= frame + 8.0 + 292.0 + 4.0 {
                    interactive = true;
                }
                if !interactive {
                    if let Some(r) = win.layout.find_bar.as_ref() {
                        if px >= r.x - 6.0 && px <= r.x + r.w + 6.0 && py >= r.y - 6.0 && py <= r.y + r.h + 6.0 {
                            interactive = true;
                        }
                    }
                }
                if !interactive && py <= frame + 8.0 {
                    interactive = true;
                }
            }
            let previous = win.shell_target;
            if previous != interactive {
                if std::env::var_os("SERENGETI_DEBUG").is_some() { eprintln!("[dbg] shell_target window={} {} -> {} (pointer {:.0},{:.0}, chrome {:.1}, capture {})", window_id, previous, interactive, px, py, win.layout.chrome_bottom, win.layout.capture_all); }
                win.shell_target = interactive;
                win.shell.set_can_target(interactive);
            }
            (interactive, previous, win.shell.clone())
        };
        if interactive && !previous {
            let (x, y) = {
                let windows = self.windows.borrow();
                windows.get(&window_id).map(|w| w.last_pointer).unwrap_or((0.0, 0.0))
            };
            let script = format!(
                "try{{window.dispatchEvent(new MouseEvent('mousemove',{{clientX:{},clientY:{},bubbles:true}}));}}catch(e){{}}",
                x, y
            );
            eval_ignore(&shell, &script);
        }
        if interactive {
            // If a shell overlay/input is active, keep keyboard focus on the shell.
            let want_focus = {
                let windows = self.windows.borrow();
                windows
                    .get(&window_id)
                    .map(|w| w.layout.capture_all || w.layout.find_bar.is_some())
                    .unwrap_or(false)
            };
            if want_focus {
                shell.grab_focus();
            }
        }
    }

    pub fn focus_shell(&self, window_id: u32) {
        let (shell, was_target) = {
            let mut windows = self.windows.borrow_mut();
            let Some(win) = windows.get_mut(&window_id) else { return };
            let was = win.shell_target;
            win.shell_target = true;
            win.shell.set_can_target(true);
            (win.shell.clone(), was)
        };
        shell.grab_focus();
        let _ = was_target;
    }

    pub fn focus_guest(&self, window_id: u32, guest_id: u64) {
        let webview = {
            let windows = self.windows.borrow();
            windows
                .get(&window_id)
                .and_then(|w| w.guests.get(&guest_id))
                .map(|g| g.webview.clone())
        };
        if let Some(webview) = webview {
            webview.grab_focus();
        }
    }

    /* ---------------------------------------------------------------------- */
    /* Guest lifecycle                                                         */
    /* ---------------------------------------------------------------------- */

    pub fn create_guest(self: &Rc<Self>, window_id: u32, args: &Value) {
        let guest_id = args.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
        if guest_id == 0 {
            return;
        }
        let tab_id = args.get("tabId").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let is_internal = args
            .get("internal")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
            || is_internal_url(&url);

        let (profile_id, is_private, partition, guest_box, window) = {
            let windows = self.windows.borrow();
            let Some(win) = windows.get(&window_id) else { return };
            (
                win.profile_id.clone(),
                win.is_private,
                win.partition.clone(),
                win.guest_box.clone(),
                win.window.clone(),
            )
        };
        let _ = window;
        let session = self.ensure_session(&partition);

        let ucm = webkit::UserContentManager::new();
        ucm.register_script_message_handler("sgGuest", None);
        let state_msg = self.clone();
        ucm.connect_script_message_received(Some("sgGuest"), move |_ucm, value| {
            if let Some(text) = jsc_to_json_string(value) {
                state_msg.on_guest_message(window_id, guest_id, &text);
            }
        });
        let script = webkit::UserScript::new(
            &self.guest_script,
            webkit::UserContentInjectedFrames::TopFrame,
            webkit::UserScriptInjectionTime::Start,
            &[],
            &[],
        );
        ucm.add_script(&script);
        self.filter_managers.borrow_mut().push(ucm.clone());
        if self.settings().get("blockTrackers").and_then(|v| v.as_bool()).unwrap_or(true) {
            if let Some(filter) = self.tracker_filter.borrow().as_ref() {
                ucm.add_filter(filter);
            }
        }

        let settings = webkit::Settings::new();
        let ua = desired_user_agent(&url);
        settings.set_user_agent(Some(ua.as_str()));
        settings.set_enable_javascript(true);
        settings.set_enable_developer_extras(true);
        settings.set_enable_fullscreen(true);
        settings.set_enable_media(true);
        settings.set_enable_media_stream(true);
        settings.set_enable_media_capabilities(true);
        settings.set_enable_mediasource(true);
        settings.set_enable_webaudio(true);
        settings.set_enable_webgl(true);
        settings.set_enable_encrypted_media(true);
        settings.set_enable_webrtc(true);
        settings.set_enable_back_forward_navigation_gestures(true);
        settings.set_media_playback_requires_user_gesture(true);
        settings.set_allow_file_access_from_file_urls(true);
        settings.set_allow_universal_access_from_file_urls(true);
        settings.set_enable_write_console_messages_to_stdout(false);

        let web_context = webkit::WebContext::default();
        let mut builder = webkit::WebView::builder()
            .network_session(&session)
            .user_content_manager(&ucm)
            .settings(&settings);
        if let Some(ctx) = web_context.as_ref() {
            builder = builder.web_context(ctx);
        }
        let webview = builder.build();
        if is_internal {
            webview.set_background_color(&gdk::RGBA::new(0.0, 0.0, 0.0, 0.0));
        }
        webview.set_hexpand(true);
        webview.set_vexpand(true);
        webview.set_zoom_level(1.0);

        let wrapper = gtk::Box::new(gtk::Orientation::Vertical, 0);
        wrapper.set_hexpand(true);
        wrapper.set_vexpand(true);
        wrapper.set_overflow(gtk::Overflow::Hidden);
        wrapper.set_css_classes(&["guest-frame"]);
        wrapper.append(&webview);
        wrapper.set_visible(false);
        guest_box.append(&wrapper);

        let guest = Guest {
            id: guest_id,
            tab_id,
            webview: webview.clone(),
            wrapper,
            user_content_manager: ucm,
            url: url.clone(),
            title: String::new(),
            can_go_back: false,
            can_go_forward: false,
            loading: false,
            internal: is_internal,
            error_url: String::new(),
            find_text: String::new(),
            find_matches: 0,
            find_active: 0,
            find_forward: true,
            dom_ready_emitted: false,
            internal_data_url: is_internal_url(&url),
            last_pointer: (0.0, 0.0),
            suspended: false,
            native_glass: false,
            inspector_open: false,
        };
        {
            let mut windows = self.windows.borrow_mut();
            if let Some(win) = windows.get_mut(&window_id) {
                win.guests.insert(guest_id, guest);
            } else {
                return;
            }
        }
        let _ = (profile_id, is_private);

        // Signals
        if let Some(inspector) = webview.inspector() {
            let state_inspector = self.clone();
            inspector.connect_closed(move |_| {
                state_inspector.set_guest_inspector_open(window_id, guest_id, false);
            });
        }
        let state_load = self.clone();
        webview.connect_load_changed(move |_wv, event| {
            state_load.on_guest_load_changed(window_id, guest_id, event);
        });
        let state_fail = self.clone();
        webview.connect_load_failed(move |_wv, event, failing_uri, error| {
            state_fail.on_guest_load_failed(window_id, guest_id, event, failing_uri, error)
        });
        let state_policy = self.clone();
        webview.connect_decide_policy(move |_wv, decision, decision_type| {
            state_policy.on_guest_decide_policy(window_id, guest_id, decision, decision_type)
        });
        let state_create = self.clone();
        webview.connect_create(move |_wv, _action| {
            let _ = &state_create;
            None
        });
        let state_ctx = self.clone();
        webview.connect_context_menu(move |_wv, _menu, hit| {
            state_ctx.on_guest_context_menu(window_id, guest_id, hit);
            true
        });
        let motion_guest = gtk::EventControllerMotion::new();
        let state_motion_guest = self.clone();
        motion_guest.connect_motion(move |_c, x, y| {
            let mut windows = state_motion_guest.windows.borrow_mut();
            if let Some(g) = windows.get_mut(&window_id).and_then(|w| w.guests.get_mut(&guest_id)) {
                g.last_pointer = (x, y);
            }
        });
        webview.add_controller(motion_guest);
        let state_perm = self.clone();
        webview.connect_permission_request(move |_wv, request| {
            state_perm.on_guest_permission_request(window_id, guest_id, request)
        });
        let state_query = self.clone();
        webview.connect_query_permission_state(move |_wv, query| {
            state_query.on_guest_query_permission_state(window_id, guest_id, query)
        });
        let state_fs = self.clone();
        webview.connect_enter_fullscreen(move |_wv| {
            state_fs.emit_guest_event(window_id, guest_id, "enter-html-full-screen", json!({}));
            true
        });
        let state_fs_leave = self.clone();
        webview.connect_leave_fullscreen(move |_wv| {
            state_fs_leave.emit_guest_event(window_id, guest_id, "leave-html-full-screen", json!({}));
            true
        });
        let state_crash = self.clone();
        webview.connect_web_process_terminated(move |_wv, _reason| {
            let suspended = {
                let windows = state_crash.windows.borrow();
                windows
                    .get(&window_id)
                    .and_then(|w| w.guests.get(&guest_id))
                    .map(|g| g.suspended)
                    .unwrap_or(false)
            };
            if !suspended {
                state_crash.emit_guest_event(window_id, guest_id, "crashed", json!({}));
            }
        });
        let state_uri = self.clone();
        webview.connect_uri_notify(move |_wv| {
            state_uri.on_guest_uri_changed(window_id, guest_id);
        });
        let state_title = self.clone();
        webview.connect_title_notify(move |_wv| {
            state_title.on_guest_title_changed(window_id, guest_id);
        });
        let state_find_count = self.clone();
        let state_find_found = self.clone();
        let state_find_failed = self.clone();
        webview.find_controller().map(|fc| {
            fc.connect_counted_matches(move |_fc, count| {
                state_find_count.on_guest_find_counted(window_id, guest_id, count);
            });
            fc.connect_found_text(move |_fc, match_count| {
                state_find_found.on_guest_find_found(window_id, guest_id, match_count);
            });
            fc.connect_failed_to_find_text(move |_fc| {
                state_find_failed.on_guest_find_failed(window_id, guest_id);
            });
        });

        if !url.is_empty() {
            webview.load_uri(&url);
        }
        self.apply_window_layout(window_id);
    }

    pub fn suspend_guest(&self, window_id: u32, guest_id: u64) {
        let webview = {
            let mut windows = self.windows.borrow_mut();
            match windows.get_mut(&window_id).and_then(|w| w.guests.get_mut(&guest_id)) {
                Some(g) => {
                    if g.suspended {
                        return;
                    }
                    g.suspended = true;
                    g.loading = false;
                    Some(g.webview.clone())
                }
                None => None,
            }
        };
        if let Some(webview) = webview {
            webview.terminate_web_process();
        }
    }

    pub fn destroy_guest(&self, window_id: u32, guest_id: u64) {
        self.find_state.borrow_mut().remove(&(window_id, guest_id));
        let removed = {
            let mut windows = self.windows.borrow_mut();
            let Some(win) = windows.get_mut(&window_id) else { return };
            let guest = win.guests.remove(&guest_id);
            if win.active_guest_id == Some(guest_id) {
                win.active_guest_id = None;
            }
            guest
        };
        if let Some(guest) = removed {
            if let Some(parent) = guest.wrapper.parent() {
                if let Ok(box_parent) = parent.downcast::<gtk::Box>() {
                    box_parent.remove(&guest.wrapper);
                }
            }
            guest.wrapper.set_visible(false);
        }
        self.apply_window_layout(window_id);
    }

    pub fn destroy_window_guests(&self, window_id: u32) {
        let wrappers: Vec<gtk::Box> = {
            let mut windows = self.windows.borrow_mut();
            let Some(win) = windows.get_mut(&window_id) else { return };
            win.guests.clear();
            win.active_guest_id = None;
            let mut out = Vec::new();
            let mut child = win.guest_box.first_child();
            while let Some(w) = child {
                if let Ok(b) = w.clone().downcast::<gtk::Box>() {
                    out.push(b);
                }
                child = w.next_sibling();
            }
            out
        };
        for wrapper in wrappers {
            wrapper.set_visible(false);
            if let Some(parent) = wrapper.parent() {
                if let Ok(box_parent) = parent.downcast::<gtk::Box>() {
                    box_parent.remove(&wrapper);
                }
            }
        }
    }

    pub fn guest_webview(&self, window_id: u32, guest_id: u64) -> Option<webkit::WebView> {
        let windows = self.windows.borrow();
        windows.get(&window_id).and_then(|w| w.guests.get(&guest_id)).map(|g| g.webview.clone())
    }

    pub fn apply_guest_user_agent(&self, window_id: u32, guest_id: u64, url: &str) {
        let ua = desired_user_agent(url);
        if let Some(webview) = self.guest_webview(window_id, guest_id) {
            if let Some(settings) = webkit::prelude::WebViewExt::settings(&webview) {
                settings.set_user_agent(Some(ua.as_str()));
            }
        }
    }

    pub fn on_guest_load_changed(&self, window_id: u32, guest_id: u64, event: webkit::LoadEvent) {
        let (url, title) = {
            let windows = self.windows.borrow();
            match windows.get(&window_id).and_then(|w| w.guests.get(&guest_id)) {
                Some(g) => (
                    g.webview.uri().map(|s| s.to_string()).unwrap_or_else(|| g.url.clone()),
                    g.webview.title().map(|s| s.to_string()).unwrap_or_default(),
                ),
                None => return,
            }
        };
        match event {
            webkit::LoadEvent::Started => {
                {
                    let mut windows = self.windows.borrow_mut();
                    if let Some(g) = windows.get_mut(&window_id).and_then(|w| w.guests.get_mut(&guest_id)) {
                        g.loading = true;
                        g.dom_ready_emitted = false;
                        if !url.is_empty() && !url.starts_with("about:") {
                            g.url = url.clone();
                        }
                    }
                }
                self.emit_guest_event(window_id, guest_id, "did-start-loading", json!({}));
                self.emit_guest_event(
                    window_id,
                    guest_id,
                    "did-start-navigation",
                    json!({"url": url, "isMainFrame": true}),
                );
                self.push_guest_state(window_id, guest_id);
            }
            webkit::LoadEvent::Redirected => {
                if !url.is_empty() {
                    let mut windows = self.windows.borrow_mut();
                    if let Some(g) = windows.get_mut(&window_id).and_then(|w| w.guests.get_mut(&guest_id)) {
                        g.url = url.clone();
                    }
                }
                self.emit_guest_event(
                    window_id,
                    guest_id,
                    "did-start-navigation",
                    json!({"url": url, "isMainFrame": true}),
                );
                self.push_guest_state(window_id, guest_id);
            }
            webkit::LoadEvent::Committed => {
                self.apply_guest_user_agent(window_id, guest_id, &url);
                let internal_now = is_internal_url(&url);
                {
                    let mut windows = self.windows.borrow_mut();
                    if let Some(g) = windows.get_mut(&window_id).and_then(|w| w.guests.get_mut(&guest_id)) {
                        if !url.is_empty() && !url.starts_with("about:") {
                            g.url = url.clone();
                        }
                        g.loading = true;
                        g.internal = internal_now || is_internal_file_url(&url);
                        g.internal_data_url = internal_now;
                    }
                }
                self.emit_guest_event(
                    window_id,
                    guest_id,
                    "did-navigate",
                    json!({"url": url}),
                );
                self.push_guest_state(window_id, guest_id);
            }
            webkit::LoadEvent::Finished => {
                {
                    let mut windows = self.windows.borrow_mut();
                    if let Some(g) = windows.get_mut(&window_id).and_then(|w| w.guests.get_mut(&guest_id)) {
                        g.loading = false;
                        if !url.is_empty() && !url.starts_with("about:") {
                            g.url = url.clone();
                        }
                        if !title.is_empty() {
                            g.title = title.clone();
                        }
                        g.can_go_back = g.webview.can_go_back();
                        g.can_go_forward = g.webview.can_go_forward();
                    }
                }
                self.refresh_guest_nav(window_id, guest_id);
                self.emit_guest_event(window_id, guest_id, "did-stop-loading", json!({}));
                self.emit_guest_event(window_id, guest_id, "did-finish-load", json!({}));
                if !title.is_empty() {
                    self.emit_guest_event(
                        window_id,
                        guest_id,
                        "page-title-updated",
                        json!({"title": title}),
                    );
                }
                self.kick_backdrop(window_id);
            }
            _ => {}
        }
    }

    pub fn on_guest_uri_changed(&self, window_id: u32, guest_id: u64) {
        let (uri, loading, old_url) = {
            let windows = self.windows.borrow();
            match windows.get(&window_id).and_then(|w| w.guests.get(&guest_id)) {
                Some(g) => (
                    g.webview.uri().map(|s| s.to_string()).unwrap_or_default(),
                    g.loading,
                    g.url.clone(),
                ),
                None => return,
            }
        };
        if uri.is_empty() || loading {
            return;
        }
        // Same-document navigation (pushState / hash change)
        if uri != old_url {
            {
                let mut windows = self.windows.borrow_mut();
                if let Some(g) = windows.get_mut(&window_id).and_then(|w| w.guests.get_mut(&guest_id)) {
                    g.url = uri.clone();
                    g.can_go_back = g.webview.can_go_back();
                    g.can_go_forward = g.webview.can_go_forward();
                }
            }
            self.emit_guest_event(
                window_id,
                guest_id,
                "did-navigate-in-page",
                json!({"url": uri, "isMainFrame": true}),
            );
            self.push_guest_state(window_id, guest_id);
        }
    }

    pub fn on_guest_title_changed(&self, window_id: u32, guest_id: u64) {
        let title = {
            let windows = self.windows.borrow();
            windows
                .get(&window_id)
                .and_then(|w| w.guests.get(&guest_id))
                .and_then(|g| g.webview.title())
                .map(|s| s.to_string())
                .unwrap_or_default()
        };
        if title.is_empty() {
            return;
        }
        let changed = {
            let mut windows = self.windows.borrow_mut();
            match windows.get_mut(&window_id).and_then(|w| w.guests.get_mut(&guest_id)) {
                Some(g) => {
                    if g.title != title {
                        g.title = title.clone();
                        true
                    } else {
                        false
                    }
                }
                None => false,
            }
        };
        if changed {
            self.emit_guest_event(
                window_id,
                guest_id,
                "page-title-updated",
                json!({"title": title}),
            );
            self.push_guest_state(window_id, guest_id);
        }
    }

    pub fn on_guest_load_failed(
        &self,
        window_id: u32,
        guest_id: u64,
        event: webkit::LoadEvent,
        failing_uri: &str,
        error: &glib::Error,
    ) -> bool {
        if event != webkit::LoadEvent::Committed && event != webkit::LoadEvent::Started {
            // Keep handling main-frame failures that occur before commit
        }
        let message = error.message().to_string();
        let lower = message.to_lowercase();
        // Cancelled loads / downloads (navigation replaced, frame load interrupted) are not errors.
        if lower.contains("cancelled")
            || lower.contains("canceled")
            || lower.contains("aborted")
            || lower.contains("interrupted")
            || lower.contains("download")
        {
            return false;
        }
        if failing_uri.starts_with("file:") && failing_uri.contains("sg=error") {
            return false;
        }
        let code = map_load_error_code(error, &message);
        let description = message.clone();
        let was_loading = {
            let mut windows = self.windows.borrow_mut();
            match windows.get_mut(&window_id).and_then(|w| w.guests.get_mut(&guest_id)) {
                Some(g) => {
                    let prev = g.loading;
                    g.loading = false;
                    if !failing_uri.is_empty() {
                        g.url = failing_uri.to_string();
                    }
                    prev
                }
                None => false,
            }
        };
        let _ = was_loading;
        self.emit_guest_event(
            window_id,
            guest_id,
            "did-fail-load",
            json!({
                "errorCode": code,
                "errorDescription": description,
                "validatedURL": failing_uri,
                "isMainFrame": true
            }),
        );
        self.push_guest_state(window_id, guest_id);
        true
    }

    pub fn on_guest_decide_policy(
        &self,
        window_id: u32,
        guest_id: u64,
        decision: &webkit::PolicyDecision,
        decision_type: webkit::PolicyDecisionType,
    ) -> bool {
        match decision_type {
            webkit::PolicyDecisionType::NavigationAction => {
                let uri = decision
                    .downcast_ref::<webkit::NavigationPolicyDecision>()
                    .and_then(|d| d.navigation_action())
                    .and_then(|a| a.request())
                    .and_then(|r| r.uri().map(|s| s.to_string()))
                    .unwrap_or_default();
                if uri.is_empty() {
                    return false;
                }
                let lower = uri.to_lowercase();
                if lower.starts_with("http://")
                    || lower.starts_with("https://")
                    || lower.starts_with("file://")
                    || lower.starts_with("about:")
                    || lower.starts_with("data:")
                    || lower.starts_with("blob:")
                    || lower.starts_with("serengeti://")
                {
                    if lower.starts_with("serengeti://") && !lower.starts_with("serengeti://start") && !lower.starts_with("serengeti://error") {
                        decision.ignore();
                        return true;
                    }
                    // YouTube's player breaks seeking with the desktop-platform
                    // User-Agent in WebKitGTK; use a Linux WebKit UA for YouTube
                    // origins. Other sites keep the compatible UA (restored on commit).
                    if is_youtube_url(&uri) {
                        self.apply_guest_user_agent(window_id, guest_id, &uri);
                    }
                    decision.use_();
                    return true;
                }
                if lower.starts_with("mailto:") || lower.starts_with("tel:") {
                    decision.ignore();
                    self.emit_guest_open_url(window_id, guest_id, &uri);
                    return true;
                }
                decision.ignore();
                return true;
            }
            webkit::PolicyDecisionType::NewWindowAction => {
                let uri = decision
                    .downcast_ref::<webkit::NavigationPolicyDecision>()
                    .and_then(|d| d.navigation_action())
                    .and_then(|a| a.request())
                    .and_then(|r| r.uri().map(|s| s.to_string()))
                    .unwrap_or_default();
                decision.ignore();
                if !uri.is_empty() {
                    self.emit_guest_open_url(window_id, guest_id, &uri);
                }
                return true;
            }
            _ => false,
        }
    }

    pub fn emit_guest_open_url(&self, window_id: u32, guest_id: u64, url: &str) {
        let tab_id = {
            let windows = self.windows.borrow();
            windows
                .get(&window_id)
                .and_then(|w| w.guests.get(&guest_id))
                .map(|g| g.tab_id.clone())
                .unwrap_or_default()
        };
        self.send_shell_event(
            window_id,
            "guest:open-url",
            &json!({
                "guestId": guest_id,
                "tabId": tab_id,
                "url": url,
                "disposition": "foreground-tab",
                "background": false
            }),
        );
    }

    pub fn on_guest_context_menu(
        &self,
        window_id: u32,
        guest_id: u64,
        hit: &webkit::HitTestResult,
    ) {
        let (x, y, page_url, tab_id) = {
            let windows = self.windows.borrow();
            match windows.get(&window_id).and_then(|w| w.guests.get(&guest_id)) {
                Some(g) => (g.last_pointer.0, g.last_pointer.1, g.url.clone(), g.tab_id.clone()),
                None => return,
            }
        };
        if std::env::var_os("SERENGETI_DEBUG").is_some() { eprintln!("[dbg] native context-menu triggered window={} guest={} ptr={:.0},{:.0}", window_id, guest_id, x, y); }
        let is_image = hit.context_is_image();
        let is_media = hit.context_is_media();
        let is_editable = hit.context_is_editable();
        let link_url = if hit.context_is_link() {
            hit.link_uri().map(|s| s.to_string()).unwrap_or_default()
        } else {
            String::new()
        };
        let link_text = hit.link_label().map(|s| s.to_string()).unwrap_or_default();
        let src_url = hit.image_uri().map(|s| s.to_string()).unwrap_or_default();
        let media_type = if is_image { "image" } else if is_media { "video" } else { "none" };
        let params = json!({
            "x": x.round() as i64,
            "y": y.round() as i64,
            "linkURL": link_url,
            "linkText": link_text.chars().take(200).collect::<String>(),
            "srcURL": src_url,
            "selectionText": "",
            "isEditable": is_editable,
            "pageURL": page_url,
            "frameURL": page_url,
            "mediaType": media_type,
            "misspelledWord": "",
            "editFlags": {
                "canUndo": true, "canRedo": true, "canCut": is_editable,
                "canCopy": true, "canPaste": is_editable
            }
        });
        let (params, _) = self.adjust_context_params(window_id, guest_id, params);
        self.send_shell_event(
            window_id,
            "guest:context-menu",
            &json!({"guestId": guest_id, "tabId": tab_id, "params": params}),
        );
    }

    /* ---------------------------------------------------------------------- */
    /* Find in page                                                           */
    /* ---------------------------------------------------------------------- */

    pub fn find_in_guest(&self, window_id: u32, guest_id: u64, text: &str, options: &Value) {
        let webview = match self.guest_webview(window_id, guest_id) {
            Some(w) => w,
            None => return,
        };
        let fc = match webview.find_controller() {
            Some(fc) => fc,
            None => return,
        };
        if text.is_empty() {
            fc.search_finish();
            return;
        }
        let forward = options.get("forward").and_then(|v| v.as_bool()).unwrap_or(true);
        let find_next = options.get("findNext").and_then(|v| v.as_bool()).unwrap_or(false);
        let match_case = options.get("matchCase").and_then(|v| v.as_bool()).unwrap_or(false);
        let mut opts = 0u32;
        if match_case {
            opts |= 1; // WEBKIT_FIND_OPTIONS_CASE_SENSITIVE
        }
        if !forward {
            opts |= 4; // WEBKIT_FIND_OPTIONS_BACKWARDS
        }
        let prev_text = self
            .find_state
            .borrow()
            .get(&(window_id, guest_id))
            .map(|s| s.text.clone())
            .unwrap_or_default();
        let same = prev_text == text;
        {
            let mut fs = self.find_state.borrow_mut();
            let entry = fs.entry((window_id, guest_id)).or_default();
            entry.text = text.to_string();
            entry.forward = forward;
            if !same {
                entry.active = 0;
                entry.matches = 0;
            }
            if find_next && same {
                entry.active = if forward { entry.active + 1 } else { entry.active.saturating_sub(1) };
            } else if same && !find_next {
                entry.active = entry.active.max(1);
            } else {
                entry.active = 1;
            }
        }
        if find_next && same {
            if forward {
                fc.search_next();
            } else {
                fc.search_previous();
            }
        } else {
            fc.search(text, opts, 1000);
        }
    }

    pub fn stop_find_in_guest(&self, window_id: u32, guest_id: u64, action: &str) {
        if let Some(webview) = self.guest_webview(window_id, guest_id) {
            if let Some(fc) = webview.find_controller() {
                fc.search_finish();
            }
            if action == "clearSelection" {
                eval_ignore(&webview, "try{window.getSelection().removeAllRanges();}catch(e){}");
            }
        }
        self.find_state.borrow_mut().remove(&(window_id, guest_id));
    }

    pub fn emit_find_result(&self, window_id: u32, guest_id: u64, final_update: bool) {
        let (matches, active, text_empty) = {
            let fs = self.find_state.borrow();
            match fs.get(&(window_id, guest_id)) {
                Some(s) => (s.matches, s.active, s.text.is_empty()),
                None => (0, 0, true),
            }
        };
        if text_empty {
            return;
        }
        let active = if matches > 0 {
            let a = if active == 0 { 1 } else { active };
            ((a - 1) % matches) + 1
        } else {
            active
        };
        {
            let mut fs = self.find_state.borrow_mut();
            if let Some(s) = fs.get_mut(&(window_id, guest_id)) {
                s.active = active;
            }
        }
        self.emit_guest_event(
            window_id,
            guest_id,
            "found-in-page",
            json!({"result": {"matches": matches, "activeMatchOrdinal": active, "finalUpdate": final_update}}),
        );
    }

    pub fn on_guest_find_counted(&self, window_id: u32, guest_id: u64, count: u32) {
        {
            let mut fs = self.find_state.borrow_mut();
            if let Some(s) = fs.get_mut(&(window_id, guest_id)) {
                s.matches = count;
                if count == 0 {
                    s.active = 0;
                } else if s.active == 0 {
                    s.active = 1;
                }
            }
        }
        self.emit_find_result(window_id, guest_id, false);
    }

    pub fn on_guest_find_found(&self, window_id: u32, guest_id: u64, _match_count: u32) {
        self.emit_find_result(window_id, guest_id, true);
    }

    pub fn on_guest_find_failed(&self, window_id: u32, guest_id: u64) {
        {
            let mut fs = self.find_state.borrow_mut();
            if let Some(s) = fs.get_mut(&(window_id, guest_id)) {
                s.matches = 0;
                s.active = 0;
            }
        }
        self.emit_find_result(window_id, guest_id, true);
    }

    /* ---------------------------------------------------------------------- */
    /* Permissions                                                            */
    /* ---------------------------------------------------------------------- */

    pub fn on_guest_query_permission_state(
        &self,
        _window_id: u32,
        guest_id: u64,
        query: &webkit::PermissionStateQuery,
    ) -> bool {
        let name = query.name().map(|s| s.to_string()).unwrap_or_default();
        let (profile_id, host) = {
            let windows = self.windows.borrow();
            match windows.get(&_window_id) {
                Some(w) => {
                    let host = w
                        .guests
                        .get(&guest_id)
                        .map(|g| core::host_of(&g.url))
                        .unwrap_or_default();
                    (w.profile_id.clone(), host)
                }
                None => return false,
            }
        };
        let perm = map_permission_name(&name);
        let site = self
            .profile_data(Some(&profile_id))
            .get("siteSettings")
            .and_then(|s| s.get(&host))
            .and_then(|s| s.get("permissions"))
            .and_then(|p| p.get(&perm))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let state = match site.as_deref() {
            Some("allow") => webkit::PermissionState::Granted,
            Some("deny") => webkit::PermissionState::Denied,
            _ => webkit::PermissionState::Prompt,
        };
        query.finish(state);
        true
    }

    pub fn on_guest_permission_request(
        self: &Rc<Self>,
        window_id: u32,
        guest_id: u64,
        request: &webkit::PermissionRequest,
    ) -> bool {
        let req = request.clone();
        // Low-risk capabilities allowed directly.
        if req.downcast_ref::<webkit::PointerLockPermissionRequest>().is_some() {
            req.allow();
            return true;
        }
        let permission = if req.downcast_ref::<webkit::UserMediaPermissionRequest>().is_some() {
            "media"
        } else if req.downcast_ref::<webkit::GeolocationPermissionRequest>().is_some() {
            "geolocation"
        } else if req.downcast_ref::<webkit::NotificationPermissionRequest>().is_some() {
            "notifications"
        } else if req.downcast_ref::<webkit::ClipboardPermissionRequest>().is_some() {
            "clipboard-read"
        } else if req.downcast_ref::<webkit::DeviceInfoPermissionRequest>().is_some() {
            "media"
        } else if req.downcast_ref::<webkit::MediaKeySystemPermissionRequest>().is_some() {
            "encrypted-media"
        } else if req.downcast_ref::<webkit::WebsiteDataAccessPermissionRequest>().is_some() {
            req.deny();
            return true;
        } else if req.downcast_ref::<webkit::XRPermissionRequest>().is_some() {
            req.deny();
            return true;
        } else {
            req.deny();
            return true;
        };

        let (profile_id, is_private, host, origin) = {
            let windows = self.windows.borrow();
            match windows.get(&window_id) {
                Some(w) => {
                    let origin = w
                        .guests
                        .get(&guest_id)
                        .and_then(|g| g.webview.uri())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| {
                            w.guests
                                .get(&guest_id)
                                .map(|g| g.url.clone())
                                .unwrap_or_default()
                        });
                    let host = core::host_of(&origin);
                    (w.profile_id.clone(), w.is_private, host, origin)
                }
                None => {
                    req.deny();
                    return true;
                }
            }
        };
        let known = self
            .profile_data(Some(&profile_id))
            .get("siteSettings")
            .and_then(|s| s.get(&host))
            .and_then(|s| s.get("permissions"))
            .and_then(|p| p.get(permission))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        if known.as_deref() == Some("allow") {
            req.allow();
            return true;
        }
        if known.as_deref() == Some("deny") {
            req.deny();
            return true;
        }
        let id = core::uid("perm");
        let expires_at = defaults::now_ms() + 60_000;
        self.pending_permissions.borrow_mut().insert(
            id.clone(),
            PendingPermission {
                window_id,
                profile_id: profile_id.clone(),
                is_private,
                permission: permission.to_string(),
                host: host.clone(),
                request: req,
                expires_at,
            },
        );
        let state_timeout = self.clone();
        let id_timeout = id.clone();
        glib::timeout_add_local_once(std::time::Duration::from_secs(60), move || {
            if let Some(pending) = state_timeout.pending_permissions.borrow_mut().remove(&id_timeout) {
                pending.request.deny();
            }
        });
        self.send_shell_event(
            window_id,
            "permission:request",
            &json!({
                "id": id,
                "permission": permission,
                "host": host,
                "origin": origin
            }),
        );
        true
    }

    pub fn resolve_permission(&self, window_id: u32, input: &Value) {
        let id = input.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let allow = input.get("allow").and_then(|v| v.as_bool()).unwrap_or(false);
        let remember = input.get("remember").and_then(|v| v.as_bool()).unwrap_or(false);
        let pending = self.pending_permissions.borrow_mut().remove(id);
        let Some(pending) = pending else { return };
        if pending.window_id != window_id {
            self.pending_permissions.borrow_mut().insert(id.to_string(), pending);
            return;
        }
        if allow {
            pending.request.allow();
        } else {
            pending.request.deny();
        }
        if remember && !pending.host.is_empty() && !pending.is_private {
            let profile_id = pending.profile_id.clone();
            let host = pending.host.clone();
            let permission = pending.permission.clone();
            {
                let mut store = self.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if !data.get("siteSettings").map(|s| s.is_object()).unwrap_or(false) {
                        data["siteSettings"] = json!({});
                    }
                    if !data["siteSettings"].get(&host).map(|s| s.is_object()).unwrap_or(false) {
                        data["siteSettings"][&host] = json!({});
                    }
                    let site = &mut data["siteSettings"][&host];
                    if !site.get("permissions").map(|s| s.is_object()).unwrap_or(false) {
                        site["permissions"] = json!({});
                    }
                    site["permissions"][&permission] = json!(if allow { "allow" } else { "deny" });
                });
            }
            self.flush_store();
            self.broadcast_to_profile(
                &profile_id,
                "store:changed",
                &json!({"profileId": profile_id, "data": true}),
            );
        }
    }

    /* ---------------------------------------------------------------------- */
    /* Downloads                                                              */
    /* ---------------------------------------------------------------------- */

    pub fn on_download_started(self: &Rc<Self>, _partition: &str, download: &webkit::Download) {
        let webview = match download.web_view() {
            Some(w) => w,
            None => {
                download.cancel();
                return;
            }
        };
        let owner = {
            let windows = self.windows.borrow();
            let mut found = None;
            for (wid, win) in windows.iter() {
                for (gid, g) in win.guests.iter() {
                    if g.webview == webview {
                        found = Some((*wid, *gid, win.profile_id.clone(), win.is_private));
                        break;
                    }
                }
                if found.is_some() {
                    break;
                }
            }
            found
        };
        let Some((window_id, _guest_id, profile_id, is_private)) = owner else {
            download.cancel();
            return;
        };
        let request_url = download
            .request()
            .and_then(|r| r.uri())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let suggested = download
            .response()
            .and_then(|r| r.suggested_filename())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                let url = url::Url::parse(&request_url).ok();
                url.and_then(|u| {
                    u.path_segments()
                        .and_then(|mut s| s.next_back().map(|x| x.to_string()))
                })
                .unwrap_or_else(|| "download".to_string())
            });
        let filename = core::sanitize_filename(&suggested);
        let total_bytes = download
            .response()
            .map(|r| r.content_length())
            .unwrap_or(0) as i64;
        let mime_type = download
            .response()
            .and_then(|r| r.mime_type())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let default_path = unique_download_path(&self.downloads_dir, &filename);
        let id = core::uid("dl");
        let record = json!({
            "id": id,
            "filename": filename,
            "url": request_url,
            "path": default_path.to_string_lossy(),
            "state": "progressing",
            "receivedBytes": 0,
            "totalBytes": total_bytes,
            "startedAt": defaults::now_ms(),
            "mimeType": mime_type
        });
        if is_private {
            let mut map = self.private_downloads.borrow_mut();
            let list = map.entry(window_id).or_default();
            list.insert(0, record);
        } else {
            let mut store = self.store.borrow_mut();
            let rec = record.clone();
            store.update_profile(Some(&profile_id), |data| {
                if !data.get("downloads").map(|v| v.is_array()).unwrap_or(false) {
                    data["downloads"] = json!([]);
                }
                if let Some(arr) = data.get_mut("downloads").and_then(|v| v.as_array_mut()) {
                    arr.insert(0, rec);
                    if arr.len() > 200 {
                        arr.truncate(200);
                    }
                }
            });
            drop(store);
            self.touch_store();
        }
        self.downloads_active.borrow_mut().insert(id.clone(), download.clone());
        self.broadcast_downloads(&profile_id, if is_private { Some(window_id) } else { None });

        let ask_first = self
            .settings()
            .get("askDownloadLocation")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let state_decide = self.clone();
        let id_decide = id.clone();
        let profile_decide = profile_id.clone();
        let downloads_dir_decide = self.downloads_dir.clone();
        download.connect_decide_destination(move |dl, suggested_name| {
            if !ask_first {
                let clean_name = core::sanitize_filename(suggested_name);
                let target = unique_download_path(&downloads_dir_decide, &clean_name);
                dl.set_destination(&target.to_string_lossy());
                state_decide.set_download_record_field(window_id, &profile_decide, is_private, &id_decide, "filename", json!(clean_name));
                state_decide.set_download_record_field(window_id, &profile_decide, is_private, &id_decide, "path", json!(target.to_string_lossy()));
                if let Some(resp) = dl.response() {
                    let total = resp.content_length() as i64;
                    let mime = resp.mime_type().map(|s| s.to_string()).unwrap_or_default();
                    state_decide.set_download_record_field(window_id, &profile_decide, is_private, &id_decide, "totalBytes", json!(total));
                    state_decide.set_download_record_field(window_id, &profile_decide, is_private, &id_decide, "mimeType", json!(mime));
                }
                state_decide.broadcast_downloads(&profile_decide, if is_private { Some(window_id) } else { None });
                return true;
            }
            state_decide.set_download_record_field(
                window_id,
                &profile_decide,
                is_private,
                &id_decide,
                "state",
                json!("paused"),
            );
            state_decide.broadcast_downloads(&profile_decide, if is_private { Some(window_id) } else { None });
            let state_dlg = state_decide.clone();
            let id_dlg = id_decide.clone();
            let profile_dlg = profile_decide.clone();
            let download_clone = dl.clone();
            let dialog = gtk::FileDialog::builder()
                .title("Сохранить файл")
                .initial_name(suggested_name)
                .build();
            let parent = {
                let windows = state_decide.windows.borrow();
                windows.get(&window_id).map(|w| w.window.clone())
            };
            dialog.save(parent.as_ref(), None::<&gio::Cancellable>, move |res| {
                match res {
                    Ok(file) => {
                        if let Some(path) = file.path() {
                            download_clone.set_destination(&path.to_string_lossy());
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| "download".to_string());
                            state_dlg.set_download_record_field(window_id, &profile_dlg, is_private, &id_dlg, "path", json!(path.to_string_lossy()));
                            state_dlg.set_download_record_field(window_id, &profile_dlg, is_private, &id_dlg, "filename", json!(name));
                            state_dlg.set_download_record_field(window_id, &profile_dlg, is_private, &id_dlg, "state", json!("progressing"));
                        } else {
                            download_clone.cancel();
                            state_dlg.set_download_record_field(window_id, &profile_dlg, is_private, &id_dlg, "state", json!("cancelled"));
                        }
                    }
                    Err(_) => {
                        download_clone.cancel();
                        state_dlg.set_download_record_field(window_id, &profile_dlg, is_private, &id_dlg, "state", json!("cancelled"));
                    }
                }
                state_dlg.broadcast_downloads(&profile_dlg, if is_private { Some(window_id) } else { None });
            });
            true
        });

        let state_data = self.clone();
        let id_data = id.clone();
        let profile_data = profile_id.clone();
        download.connect_received_data(move |dl, _length| {
            let received = dl.received_data_length() as i64;
            let total = dl
                .response()
                .map(|r| r.content_length())
                .unwrap_or(0) as i64;
            state_data.set_download_record_field(window_id, &profile_data, is_private, &id_data, "receivedBytes", json!(received));
            if total > 0 {
                state_data.set_download_record_field(window_id, &profile_data, is_private, &id_data, "totalBytes", json!(total));
            }
            state_data.broadcast_downloads(&profile_data, if is_private { Some(window_id) } else { None });
        });

        let state_finished = self.clone();
        let id_finished = id.clone();
        let profile_finished = profile_id.clone();
        download.connect_finished(move |dl| {
            let received = dl.received_data_length() as i64;
            state_finished.set_download_record_field(window_id, &profile_finished, is_private, &id_finished, "receivedBytes", json!(received));
            state_finished.set_download_record_field(window_id, &profile_finished, is_private, &id_finished, "state", json!("completed"));
            state_finished.set_download_record_field(window_id, &profile_finished, is_private, &id_finished, "finishedAt", json!(defaults::now_ms()));
            state_finished.downloads_active.borrow_mut().remove(&id_finished);
            if !is_private {
                state_finished.touch_store();
            }
            state_finished.broadcast_downloads(&profile_finished, if is_private { Some(window_id) } else { None });
        });

        let state_failed = self.clone();
        let id_failed = id.clone();
        let profile_failed = profile_id.clone();
        download.connect_failed(move |dl, error| {
            let msg = error.message().to_lowercase();
            let state_str = if msg.contains("cancel") { "cancelled" } else { "interrupted" };
            let received = dl.received_data_length() as i64;
            state_failed.set_download_record_field(window_id, &profile_failed, is_private, &id_failed, "receivedBytes", json!(received));
            state_failed.set_download_record_field(window_id, &profile_failed, is_private, &id_failed, "state", json!(state_str));
            state_failed.set_download_record_field(window_id, &profile_failed, is_private, &id_failed, "finishedAt", json!(defaults::now_ms()));
            state_failed.downloads_active.borrow_mut().remove(&id_failed);
            if !is_private {
                state_failed.touch_store();
            }
            state_failed.broadcast_downloads(&profile_failed, if is_private { Some(window_id) } else { None });
        });
    }

    pub fn set_download_record_field(
        &self,
        window_id: u32,
        profile_id: &str,
        is_private: bool,
        id: &str,
        field: &str,
        value: Value,
    ) {
        if is_private {
            let mut map = self.private_downloads.borrow_mut();
            if let Some(list) = map.get_mut(&window_id) {
                if let Some(rec) = list.iter_mut().find(|r| r.get("id").and_then(|v| v.as_str()) == Some(id)) {
                    rec[field] = value;
                }
            }
        } else {
            let mut store = self.store.borrow_mut();
            store.update_profile(Some(profile_id), |data| {
                if let Some(arr) = data.get_mut("downloads").and_then(|v| v.as_array_mut()) {
                    if let Some(rec) = arr.iter_mut().find(|r| r.get("id").and_then(|v| v.as_str()) == Some(id)) {
                        rec[field] = value;
                    }
                }
            });
        }
    }

    pub fn find_download_record(&self, id: &str) -> Option<Value> {
        let profiles: Vec<String> = self.store.borrow().get_profiles()
            .iter()
            .filter_map(|p| p.get("id").and_then(|v| v.as_str()).map(String::from))
            .collect();
        for pid in profiles {
            let data = self.profile_data(Some(&pid));
            if let Some(arr) = data.get("downloads").and_then(|v| v.as_array()) {
                if let Some(rec) = arr.iter().find(|r| r.get("id").and_then(|v| v.as_str()) == Some(id)) {
                    return Some(rec.clone());
                }
            }
        }
        for list in self.private_downloads.borrow().values() {
            if let Some(rec) = list.iter().find(|r| r.get("id").and_then(|v| v.as_str()) == Some(id)) {
                return Some(rec.clone());
            }
        }
        None
    }

    /* ---------------------------------------------------------------------- */
    /* Workspace / internal pages helpers                                     */
    /* ---------------------------------------------------------------------- */

    pub fn internal_urls(&self) -> Value {
        let pages = self.web_dir.join("renderer").join("pages");
        let start = file_url(&pages.join("start.html"));
        let error = file_url(&pages.join("error.html"));
        json!({"start": start, "error": error})
    }

    pub fn start_data(&self, profile_id: &str, is_private: bool, window_id: u32) -> Value {
        let data = self.profile_data(Some(profile_id));
        let settings = self.settings();
        let privacy = if is_private {
            self.get_private_privacy(window_id)
        } else {
            data.get("privacy").cloned().unwrap_or_else(fresh_privacy)
        };
        let closed: Vec<Value> = data
            .get("closedTabs")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter(|tab| core::is_http_url(tab.get("url").and_then(|v| v.as_str()).unwrap_or("")))
                    .take(24)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let recent_tabs: Vec<Value> = closed
            .iter()
            .map(|tab| {
                let url = tab.get("url").and_then(|v| v.as_str()).unwrap_or("");
                let title = tab.get("title").and_then(|v| v.as_str()).unwrap_or("");
                let topic = tab
                    .get("topic")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .unwrap_or_else(|| core::topic_for_url(url, title));
                json!({
                    "id": tab.get("id").cloned().unwrap_or(json!(core::uid("ct"))),
                    "url": url,
                    "title": title,
                    "topic": topic
                })
            })
            .collect();
        let language = settings.get("language").and_then(|v| v.as_str()).unwrap_or("ru");
        let groups = core::group_tabs(&recent_tabs, &[], language);
        let resume: Vec<Value> = groups
            .iter()
            .filter_map(|g| {
                let tabs = g.get("tabs").and_then(|v| v.as_array()).cloned().unwrap_or_default();
                if tabs.is_empty() {
                    return None;
                }
                let preview: Vec<Value> = tabs
                    .iter()
                    .take(6)
                    .map(|t| json!({"title": t.get("title"), "url": t.get("url")}))
                    .collect();
                Some(json!({
                    "id": g.get("id"),
                    "name": g.get("name"),
                    "color": g.get("color"),
                    "icon": g.get("icon"),
                    "count": tabs.len(),
                    "tabs": preview
                }))
            })
            .take(4)
            .collect();
        let profile_name = self
            .store
            .borrow()
            .get_profiles()
            .iter()
            .find(|p| p.get("id").and_then(|v| v.as_str()) == Some(profile_id))
            .and_then(|p| p.get("name").and_then(|v| v.as_str()).map(String::from))
            .unwrap_or_default();
        json!({
            "settings": settings,
            "favorites": data.get("favorites").cloned().unwrap_or(json!([])),
            "readingList": data.get("readingList").cloned().unwrap_or(json!([])),
            "privacy": privacy,
            "resume": resume,
            "closedCount": closed.len(),
            "isPrivate": is_private,
            "profileId": profile_id,
            "profileName": profile_name,
            "dark": self.dark_mode(),
            "language": language
        })
    }

    pub fn state_payload(&self, profile_id: &str, window_id: u32, is_private: bool) -> Value {
        let data = self.profile_data(Some(profile_id));
        let mut public = if is_private {
            let mut p = public_profile_data(&data);
            p["history"] = json!([]);
            p["downloads"] = json!(self.get_private_downloads(window_id));
            p["privacy"] = self.get_private_privacy(window_id);
            p["closedTabs"] = json!([]);
            p["session"] = Value::Null;
            p
        } else {
            public_profile_data(&data)
        };
        if public.get("siteSettings").map(|v| v.is_null()).unwrap_or(true) {
            public["siteSettings"] = json!({});
        }
        json!({
            "settings": self.settings(),
            "activeProfile": self.active_profile(),
            "profiles": self.store.borrow().get_profiles(),
            "data": public
        })
    }

    /* ---------------------------------------------------------------------- */
    /* Message handlers                                                       */
    /* ---------------------------------------------------------------------- */

    pub fn on_shell_message(self: &Rc<Self>, window_id: u32, text: &str) {
        let parsed: Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(_) => return,
        };
        let id = parsed.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
        let channel = parsed.get("channel").and_then(|v| v.as_str()).unwrap_or("");
        if std::env::var_os("SERENGETI_DEBUG").is_some() && channel != "shell:layout" { eprintln!("[dbg] shell invoke {} {}", channel, args_preview(&parsed)); }
        let args = parsed
            .get("args")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        crate::ipc::dispatch(self, window_id, id, channel, &args);
    }

    pub fn on_guest_message(self: &Rc<Self>, window_id: u32, guest_id: u64, text: &str) {
        let msg: Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(_) => return,
        };
        let kind = msg.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        if std::env::var_os("SERENGETI_DEBUG").is_some() && kind != "mousemove" && kind != "tracker" {
            eprintln!("[dbg] guest msg id={} kind={} raw={}", guest_id, kind, text.chars().take(160).collect::<String>());
        }
        match kind {
            "invoke" => {
                let req_id = msg.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
                let channel = msg.get("channel").and_then(|v| v.as_str()).unwrap_or("");
                let args = msg.get("args").cloned().unwrap_or(json!({}));
                let result = self.handle_guest_invoke(window_id, guest_id, channel, &args);
                self.resolve_guest(window_id, guest_id, req_id, result);
            }
            "dom-ready" => {
                {
                    let mut windows = self.windows.borrow_mut();
                    if let Some(g) = windows.get_mut(&window_id).and_then(|w| w.guests.get_mut(&guest_id)) {
                        g.dom_ready_emitted = true;
                        g.can_go_back = g.webview.can_go_back();
                        g.can_go_forward = g.webview.can_go_forward();
                    }
                }
                self.refresh_guest_nav(window_id, guest_id);
                self.emit_guest_event(window_id, guest_id, "dom-ready", json!({}));
            }
            "link" => {
                let href = msg.get("href").and_then(|v| v.as_str()).unwrap_or("");
                self.guest_ipc_event(window_id, guest_id, "guest:link", json!({"href": href}));
            }
            "login-detected" => {
                let payload = json!({
                    "host": msg.get("host"),
                    "username": msg.get("username"),
                    "hasUsername": msg.get("hasUsername")
                });
                self.guest_ipc_event(window_id, guest_id, "guest:login-detected", payload);
            }
            "login-submitted" => {
                let payload = json!({
                    "host": msg.get("host"),
                    "username": msg.get("username"),
                    "password": msg.get("password"),
                    "pageUrl": msg.get("pageUrl")
                });
                self.guest_ipc_event(window_id, guest_id, "guest:login-submitted", payload);
            }
            "mousemove" => {
                let (x, y) = self.adjust_guest_coords(window_id, guest_id, msg.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0), msg.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0));
                self.guest_ipc_event(window_id, guest_id, "guest:mousemove", json!({"x": x, "y": y}));
            }
            "context-menu" => {
                let params = msg.get("params").cloned().unwrap_or(json!({}));
                let (mut params, tab_id) = self.adjust_context_params(window_id, guest_id, params);
                if let Some(obj) = params.as_object_mut() {
                    obj.insert("guestId".into(), json!(guest_id));
                }
                let tab_id_val: Value = json!(tab_id);
                self.send_shell_event(
                    window_id,
                    "guest:context-menu",
                    &json!({"guestId": guest_id, "tabId": tab_id_val, "params": params}),
                );
            }
            "shortcut" => {
                let tab_id = self.guest_tab_id(window_id, guest_id);
                let input = msg.get("input").cloned().unwrap_or(json!({}));
                self.send_shell_event(
                    window_id,
                    "guest:shortcut",
                    &json!({"guestId": guest_id, "tabId": tab_id, "input": input}),
                );
            }
            "alt-key" => {
                let down = msg.get("down").and_then(|v| v.as_bool()).unwrap_or(false);
                self.send_shell_event(window_id, "guest:alt-key", &json!({"down": down}));
            }
            "glass-ready" => {
                let active = {
                    let mut windows = self.windows.borrow_mut();
                    match windows.get_mut(&window_id) {
                        Some(win) => {
                            if let Some(g) = win.guests.get_mut(&guest_id) {
                                g.native_glass = true;
                            }
                            let is_active = win.active_guest_id == Some(guest_id);
                            if is_active {
                                // Force a fresh native-glass notice even on
                                // same-tab navigations so the shell re-sends the
                                // current overlay geometry to the new document.
                                win.native_glass_notified = false;
                            }
                            is_active
                        }
                        None => false,
                    }
                };
                if active {
                    self.apply_window_layout(window_id);
                }
            }
            "scrolled" => {
                let y = msg.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0).max(0.0);
                let changed = {
                    let mut windows = self.windows.borrow_mut();
                    match windows.get_mut(&window_id) {
                        Some(win) if win.active_guest_id == Some(guest_id) => {
                            let changed = (win.scroll_y - y).abs() > 0.25;
                            win.scroll_y = y;
                            changed
                        }
                        _ => false,
                    }
                };
                if changed {
                    self.send_shell_event(window_id, "shell:scroll", &json!({"y": y}));
                }
                self.kick_backdrop(window_id);
            }
            "tracker" => {
                let block = self
                    .settings()
                    .get("blockTrackers")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                if !block {
                    return;
                }
                let domain = msg.get("domain").and_then(|v| v.as_str()).unwrap_or("");
                let page_host = msg.get("pageHost").and_then(|v| v.as_str()).unwrap_or("");
                let tracker = crate::defaults::trackable_domain(domain).unwrap_or(domain);
                self.handle_tracker_blocked(window_id, guest_id, tracker, page_host);
            }
            _ => {}
        }
    }

    pub fn handle_guest_invoke(
        &self,
        window_id: u32,
        guest_id: u64,
        channel: &str,
        args: &Value,
    ) -> Result<Value, String> {
        match channel {
            "internal:start-data" => {
                let (profile_id, is_private, default_profile) = {
                    let windows = self.windows.borrow();
                    let Some(win) = windows.get(&window_id) else {
                        return Err("Unknown window".into());
                    };
                    let owner_profile = win
                        .guests
                        .get(&guest_id)
                        .map(|_| win.profile_id.clone())
                        .unwrap_or_else(|| win.profile_id.clone());
                    (owner_profile, win.is_private, win.profile_id.clone())
                };
                let requested = args.get("profileId").and_then(|v| v.as_str()).unwrap_or("");
                let profile = if !requested.is_empty() && self.store.borrow().has_profile(requested) {
                    requested.to_string()
                } else {
                    default_profile
                };
                let _ = profile_id;
                Ok(self.start_data(&profile, is_private, window_id))
            }
            "internal:host-action" => {
                let tab_id = self.guest_tab_id(window_id, guest_id);
                let action = args.clone();
                self.send_shell_event(
                    window_id,
                    "internal:action",
                    &json!({"action": action, "tabId": tab_id}),
                );
                Ok(json!({"ok": true}))
            }
            _ => Err(format!("Unknown internal channel: {}", channel)),
        }
    }

    pub fn guest_tab_id(&self, window_id: u32, guest_id: u64) -> String {
        let windows = self.windows.borrow();
        windows
            .get(&window_id)
            .and_then(|w| w.guests.get(&guest_id))
            .map(|g| g.tab_id.clone())
            .unwrap_or_default()
    }

    pub fn adjust_guest_coords(&self, window_id: u32, guest_id: u64, x: f64, y: f64) -> (f64, f64) {
        let windows = self.windows.borrow();
        let Some(win) = windows.get(&window_id) else { return (x, y) };
        let _ = guest_id;
        let off_x = if win.layout.sidebar_open { 308.0 } else { 0.0 };
        let off_y = if win.layout.full_bleed { 0.0 } else { win.layout.chrome_bottom };
        (x + off_x, y + off_y)
    }

    pub fn adjust_context_params(&self, window_id: u32, guest_id: u64, mut params: Value) -> (Value, String) {
        let (off_x, off_y, tab_id) = {
            let windows = self.windows.borrow();
            match windows.get(&window_id) {
                Some(win) => {
                    let ox = if win.layout.sidebar_open { 308.0 } else { 0.0 };
                    let oy = if win.layout.full_bleed { 0.0 } else { win.layout.chrome_bottom };
                    let tid = win.guests.get(&guest_id).map(|g| g.tab_id.clone()).unwrap_or_default();
                    (ox, oy, tid)
                }
                None => (0.0, 0.0, String::new()),
            }
        };
        if let Some(obj) = params.as_object_mut() {
            let x = obj.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) + off_x;
            let y = obj.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) + off_y;
            obj.insert("x".into(), json!(x.round() as i64));
            obj.insert("y".into(), json!(y.round() as i64));
        }
        (params, tab_id)
    }
}

fn get_or_create_private_privacy(state: &Rc<AppState>, window_id: u32, is_private: bool) -> Value {
    if !is_private {
        return Value::Null;
    }
    let value = fresh_privacy();
    state
        .private_privacy
        .borrow_mut()
        .insert(window_id, value.clone());
    value
}

pub fn is_internal_file_url(url: &str) -> bool {
    if url.starts_with("serengeti://") {
        return true;
    }
    if !url.starts_with("file:") {
        return false;
    }
    if let Ok(parsed) = url::Url::parse(url) {
        let has_sg = parsed.query_pairs().any(|(k, _)| k == "sg");
        if has_sg {
            return true;
        }
        let path = parsed.path();
        return path.ends_with("/pages/start.html") || path.ends_with("/pages/error.html");
    }
    false
}

pub fn is_internal_url(url: &str) -> bool {
    url.starts_with("serengeti://") || is_internal_file_url(url)
}

pub fn file_url(path: &std::path::Path) -> String {
    url::Url::from_file_path(path)
        .map(|u| u.to_string())
        .unwrap_or_else(|_| format!("file://{}", path.to_string_lossy()))
}

fn map_load_error_code(error: &glib::Error, message: &str) -> i64 {
    let m = message.to_lowercase();
    let domain = format!("{:?}", error.domain());
    let _ = domain;
    if m.contains("name") && (m.contains("resolve") || m.contains("resolution") || m.contains("known")) {
        return -105; // NAME_NOT_RESOLVED
    }
    if m.contains("network is unreachable") || m.contains("internet") || m.contains("offline") || m.contains("network unreachable") {
        return -106; // INTERNET_DISCONNECTED
    }
    if m.contains("connection refused") {
        return -102;
    }
    if m.contains("timed out") || m.contains("timeout") {
        return -118;
    }
    if m.contains("tls") || m.contains("certificate") || m.contains("ssl") {
        return -200;
    }
    if m.contains("no such file") || m.contains("not found") || m.contains("does not exist") {
        return -6;
    }
    // WebKit network error codes: CANCELLED=1, FAILED=2, TLS=3, ...
    let code = error.code();
    match code {
        2 => -105,
        3 => -200,
        4 => -102,
        5 => -118,
        _ => -2,
    }
}

fn map_permission_name(webkit_name: &str) -> String {
    let n = webkit_name.to_lowercase();
    if n.contains("notification") {
        "notifications".into()
    } else if n.contains("geolocation") {
        "geolocation".into()
    } else if n.contains("camera") || n.contains("microphone") || n.contains("media") {
        "media".into()
    } else if n.contains("clipboard") {
        "clipboard-read".into()
    } else if n.contains("pointer") {
        "pointerLock".into()
    } else {
        n
    }
}

pub fn unique_download_path(dir: &std::path::Path, filename: &str) -> PathBuf {
    let name = std::path::Path::new(filename);
    let stem = name.file_stem().and_then(|s| s.to_str()).unwrap_or("download");
    let ext = name.extension().and_then(|s| s.to_str()).map(|s| format!(".{}", s)).unwrap_or_default();
    let mut candidate = dir.join(filename);
    let mut counter = 1;
    while candidate.exists() {
        candidate = dir.join(format!("{} ({}){}", stem, counter, ext));
        counter += 1;
    }
    candidate
}

thread_local! {
    pub static CURRENT_STATE: RefCell<Option<Rc<AppState>>> = RefCell::new(None);
}

pub fn set_current_state(state: Rc<AppState>) {
    CURRENT_STATE.with(|s| *s.borrow_mut() = Some(state));
}

pub fn current_state() -> Option<Rc<AppState>> {
    CURRENT_STATE.with(|s| s.borrow().clone())
}

#[allow(dead_code)]
pub fn map_get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.get(key)
}

#[allow(dead_code)]
pub fn map_str(v: &Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

#[allow(dead_code)]
pub fn map_obj(v: &Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}
