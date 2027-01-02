//! IPC dispatcher — mirrors src/main/ipc.js and the main-process helpers.

use crate::core;
use crate::defaults;
use crate::net;
use crate::state::{self, AppState, Rect};
use gdk_pixbuf::prelude::*;
use gtk::prelude::*;
use serde_json::{json, Value};
use std::rc::Rc;
use webkit::prelude::*;

fn arg<'a>(args: &'a [Value], idx: usize) -> &'a Value {
    args.get(idx).unwrap_or(&Value::Null)
}

fn arg_obj(args: &[Value], idx: usize) -> Value {
    arg(args, idx).clone()
}

fn as_str_val<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}

fn window_context(state: &AppState, window_id: u32) -> (String, bool, String) {
    let windows = state.windows.borrow();
    if let Some(win) = windows.get(&window_id) {
        let profile = if state.store.borrow().has_profile(&win.profile_id) {
            win.profile_id.clone()
        } else {
            state.active_profile()
        };
        (profile, win.is_private, win.partition.clone())
    } else {
        (state.active_profile(), false, String::new())
    }
}

fn notify_profile(state: &AppState, profile_id: &str, extra: Value) {
    let mut payload = json!({"profileId": profile_id});
    if let (Some(obj), Some(extra_obj)) = (payload.as_object_mut(), extra.as_object()) {
        for (k, v) in extra_obj {
            obj.insert(k.clone(), v.clone());
        }
    }
    state.broadcast_to_profile(profile_id, "store:changed", &payload);
}

fn notify_store(state: &AppState, profile_id: &str, extra: Value) {
    let mut payload = json!({"profileId": profile_id});
    if let (Some(obj), Some(extra_obj)) = (payload.as_object_mut(), extra.as_object()) {
        for (k, v) in extra_obj {
            obj.insert(k.clone(), v.clone());
        }
    }
    state.broadcast_all("store:changed", &payload);
}

fn save(state: &AppState) {
    state.touch_store();
}

fn clean_text_arg(v: Option<&Value>, max: usize) -> String {
    core::clean_text(v, max)
}

