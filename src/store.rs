//! JSON data store with profiles, validation and atomic persistence.
//! Mirrors src/main/store.js and the shared defaults.

use crate::core;
use crate::defaults;
use serde_json::{Map, Value};
use std::fs;
use std::path::PathBuf;

pub struct Store {
    pub file_path: PathBuf,
    pub root: Value,
}

fn object_merge(base: &Value, incoming: &Value) -> serde_json::Map<String, Value> {
    let mut out = base.as_object().cloned().unwrap_or_default();
    if let Some(inc) = incoming.as_object() {
        for (k, v) in inc {
            if k == "startSections" && v.is_object() {
                let mut sections = out
                    .get("startSections")
                    .and_then(|s| s.as_object())
                    .cloned()
                    .unwrap_or_default();
                if let Some(inc_sec) = v.as_object() {
                    for (sk, sv) in inc_sec {
                        sections.insert(sk.clone(), sv.clone());
                    }
                }
                out.insert("startSections".to_string(), Value::Object(sections));
            } else {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

pub fn merge_settings(base: &Value, incoming: &Value) -> Value {
    let mut out = object_merge(base, incoming);
    let theme = out.get("theme").and_then(|v| v.as_str()).unwrap_or("");
    if !["auto", "light", "dark"].contains(&theme) {
        out.insert("theme".into(), Value::String("auto".into()));
    }
    let layout = out.get("tabLayout").and_then(|v| v.as_str()).unwrap_or("");
    if !["compact", "separate", "vertical"].contains(&layout) {
        out.insert("tabLayout".into(), Value::String("compact".into()));
    }
    let lang = out.get("language").and_then(|v| v.as_str()).unwrap_or("");
    if !["ru", "en"].contains(&lang) {
        out.insert("language".into(), Value::String("ru".into()));
    }
    let bg = out.get("startBackground").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let built_in = defaults::backgrounds()
        .iter()
        .any(|b| b.get("id").and_then(|v| v.as_str()) == Some(bg.as_str()));
    let custom_ok = bg == "custom"
        && out
            .get("startBackgroundCustom")
            .and_then(|v| v.as_str())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
    if !built_in && !custom_ok {
        out.insert("startBackground".into(), Value::String("none".into()));
    }
    // Older builds stored a 0.35..1 transparency amount; migrate any legacy
    // numeric value to the boolean toggle (enabled unless explicitly off).
    let liquid = match out.get("liquidGlass") {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|n| n > 0.0).unwrap_or(true),
        Some(Value::String(s)) => {
            let v = s.trim().to_ascii_lowercase();
            !(v == "false" || v == "0" || v == "off" || v.is_empty())
        }
        _ => true,
    };
    out.insert("liquidGlass".into(), Value::Bool(liquid));
    let reader_size = out
        .get("readerFontSize")
        .map(|v| match v {
            Value::Number(n) => n.as_f64().unwrap_or(0.0),
            Value::String(s) => s.parse::<f64>().unwrap_or(0.0),
            _ => 0.0,
        })
        .filter(|n| *n != 0.0 && n.is_finite())
        .unwrap_or(18.0);
    let reader_size = reader_size.clamp(12.0, 32.0);
    out.insert("readerFontSize".into(), Value::from(reader_size));
    Value::Object(out)
}

pub fn merge_profile_data(base: &Value, incoming: &Value) -> Value {
    let mut out = base.as_object().cloned().unwrap_or_default();
    if let Some(inc) = incoming.as_object() {
        if let Some(base_obj) = base.as_object() {
            for (key, base_val) in base_obj {
                let Some(inc_val) = inc.get(key) else { continue };
                match key.as_str() {
                    "privacy" => {
                        if let Some(p) = inc_val.as_object() {
                            let mut privacy = Map::new();
                            privacy.insert(
                                "total".into(),
                                Value::from(
                                    p.get("total")
                                        .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
                                        .unwrap_or(0.0),
                                ),
                            );
                            for k in ["byDomain", "byDay", "bySite"] {
                                let obj = p.get(k).and_then(|v| v.as_object()).cloned().unwrap_or_default();
                                privacy.insert(k.into(), Value::Object(obj));
                            }
                            out.insert("privacy".into(), Value::Object(privacy));
                        }
                    }
                    "siteSettings" | "session" => {
                        if inc_val.is_object() || inc_val.is_null() {
                            out.insert(key.clone(), inc_val.clone());
                        }
                    }
                    _ => {
                        if base_val.is_array() {
                            if inc_val.is_array() {
                                out.insert(key.clone(), inc_val.clone());
                            }
                        }
                    }
                }
            }
        }
    }
    Value::Object(out)
}

impl Store {
    pub fn new(file_path: PathBuf) -> Self {
        let mut store = Store {
            file_path,
            root: Value::Null,
        };
        store.root = store.load();
        store
    }

    fn load(&self) -> Value {
        if self.file_path.exists() {
            match fs::read_to_string(&self.file_path) {
                Ok(text) => match serde_json::from_str::<Value>(&text) {
                    Ok(raw) => return self.normalize(&raw),
                    Err(err) => {
                        eprintln!("[store] Could not read data file, starting fresh: {}", err);
                        let backup = self.file_path.with_file_name(format!(
                            "{}.corrupt-{}",
                            self.file_path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("serengeti-data.json"),
                            defaults::now_ms()
                        ));
                        let _ = fs::copy(&self.file_path, backup);
                    }
                },
                Err(err) => eprintln!("[store] Could not read data file: {}", err),
            }
        }
        defaults::create_default_store()
    }

    fn normalize(&self, raw: &Value) -> Value {
        let fresh = defaults::create_default_store();
        let valid = raw.is_object()
            && raw.get("version").and_then(|v| v.as_i64()) == Some(2)
            && raw.get("data").map(|v| v.is_object()).unwrap_or(false);
        if !valid {
            return fresh;
        }
        let base_settings = fresh.get("settings").cloned().unwrap_or_else(defaults::default_settings);
        let settings = merge_settings(
            &base_settings,
            raw.get("settings").unwrap_or(&Value::Null),
        );
        let mut profiles: Vec<Value> = raw
            .get("profiles")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter(|p| {
                        p.get("id")
                            .and_then(|id| id.as_str())
                            .map(|s| !s.is_empty())
                            .unwrap_or(false)
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if profiles.is_empty() {
            profiles = fresh
                .get("profiles")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
        }
        if !profiles.iter().any(|p| p.get("id").and_then(|v| v.as_str()) == Some("personal")) {
            if let Some(first) = fresh.get("profiles").and_then(|v| v.as_array()).and_then(|a| a.first()) {
                profiles.insert(0, first.clone());
            }
        }
        let fallback_ids: Vec<String> = fresh
            .get("profiles")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|p| p.get("id").and_then(|v| v.as_str()).map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let mut data_map = Map::new();
        let raw_data = raw.get("data").and_then(|v| v.as_object()).cloned().unwrap_or_default();
        let mut ids: Vec<String> = profiles
            .iter()
            .filter_map(|p| p.get("id").and_then(|v| v.as_str()).map(String::from))
            .collect();
        for k in raw_data.keys() {
            if !ids.contains(k) {
                ids.push(k.clone());
            }
        }
        for id in ids {
            if let Some(raw_profile) = raw_data.get(&id) {
                let base = defaults::default_profile_data();
                let mut merged = merge_profile_data(&base, raw_profile);
                if let Some(list) = merged.get_mut("favorites").and_then(|v| v.as_array_mut()) {
                    list.truncate(16);
                }
                // Migrate the legacy built-in reading-list item to a neutral article.
                if let Some(list) = merged.get_mut("readingList").and_then(|v| v.as_array_mut()) {
                    for item in list.iter_mut() {
                        let old_id = item.get("id").and_then(|v| v.as_str()) == Some("read_safari_notes");
                        let old_domain = item.get("domain").and_then(|v| v.as_str()) == Some("developer.apple.com");
                        if old_id || old_domain {
                            let added = item.get("addedAt").cloned().unwrap_or_else(|| serde_json::json!(defaults::now_ms()));
                            *item = serde_json::json!({
                                "id": "read_web_standards",
                                "title": "Веб-стандарты — MDN",
                                "url": "https://developer.mozilla.org/ru/docs/Web",
                                "excerpt": "Справочник по HTML, CSS и JavaScript для современных сайтов.",
                                "domain": "developer.mozilla.org",
                                "color": "#0a84ff",
                                "glyph": "M",
                                "addedAt": added,
                                "read": false
                            });
                        }
                    }
                }
                data_map.insert(id, merged);
            } else if profiles.iter().any(|p| p.get("id").and_then(|v| v.as_str()) == Some(id.as_str()))
                && fallback_ids.contains(&id)
            {
                data_map.insert(id, defaults::default_profile_data());
            }
        }
        let active_raw = raw.get("activeProfile").and_then(|v| v.as_str()).unwrap_or("");
        let active = if data_map.contains_key(active_raw) {
            active_raw.to_string()
        } else {
            profiles
                .first()
                .and_then(|p| p.get("id").and_then(|v| v.as_str()))
                .unwrap_or("personal")
                .to_string()
        };
        serde_json::json!({
            "version": 2,
            "settings": settings,
            "activeProfile": active,
            "profiles": profiles,
            "data": Value::Object(data_map)
        })
    }

    pub fn settings(&self) -> Value {
        self.root.get("settings").cloned().unwrap_or_else(defaults::default_settings)
    }

    pub fn settings_ref(&self) -> Option<&Value> {
        self.root.get("settings")
    }

    pub fn get_profiles(&self) -> Vec<Value> {
        self.root
            .get("profiles")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
    }

    pub fn active_profile(&self) -> String {
        self.root
            .get("activeProfile")
            .and_then(|v| v.as_str())
            .unwrap_or("personal")
            .to_string()
    }

    pub fn has_profile(&self, id: &str) -> bool {
        self.root
            .get("data")
            .and_then(|d| d.get(id))
            .map(|v| v.is_object())
            .unwrap_or(false)
    }

    pub fn resolve_profile(&self, id: Option<&str>) -> String {
        match id {
            Some(pid) if self.has_profile(pid) => pid.to_string(),
            _ => self.active_profile(),
        }
    }

    pub fn profile(&self, id: Option<&str>) -> Value {
        let key = self.resolve_profile(id);
        self.root
            .get("data")
            .and_then(|d| d.get(&key))
            .cloned()
            .unwrap_or_else(defaults::default_profile_data)
    }

    pub fn update_settings(&mut self, patch: &Value) -> Value {
        let base = self.settings();
        let merged = merge_settings(&base, patch);
        if let Some(obj) = self.root.as_object_mut() {
            obj.insert("settings".into(), merged.clone());
        }
        merged
    }

    pub fn update_profile<R>(&mut self, id: Option<&str>, f: impl FnOnce(&mut Value) -> R) -> R {
        let key = self.resolve_profile(id);
        if !self.root.get("data").map(|d| d.is_object()).unwrap_or(false) {
            self.root["data"] = Value::Object(Map::new());
        }
        let data = self.root
            .get_mut("data")
            .and_then(|d| d.as_object_mut())
            .unwrap();
        let entry = data
            .entry(key)
            .or_insert_with(defaults::default_profile_data);
        if !entry.is_object() {
            *entry = defaults::default_profile_data();
        }
        f(entry)
    }

    pub fn update_profile_opt<R>(&mut self, id: Option<&str>, f: impl FnOnce(&mut Value) -> R) -> R {
        self.update_profile(id, f)
    }

    pub fn add_profile(&mut self, profile: Value) {
        if let Some(arr) = self.root.get_mut("profiles").and_then(|p| p.as_array_mut()) {
            arr.push(profile.clone());
        }
        let id = profile.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if let Some(data) = self.root.get_mut("data").and_then(|d| d.as_object_mut()) {
            data.insert(id, defaults::default_profile_data());
        }
    }

    pub fn remove_profile(&mut self, id: &str) -> bool {
        if id == "personal" || !self.has_profile(id) {
            return false;
        }
        if let Some(data) = self.root.get_mut("data").and_then(|d| d.as_object_mut()) {
            data.remove(id);
        }
        if let Some(arr) = self.root.get_mut("profiles").and_then(|p| p.as_array_mut()) {
            arr.retain(|p| p.get("id").and_then(|v| v.as_str()) != Some(id));
        }
        if self.active_profile() == id {
            let first = self
                .get_profiles()
                .first()
                .and_then(|p| p.get("id").and_then(|v| v.as_str()).map(String::from))
                .unwrap_or_else(|| "personal".to_string());
            self.root["activeProfile"] = Value::String(first);
        }
        true
    }

    pub fn set_active_profile(&mut self, id: &str) -> bool {
        if !self.has_profile(id) {
            return false;
        }
        self.root["activeProfile"] = Value::String(id.to_string());
        true
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(dir) = self.file_path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self.file_path.with_file_name(format!(
            "{}.tmp-{}",
            self.file_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("serengeti-data.json"),
            std::process::id()
        ));
        let data = serde_json::to_string(&self.root).unwrap_or_else(|_| "{}".into());
        fs::write(&tmp, data)?;
        fs::rename(&tmp, &self.file_path)?;
        Ok(())
    }
}

pub fn public_profile_data(data: &Value) -> Value {
    let mut out = Map::new();
    for key in [
        "favorites",
        "bookmarks",
        "history",
        "readingList",
        "closedTabs",
        "downloads",
        "groups",
        "monitors",
        "notes",
        "privacy",
        "siteSettings",
        "session",
        "recentTopics",
    ] {
        let val = data.get(key).cloned().unwrap_or_else(|| match key {
            "favorites" | "bookmarks" | "history" | "readingList" | "closedTabs" | "downloads" | "groups"
            | "monitors" | "notes" | "recentTopics" => Value::Array(vec![]),
            "siteSettings" => Value::Object(Map::new()),
            "privacy" => serde_json::json!({"total": 0, "byDomain": {}, "byDay": {}, "bySite": {}}),
            _ => Value::Null,
        });
        out.insert(key.to_string(), val);
    }
    Value::Object(out)
}

pub fn fresh_privacy() -> Value {
    serde_json::json!({"total": 0, "byDomain": {}, "byDay": {}, "bySite": {}})
}

pub fn is_http_url(s: &str) -> bool {
    let l = s.to_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}

pub fn clone_value(v: &Value) -> Value {
    v.clone()
}

#[allow(dead_code)]
pub fn clean_text(value: Option<&Value>, max: usize) -> String {
    core::clean_text(value, max)
}
