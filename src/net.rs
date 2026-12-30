//! Asynchronous HTTP helpers (libsoup), translation, search suggestions,
//! Notify Me page monitors and the WebKit content-blocker rule set.

use crate::core;
use crate::defaults;
use crate::state::AppState;
use serde_json::{json, Value};
use soup::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

pub fn http_get_async(
    url: String,
    user_agent: Option<String>,
    timeout_secs: u32,
    callback: impl FnOnce(Result<Vec<u8>, String>) + 'static,
) {
    let session = soup::Session::new();
    session.set_timeout(timeout_secs);
    let msg = match soup::Message::new("GET", &url) {
        Ok(m) => m,
        Err(e) => {
            callback(Err(e.to_string()));
            return;
        }
    };
    if let Some(headers) = msg.request_headers() {
        if let Some(ua) = user_agent {
            headers.replace("User-Agent", &ua);
        }
    }
    let cancellable = gio::Cancellable::new();
    let cancel_timeout = cancellable.clone();
    glib::timeout_add_local_once(Duration::from_secs(timeout_secs as u64 + 2), move || {
        cancel_timeout.cancel();
    });
    session.send_and_read_async(
        &msg,
        glib::Priority::DEFAULT,
        Some(&cancellable),
        move |res| match res {
            Ok(bytes) => {
                let data: Vec<u8> = bytes.as_ref().to_vec();
                callback(Ok(data));
            }
            Err(err) => callback(Err(err.message().to_string())),
        },
    );
}

pub fn setup_tracker_filter(state: &Rc<AppState>) {
    let mut rules = Vec::new();
    for domain in defaults::tracker_domains() {
        let escaped = domain.replace('.', "\\.");
        let pattern = format!("^https?://([^/]+\\.)?{}[/:]", escaped);
        rules.push(json!({
            "trigger": {
                "url-filter": pattern,
                "load-type": ["third-party"]
            },
            "action": {"type": "block"}
        }));
    }
    let rules_json = serde_json::to_string(&Value::Array(rules)).unwrap_or_else(|_| "[]".into());
    let store_path = state.config_dir.join("content-blockers");
    let _ = std::fs::create_dir_all(&store_path);
    let store = webkit::UserContentFilterStore::new(&store_path.to_string_lossy());
    let state_cb = state.clone();
    let rules_bytes = glib::Bytes::from(rules_json.as_bytes());
    store.save(
        "serengeti-trackers",
        &rules_bytes,
        None::<&gio::Cancellable>,
        move |res| match res {
            Ok(filter) => {
                *state_cb.tracker_filter.borrow_mut() = Some(filter.clone());
                let managers: Vec<webkit::UserContentManager> =
                    state_cb.filter_managers.borrow().clone();
                for ucm in managers {
                    ucm.add_filter(&filter);
                }
            }
            Err(err) => {
                eprintln!("[privacy] content blocker compile failed: {}", err.message());
            }
        },
    );
}

pub fn apply_tracker_filter(state: &Rc<AppState>, enabled: bool) {
    let filter = state.tracker_filter.borrow().clone();
    let managers: Vec<webkit::UserContentManager> = state.filter_managers.borrow().clone();
    for ucm in managers {
        if enabled {
            if let Some(f) = filter.as_ref() {
                ucm.add_filter(f);
            }
        } else {
            ucm.remove_filter_by_id("serengeti-trackers");
        }
    }
}