pub fn dispatch(state: &Rc<AppState>, window_id: u32, req_id: u64, channel: &str, args: &[Value]) {
    match channel {
        "shell:layout" => {
            let info = arg_obj(args, 0);
            let mut windows = state.windows.borrow_mut();
            if let Some(win) = windows.get_mut(&window_id) {
                if let Some(v) = info.get("chromeBottom").and_then(|v| v.as_f64()) {
                    win.layout.chrome_bottom = v;
                }
                if let Some(v) = info.get("sidebarOpen").and_then(|v| v.as_bool()) {
                    win.layout.sidebar_open = v;
                }
                if let Some(v) = info.get("fullBleed").and_then(|v| v.as_bool()) {
                    win.layout.full_bleed = v;
                }
                if let Some(v) = info.get("activeTabId") {
                    win.layout.active_tab_id = v.as_str().map(String::from);
                }
                if let Some(v) = info.get("captureAll").and_then(|v| v.as_bool()) {
                    win.layout.capture_all = v;
                }
                if let Some(v) = info.get("fullScreen").and_then(|v| v.as_bool()) {
                    win.layout.full_screen = v;
                }
                if let Some(v) = info.get("maximized").and_then(|v| v.as_bool()) {
                    win.layout.maximized = v;
                }
                if let Some(v) = info.get("fullscreenIdle").and_then(|v| v.as_bool()) {
                    win.layout.fullscreen_idle = v;
                }
                if let Some(v) = info.get("viewportWidth").and_then(|v| v.as_f64()) {
                    win.layout.viewport_w = v;
                }
                if let Some(v) = info.get("viewportHeight").and_then(|v| v.as_f64()) {
                    win.layout.viewport_h = v;
                }
                if let Some(v) = info.get("nativeBlur").and_then(|v| v.as_bool()) {
                    win.layout.native_blur = v;
                }
                win.layout.page_tint = info.get("pageTint").and_then(|t| {
                    let arr = t.as_array()?;
                    if arr.len() != 3 {
                        return None;
                    }
                    let r = arr[0].as_f64()?.clamp(0.0, 255.0).round() as u8;
                    let g = arr[1].as_f64()?.clamp(0.0, 255.0).round() as u8;
                    let b = arr[2].as_f64()?.clamp(0.0, 255.0).round() as u8;
                    Some([r, g, b])
                });
                win.layout.find_bar = info.get("findBar").and_then(|fb| {
                    if fb.is_object() {
                        Some(Rect {
                            x: fb.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0),
                            y: fb.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0),
                            w: fb.get("w").and_then(|v| v.as_f64()).unwrap_or(0.0),
                            h: fb.get("h").and_then(|v| v.as_f64()).unwrap_or(0.0),
                        })
                    } else {
                        None
                    }
                });
            }
            drop(windows);
            state.apply_window_layout(window_id);
            state.update_shell_target(window_id);
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "shell:focus" => {
            state.focus_shell(window_id);
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "shell:menu-mirror" => {
            state.update_menu_mirror(window_id, arg(args, 0));
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:create" => {
            state.create_guest(window_id, arg(args, 0));
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:suspend" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            state.suspend_guest(window_id, guest_id);
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:destroy" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            state.destroy_guest(window_id, guest_id);
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:load" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            let url = info.get("url").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if let Some(webview) = state.guest_webview(window_id, guest_id) {
                {
                    let mut windows = state.windows.borrow_mut();
                    if let Some(g) = windows.get_mut(&window_id).and_then(|w| w.guests.get_mut(&guest_id)) {
                        g.url = url.clone();
                        g.loading = true;
                        g.internal = state::is_internal_file_url(&url);
                        g.internal_data_url = url.starts_with("serengeti://");
                        g.dom_ready_emitted = false;
                        g.suspended = false;
                    }
                }
                webview.load_uri(&url);
            }
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:back" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            if let Some(webview) = state.guest_webview(window_id, guest_id) {
                if webview.can_go_back() {
                    webview.go_back();
                }
            }
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:forward" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            if let Some(webview) = state.guest_webview(window_id, guest_id) {
                if webview.can_go_forward() {
                    webview.go_forward();
                }
            }
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:reload" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            let ignore = info.get("ignoreCache").and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(webview) = state.guest_webview(window_id, guest_id) {
                if ignore {
                    webview.reload_bypass_cache();
                } else {
                    webview.reload();
                }
            }
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:stop" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            if let Some(webview) = state.guest_webview(window_id, guest_id) {
                webview.stop_loading();
                let mut windows = state.windows.borrow_mut();
                if let Some(g) = windows.get_mut(&window_id).and_then(|w| w.guests.get_mut(&guest_id)) {
                    g.loading = false;
                }
            }
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:set-zoom" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            let zoom = info.get("zoom").and_then(|v| v.as_f64()).unwrap_or(1.0).clamp(0.25, 5.0);
            if let Some(webview) = state.guest_webview(window_id, guest_id) {
                webview.set_zoom_level(zoom);
            }
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:set-muted" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            let muted = info.get("muted").and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(webview) = state.guest_webview(window_id, guest_id) {
                webview.set_is_muted(muted);
            }
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:focus" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            state.focus_guest(window_id, guest_id);
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:message" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            let ch = info.get("channel").and_then(|v| v.as_str()).unwrap_or("");
            let payload = info.get("payload").cloned().unwrap_or(Value::Null);
            state.send_guest_message(window_id, guest_id, ch, &payload);
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:exec" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            let code = info.get("code").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let webview = match state.guest_webview(window_id, guest_id) {
                Some(w) => w,
                None => {
                    state.resolve_shell(window_id, req_id, Err("Guest not found".into()));
                    return;
                }
            };
            let script = format!(
                "(function(){{ try {{ var __v = ({}); if (__v && typeof __v.then === 'function') {{ return __v.then(function(v){{ return JSON.stringify(v === undefined ? null : v); }}, function(e){{ return JSON.stringify({{__sgError: String(e && e.message || e)}}); }}); }} return JSON.stringify(__v === undefined ? null : __v); }} catch(e) {{ return JSON.stringify({{__sgError: String(e && e.message || e)}}); }} }})()",
                code
            );
            let state_cb = state.clone();
            webview.evaluate_javascript(
                &script,
                None,
                None,
                None::<&gio::Cancellable>,
                move |res| match res {
                    Ok(value) => {
                        let raw = state::jsc_to_json_string(&value).unwrap_or_else(|| "null".into());
                        match serde_json::from_str::<Value>(&raw) {
                            Ok(Value::Object(obj)) if obj.contains_key("__sgError") => {
                                let msg = obj
                                    .get("__sgError")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("JavaScript error")
                                    .to_string();
                                state_cb.resolve_shell(window_id, req_id, Err(msg));
                            }
                            Ok(val) => state_cb.resolve_shell(window_id, req_id, Ok(val)),
                            Err(_) => state_cb.resolve_shell(window_id, req_id, Ok(Value::String(raw))),
                        }
                    }
                    Err(err) => state_cb.resolve_shell(window_id, req_id, Err(err.message().to_string())),
                },
            );
        }
        "guest:find" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            let text = info.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let options = info.get("options").cloned().unwrap_or(json!({}));
            state.find_in_guest(window_id, guest_id, &text, &options);
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:stop-find" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            let action = info.get("action").and_then(|v| v.as_str()).unwrap_or("clearSelection");
            state.stop_find_in_guest(window_id, guest_id, action);
            state.resolve_shell(window_id, req_id, Ok(Value::Null));
        }
        "guest:register" => {
            let info = arg_obj(args, 0);
            let guest_id = info.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            let tab_id = info.get("tabId").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let mut windows = state.windows.borrow_mut();
            if let Some(g) = windows.get_mut(&window_id).and_then(|w| w.guests.get_mut(&guest_id)) {
                if !tab_id.is_empty() {
                    g.tab_id = tab_id;
                }
            }
            drop(windows);
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "guest:unregister" => {
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "app:bootstrap" => {
            let (profile_id, is_private, partition) = window_context(state, window_id);
            let mut payload = state.state_payload(&profile_id, window_id, is_private);
            let (extra, initial_urls, restore, maxed, fullscreen) = {
                let windows = state.windows.borrow();
                match windows.get(&window_id) {
                    Some(win) => (
                        json!({
                            "appVersion": "0.2.2",
                            "electron": "WebKitGTK 6.0",
                            "platform": "linux",
                            "isPrivate": is_private,
                            "profileId": profile_id,
                            "windowId": window_id,
                            "initialUrls": win.initial_urls,
                            "guestPreloadUrl": "",
                            "internalUrls": state.internal_urls(),
                            "restoreSession": win.restore_session,
                            "partition": partition,
                            "searchEngines": core::SEARCH_ENGINES.iter().map(|e| json!({"id": e.id, "name": e.name})).collect::<Vec<_>>(),
                            "backgrounds": defaults::backgrounds(),
                            "windowState": {"maximized": win.window.is_maximized(), "fullScreen": win.window.is_fullscreen()},
                            "dark": state.dark_mode(),
                            "downloadsActive": active_downloads_for(state, &profile_id)
                        }),
                        win.initial_urls.clone(),
                        win.restore_session,
                        win.window.is_maximized(),
                        win.window.is_fullscreen(),
                    ),
                    None => (json!({}), vec![], false, false, false),
                }
            };
            let _ = (initial_urls, restore, maxed, fullscreen);
            if let (Some(obj), Some(extra_obj)) = (payload.as_object_mut(), extra.as_object()) {
                for (k, v) in extra_obj {
                    obj.insert(k.clone(), v.clone());
                }
            }
            state.resolve_shell(window_id, req_id, Ok(payload));
        }
        "app:get-state" => {
            let (profile_id, is_private, _partition) = window_context(state, window_id);
            let payload = state.state_payload(&profile_id, window_id, is_private);
            state.resolve_shell(window_id, req_id, Ok(payload));
        }
        "window:control" => {
            let action = arg(args, 0).as_str().unwrap_or("").to_string();
            let handles = {
                let windows = state.windows.borrow();
                windows.get(&window_id).map(|win| (win.window.clone(), win.shell.clone()))
            };
            let Some((window, shell)) = handles else {
                state.resolve_shell(window_id, req_id, Ok(json!({"maximized": false, "fullScreen": false})));
                return;
            };
            match action.as_str() {
                "minimize" => window.minimize(),
                "maximize" => {
                    if window.is_fullscreen() {
                        window.set_fullscreened(false);
                        if window.is_maximized() {
                            window.unmaximize();
                        }
                    } else if window.is_maximized() {
                        window.unmaximize();
                    } else {
                        window.maximize();
                    }
                }
                "close" => {
                    window.close();
                    state.resolve_shell(window_id, req_id, Ok(json!({"maximized": false, "fullScreen": false})));
                    return;
                }
                "fullscreen" => {
                    window.set_fullscreened(!window.is_fullscreen());
                }
                "devtools" => {
                    let was_open = state
                        .windows
                        .borrow()
                        .get(&window_id)
                        .map(|w| w.shell_devtools_open)
                        .unwrap_or(false);
                    let open = if let Some(inspector) = shell.inspector() {
                        if was_open || inspector.is_attached() {
                            inspector.close();
                            false
                        } else {
                            inspector.show();
                            true
                        }
                    } else {
                        false
                    };
                    state.set_shell_devtools_open(window_id, open);
                }
                _ => {}
            }
            let maximized = window.is_maximized();
            let fullscreen = window.is_fullscreen();
            let devtools_open = state
                .windows
                .borrow()
                .get(&window_id)
                .map(|w| w.shell_devtools_open)
                .unwrap_or(false);
            state.on_window_state_changed(window_id);
            state.resolve_shell(window_id, req_id, Ok(json!({"maximized": maximized, "fullScreen": fullscreen, "devtoolsOpen": devtools_open})));
        }
        "app:new-window" => {
            let options = arg_obj(args, 0);
            let is_private = options.get("private").and_then(|v| v.as_bool()).unwrap_or(false);
            let urls: Vec<String> = options
                .get("urls")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            state.create_window(is_private, urls, None, None);
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "app:open-url" => {
            let options = arg_obj(args, 0);
            let raw = as_str_val(&options, "url").trim().to_string();
            let lower = raw.to_lowercase();
            if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") || lower.starts_with("tel:") {
                let _ = gio::AppInfo::launch_default_for_uri(&raw, None::<&gio::AppLaunchContext>);
                state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
            } else {
                state.resolve_shell(window_id, req_id, Ok(json!({"ok": false})));
            }
        }
        "app:show-item" => {
            let path = arg(args, 0).as_str().unwrap_or("");
            if !path.is_empty() {
                let file = gio::File::for_path(path);
                let launcher = gtk::FileLauncher::new(Some(&file));
                launcher.open_containing_folder(None::<&gtk::Window>, None::<&gio::Cancellable>, |_| {});
            }
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "app:reload" => {
            let shell = state.windows.borrow().get(&window_id).map(|w| w.shell.clone());
            if let Some(shell) = shell {
                shell.reload();
            }
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "app:quit" => {
            state.flush_store();
            state.app.quit();
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "settings:update" => {
            let patch = arg_obj(args, 0);
            let old_block = state
                .settings()
                .get("blockTrackers")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let merged = {
                let mut store = state.store.borrow_mut();
                store.update_settings(&patch)
            };
            save(state);
            let new_block = merged
                .get("blockTrackers")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            if old_block != new_block {
                net::apply_tracker_filter(state, new_block);
                let guest_ids: Vec<(u32, u64)> = state
                    .windows
                    .borrow()
                    .iter()
                    .flat_map(|(wid, w)| w.guests.keys().map(move |gid| (*wid, *gid)))
                    .collect();
                for (wid, gid) in guest_ids {
                    state.send_guest_message(wid, gid, "sg:config", &json!({"blockTrackers": new_block}));
                }
            }
            let (profile_id, _, _) = window_context(state, window_id);
            notify_store(state, &profile_id, json!({"settings": true}));
            state.resolve_shell(window_id, req_id, Ok(json!({"settings": merged})));
        }
        "profile:list" => {
            let profiles = state.store.borrow().get_profiles();
            state.resolve_shell(window_id, req_id, Ok(Value::Array(profiles)));
        }
        "profile:switch" => {
            let profile_id = arg(args, 0).as_str().unwrap_or("").to_string();
            let ok = {
                let mut store = state.store.borrow_mut();
                store.set_active_profile(&profile_id)
            };
            if !ok {
                state.resolve_shell(window_id, req_id, Ok(json!({"ok": false})));
                return;
            }
            save(state);
            let window_ids: Vec<(u32, bool)> = state
                .windows
                .borrow()
                .iter()
                .map(|(id, w)| (*id, w.is_private))
                .collect();
            for (wid, is_private) in window_ids {
                if is_private {
                    continue;
                }
                let partition = state.partition_for(&profile_id, false, wid);
                {
                    let mut windows = state.windows.borrow_mut();
                    if let Some(win) = windows.get_mut(&wid) {
                        win.profile_id = profile_id.clone();
                        win.partition = partition;
                        win.initial_urls.clear();
                        win.restore_session = false;
                    }
                }
                state.destroy_window_guests(wid);
                state.send_shell_event(wid, "app:profile-changed", &json!({"profileId": profile_id}));
            }
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true, "profileId": profile_id})));
        }
        "profile:create" => {
            let input = arg_obj(args, 0);
            let name = clean_text_arg(input.get("name"), 40);
            if name.is_empty() {
                state.resolve_shell(window_id, req_id, Err("Profile name is required".into()));
                return;
            }
            let uid = core::uid("");
            let id_num: String = uid.chars().skip(1).take(8).collect();
            let id = format!("p_{}", id_num);
            let color = match input.get("color").and_then(|v| v.as_str()) {
                Some(c) if core::is_hex_color(c) => c.to_string(),
                _ => core::palette_color(&name),
            };
            let icon = match input.get("icon").and_then(|v| v.as_str()) {
                Some(i) if ["person", "briefcase", "star", "book", "heart", "game"].contains(&i) => i.to_string(),
                _ => "person".to_string(),
            };
            let profile = json!({"id": id, "name": name, "color": color, "icon": icon});
            {
                let mut store = state.store.borrow_mut();
                store.add_profile(profile.clone());
            }
            save(state);
            let active = state.active_profile();
            notify_store(state, &active, Value::Null);
            state.resolve_shell(window_id, req_id, Ok(profile));
        }
        "profile:delete" => {
            let profile_id = arg(args, 0).as_str().unwrap_or("").to_string();
            if profile_id == "personal" {
                state.resolve_shell(window_id, req_id, Ok(json!({"ok": false, "reason": "default"})));
                return;
            }
            let was_active = {
                let mut store = state.store.borrow_mut();
                let was = store.active_profile() == profile_id;
                let ok = store.remove_profile(&profile_id);
                if ok {
                    save(state);
                }
                (ok, was)
            };
            let (ok, was_active) = was_active;
            if ok {
                let partition = state.partition_for(&profile_id, false, 0);
                state.clear_session_data(&partition, true);
                if was_active {
                    let new_active = state.active_profile();
                    let window_ids: Vec<(u32, bool)> = state
                        .windows
                        .borrow()
                        .iter()
                        .map(|(id, w)| (*id, w.is_private))
                        .collect();
                    for (wid, is_private) in window_ids {
                        if is_private {
                            continue;
                        }
                        let partition = state.partition_for(&new_active, false, wid);
                        {
                            let mut windows = state.windows.borrow_mut();
                            if let Some(win) = windows.get_mut(&wid) {
                                win.profile_id = new_active.clone();
                                win.partition = partition;
                                win.initial_urls.clear();
                            }
                        }
                        state.destroy_window_guests(wid);
                        state.send_shell_event(wid, "app:profile-changed", &json!({"profileId": new_active}));
                    }
                } else {
                    let active = state.active_profile();
                    notify_store(state, &active, Value::Null);
                }
            }
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": ok})));
        }
        "favorites:list" => {
            let (profile_id, _, _) = window_context(state, window_id);
            let data = state.profile_data(Some(&profile_id));
            state.resolve_shell(window_id, req_id, Ok(data.get("favorites").cloned().unwrap_or(json!([]))));
        }
        "favorites:add" => {
            let input = arg_obj(args, 0);
            let url = core::clean_site_url(as_str_val(&input, "url"));
            if url.is_empty() {
                state.resolve_shell(window_id, req_id, Err("Некорректный адрес".into()));
                return;
            }
            let (profile_id, _, _) = window_context(state, window_id);
            let favorite = {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if !data.get("favorites").map(|v| v.is_array()).unwrap_or(false) {
                        data["favorites"] = json!([]);
                    }
                    if let Some(existing) = data
                        .get("favorites")
                        .and_then(|v| v.as_array())
                        .and_then(|arr| arr.iter().find(|f| f.get("url").and_then(|v| v.as_str()) == Some(url.as_str())))
                    {
                        return existing.clone();
                    }
                    if data
                        .get("favorites")
                        .and_then(|v| v.as_array())
                        .map(|arr| arr.len() >= 16)
                        .unwrap_or(false)
                    {
                        return Value::Null;
                    }
                    let title_in = clean_text_arg(input.get("title"), 80);
                    let title = if title_in.is_empty() { core::title_from_url(&url) } else { title_in };
                    let color = match input.get("color").and_then(|v| v.as_str()) {
                        Some(c) if core::is_hex_color(c) => c.to_string(),
                        _ => core::palette_color(&core::host_of(&url)),
                    };
                    let text_color = input
                        .get("textColor")
                        .and_then(|v| v.as_str())
                        .map(String::from)
                        .unwrap_or_else(|| if color.to_lowercase() == "#f5f5f7" { "#1d1d1f".into() } else { "#ffffff".into() });
                    let glyph = title
                        .trim()
                        .chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "•".into());
                    let item = json!({
                        "id": core::uid("fav"),
                        "title": title,
                        "url": url,
                        "color": color,
                        "textColor": text_color,
                        "glyph": glyph,
                        "favicon": true
                    });
                    if let Some(arr) = data.get_mut("favorites").and_then(|v| v.as_array_mut()) {
                        arr.push(item.clone());
                    }
                    item
                })
            };
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(favorite));
        }
        "favorites:update" => {
            let item = arg_obj(args, 0);
            let id = as_str_val(&item, "id").to_string();
            let (profile_id, _, _) = window_context(state, window_id);
            let updated = {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    let arr = data.get_mut("favorites").and_then(|v| v.as_array_mut());
                    let Some(arr) = arr else { return Value::Null };
                    let Some(idx) = arr.iter().position(|f| f.get("id").and_then(|v| v.as_str()) == Some(id.as_str())) else { return Value::Null };
                    let old_url = arr[idx].get("url").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let old_title = arr[idx].get("title").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let old_color = arr[idx].get("color").and_then(|v| v.as_str()).unwrap_or("#0a84ff").to_string();
                    let url = {
                        let u = core::clean_site_url(as_str_val(&item, "url"));
                        if u.is_empty() { old_url } else { u }
                    };
                    let title_in = clean_text_arg(item.get("title"), 80);
                    let title = if title_in.is_empty() { old_title } else { title_in };
                    let color = match item.get("color").and_then(|v| v.as_str()) {
                        Some(c) if core::is_hex_color(c) => c.to_string(),
                        _ => old_color,
                    };
                    let glyph_in = clean_text_arg(item.get("glyph"), 3).to_uppercase();
                    let glyph = if glyph_in.is_empty() {
                        title.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default()
                    } else {
                        glyph_in
                    };
                    arr[idx]["title"] = json!(title);
                    arr[idx]["url"] = json!(url);
                    arr[idx]["color"] = json!(color);
                    arr[idx]["glyph"] = json!(glyph);
                    arr[idx].clone()
                })
            };
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(updated));
        }
        "favorites:remove" => {
            let id = arg(args, 0).as_str().unwrap_or("").to_string();
            let (profile_id, _, _) = window_context(state, window_id);
            {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if let Some(arr) = data.get_mut("favorites").and_then(|v| v.as_array_mut()) {
                        arr.retain(|f| f.get("id").and_then(|v| v.as_str()) != Some(id.as_str()));
                    }
                });
            }
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "bookmarks:add" => {
            let input = arg_obj(args, 0);
            let url = core::clean_site_url(as_str_val(&input, "url"));
            if url.is_empty() {
                state.resolve_shell(window_id, req_id, Err("Некорректный адрес".into()));
                return;
            }
            let (profile_id, _, _) = window_context(state, window_id);
            let bookmark = {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if !data.get("bookmarks").map(|v| v.is_array()).unwrap_or(false) {
                        data["bookmarks"] = json!([]);
                    }
                    if let Some(existing) = data
                        .get_mut("bookmarks")
                        .and_then(|v| v.as_array_mut())
                        .and_then(|arr| arr.iter_mut().find(|b| b.get("url").and_then(|v| v.as_str()) == Some(url.as_str())))
                    {
                        let title_in = clean_text_arg(input.get("title"), 160);
                        if !title_in.is_empty() {
                            existing["title"] = json!(title_in);
                        }
                        return existing.clone();
                    }
                    let title_in = clean_text_arg(input.get("title"), 160);
                    let title = if title_in.is_empty() { core::title_from_url(&url) } else { title_in };
                    let folder = clean_text_arg(input.get("folder"), 80);
                    let item = json!({
                        "id": core::uid("bm"),
                        "title": title,
                        "url": url,
                        "folder": folder,
                        "topic": core::topic_for_url(&url, &title),
                        "addedAt": defaults::now_ms()
                    });
                    if let Some(arr) = data.get_mut("bookmarks").and_then(|v| v.as_array_mut()) {
                        arr.insert(0, item.clone());
                    }
                    item
                })
            };
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(bookmark));
        }
        "bookmarks:update" => {
            let input = arg_obj(args, 0);
            let id = as_str_val(&input, "id").to_string();
            let (profile_id, _, _) = window_context(state, window_id);
            let updated = {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    let arr = data.get_mut("bookmarks").and_then(|v| v.as_array_mut());
                    let Some(arr) = arr else { return Value::Null };
                    let Some(idx) = arr.iter().position(|b| b.get("id").and_then(|v| v.as_str()) == Some(id.as_str())) else { return Value::Null };
                    let old_title = arr[idx].get("title").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let old_url = arr[idx].get("url").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let title_in = clean_text_arg(input.get("title"), 160);
                    let title = if title_in.is_empty() { old_title } else { title_in };
                    let url_in = core::clean_site_url(as_str_val(&input, "url"));
                    let url = if url_in.is_empty() { old_url } else { url_in };
                    let folder = clean_text_arg(input.get("folder"), 80);
                    arr[idx]["title"] = json!(title);
                    arr[idx]["url"] = json!(url);
                    arr[idx]["folder"] = json!(folder);
                    arr[idx]["topic"] = json!(core::topic_for_url(&url, &title));
                    arr[idx].clone()
                })
            };
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(updated));
        }
        "bookmarks:remove" => {
            let id = arg(args, 0).as_str().unwrap_or("").to_string();
            let (profile_id, _, _) = window_context(state, window_id);
            {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if let Some(arr) = data.get_mut("bookmarks").and_then(|v| v.as_array_mut()) {
                        arr.retain(|b| b.get("id").and_then(|v| v.as_str()) != Some(id.as_str()));
                    }
                });
            }
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "reading:add" => {
            let input = arg_obj(args, 0);
            let url = core::clean_site_url(as_str_val(&input, "url"));
            if url.is_empty() {
                state.resolve_shell(window_id, req_id, Err("Некорректный адрес".into()));
                return;
            }
            let (profile_id, _, _) = window_context(state, window_id);
            let item = {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if !data.get("readingList").map(|v| v.is_array()).unwrap_or(false) {
                        data["readingList"] = json!([]);
                    }
                    if let Some(existing) = data
                        .get("readingList")
                        .and_then(|v| v.as_array())
                        .and_then(|arr| arr.iter().find(|r| r.get("url").and_then(|v| v.as_str()) == Some(url.as_str())))
                    {
                        return existing.clone();
                    }
                    let title_in = clean_text_arg(input.get("title"), 180);
                    let title = if title_in.is_empty() { core::title_from_url(&url) } else { title_in };
                    let host = core::host_of(&url);
                    let excerpt_in = clean_text_arg(input.get("excerpt"), 240);
                    let excerpt = if excerpt_in.is_empty() { format!("Сохранено со страницы {}", host) } else { excerpt_in };
                    let glyph = title
                        .trim()
                        .chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "•".into());
                    let entry = json!({
                        "id": core::uid("read"),
                        "title": title,
                        "url": url,
                        "excerpt": excerpt,
                        "domain": host,
                        "color": core::palette_color(&host),
                        "glyph": glyph,
                        "addedAt": defaults::now_ms(),
                        "read": false
                    });
                    if let Some(arr) = data.get_mut("readingList").and_then(|v| v.as_array_mut()) {
                        arr.insert(0, entry.clone());
                    }
                    entry
                })
            };
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(item));
        }
        "reading:update" => {
            let input = arg_obj(args, 0);
            let id = as_str_val(&input, "id").to_string();
            let (profile_id, _, _) = window_context(state, window_id);
            {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if let Some(arr) = data.get_mut("readingList").and_then(|v| v.as_array_mut()) {
                        if let Some(item) = arr.iter_mut().find(|r| r.get("id").and_then(|v| v.as_str()) == Some(id.as_str())) {
                            if let Some(read) = input.get("read").and_then(|v| v.as_bool()) {
                                item["read"] = json!(read);
                            }
                            if let Some(title) = input.get("title").and_then(|v| v.as_str()) {
                                item["title"] = json!(core::clean_text_str(title, 180));
                            }
                            if let Some(excerpt) = input.get("excerpt").and_then(|v| v.as_str()) {
                                item["excerpt"] = json!(core::clean_text_str(excerpt, 240));
                            }
                        }
                    }
                });
            }
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "reading:remove" => {
            let id = arg(args, 0).as_str().unwrap_or("").to_string();
            let (profile_id, _, _) = window_context(state, window_id);
            {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if let Some(arr) = data.get_mut("readingList").and_then(|v| v.as_array_mut()) {
                        arr.retain(|r| r.get("id").and_then(|v| v.as_str()) != Some(id.as_str()));
                    }
                });
            }
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "history:list" => {
            let (profile_id, _, _) = window_context(state, window_id);
            let data = state.profile_data(Some(&profile_id));
            state.resolve_shell(window_id, req_id, Ok(data.get("history").cloned().unwrap_or(json!([]))));
        }
        "history:add" => {
            let input = arg_obj(args, 0);
            let url = core::clean_url(as_str_val(&input, "url"));
            if url.is_empty() {
                state.resolve_shell(window_id, req_id, Ok(Value::Null));
                return;
            }
            let (profile_id, is_private, _) = window_context(state, window_id);
            if is_private {
                state.resolve_shell(window_id, req_id, Ok(Value::Null));
                return;
            }
            let title_in = clean_text_arg(input.get("title"), 240);
            let entry = {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if !data.get("history").map(|v| v.is_array()).unwrap_or(false) {
                        data["history"] = json!([]);
                    }
                    let arr = data.get_mut("history").and_then(|v| v.as_array_mut()).unwrap();
                    let now = defaults::now_ms();
                    if let Some(idx) = arr.iter().position(|h| h.get("url").and_then(|v| v.as_str()) == Some(url.as_str())) {
                        let mut existing = arr.remove(idx);
                        let title = if title_in.is_empty() {
                            existing.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string()
                        } else {
                            title_in.clone()
                        };
                        let title = if title.is_empty() { core::title_from_url(&url) } else { title };
                        let count = existing.get("visitCount").and_then(|v| v.as_i64()).unwrap_or(1) + 1;
                        existing["title"] = json!(title);
                        existing["visitedAt"] = json!(now);
                        existing["visitCount"] = json!(count);
                        existing["topic"] = json!(core::topic_for_url(&url, &title));
                        arr.insert(0, existing.clone());
                        return existing;
                    }
                    let title = if title_in.is_empty() { core::title_from_url(&url) } else { title_in };
                    let item = json!({
                        "id": core::uid("h"),
                        "title": title,
                        "url": url,
                        "visitedAt": now,
                        "visitCount": 1,
                        "topic": core::topic_for_url(&url, &title)
                    });
                    arr.insert(0, item.clone());
                    if arr.len() > 5000 {
                        arr.truncate(5000);
                    }
                    item
                })
            };
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(entry));
        }
        "history:remove" => {
            let id = arg(args, 0).as_str().unwrap_or("").to_string();
            let (profile_id, _, _) = window_context(state, window_id);
            {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if let Some(arr) = data.get_mut("history").and_then(|v| v.as_array_mut()) {
                        arr.retain(|h| h.get("id").and_then(|v| v.as_str()) != Some(id.as_str()));
                    }
                });
            }
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "history:clear" => {
            let options = arg_obj(args, 0);
            let range = options.get("range").and_then(|v| v.as_str()).unwrap_or("all").to_string();
            let (profile_id, _, _) = window_context(state, window_id);
            let now = defaults::now_ms();
            let cutoff = match range.as_str() {
                "hour" => now - 3_600_000,
                "today" => core::start_of_today_ms(),
                "week" => now - 7 * 24 * 3_600_000,
                _ => 0,
            };
            let site = options
                .get("site")
                .or_else(|| options.get("host"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_lowercase());
            {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if let Some(arr) = data.get_mut("history").and_then(|v| v.as_array_mut()) {
                        if let Some(site) = site.as_ref() {
                            arr.retain(|h| core::host_of(h.get("url").and_then(|v| v.as_str()).unwrap_or("")) != *site);
                        } else if range == "all" {
                            arr.clear();
                        } else {
                            arr.retain(|h| h.get("visitedAt").and_then(|v| v.as_i64()).unwrap_or(0) < cutoff);
                        }
                    }
                });
            }
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "closed:push" => {
            let input = arg_obj(args, 0);
            let url = as_str_val(&input, "url").to_string();
            if url.is_empty() {
                state.resolve_shell(window_id, req_id, Ok(json!({"ok": false})));
                return;
            }
            let (profile_id, is_private, _) = window_context(state, window_id);
            if is_private {
                state.resolve_shell(window_id, req_id, Ok(json!({"ok": true, "ephemeral": true})));
                return;
            }
            let title = clean_text_arg(input.get("title"), 240);
            let pinned = input.get("pinned").and_then(|v| v.as_bool()).unwrap_or(false);
            {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if !data.get("closedTabs").map(|v| v.is_array()).unwrap_or(false) {
                        data["closedTabs"] = json!([]);
                    }
                    let item = json!({
                        "id": core::uid("ct"),
                        "url": url,
                        "title": if title.is_empty() { core::title_from_url(&url) } else { title.clone() },
                        "closedAt": defaults::now_ms(),
                        "topic": core::topic_for_url(&url, &title),
                        "pinned": pinned
                    });
                    if let Some(arr) = data.get_mut("closedTabs").and_then(|v| v.as_array_mut()) {
                        arr.insert(0, item);
                        if arr.len() > 30 {
                            arr.truncate(30);
                        }
                    }
                });
            }
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "closed:list" => {
            let (profile_id, _, _) = window_context(state, window_id);
            let data = state.profile_data(Some(&profile_id));
            state.resolve_shell(window_id, req_id, Ok(data.get("closedTabs").cloned().unwrap_or(json!([]))));
        }
        "closed:pop" => {
            let (profile_id, is_private, _) = window_context(state, window_id);
            if is_private {
                state.resolve_shell(window_id, req_id, Ok(Value::Null));
                return;
            }
            let item = {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if let Some(arr) = data.get_mut("closedTabs").and_then(|v| v.as_array_mut()) {
                        if !arr.is_empty() {
                            return arr.remove(0);
                        }
                    }
                    Value::Null
                })
            };
            if item.is_null() {
                state.resolve_shell(window_id, req_id, Ok(Value::Null));
            } else {
                save(state);
                notify_profile(state, &profile_id, json!({"data": true}));
                state.resolve_shell(window_id, req_id, Ok(item));
            }
        }
        "session:save" => {
            let session = arg_obj(args, 0);
            let (profile_id, is_private, _) = window_context(state, window_id);
            if is_private {
                state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
                return;
            }
            let tabs_in = session.get("tabs").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let mut tabs: Vec<Value> = Vec::new();
            for tab in tabs_in.into_iter().take(60) {
                let url = tab.get("url").and_then(|v| v.as_str()).unwrap_or("").chars().take(4096).collect::<String>();
                if url.is_empty() {
                    continue;
                }
                let valid = if core::is_internal_url(&url) {
                    url.starts_with("serengeti://start")
                } else {
                    let l = url.to_lowercase();
                    l.starts_with("http://") || l.starts_with("https://")
                };
                if !valid {
                    continue;
                }
                tabs.push(json!({
                    "url": url,
                    "title": clean_text_arg(tab.get("title"), 240),
                    "pinned": tab.get("pinned").and_then(|v| v.as_bool()).unwrap_or(false),
                    "groupId": tab.get("groupId").cloned().unwrap_or(Value::Null)
                }));
            }
            let groups_in = session.get("groups").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let mut groups: Vec<Value> = Vec::new();
            for group in groups_in.into_iter().take(40) {
                let name = clean_text_arg(group.get("name"), 40);
                let color = match group.get("color").and_then(|v| v.as_str()) {
                    Some(c) if core::is_hex_color(c) => c.to_string(),
                    _ => "#0a84ff".to_string(),
                };
                let indexes: Vec<Value> = group
                    .get("tabIndexes")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        let mut set = Vec::new();
                        for v in arr {
                            if let Some(n) = v.as_i64() {
                                if n >= 0 && (n as usize) < tabs.len() && !set.contains(&json!(n)) {
                                    set.push(json!(n));
                                }
                            }
                        }
                        set
                    })
                    .unwrap_or_default();
                if indexes.is_empty() {
                    continue;
                }
                groups.push(json!({
                    "id": group.get("id").and_then(|v| v.as_str()).map(String::from).unwrap_or_else(|| core::uid("grp")),
                    "name": if name.is_empty() { "Группа".to_string() } else { name },
                    "color": color,
                    "order": group.get("order").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    "tabIndexes": indexes
                }));
            }
            let active_index = session
                .get("activeIndex")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0)
                .max(0.0)
                .min((tabs.len().saturating_sub(1)) as f64) as i64;
            let sidebar_open = session.get("sidebarOpen").and_then(|v| v.as_bool()).unwrap_or(false);
            {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    data["session"] = json!({
                        "tabs": tabs,
                        "groups": groups,
                        "activeIndex": active_index,
                        "savedAt": defaults::now_ms(),
                        "sidebarOpen": sidebar_open
                    });
                });
            }
            save(state);
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "groups:save" => {
            let groups_in = arg(args, 0).as_array().cloned().unwrap_or_default();
            let (profile_id, _, _) = window_context(state, window_id);
            let mut cleaned: Vec<Value> = Vec::new();
            for g in groups_in.into_iter().take(40) {
                let name = clean_text_arg(g.get("name"), 40);
                let color = match g.get("color").and_then(|v| v.as_str()) {
                    Some(c) if core::is_hex_color(c) => c.to_string(),
                    _ => "#0a84ff".to_string(),
                };
                let tab_ids: Vec<Value> = g
                    .get("tabIds")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().take(100).map(|v| json!(v.as_str().unwrap_or(""))).collect())
                    .unwrap_or_default();
                cleaned.push(json!({
                    "id": g.get("id").and_then(|v| v.as_str()).map(String::from).unwrap_or_else(|| core::uid("grp")),
                    "name": if name.is_empty() { "Группа".to_string() } else { name },
                    "color": color,
                    "tabIds": tab_ids,
                    "order": g.get("order").and_then(|v| v.as_f64()).unwrap_or(0.0)
                }));
            }
            {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    data["groups"] = Value::Array(cleaned);
                });
            }
            save(state);
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "recent-topics:save" => {
            let topics = arg(args, 0).as_array().cloned().unwrap_or_default();
            let (profile_id, _, _) = window_context(state, window_id);
            {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    data["recentTopics"] = Value::Array(topics.into_iter().take(20).collect());
                });
            }
            save(state);
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "privacy:get" => {
            let (profile_id, is_private, _) = window_context(state, window_id);
            let privacy = if is_private {
                state.get_private_privacy(window_id)
            } else {
                state.profile_data(Some(&profile_id)).get("privacy").cloned().unwrap_or_else(crate::store::fresh_privacy)
            };
            state.resolve_shell(window_id, req_id, Ok(privacy));
        }
        "privacy:clear" => {
            let (profile_id, is_private, _) = window_context(state, window_id);
            let privacy = if is_private {
                let fresh = crate::store::fresh_privacy();
                state.private_privacy.borrow_mut().insert(window_id, fresh.clone());
                fresh
            } else {
                {
                    let mut store = state.store.borrow_mut();
                    store.update_profile(Some(&profile_id), |data| {
                        data["privacy"] = crate::store::fresh_privacy();
                    });
                }
                save(state);
                crate::store::fresh_privacy()
            };
            state.broadcast_to_profile(
                &profile_id,
                "privacy:changed",
                &json!({"profileId": profile_id, "privacy": privacy}),
            );
            state.resolve_shell(window_id, req_id, Ok(json!({"privacy": privacy})));
        }
        "site:settings" => {
            let input = arg_obj(args, 0);
            let host = as_str_val(&input, "host").to_lowercase();
            let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
            if host.is_empty() {
                state.resolve_shell(window_id, req_id, Err("host is required".into()));
                return;
            }
            let (profile_id, _, _) = window_context(state, window_id);
            let updated = {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if !data.get("siteSettings").map(|v| v.is_object()).unwrap_or(false) {
                        data["siteSettings"] = json!({});
                    }
                    if !data["siteSettings"].get(&host).map(|v| v.is_object()).unwrap_or(false) {
                        data["siteSettings"][&host] = json!({});
                    }
                    let site = &mut data["siteSettings"][&host];
                    if let Some(perms) = input.get("permissions").and_then(|v| v.as_object()) {
                        if !site.get("permissions").map(|v| v.is_object()).unwrap_or(false) {
                            site["permissions"] = json!({});
                        }
                        let perms_map = site["permissions"].as_object_mut().unwrap();
                        for (perm, value) in perms {
                            if value.as_str() == Some("allow") || value.as_str() == Some("deny") {
                                perms_map.insert(perm.clone(), value.clone());
                            } else {
                                perms_map.remove(perm);
                            }
                        }
                    }
                    for key in ["zoom", "autoplay", "contentBlockers", "adaptiveDarkMode", "notifications"] {
                        if let Some(v) = input.get(key) {
                            site[key] = v.clone();
                        }
                    }
                    site.clone()
                })
            };
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(updated));
        }
        "downloads:list" => {
            let downloads = state.downloads_for_window(window_id);
            state.resolve_shell(window_id, req_id, Ok(Value::Array(downloads)));
        }
        "downloads:clear" => {
            let (profile_id, is_private, _) = window_context(state, window_id);
            if is_private {
                let list = state.get_private_downloads(window_id);
                let keep: Vec<Value> = list
                    .into_iter()
                    .filter(|d| matches!(d.get("state").and_then(|v| v.as_str()), Some("progressing") | Some("paused")))
                    .collect();
                state.private_downloads.borrow_mut().insert(window_id, keep);
            } else {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if let Some(arr) = data.get_mut("downloads").and_then(|v| v.as_array_mut()) {
                        arr.retain(|d| matches!(d.get("state").and_then(|v| v.as_str()), Some("progressing") | Some("paused")));
                    }
                });
            }
            save(state);
            state.broadcast_downloads(&profile_id, if is_private { Some(window_id) } else { None });
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "downloads:cancel" => {
            let id = arg(args, 0).as_str().unwrap_or("").to_string();
            if let Some(download) = state.downloads_active.borrow().get(&id).cloned() {
                download.cancel();
            } else {
                let (profile_id, is_private, _) = window_context(state, window_id);
                state.set_download_record_field(window_id, &profile_id, is_private, &id, "state", json!("cancelled"));
                save(state);
                state.broadcast_downloads(&profile_id, if is_private { Some(window_id) } else { None });
            }
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "downloads:open" => {
            let id = arg(args, 0).as_str().unwrap_or("");
            let record = state.find_download_record(id);
            if let Some(path) = record.and_then(|r| r.get("path").and_then(|v| v.as_str()).map(String::from)) {
                let file = gio::File::for_path(&path);
                let launcher = gtk::FileLauncher::new(Some(&file));
                launcher.launch(None::<&gtk::Window>, None::<&gio::Cancellable>, |_| {});
            }
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "downloads:show" => {
            let id = arg(args, 0).as_str().unwrap_or("");
            let record = state.find_download_record(id);
            if let Some(path) = record.and_then(|r| r.get("path").and_then(|v| v.as_str()).map(String::from)) {
                let file = gio::File::for_path(&path);
                let launcher = gtk::FileLauncher::new(Some(&file));
                launcher.open_containing_folder(None::<&gtk::Window>, None::<&gio::Cancellable>, |_| {});
            }
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "passwords:list" => {
            let (profile_id, _, _) = window_context(state, window_id);
            let data = state.profile_data(Some(&profile_id));
            let list: Vec<Value> = data
                .get("passwords")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .map(|p| {
                            json!({
                                "id": p.get("id"),
                                "site": p.get("site"),
                                "username": p.get("username"),
                                "note": p.get("note").cloned().unwrap_or(json!("")),
                                "updatedAt": p.get("updatedAt")
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            state.resolve_shell(window_id, req_id, Ok(Value::Array(list)));
        }
        "passwords:add" => {
            let input = arg_obj(args, 0);
            let site = clean_text_arg(input.get("site"), 200).to_lowercase();
            let site = site.strip_prefix("www.").unwrap_or(&site).to_string();
            let username = clean_text_arg(input.get("username"), 200);
            let password = as_str_val(&input, "password").to_string();
            if site.is_empty() || password.is_empty() {
                state.resolve_shell(window_id, req_id, Err("Укажите сайт и пароль".into()));
                return;
            }
            let (profile_id, _, _) = window_context(state, window_id);
            let secret = core::base64_encode(password.as_bytes());
            let note = clean_text_arg(input.get("note"), 200);
            let item = {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if !data.get("passwords").map(|v| v.is_array()).unwrap_or(false) {
                        data["passwords"] = json!([]);
                    }
                    let arr = data.get_mut("passwords").and_then(|v| v.as_array_mut()).unwrap();
                    if let Some(existing) = arr.iter_mut().find(|p| {
                        p.get("site").and_then(|v| v.as_str()) == Some(site.as_str())
                            && p.get("username").and_then(|v| v.as_str()) == Some(username.as_str())
                    }) {
                        existing["note"] = json!(note);
                        existing["secret"] = json!(secret);
                        existing["enc"] = json!("b64");
                        existing["updatedAt"] = json!(defaults::now_ms());
                        return existing.clone();
                    }
                    let record = json!({
                        "id": core::uid("pw"),
                        "site": site,
                        "username": username,
                        "note": note,
                        "secret": secret,
                        "enc": "b64",
                        "updatedAt": defaults::now_ms()
                    });
                    arr.insert(0, record.clone());
                    record
                })
            };
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(
                window_id,
                req_id,
                Ok(json!({
                    "id": item.get("id"),
                    "site": item.get("site"),
                    "username": item.get("username"),
                    "note": item.get("note"),
                    "updatedAt": item.get("updatedAt")
                })),
            );
        }
        "passwords:remove" => {
            let id = arg(args, 0).as_str().unwrap_or("").to_string();
            let (profile_id, _, _) = window_context(state, window_id);
            {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if let Some(arr) = data.get_mut("passwords").and_then(|v| v.as_array_mut()) {
                        arr.retain(|p| p.get("id").and_then(|v| v.as_str()) != Some(id.as_str()));
                    }
                });
            }
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "passwords:reveal" => {
            let id = arg(args, 0).as_str().unwrap_or("");
            let (profile_id, _, _) = window_context(state, window_id);
            let data = state.profile_data(Some(&profile_id));
            let password = data
                .get("passwords")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.iter().find(|p| p.get("id").and_then(|v| v.as_str()) == Some(id)))
                .and_then(|p| p.get("secret").and_then(|v| v.as_str()))
                .and_then(|s| core::base64_decode(s))
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .unwrap_or_default();
            state.resolve_shell(window_id, req_id, Ok(json!({"password": password})));
        }
        "passwords:find" => {
            let (profile_id, is_private, _) = window_context(state, window_id);
            let autofill = state.settings().get("autofillPasswords").and_then(|v| v.as_bool()).unwrap_or(true);
            if is_private || !autofill {
                state.resolve_shell(window_id, req_id, Ok(json!([])));
                return;
            }
            let host = arg(args, 0).as_str().unwrap_or("").to_lowercase();
            let clean_host = host.strip_prefix("www.").unwrap_or(&host).to_string();
            if clean_host.is_empty() {
                state.resolve_shell(window_id, req_id, Ok(json!([])));
                return;
            }
            let data = state.profile_data(Some(&profile_id));
            let mut results = Vec::new();
            if let Some(arr) = data.get("passwords").and_then(|v| v.as_array()) {
                for p in arr {
                    let site = p.get("site").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    if site.is_empty() {
                        continue;
                    }
                    let matches = site == clean_host
                        || clean_host.ends_with(&format!(".{}", site))
                        || site.ends_with(&format!(".{}", clean_host));
                    if !matches {
                        continue;
                    }
                    let password = p
                        .get("secret")
                        .and_then(|v| v.as_str())
                        .and_then(|s| core::base64_decode(s))
                        .and_then(|bytes| String::from_utf8(bytes).ok())
                        .unwrap_or_default();
                    if !password.is_empty() {
                        results.push(json!({
                            "username": p.get("username").cloned().unwrap_or(json!("")),
                            "password": password
                        }));
                    }
                }
            }
            state.resolve_shell(window_id, req_id, Ok(Value::Array(results)));
        }
        "notes:list" => {
            let (profile_id, _, _) = window_context(state, window_id);
            let notes = state.profile_data(Some(&profile_id)).get("notes").cloned().unwrap_or(json!([]));
            state.resolve_shell(window_id, req_id, Ok(notes));
        }
        "notes:save" => {
            if !state.settings().get("quickNoteEnabled").and_then(|v| v.as_bool()).unwrap_or(true) {
                state.resolve_shell(window_id, req_id, Ok(Value::Null));
                return;
            }
            let input = arg_obj(args, 0);
            let (profile_id, _, _) = window_context(state, window_id);
            let text: String = as_str_val(&input, "text").chars().take(20000).collect();
            let title_in = clean_text_arg(input.get("title"), 160);
            let title = if title_in.is_empty() { "Быстрая заметка".to_string() } else { title_in };
            let url: String = as_str_val(&input, "url").chars().take(2048).collect();
            let note_id = input.get("id").and_then(|v| v.as_str()).map(String::from);
            let note = {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if !data.get("notes").map(|v| v.is_array()).unwrap_or(false) {
                        data["notes"] = json!([]);
                    }
                    let arr = data.get_mut("notes").and_then(|v| v.as_array_mut()).unwrap();
                    if let Some(id) = note_id.as_deref() {
                        if let Some(existing) = arr.iter_mut().find(|n| n.get("id").and_then(|v| v.as_str()) == Some(id)) {
                            existing["title"] = json!(title);
                            existing["text"] = json!(text);
                            existing["updatedAt"] = json!(defaults::now_ms());
                            if !url.is_empty() {
                                existing["url"] = json!(url);
                            }
                            return existing.clone();
                        }
                    }
                    let item = json!({
                        "id": core::uid("note"),
                        "title": title,
                        "text": text,
                        "url": url,
                        "createdAt": defaults::now_ms(),
                        "updatedAt": defaults::now_ms()
                    });
                    arr.insert(0, item.clone());
                    if arr.len() > 300 {
                        arr.truncate(300);
                    }
                    item
                })
            };
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(note));
        }
        "notes:remove" => {
            let id = arg(args, 0).as_str().unwrap_or("").to_string();
            let (profile_id, _, _) = window_context(state, window_id);
            {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if let Some(arr) = data.get_mut("notes").and_then(|v| v.as_array_mut()) {
                        arr.retain(|n| n.get("id").and_then(|v| v.as_str()) != Some(id.as_str()));
                    }
                });
            }
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "monitors:list" => {
            let (profile_id, _, _) = window_context(state, window_id);
            let monitors = state.profile_data(Some(&profile_id)).get("monitors").cloned().unwrap_or(json!([]));
            state.resolve_shell(window_id, req_id, Ok(monitors));
        }
        "monitors:add" => {
            let input = arg_obj(args, 0);
            let url = core::clean_site_url(as_str_val(&input, "url"));
            if url.is_empty() {
                state.resolve_shell(window_id, req_id, Err("Некорректный адрес".into()));
                return;
            }
            let (profile_id, _, _) = window_context(state, window_id);
            let page_title_in = clean_text_arg(input.get("pageTitle"), 180);
            let page_title = if page_title_in.is_empty() { core::title_from_url(&url) } else { page_title_in };
            let label_in = clean_text_arg(input.get("label"), 120);
            let label = if label_in.is_empty() { core::title_from_url(&url) } else { label_in };
            let query = clean_text_arg(input.get("query"), 200);
            let frequency = match input.get("frequency").and_then(|v| v.as_str()) {
                Some(f @ ("hourly" | "daily" | "weekly")) => f.to_string(),
                _ => "daily".to_string(),
            };
            let monitor = {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if !data.get("monitors").map(|v| v.is_array()).unwrap_or(false) {
                        data["monitors"] = json!([]);
                    }
                    let item = json!({
                        "id": core::uid("mon"),
                        "url": url,
                        "pageTitle": page_title,
                        "label": label,
                        "query": query,
                        "frequency": frequency,
                        "enabled": true,
                        "createdAt": defaults::now_ms(),
                        "lastChecked": 0,
                        "lastChanged": 0,
                        "lastHash": "",
                        "lastSnippet": "",
                        "changes": 0
                    });
                    let arr = data.get_mut("monitors").and_then(|v| v.as_array_mut()).unwrap();
                    arr.insert(0, item.clone());
                    if arr.len() > 50 {
                        arr.truncate(50);
                    }
                    item
                })
            };
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            let mid = monitor.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            state.check_monitors(Some(profile_id.clone()), Some(mid), false, None);
            state.resolve_shell(window_id, req_id, Ok(monitor));
        }
        "monitors:remove" => {
            let id = arg(args, 0).as_str().unwrap_or("").to_string();
            let (profile_id, _, _) = window_context(state, window_id);
            {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if let Some(arr) = data.get_mut("monitors").and_then(|v| v.as_array_mut()) {
                        arr.retain(|m| m.get("id").and_then(|v| v.as_str()) != Some(id.as_str()));
                    }
                });
            }
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "monitors:toggle" => {
            let input = arg_obj(args, 0);
            let id = as_str_val(&input, "id").to_string();
            let enabled = input.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
            let (profile_id, _, _) = window_context(state, window_id);
            {
                let mut store = state.store.borrow_mut();
                store.update_profile(Some(&profile_id), |data| {
                    if let Some(m) = data
                        .get_mut("monitors")
                        .and_then(|v| v.as_array_mut())
                        .and_then(|arr| arr.iter_mut().find(|m| m.get("id").and_then(|v| v.as_str()) == Some(id.as_str())))
                    {
                        m["enabled"] = json!(enabled);
                    }
                });
            }
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "monitors:check" => {
            let (profile_id, _, _) = window_context(state, window_id);
            let monitor_id = if arg(args, 0).is_null() { None } else { Some(arg(args, 0).as_str().unwrap_or("").to_string()) };
            let state_cb = state.clone();
            let profile_cb = profile_id.clone();
            state.check_monitors(
                Some(profile_id),
                monitor_id,
                true,
                Some(Box::new(move || {
                    let monitors = state_cb
                        .profile_data(Some(&profile_cb))
                        .get("monitors")
                        .cloned()
                        .unwrap_or(json!([]));
                    state_cb.resolve_shell(window_id, req_id, Ok(json!({"monitors": monitors})));
                })),
            );
        }
        "page:capture" => {
            let guest_id = match arg(args, 0) {
                Value::Number(n) => n.as_u64().unwrap_or(0),
                Value::String(s) => s.parse::<u64>().unwrap_or(0),
                _ => arg_obj(args, 0).get("guestId").and_then(|v| v.as_u64()).unwrap_or(0),
            };
            let webview = match state.guest_webview(window_id, guest_id) {
                Some(w) => w,
                None => {
                    state.resolve_shell(window_id, req_id, Ok(Value::Null));
                    return;
                }
            };
            let state_cb = state.clone();
            webview.snapshot(
                webkit::SnapshotRegion::Visible,
                webkit::SnapshotOptions::NONE,
                None::<&gio::Cancellable>,
                move |res| match res {
                    Ok(texture) => {
                        let data_url = capture_texture_data_url(&texture);
                        state_cb.resolve_shell(window_id, req_id, Ok(match data_url {
                            Some(url) => Value::String(url),
                            None => Value::Null,
                        }));
                    }
                    Err(_) => state_cb.resolve_shell(window_id, req_id, Ok(Value::Null)),
                },
            );
        }
        "page:save" => {
            let options = arg_obj(args, 0);
            let guest_id = options.get("guestId").and_then(|v| v.as_u64()).unwrap_or(0);
            let kind = if options.get("kind").and_then(|v| v.as_str()) == Some("html") { "html" } else { "pdf" };
            let suggested = core::sanitize_filename(options.get("suggestedName").and_then(|v| v.as_str()).unwrap_or("page"));
            let ext = if kind == "pdf" { ".pdf" } else { ".html" };
            let webview = match state.guest_webview(window_id, guest_id) {
                Some(w) => w,
                None => {
                    state.resolve_shell(window_id, req_id, Ok(json!({"ok": false})));
                    return;
                }
            };
            let parent = state.windows.borrow().get(&window_id).map(|w| w.window.clone());
            let downloads_file = gio::File::for_path(&state.downloads_dir);
            let dialog = gtk::FileDialog::builder()
                .title(if kind == "pdf" { "Сохранить в PDF" } else { "Сохранить страницу" })
                .initial_name(format!("{}{}", suggested, ext))
                .initial_folder(&downloads_file)
                .build();
            let state_cb = state.clone();
            dialog.save(parent.as_ref(), None::<&gio::Cancellable>, move |res| {
                let path = match res.ok().and_then(|f| f.path()) {
                    Some(p) => p,
                    None => {
                        state_cb.resolve_shell(window_id, req_id, Ok(json!({"ok": false})));
                        return;
                    }
                };
                let path_str = path.to_string_lossy().to_string();
                if kind == "html" {
                    let state_w = state_cb.clone();
                    let save_file = gio::File::for_path(&path);
                    webview.save_to_file(
                        &save_file,
                        webkit::SaveMode::Mhtml,
                        None::<&gio::Cancellable>,
                        move |res| {
                            let out = match res {
                                Ok(()) => json!({"ok": true, "path": path_str}),
                                Err(err) => json!({"ok": false, "error": err.message()}),
                            };
                            state_w.resolve_shell(window_id, req_id, Ok(out));
                        },
                    );
                } else {
                    let state_w = state_cb.clone();
                    let path_w = path.clone();
                    webview.snapshot(
                        webkit::SnapshotRegion::FullDocument,
                        webkit::SnapshotOptions::NONE,
                        None::<&gio::Cancellable>,
                        move |res| {
                            let out = match res {
                                Ok(texture) => {
                                    let png = texture.save_to_png_bytes();
                                    match write_pdf_from_png(&path_w, png.as_ref()) {
                                        Ok(()) => json!({"ok": true, "path": path_w.to_string_lossy()}),
                                        Err(err) => json!({"ok": false, "error": err}),
                                    }
                                }
                                Err(err) => json!({"ok": false, "error": err.message()}),
                            };
                            state_w.resolve_shell(window_id, req_id, Ok(out));
                        },
                    );
                }
            });
        }
        "page:print" => {
            let guest_id = match arg(args, 0) {
                Value::Number(n) => n.as_u64().unwrap_or(0),
                Value::String(s) => s.parse::<u64>().unwrap_or(0),
                _ => arg_obj(args, 0).get("guestId").and_then(|v| v.as_u64()).unwrap_or(0),
            };
            let webview = state.guest_webview(window_id, guest_id);
            if let Some(webview) = webview {
                let op = webkit::PrintOperation::new(&webview);
                let parent = state.windows.borrow().get(&window_id).map(|w| w.window.clone());
                op.run_dialog(parent.as_ref());
                state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
            } else {
                state.resolve_shell(window_id, req_id, Ok(json!({"ok": false})));
            }
        }
        "page:devtools" => {
            let guest_id = match arg(args, 0) {
                Value::Number(n) => n.as_u64().unwrap_or(0),
                Value::String(s) => s.parse::<u64>().unwrap_or(0),
                _ => arg_obj(args, 0).get("guestId").and_then(|v| v.as_u64()).unwrap_or(0),
            };
            if let Some(webview) = state.guest_webview(window_id, guest_id) {
                let was_open = state
                    .windows
                    .borrow()
                    .get(&window_id)
                    .and_then(|w| w.guests.get(&guest_id))
                    .map(|g| g.inspector_open)
                    .unwrap_or(false);
                let open = if let Some(inspector) = webview.inspector() {
                    if was_open || inspector.is_attached() {
                        inspector.close();
                        false
                    } else {
                        inspector.show();
                        true
                    }
                } else {
                    false
                };
                state.set_guest_inspector_open(window_id, guest_id, open);
                state.resolve_shell(window_id, req_id, Ok(json!({"ok": true, "open": open})));
            } else {
                state.resolve_shell(window_id, req_id, Ok(json!({"ok": false})));
            }
        }
        "search:suggest" => {
            let input = arg_obj(args, 0);
            let query = clean_text_arg(input.get("query"), 200);
            if query.is_empty() {
                state.resolve_shell(window_id, req_id, Ok(json!([])));
                return;
            }
            let engine_id = input.get("engine").and_then(|v| v.as_str()).unwrap_or("google");
            let engine = core::search_engine(engine_id);
            if engine.suggest_url.is_empty() {
                state.resolve_shell(window_id, req_id, Ok(json!([])));
                return;
            }
            let url = engine.suggest_url.replacen("%s", &core::encode_component(&query), 1);
            let state_cb = state.clone();
            let engine_id_owned = engine.id.to_string();
            net::http_get_async(url, Some("Mozilla/5.0".into()), 2, move |res| {
                let mut out: Vec<Value> = Vec::new();
                if let Ok(bytes) = res {
                    if let Ok(parsed) = serde_json::from_slice::<Value>(&bytes) {
                        let list = net::parse_suggest(&engine_id_owned, &parsed);
                        for item in list {
                            let cleaned = core::clean_text_str(&item, 160);
                            if !cleaned.is_empty() {
                                out.push(Value::String(cleaned));
                            }
                            if out.len() >= 8 {
                                break;
                            }
                        }
                    }
                }
                state_cb.resolve_shell(window_id, req_id, Ok(Value::Array(out)));
            });
        }
        "clipboard:write" => {
            let text = arg(args, 0).as_str().unwrap_or("").to_string();
            if let Some(display) = gdk::Display::default() {
                display.clipboard().set_text(&text);
            }
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "clipboard:read" => {
            let state_cb = state.clone();
            if let Some(display) = gdk::Display::default() {
                let clipboard = display.clipboard();
                clipboard.read_text_async(None::<&gio::Cancellable>, move |res| {
                    let text = res.ok().flatten().map(|s| s.to_string()).unwrap_or_default();
                    state_cb.resolve_shell(window_id, req_id, Ok(json!({"text": text})));
                });
            } else {
                state.resolve_shell(window_id, req_id, Ok(json!({"text": ""})));
            }
        }
        "dialog:open-files" => {
            let parent = state.windows.borrow().get(&window_id).map(|w| w.window.clone());
            let filter_web = gtk::FileFilter::new();
            filter_web.set_name(Some("Веб-страницы"));
            for ext in ["html", "htm", "xhtml", "svg", "pdf", "txt", "webp", "png", "jpg", "jpeg"] {
                filter_web.add_suffix(ext);
            }
            let filter_all = gtk::FileFilter::new();
            filter_all.set_name(Some("Все файлы"));
            filter_all.add_pattern("*");
            let model = gio::ListStore::new::<gtk::FileFilter>();
            model.append(&filter_web);
            model.append(&filter_all);
            let dialog = gtk::FileDialog::builder()
                .title("Открыть файл")
                .modal(true)
                .filters(&model)
                .build();
            let state_cb = state.clone();
            dialog.open_multiple(parent.as_ref(), None::<&gio::Cancellable>, move |res| {
                let mut files = Vec::new();
                if let Ok(list) = res {
                    let n = list.n_items();
                    for i in 0..n {
                        if let Some(file) = list.item(i).and_then(|o| o.downcast::<gio::File>().ok()) {
                            if let Some(path) = file.path() {
                                let url = url::Url::from_file_path(&path)
                                    .map(|u| u.to_string())
                                    .unwrap_or_default();
                                files.push(json!({"path": path.to_string_lossy(), "url": url}));
                            }
                        }
                    }
                }
                state_cb.resolve_shell(window_id, req_id, Ok(Value::Array(files)));
            });
        }
        "background:choose" => {
            let parent = state.windows.borrow().get(&window_id).map(|w| w.window.clone());
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("Изображения"));
            for ext in ["png", "jpg", "jpeg", "webp", "gif", "bmp", "avif"] {
                filter.add_suffix(ext);
            }
            let model = gio::ListStore::new::<gtk::FileFilter>();
            model.append(&filter);
            let dialog = gtk::FileDialog::builder()
                .title("Выбрать обои для стартовой страницы")
                .modal(true)
                .filters(&model)
                .build();
            let state_cb = state.clone();
            dialog.open(parent.as_ref(), None::<&gio::Cancellable>, move |res| {
                let out = match res.ok().and_then(|f| f.path()) {
                    Some(path) => import_custom_background(&state_cb, &path),
                    None => json!({"canceled": true}),
                };
                state_cb.resolve_shell(window_id, req_id, Ok(out));
            });
        }
        "background:import" => {
            let source = arg(args, 0).as_str().unwrap_or("");
            let out = if source.is_empty() {
                json!({"canceled": true})
            } else {
                import_custom_background(state, std::path::Path::new(source))
            };
            state.resolve_shell(window_id, req_id, Ok(out));
        }
        "data:clear" => {
            let options = arg_obj(args, 0);
            let (profile_id, is_private, partition) = window_context(state, window_id);
            let range = options.get("range").and_then(|v| v.as_str()).unwrap_or("all").to_string();
            let cookies = options.get("cookies").and_then(|v| v.as_bool()).unwrap_or(false)
                || options.get("all").and_then(|v| v.as_bool()).unwrap_or(false);
            let cache = options.get("cache").and_then(|v| v.as_bool()).unwrap_or(false);
            let history = options.get("history").and_then(|v| v.as_bool()).unwrap_or(false);
            let storages = options.get("storages").and_then(|v| v.as_bool()).unwrap_or(true);
            if cookies || cache {
                let session = state.ensure_session(&partition);
                if let Some(manager) = session.website_data_manager() {
                    let types = if cookies && storages {
                        webkit::WebsiteDataTypes::ALL
                    } else if cookies {
                        webkit::WebsiteDataTypes::COOKIES
                    } else {
                        webkit::WebsiteDataTypes::MEMORY_CACHE | webkit::WebsiteDataTypes::DISK_CACHE
                    };
                    manager.clear(types, glib::TimeSpan::from_microseconds(i64::MAX), None::<&gio::Cancellable>, |_| {});
                }
            }
            if history && !is_private {
                let now = defaults::now_ms();
                let cutoff = match range.as_str() {
                    "hour" => now - 3_600_000,
                    "today" => core::start_of_today_ms(),
                    "week" => now - 7 * 24 * 3_600_000,
                    _ => 0,
                };
                {
                    let mut store = state.store.borrow_mut();
                    store.update_profile(Some(&profile_id), |data| {
                        if let Some(arr) = data.get_mut("history").and_then(|v| v.as_array_mut()) {
                            if range == "all" {
                                arr.clear();
                            } else {
                                arr.retain(|h| h.get("visitedAt").and_then(|v| v.as_i64()).unwrap_or(0) < cutoff);
                            }
                        }
                    });
                }
            }
            save(state);
            notify_profile(state, &profile_id, json!({"data": true}));
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        "permission:respond" => {
            let input = arg_obj(args, 0);
            state.resolve_permission(window_id, &input);
            state.resolve_shell(window_id, req_id, Ok(json!({"ok": true})));
        }
        _ => {
            state.resolve_shell(window_id, req_id, Err(format!("Unknown IPC channel: {}", channel)));
        }
    }
}