pub fn parse_suggest(engine: &str, data: &Value) -> Vec<String> {
    match engine {
        "duckduckgo" => data
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| match item {
                        Value::String(s) => Some(s.clone()),
                        Value::Object(o) => o.get("phrase").and_then(|v| v.as_str()).map(String::from),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        _ => data
            .get(1)
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

pub fn setup_monitor_timers(state: &Rc<AppState>) {
    let state_first = state.clone();
    glib::timeout_add_local_once(Duration::from_secs(6), move || {
        state_first.check_monitors(None, None, false, None);
    });
    let state_interval = state.clone();
    glib::timeout_add_seconds_local(60, move || {
        state_interval.check_monitors(None, None, false, None);
        glib::ControlFlow::Continue
    });
}

impl AppState {
    pub fn check_monitors(
        self: &Rc<Self>,
        profile_filter: Option<String>,
        monitor_filter: Option<String>,
        force: bool,
        on_done: Option<Box<dyn FnOnce()>>,
    ) -> usize {
        let now = defaults::now_ms();
        let store = self.store.borrow();
        let mut targets: Vec<(String, Value)> = Vec::new();
        for profile in store.get_profiles() {
            let pid = profile.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(filter) = profile_filter.as_deref() {
                if pid != filter {
                    continue;
                }
            }
            if !store.has_profile(pid) {
                continue;
            }
            let data = store.profile(Some(pid));
            if let Some(arr) = data.get("monitors").and_then(|v| v.as_array()) {
                for monitor in arr {
                    let mid = monitor.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    if let Some(filter) = monitor_filter.as_deref() {
                        if mid != filter {
                            continue;
                        }
                    }
                    let enabled = monitor.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
                    if !enabled && !force {
                        continue;
                    }
                    let last = monitor.get("lastChecked").and_then(|v| v.as_i64()).unwrap_or(0);
                    let freq = monitor.get("frequency").and_then(|v| v.as_str()).unwrap_or("daily");
                    let due = force || last == 0 || now - last >= core::monitor_interval(freq);
                    if due {
                        targets.push((pid.to_string(), monitor.clone()));
                    }
                }
            }
        }
        drop(store);
        let count = targets.len();
        let done = Rc::new(RefCell::new(on_done));
        if targets.is_empty() {
            if let Some(cb) = done.borrow_mut().take() {
                cb();
            }
            return 0;
        }
        monitor_step(self.clone(), targets, 0, done);
        count
    }

    pub fn check_one_monitor(
        self: &Rc<Self>,
        profile_id: String,
        monitor: Value,
        done: Box<dyn FnOnce()>,
    ) {
        let url = monitor.get("url").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let query = monitor.get("query").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let monitor_id = monitor.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let profile = profile_id.clone();
        let state = self.clone();
        let monitor_for_cb = monitor.clone();
        http_get_async(
            url,
            Some(defaults::COMPAT_UA.to_string()),
            20,
            move |res| {
                match res {
                    Ok(bytes) => {
                        let html = String::from_utf8_lossy(&bytes[..bytes.len().min(2_000_000)]).to_string();
                        let page_text = core::strip_html(&html);
                        let page_text: String = page_text.chars().take(500_000).collect();
                        let (snapshot, snippet, found) = core::snapshot_for_monitor(&page_text, &query);
                        let hash = core::sha1_hex(snapshot.as_bytes());
                        let now = defaults::now_ms();
                        let mut changed = false;
                        {
                            let mut store = state.store.borrow_mut();
                            store.update_profile(Some(&profile), |data| {
                                if let Some(m) = data
                                    .get_mut("monitors")
                                    .and_then(|v| v.as_array_mut())
                                    .and_then(|arr| {
                                        arr.iter_mut().find(|m| m.get("id").and_then(|v| v.as_str()) == Some(monitor_id.as_str()))
                                    })
                                {
                                    let last_hash = m.get("lastHash").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                    if !last_hash.is_empty() && last_hash != hash {
                                        changed = true;
                                        let changes = m.get("changes").and_then(|v| v.as_i64()).unwrap_or(0) + 1;
                                        m["changes"] = json!(changes);
                                        m["lastChanged"] = json!(now);
                                    }
                                    m["lastHash"] = json!(hash);
                                    m["lastChecked"] = json!(now);
                                    m["lastSnippet"] = json!(snippet);
                                    m["lastFound"] = json!(found);
                                    m["lastError"] = json!("");
                                }
                            });
                        }
                        state.touch_store();
                        if changed {
                            let updated = state
                                .profile_data(Some(&profile))
                                .get("monitors")
                                .and_then(|v| v.as_array())
                                .and_then(|arr| {
                                    arr.iter().find(|m| m.get("id").and_then(|v| v.as_str()) == Some(monitor_id.as_str())).cloned()
                                })
                                .unwrap_or_else(|| monitor_for_cb.clone());
                            state.broadcast_to_profile(
                                &profile,
                                "monitor:changed",
                                &json!({"profileId": profile, "monitor": updated, "changed": true}),
                            );
                            send_monitor_notification(&state, &updated);
                        }
                    }
                    Err(message) => {
                        let now = defaults::now_ms();
                        let freq = monitor_for_cb.get("frequency").and_then(|v| v.as_str()).unwrap_or("daily");
                        let retry_at = now - core::monitor_interval(freq) + 5 * 60 * 1000;
                        let err_text = if message.to_lowercase().contains("timeout") || message.to_lowercase().contains("cancelled") {
                            "Превышено время ожидания".to_string()
                        } else {
                            message
                        };
                        {
                            let mut store = state.store.borrow_mut();
                            store.update_profile(Some(&profile), |data| {
                                if let Some(m) = data
                                    .get_mut("monitors")
                                    .and_then(|v| v.as_array_mut())
                                    .and_then(|arr| {
                                        arr.iter_mut().find(|m| m.get("id").and_then(|v| v.as_str()) == Some(monitor_id.as_str()))
                                    })
                                {
                                    m["lastChecked"] = json!(retry_at);
                                    m["lastError"] = json!(err_text);
                                }
                            });
                        }
                        state.touch_store();
                    }
                }
                done();
            },
        );
    }
}

fn monitor_step(
    state: Rc<AppState>,
    targets: Vec<(String, Value)>,
    idx: usize,
    done: Rc<RefCell<Option<Box<dyn FnOnce()>>>>,
) {
    if idx >= targets.len() {
        let profiles: Vec<String> = state
            .store
            .borrow()
            .get_profiles()
            .iter()
            .filter_map(|p| p.get("id").and_then(|v| v.as_str()).map(String::from))
            .collect();
        for pid in profiles {
            state.broadcast_to_profile(
                &pid,
                "store:changed",
                &json!({"profileId": pid, "data": true}),
            );
        }
        state.touch_store();
        if let Some(cb) = done.borrow_mut().take() {
            cb();
        }
        return;
    }
    let (profile_id, monitor) = targets[idx].clone();
    let next_state = state.clone();
    let next_targets = targets.clone();
    let next_done = done.clone();
    state.check_one_monitor(
        profile_id,
        monitor,
        Box::new(move || {
            monitor_step(next_state, next_targets, idx + 1, next_done);
        }),
    );
}

fn send_monitor_notification(state: &Rc<AppState>, monitor: &Value) {
    let title_text = monitor
        .get("label")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| monitor.get("pageTitle").and_then(|v| v.as_str()))
        .unwrap_or("Страница изменилась");
    let notification = gio::Notification::new("Serengeti: страница изменилась");
    notification.set_body(Some(title_text));
    state.app.send_notification(Some(&format!("monitor-{}", monitor.get("id").and_then(|v| v.as_str()).unwrap_or(""))), &notification);
}

/// Translate visible texts using the public Google Translate endpoint, batching
/// several nodes per request with the same sentinel approach as ipc.js.
struct TranslateCtx {
    groups: Vec<Vec<String>>,
    collected: RefCell<Vec<String>>,
    error: RefCell<Option<String>>,
    target: String,
    callback: RefCell<Option<Box<dyn FnOnce(Value)>>>,
}

pub fn translate_texts_async(
    texts: Vec<String>,
    target: String,
    callback: impl FnOnce(Value) + 'static,
) {
    const SENTINEL_LEN: usize = "\n<<<SG_SEP>>>\n".len();
    if texts.is_empty() {
        callback(json!({"translations": []}));
        return;
    }
    let mut groups: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut length = 0usize;
    for text in texts {
        if !current.is_empty() && (length + text.len() > 3200 || current.len() >= 24) {
            groups.push(std::mem::take(&mut current));
            length = 0;
        }
        length += text.len() + SENTINEL_LEN;
        current.push(text);
    }
    if !current.is_empty() {
        groups.push(current);
    }
    let ctx = Rc::new(TranslateCtx {
        groups,
        collected: RefCell::new(Vec::new()),
        error: RefCell::new(None),
        target,
        callback: RefCell::new(Some(Box::new(callback))),
    });
    translate_next_group(ctx, 0);
}

fn translate_finish(ctx: &Rc<TranslateCtx>, error: Option<String>) {
    if let Some(cb) = ctx.callback.borrow_mut().take() {
        if let Some(err) = error {
            cb(json!({"translations": [], "error": err}));
        } else {
            let translations: Vec<String> = ctx
                .collected
                .borrow()
                .iter()
                .map(|t| t.trim().to_string())
                .collect();
            cb(json!({"translations": translations, "target": ctx.target}));
        }
    }
}

fn translate_url(text: &str, target: &str) -> String {
    format!(
        "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&dt=t&tl={}&q={}",
        core::encode_component(target),
        core::encode_component(text)
    )
}

fn parse_translate_response(bytes: &[u8]) -> Option<String> {
    let data: Value = serde_json::from_slice(bytes).ok()?;
    let segments = data.get(0)?.as_array()?;
    let joined: String = segments
        .iter()
        .filter_map(|seg| seg.get(0).and_then(|v| v.as_str()))
        .collect();
    if joined.is_empty() {
        None
    } else {
        Some(joined)
    }
}

fn translate_next_group(ctx: Rc<TranslateCtx>, group_index: usize) {
    if ctx.error.borrow().is_some() {
        let err = ctx.error.borrow().clone();
        translate_finish(&ctx, err);
        return;
    }
    if group_index >= ctx.groups.len() {
        translate_finish(&ctx, None);
        return;
    }
    let group = ctx.groups[group_index].clone();
    if group.len() > 1 {
        const SENTINEL: &str = "\n<<<SG_SEP>>>\n";
        let joined = group.join(SENTINEL);
        let url = translate_url(&joined, &ctx.target);
        let ctx_cb = ctx.clone();
        let group_for_cb = group.clone();
        http_get_async(url, Some("Mozilla/5.0".into()), 20, move |res| {
            let mut batch_parts: Option<Vec<String>> = None;
            if let Ok(bytes) = res {
                if let Some(joined_result) = parse_translate_response(&bytes) {
                    let parts: Vec<String> = joined_result
                        .split("<<<SG_SEP>>>")
                        .map(|s| s.trim().to_string())
                        .collect();
                    if parts.len() == group_for_cb.len() {
                        batch_parts = Some(parts);
                    }
                }
            }
            if let Some(parts) = batch_parts {
                ctx_cb.collected.borrow_mut().extend(parts);
                translate_next_group(ctx_cb, group_index + 1);
            } else {
                translate_single_step(ctx_cb, group_for_cb, 0, Vec::new(), group_index);
            }
        });
    } else {
        translate_single_step(ctx, group, 0, Vec::new(), group_index);
    }
}

fn translate_single_step(
    ctx: Rc<TranslateCtx>,
    group: Vec<String>,
    index: usize,
    mut acc: Vec<String>,
    group_index: usize,
) {
    if ctx.error.borrow().is_some() {
        let err = ctx.error.borrow().clone();
        translate_finish(&ctx, err);
        return;
    }
    if index >= group.len() {
        ctx.collected.borrow_mut().extend(acc);
        translate_next_group(ctx, group_index + 1);
        return;
    }
    let text = group[index].clone();
    let url = translate_url(&text, &ctx.target);
    let ctx_cb = ctx.clone();
    let group_cb = group.clone();
    let text_cb = text.clone();
    http_get_async(url, Some("Mozilla/5.0".into()), 15, move |res| match res {
        Ok(bytes) => {
            let translated = parse_translate_response(&bytes).unwrap_or(text_cb);
            acc.push(translated);
            translate_single_step(ctx_cb, group_cb, index + 1, acc, group_index);
        }
        Err(message) => {
            *ctx_cb.error.borrow_mut() = Some(message);
            translate_finish(&ctx_cb, ctx_cb.error.borrow().clone());
        }
    });
}