fn active_downloads_for(state: &AppState, _profile_id: &str) -> Vec<Value> {
    let keys: Vec<String> = state.downloads_active.borrow().keys().cloned().collect();
    keys.into_iter()
        .filter_map(|id| state.find_download_record(&id))
        .map(|r| {
            json!({
                "id": r.get("id"),
                "filename": r.get("filename"),
                "state": r.get("state"),
                "receivedBytes": r.get("receivedBytes"),
                "totalBytes": r.get("totalBytes")
            })
        })
        .collect()
}

fn import_custom_background(state: &Rc<AppState>, source_path: &std::path::Path) -> Value {
    let ext = source_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| format!(".{}", s.to_lowercase()))
        .unwrap_or_default();
    let allowed = [".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".avif"];
    if !allowed.contains(&ext.as_str()) {
        return json!({"canceled": true, "error": "Unsupported image format"});
    }
    let meta = match std::fs::metadata(source_path) {
        Ok(m) => m,
        Err(_) => return json!({"canceled": true, "error": "Not a file"}),
    };
    if !meta.is_file() {
        return json!({"canceled": true, "error": "Not a file"});
    }
    if meta.len() > 30 * 1024 * 1024 {
        return json!({"canceled": true, "error": "Image is too large"});
    }
    let dir = state.config_dir.join("backgrounds");
    if std::fs::create_dir_all(&dir).is_err() {
        return json!({"canceled": true, "error": "Could not create folder"});
    }
    let out_ext = if ext == ".png" { ".png" } else { ".jpg" };
    let file_name = format!("custom-{}-{}{}", defaults::now_ms(), &core::uid("")[1..7], out_ext);
    let dest = dir.join(&file_name);
    // Downscale custom wallpapers (often 6000px+ photos) so the Start Page and
    // the wallpaper picker don't decode hundreds of megabytes per image.
    let mut saved = false;
    if ext != ".gif" {
        if let Ok(pix) = gdk_pixbuf::Pixbuf::from_file_at_scale(source_path, 2560, 2560, true) {
            if out_ext == ".png" {
                if let Ok(bytes) = pix.save_to_bufferv("png", &[]) {
                    saved = std::fs::write(&dest, &bytes).is_ok();
                }
            } else if let Ok(bytes) = pix.save_to_bufferv("jpeg", &[("quality", "86")]) {
                saved = std::fs::write(&dest, &bytes).is_ok();
            }
        }
    }
    if !saved && std::fs::copy(source_path, &dest).is_err() {
        return json!({"canceled": true, "error": "Could not copy image"});
    }
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name == file_name || !name.starts_with("custom-") {
                continue;
            }
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let name = source_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    json!({
        "canceled": false,
        "url": format!("serengeti://backgrounds/{}", core::encode_component(&file_name)),
        "name": name
    })
}

fn texture_png_to_pixbuf(png: &[u8]) -> Result<gdk_pixbuf::Pixbuf, String> {
    let bytes = glib::Bytes::from(png);
    let stream = gio::MemoryInputStream::from_bytes(&bytes);
    gdk_pixbuf::Pixbuf::from_stream(&stream, None::<&gio::Cancellable>).map_err(|e| e.message().to_string())
}

fn capture_texture_data_url(texture: &gdk::Texture) -> Option<String> {
    let w = texture.width().max(1) as usize;
    let h = texture.height().max(1) as usize;
    let mut downloader = gdk::TextureDownloader::new(texture);
    downloader.set_format(gdk::MemoryFormat::R8g8b8);
    let (bytes, stride) = downloader.download_bytes();
    let pixbuf = gdk_pixbuf::Pixbuf::from_bytes(
        &bytes,
        gdk_pixbuf::Colorspace::Rgb,
        false,
        8,
        w as i32,
        h as i32,
        stride.max(w * 3) as i32,
    );
    let (pw, ph) = (pixbuf.width(), pixbuf.height());
    let target_width = 320;
    let final_pixbuf = if pw > target_width {
        let nh = ((ph as f64) * (target_width as f64 / pw as f64)).round().max(1.0) as i32;
        pixbuf
            .scale_simple(target_width, nh, gdk_pixbuf::InterpType::Bilinear)
            .unwrap_or(pixbuf)
    } else {
        pixbuf
    };
    let encoded = final_pixbuf.save_to_bufferv("jpeg", &[("quality", "68")]).ok()?;
    Some(format!("data:image/jpeg;base64,{}", core::base64_encode(&encoded)))
}

fn to_rgb_pixbuf(src: &gdk_pixbuf::Pixbuf) -> Option<gdk_pixbuf::Pixbuf> {
    if !src.has_alpha() {
        return Some(src.clone());
    }
    let w = src.width();
    let h = src.height();
    let dst = gdk_pixbuf::Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, false, 8, w, h)?;
    dst.fill(0xffffffff);
    src.composite(&dst, 0, 0, w, h, 0.0, 0.0, 1.0, 1.0, gdk_pixbuf::InterpType::Nearest, 255);
    Some(dst)
}

fn write_pdf_from_png(path: &std::path::Path, png: &[u8]) -> Result<(), String> {
    let decoded = texture_png_to_pixbuf(png)?;
    let pixbuf = to_rgb_pixbuf(&decoded).ok_or_else(|| "Could not convert image".to_string())?;
    let width = pixbuf.width() as f64;
    let height = pixbuf.height() as f64;
    let jpeg = pixbuf
        .save_to_bufferv("jpeg", &[("quality", "84")])
        .map_err(|e| e.message().to_string())?;
    let mut pdf: Vec<u8> = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets: Vec<usize> = Vec::new();
    let mut add_obj = |pdf: &mut Vec<u8>, obj: &[u8]| {
        offsets.push(pdf.len());
        pdf.extend_from_slice(obj);
    };
    let content = format!("q\n{:.0} 0 0 {:.0} 0 0 cm\n/Im0 Do\nQ\n", width, height);
    add_obj(&mut pdf, b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    add_obj(&mut pdf, b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
    let page_obj = format!(
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.0} {:.0}] /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>\nendobj\n",
        width, height
    );
    add_obj(&mut pdf, page_obj.as_bytes());
    offsets.push(pdf.len());
    pdf.extend_from_slice(
        format!(
            "4 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            pixbuf.width(),
            pixbuf.height(),
            jpeg.len()
        )
        .as_bytes(),
    );
    pdf.extend_from_slice(&jpeg);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");
    offsets.push(pdf.len());
    pdf.extend_from_slice(
        format!(
            "5 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            content.len(),
            content
        )
        .as_bytes(),
    );
    let xref_offset = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for off in &offsets {
        pdf.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            offsets.len() + 1,
            xref_offset
        )
        .as_bytes(),
    );
    std::fs::write(path, pdf).map_err(|e| e.to_string())
}
