//! Shared pure helpers: URL/search parsing, tab topics, formatting.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use url::Url;

pub const INTERNAL_PREFIX: &str = "serengeti://";

const ENCODE_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

pub fn encode_component(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, ENCODE_COMPONENT).to_string()
}

pub struct SearchEngine {
    pub id: &'static str,
    pub name: &'static str,
    pub search_url: &'static str,
    pub suggest_url: &'static str,
}

pub const SEARCH_ENGINES: &[SearchEngine] = &[
    SearchEngine {
        id: "google",
        name: "Google",
        search_url: "https://www.google.com/search?q=%s",
        suggest_url: "https://suggestqueries.google.com/complete/search?client=firefox&hl=ru&q=%s",
    },
    SearchEngine {
        id: "duckduckgo",
        name: "DuckDuckGo",
        search_url: "https://duckduckgo.com/?q=%s",
        suggest_url: "https://duckduckgo.com/ac/?type=list&q=%s",
    },
    SearchEngine {
        id: "bing",
        name: "Bing",
        search_url: "https://www.bing.com/search?q=%s",
        suggest_url: "https://api.bing.com/osjson.aspx?query=%s",
    },
    SearchEngine {
        id: "yandex",
        name: "Яндекс",
        search_url: "https://yandex.ru/search/?text=%s",
        suggest_url: "https://suggest.yandex.ru/suggest-ff.cgi?srv=serengeti&part=%s",
    },
    SearchEngine {
        id: "startpage",
        name: "Startpage",
        search_url: "https://www.startpage.com/sp/search?query=%s",
        suggest_url: "",
    },
    SearchEngine {
        id: "brave",
        name: "Brave Search",
        search_url: "https://search.brave.com/search?q=%s",
        suggest_url: "",
    },
    SearchEngine {
        id: "ecosia",
        name: "Ecosia",
        search_url: "https://www.ecosia.org/search?q=%s",
        suggest_url: "",
    },
];

pub fn search_engine(id: &str) -> &'static SearchEngine {
    SEARCH_ENGINES
        .iter()
        .find(|e| e.id == id)
        .unwrap_or(&SEARCH_ENGINES[0])
}

pub fn build_search_url(query: &str, engine_id: &str) -> String {
    let engine = search_engine(engine_id);
    engine
        .search_url
        .replacen("%s", &encode_component(query), 1)
}

pub fn is_http_url(url: &str) -> bool {
    let l = url.to_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}

pub fn is_internal_url(url: &str) -> bool {
    url.starts_with(INTERNAL_PREFIX)
}

pub fn is_start_url(url: &str) -> bool {
    url.starts_with("serengeti://start")
}

pub fn is_reader_url(url: &str) -> bool {
    url.starts_with("serengeti://reader")
}

pub fn host_of(url: &str) -> String {
    match Url::parse(url) {
        Ok(u) => {
            let host = u.host_str().unwrap_or("").to_lowercase();
            host.strip_prefix("www.").unwrap_or(&host).to_string()
        }
        Err(_) => String::new(),
    }
}

pub fn looks_like_url(text: &str) -> bool {
    let value = text.trim();
    if value.is_empty() || value.chars().any(|c| c.is_whitespace()) {
        return false;
    }
    let lower = value.to_lowercase();
    for scheme in ["http:", "https:", "file:", "ftp:", "serengeti:", "about:", "chrome:", "view-source:"] {
        if lower.starts_with(scheme) {
            return true;
        }
    }
    // localhost(:port)?(/...)?
    if let Some(rest) = lower.strip_prefix("localhost") {
        if rest.is_empty()
            || rest.starts_with('/')
            || rest.starts_with('?')
            || rest.starts_with('#')
            || (rest.starts_with(':')
                && rest[1..].chars().take_while(|c| c.is_ascii_digit()).count() > 0)
        {
            return true;
        }
    }
    // IPv4 with optional port/path
    if is_ipv4_with_optional_port(&lower) {
        return true;
    }
    // [IPv6] with optional port/path
    if lower.starts_with('[') {
        if let Some(end) = lower.find(']') {
            let inner = &lower[1..end];
            if !inner.is_empty() && inner.chars().all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.') {
                let rest = &lower[end + 1..];
                if rest.is_empty() || rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#') {
                    return true;
                }
                if let Some(after) = rest.strip_prefix(':') {
                    let digits = after.chars().take_while(|c| c.is_ascii_digit()).count();
                    if digits > 0 {
                        let tail = &after[digits..];
                        if tail.is_empty() || tail.starts_with('/') || tail.starts_with('?') || tail.starts_with('#') {
                            return true;
                        }
                    }
                }
            }
        }
    }
    // domain.tld with optional port/path; accepts IDN
    let host_part = value
        .split(|c| c == '/' || c == '?' || c == '#')
        .next()
        .unwrap_or("");
    if host_part.is_empty() {
        return false;
    }
    let (name, port) = match host_part.rsplit_once(':') {
        Some((n, p)) if !n.contains(':') => {
            if p.is_empty() || p.len() > 5 || !p.chars().all(|c| c.is_ascii_digit()) {
                return false;
            }
            (n, Some(p))
        }
        _ => (host_part, None),
    };
    let _ = port;
    if name.is_empty() || name.starts_with('.') || name.ends_with('.') || name.contains("..") {
        return false;
    }
    let labels: Vec<&str> = name.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    for label in &labels {
        let chars: Vec<char> = label.chars().collect();
        if chars.is_empty() || chars.len() > 63 {
            return false;
        }
        let first = chars[0];
        let last = chars[chars.len() - 1];
        if !first.is_alphanumeric() || !last.is_alphanumeric() {
            return false;
        }
        if !chars.iter().all(|c| c.is_alphanumeric() || *c == '-') {
            return false;
        }
    }
    true
}

fn is_ipv4_with_optional_port(s: &str) -> bool {
    let host = s.split(|c| c == '/' || c == '?' || c == '#').next().unwrap_or("");
    let (ip, port) = match host.split_once(':') {
        Some((a, b)) => (a, Some(b)),
        None => (host, None),
    };
    if let Some(p) = port {
        if p.is_empty() || p.len() > 5 || !p.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
    }
    let parts: Vec<&str> = ip.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit()) && p.parse::<u32>().map(|n| n <= 255).unwrap_or(false))
}

pub fn normalize_input(input: &str, engine_id: &str) -> Option<String> {
    let raw = input.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with(INTERNAL_PREFIX) {
        return Some(raw.to_string());
    }
    let lower = raw.to_lowercase();
    for scheme in ["http:", "https:", "file:", "ftp:", "about:"] {
        if lower.starts_with(scheme) {
            return Some(raw.to_string());
        }
    }
    for scheme in ["javascript:", "data:", "vbscript:"] {
        if lower.starts_with(scheme) {
            return Some(build_search_url(raw, engine_id));
        }
    }
    if looks_like_url(raw) {
        let l = raw.to_lowercase();
        let host_part = l.split(|c| c == '/' || c == '?' || c == '#').next().unwrap_or("");
        let is_local = host_part == "localhost"
            || host_part.starts_with("localhost:")
            || host_part.split(':').next().map(is_ipv4_with_optional_port).unwrap_or(false)
            || host_part.starts_with('[');
        if is_local {
            return Some(format!("http://{}", raw));
        }
        return Some(format!("https://{}", raw));
    }
    Some(build_search_url(raw, engine_id))
}

pub fn pretty_url(url: &str) -> String {
    if url.is_empty() || is_internal_url(url) {
        return String::new();
    }
    match Url::parse(url) {
        Ok(parsed) => {
            if parsed.scheme() != "http" && parsed.scheme() != "https" {
                return url.to_string();
            }
            let mut host = parsed.host_str().unwrap_or("").to_string();
            if let Some(stripped) = host.strip_prefix("www.") {
                host = stripped.to_string();
            }
            if let Some(port) = parsed.port() {
                host.push(':');
                host.push_str(&port.to_string());
            }
            let mut path = parsed.path().to_string();
            if path == "/" {
                path.clear();
            }
            if let Ok(decoded) = percent_encoding::percent_decode_str(&path).decode_utf8() {
                path = decoded.to_string();
            }
            let mut out = host + &path;
            if let Some(q) = parsed.query() {
                out.push('?');
                out.push_str(q);
            }
            out
        }
        Err(_) => url.to_string(),
    }
}

pub fn full_url_for_editing(url: &str) -> String {
    if url.is_empty() || is_internal_url(url) {
        String::new()
    } else {
        url.to_string()
    }
}

pub fn title_from_url(url: &str) -> String {
    if url.is_empty() {
        return String::new();
    }
    if is_start_url(url) {
        return "Стартовая страница".to_string();
    }
    if is_reader_url(url) {
        return "Режим чтения".to_string();
    }
    match Url::parse(url) {
        Ok(parsed) => {
            if parsed.scheme() != "http" && parsed.scheme() != "https" {
                return url.to_string();
            }
            let host = parsed.host_str().unwrap_or("").trim_start_matches("www.").to_string();
            let last = parsed
                .path()
                .split('/')
                .filter(|s| !s.is_empty())
                .last()
                .map(|s| s.to_string());
            if let Some(last) = last {
                let decoded = percent_encoding::percent_decode_str(&last)
                    .decode_utf8()
                    .map(|s| s.to_string())
                    .unwrap_or(last);
                let cleaned = strip_ext(&decoded.replace(['-', '_'], " "));
                if !cleaned.is_empty() {
                    return cleaned;
                }
            }
            host
        }
        Err(_) => url.to_string(),
    }
}

fn strip_ext(name: &str) -> String {
    let lower = name.to_lowercase();
    for ext in [".html", ".htm", ".php", ".asp", ".aspx"] {
        if lower.ends_with(ext) {
            return name[..name.len() - ext.len()].to_string();
        }
    }
    name.to_string()
}

/* ------------------------------------------------------------------------- */
/* Topics                                                                     */
/* ------------------------------------------------------------------------- */

pub fn topic_info(id: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    // (ru, en, color, icon)
    match id {
        "work" => ("Работа", "Work", "#0a84ff", "briefcase"),
        "tech" => ("Технологии", "Technology", "#5e5ce6", "cpu"),
        "media" => ("Развлечения", "Entertainment", "#ff375f", "play"),
        "learning" => ("Обучение", "Learning", "#30b0c7", "book"),
        "news" => ("Новости", "News", "#ff9f0a", "newspaper"),
        "shopping" => ("Покупки", "Shopping", "#bf5af2", "bag"),
        "travel" => ("Путешествия", "Travel", "#32d74b", "map"),
        "social" => ("Общение", "Social", "#64d2ff", "chat"),
        "finance" => ("Финансы", "Finance", "#30d158", "wallet"),
        "health" => ("Здоровье", "Health", "#ff453a", "heart"),
        _ => ("Другое", "Other", "#8e8e93", "globe"),
    }
}

pub fn topic_label(topic: &str, language: &str) -> String {
    let info = topic_info(topic);
    if language == "en" { info.1 } else { info.0 }.to_string()
}

const HOST_TOPICS: &[(&str, &str)] = &[
    ("mail.google.com", "work"), ("docs.google.com", "work"), ("drive.google.com", "work"),
    ("sheets.google.com", "work"), ("slides.google.com", "work"), ("calendar.google.com", "work"),
    ("figma.com", "work"), ("notion.so", "work"), ("notion.site", "work"), ("slack.com", "work"),
    ("trello.com", "work"), ("asana.com", "work"), ("jira.com", "work"), ("atlassian.net", "work"),
    ("miro.com", "work"), ("linear.app", "work"), ("zoom.us", "work"), ("teams.microsoft.com", "work"),
    ("outlook.com", "work"), ("hh.ru", "work"), ("linkedin.com", "work"),
    ("github.com", "tech"), ("gitlab.com", "tech"), ("stackoverflow.com", "tech"), ("stackexchange.com", "tech"),
    ("habr.com", "tech"), ("npmjs.com", "tech"), ("crates.io", "tech"),
    ("developer.mozilla.org", "tech"), ("webkit.org", "tech"), ("electronjs.org", "tech"), ("electron.build", "tech"),
    ("youtube.com", "media"), ("youtu.be", "media"), ("netflix.com", "media"), ("twitch.tv", "media"),
    ("spotify.com", "media"), ("kinopoisk.ru", "media"), ("steampowered.com", "media"),
    ("store.steampowered.com", "media"), ("soundcloud.com", "media"),
    ("wikipedia.org", "learning"), ("coursera.org", "learning"), ("khanacademy.org", "learning"),
    ("duolingo.com", "learning"), ("stepik.org", "learning"), ("arxiv.org", "learning"), ("scholar.google.com", "learning"),
    ("rbc.ru", "news"), ("lenta.ru", "news"), ("bbc.com", "news"), ("bbc.co.uk", "news"), ("cnn.com", "news"),
    ("reuters.com", "news"), ("meduza.io", "news"), ("kommersant.ru", "news"), ("vedomosti.ru", "news"),
    ("ria.ru", "news"), ("tass.ru", "news"), ("theverge.com", "news"), ("techcrunch.com", "news"),
    ("ozon.ru", "shopping"), ("wildberries.ru", "shopping"), ("amazon.com", "shopping"), ("ebay.com", "shopping"),
    ("aliexpress.com", "shopping"), ("market.yandex.ru", "shopping"), ("avito.ru", "shopping"), ("dns-shop.ru", "shopping"),
    ("booking.com", "travel"), ("airbnb.com", "travel"), ("tripadvisor.com", "travel"), ("aviasales.ru", "travel"),
    ("rzd.ru", "travel"), ("tutu.ru", "travel"), ("yandex.ru/travel", "travel"), ("trip.com", "travel"),
    ("vk.com", "social"), ("reddit.com", "social"), ("x.com", "social"), ("twitter.com", "social"),
    ("instagram.com", "social"), ("facebook.com", "social"), ("t.me", "social"), ("telegram.org", "social"),
    ("tiktok.com", "social"), ("pinterest.com", "social"), ("threads.net", "social"), ("whatsapp.com", "social"),
    ("sberbank.ru", "finance"), ("online.sberbank.ru", "finance"), ("tinkoff.ru", "finance"), ("tbank.ru", "finance"),
    ("gosuslugi.ru", "finance"), ("nalog.ru", "finance"), ("alfabank.ru", "finance"), ("vtb.ru", "finance"),
    ("investing.com", "finance"), ("tradingview.com", "finance"),
    ("who.int", "health"), ("zdravcity.ru", "health"), ("apteka.ru", "health"), ("webmd.com", "health"),
];

const KEYWORD_TOPICS: &[(&str, &[&str])] = &[
    ("work", &["figma", "notion", "slack", "trello", "jira", "confluence", "miro", "ваканс", "резюме", "собеседован", "проект", "документооборот", "рабоч", "дедлайн", "презентац", "отчёт", "отчет"]),
    ("tech", &["github", "gitlab", "stack overflow", "habr", "хабр", "npm", "crates", "developer", "документац", "api", "программ", "разработ", "webkit", "electron", "linux", "python", "javascript", "typescript", "rust", "react", "docker", "kubernetes", "нейросет", "искусственн", "код", "компилятор", "браузер"]),
    ("learning", &["wikipedia", "википеди", "coursera", "khan academy", "duolingo", "урок", "курс", "обучен", "учебник", "энциклопед", "наук", "исследован", "лекци", "словар"]),
    ("media", &["youtube", "netflix", "twitch", "spotify", "кино", "фильм", "сериал", "видео", "музык", "подкаст", "игр", "game", "плеер", "концерт", "альбом"]),
    ("shopping", &["ozon", "wildberries", "amazon", "ebay", "aliexpress", "маркет", "купить", "заказ", "товар", "магазин", "скидк", "доставк", "корзин", "распродаж", "цена"]),
    ("travel", &["booking", "airbnb", "tripadvisor", "aviasales", "билет", "отел", "гостиниц", "путешеств", "туризм", "маршрут", "рейс", "самолёт", "самолет", "поезд", "виза", "курорт"]),
    ("social", &["vk.com", "reddit", "twitter", "instagram", "facebook", "t.me", "telegram", "whatsapp", "tiktok", "pinterest", "соцсет", "мессендж", "сообщен", "друз"]),
    ("finance", &["сбер", "тинькофф", "т-банк", "банк", "госуслуг", "налог", "кредит", "ипотек", "инвест", "брокер", "акци", "валют", "курс", "платёж", "платеж", "кошел"]),
    ("health", &["здоров", "медиц", "врач", "симптом", "лечен", "фитнес", "трениров", "питани", "калор", "диет", "аптек", "лекарств"]),
    ("news", &["новост", "news", "происшеств", "политик", "выбор", "срочно", "сегодня"]),
];

pub fn topic_for_url(url: &str, title: &str) -> String {
    if url.is_empty() || is_internal_url(url) {
        return "other".to_string();
    }
    let parsed = match Url::parse(url) {
        Ok(p) => p,
        Err(_) => return "other".to_string(),
    };
    let host = parsed.host_str().unwrap_or("").to_lowercase();
    let path = parsed.path().to_lowercase();
    let host_no_www = host.strip_prefix("www.").unwrap_or(&host).to_string();
    for (pattern, topic) in HOST_TOPICS {
        if let Some((p_host, p_path)) = pattern.split_once('/') {
            if (host_no_www == p_host || host_no_www.ends_with(&format!(".{}", p_host)))
                && path.starts_with(&format!("/{}", p_path))
            {
                return topic.to_string();
            }
        } else if host_no_www == *pattern || host_no_www.ends_with(&format!(".{}", pattern)) {
            return topic.to_string();
        }
    }
    let haystack = format!("{} {} {}", title.to_lowercase(), host, path);
    for (topic, keywords) in KEYWORD_TOPICS {
        for keyword in *keywords {
            if haystack.contains(keyword) {
                return topic.to_string();
            }
        }
    }
    "other".to_string()
}

pub fn group_tabs(tabs: &[Value], groups: &[Value], language: &str) -> Vec<Value> {
    let mut group_by_tab: HashMap<String, usize> = HashMap::new();
    for (idx, group) in groups.iter().enumerate() {
        if let Some(ids) = group.get("tabIds").and_then(|v| v.as_array()) {
            for id in ids {
                if let Some(s) = id.as_str() {
                    group_by_tab.insert(s.to_string(), idx);
                }
            }
        }
    }
    let mut buckets: Vec<Value> = Vec::new();
    let mut bucket_index: HashMap<String, usize> = HashMap::new();
    for tab in tabs {
        let tab_id = tab.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if let Some(&gidx) = group_by_tab.get(tab_id) {
            let group = &groups[gidx];
            let gid = group.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let key = format!("group:{}", gid);
            let bidx = match bucket_index.get(&key) {
                Some(&i) => i,
                None => {
                    let mut b = json!({
                        "id": key,
                        "kind": "group",
                        "name": group.get("name").cloned().unwrap_or(json!("Группа")),
                        "color": group.get("color").cloned().unwrap_or(json!("#0a84ff")),
                        "tabs": [],
                        "order": group.get("order").and_then(|v| v.as_f64()).unwrap_or(0.0)
                    });
                    b["tabs"] = json!([]);
                    let i = buckets.len();
                    buckets.push(b);
                    bucket_index.insert(key.clone(), i);
                    i
                }
            };
            if let Some(arr) = buckets[bidx].get_mut("tabs").and_then(|v| v.as_array_mut()) {
                arr.push(tab.clone());
            }
        } else {
            let topic = tab
                .get("topic")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    topic_for_url(
                        tab.get("url").and_then(|v| v.as_str()).unwrap_or(""),
                        tab.get("title").and_then(|v| v.as_str()).unwrap_or(""),
                    )
                });
            let key = format!("topic:{}", topic);
            let bidx = match bucket_index.get(&key) {
                Some(&i) => i,
                None => {
                    let info = topic_info(&topic);
                    let name = topic_label(&topic, language);
                    let b = json!({
                        "id": key,
                        "kind": "topic",
                        "topic": topic,
                        "name": name,
                        "color": info.2,
                        "icon": info.3,
                        "tabs": [],
                        "order": 100
                    });
                    let i = buckets.len();
                    buckets.push(b);
                    bucket_index.insert(key.clone(), i);
                    i
                }
            };
            if let Some(arr) = buckets[bidx].get_mut("tabs").and_then(|v| v.as_array_mut()) {
                arr.push(tab.clone());
            }
        }
    }
    buckets.sort_by(|a, b| {
        let ao = a.get("order").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let bo = b.get("order").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if (ao - bo).abs() > 1e-9 {
            return ao.partial_cmp(&bo).unwrap_or(std::cmp::Ordering::Equal);
        }
        let al = a.get("tabs").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
        let bl = b.get("tabs").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
        bl.cmp(&al)
    });
    buckets
}

pub fn is_tracker_host(hostname: &str, tracker_list: &[&str]) -> bool {
    if hostname.is_empty() {
        return false;
    }
    let host = hostname.to_lowercase();
    let host = host.trim_end_matches('.');
    tracker_list
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{}", domain)))
}

pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() {
        "download".to_string()
    } else {
        cleaned
    }
}

pub fn format_bytes(bytes: f64) -> String {
    let n = if bytes.is_finite() { bytes } else { 0.0 };
    if n < 1024.0 {
        format!("{} Б", n as i64)
    } else if n < 1024.0 * 1024.0 {
        let v = n / 1024.0;
        if n < 10240.0 { format!("{:.1} КБ", v) } else { format!("{:.0} КБ", v) }
    } else if n < 1024.0 * 1024.0 * 1024.0 {
        let v = n / 1024.0 / 1024.0;
        if n < 10_485_760.0 { format!("{:.1} МБ", v) } else { format!("{:.0} МБ", v) }
    } else {
        format!("{:.2} ГБ", n / 1024.0 / 1024.0 / 1024.0)
    }
}

pub fn day_key_local(timestamp_ms: i64) -> String {
    let secs = timestamp_ms.div_euclid(1000);
    match glib::DateTime::from_unix_local(secs) {
        Ok(dt) => {
            let y = dt.year();
            let m = dt.month();
            let d = dt.day_of_month();
            format!("{:04}-{:02}-{:02}", y, m, d)
        }
        Err(_) => "1970-01-01".to_string(),
    }
}

pub fn start_of_today_ms() -> i64 {
    let now = glib::DateTime::now_local().ok();
    if let Some(now) = now {
        if let Ok(midnight) = glib::DateTime::new(
            &glib::TimeZone::local(),
            now.year(),
            now.month(),
            now.day_of_month(),
            0,
            0,
            0.0,
        ) {
            return midnight.to_unix() * 1000;
        }
    }
    now_ms() - (now_ms() % 86_400_000)
}

static UID_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn uid(prefix: &str) -> String {
    let millis = now_ms() as u64;
    let count = UID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let mut rand = (nanos ^ (count.wrapping_mul(2654435761)) ^ (std::process::id() as u64)) % 2_821_109_907_456; // 36^7
    let mut rnd = String::new();
    let alphabet = b"0123456789abcdefghijklmnopqrstuvwxyz";
    for _ in 0..7 {
        rnd.push(alphabet[(rand % 36) as usize] as char);
        rand /= 36;
    }
    format!("{}_{}{}", prefix, to_base36(millis), rnd)
}

fn to_base36(mut n: u64) -> String {
    if n == 0 {
        return "0".to_string();
    }
    let alphabet = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(alphabet[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

pub fn now_ms() -> i64 {
    crate::defaults::now_ms()
}

pub fn clean_text(value: Option<&Value>, max: usize) -> String {
    let s = match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(v) => v.to_string(),
    };
    let cleaned: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = cleaned.chars().take(max).collect();
    if cleaned.chars().count() > max {
        out = cleaned.chars().take(max).collect();
    }
    out
}

pub fn clean_url(value: &str) -> String {
    let raw = value.trim();
    if raw.is_empty() {
        return String::new();
    }
    match Url::parse(raw) {
        Ok(u) if u.scheme() == "http" || u.scheme() == "https" => u.to_string(),
        _ => String::new(),
    }
}

pub fn clean_site_url(value: &str) -> String {
    let raw = value.trim();
    if raw.is_empty() {
        return String::new();
    }
    let lower = raw.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return clean_url(raw);
    }
    if !raw.chars().any(|c| c.is_whitespace()) && looks_like_url(raw) {
        if let Some(u) = normalize_input(raw, "google") {
            return clean_url(&u);
        }
    }
    String::new()
}

pub fn palette_color(seed: &str) -> String {
    let palette = [
        "#0a84ff", "#5e5ce6", "#ff375f", "#ff9f0a", "#30b0c7", "#bf5af2", "#32d74b", "#ff6b35", "#3b82f6", "#14b8a6",
    ];
    let mut hash: u32 = 0;
    for unit in seed.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(unit as u32);
    }
    palette[(hash % palette.len() as u32) as usize].to_string()
}

pub fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

pub fn base64_encode(data: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(data)
}

pub fn base64_decode(data: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(data).ok()
}

pub fn sha1_hex(data: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    let mut hasher = Sha1::new();
    hasher.update(data);
    let result = hasher.finalize();
    result.iter().map(|b| format!("{:02x}", b)).collect()
}

pub fn strip_html(html: &str) -> String {
    let lower = html.to_lowercase();
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len() / 2);
    let mut i = 0usize;
    let len = bytes.len();
    while i < len {
        if bytes[i] == b'<' {
            // comment
            if html[i..].starts_with("<!--") {
                if let Some(end) = html[i + 4..].find("-->") {
                    i = i + 4 + end + 3;
                    out.push(' ');
                    continue;
                }
            }
            // skip script/style/noscript/svg/template blocks
            let mut skipped = false;
            for tag in ["script", "style", "noscript", "svg", "template"] {
                let open = format!("<{}", tag);
                if lower[i..].starts_with(&open) {
                    let after = &lower[i + open.len()..];
                    let name_ok = after
                        .chars()
                        .next()
                        .map(|c| c == '>' || c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '/')
                        .unwrap_or(true);
                    if name_ok {
                        let close = format!("</{}", tag);
                        if let Some(rel) = lower[i..].find(&close) {
                            if let Some(gt) = lower[i + rel..].find('>') {
                                i = i + rel + gt + 1;
                                out.push(' ');
                                skipped = true;
                                break;
                            }
                        }
                    }
                }
            }
            if skipped {
                continue;
            }
            if let Some(rel) = html[i..].find('>') {
                i = i + rel + 1;
                out.push(' ');
                continue;
            }
            i += 1;
            continue;
        }
        let ch = html[i..].chars().next().unwrap_or(' ');
        if ch == '&' {
            if let Some(end) = html[i..].find(';').filter(|e| *e <= 12) {
                let entity = &html[i + 1..i + end];
                let decoded: Option<String> = match entity {
                    "nbsp" => Some(" ".to_string()),
                    "amp" => Some("&".to_string()),
                    "lt" => Some("<".to_string()),
                    "gt" => Some(">".to_string()),
                    "quot" => Some("\"".to_string()),
                    "#39" => Some("'".to_string()),
                    _ => {
                        if let Some(hex) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
                            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32).map(|c| c.to_string())
                        } else if let Some(num) = entity.strip_prefix('#') {
                            num.parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string())
                        } else {
                            None
                        }
                    }
                };
                if let Some(dec) = decoded {
                    out.push_str(&dec);
                    i = i + end + 1;
                    continue;
                }
            }
        }
        out.push(ch);
        i += ch.len_utf8();
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn monitor_interval(frequency: &str) -> i64 {
    match frequency {
        "hourly" => 3_600_000,
        "weekly" => 7 * 24 * 3_600_000,
        _ => 24 * 3_600_000,
    }
}

pub fn snapshot_for_monitor(page_text: &str, query: &str) -> (String, String, bool) {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (
            page_text.to_string(),
            page_text.chars().take(320).collect(),
            !page_text.is_empty(),
        );
    }
    let lower = page_text.to_lowercase();
    match lower.find(&q) {
        None => ("__absent__".to_string(), String::new(), false),
        Some(byte_idx) => {
            // lowercasing may change lengths for some unicode; recompute on char offsets for safety
            let char_idx = lower[..byte_idx].chars().count();
            let chars: Vec<char> = page_text.chars().collect();
            let qlen = q.chars().count();
            let from = char_idx.saturating_sub(900);
            let to = (char_idx + qlen + 1700).min(chars.len());
            let snippet_from = char_idx.saturating_sub(120);
            let snippet_to = (char_idx + qlen + 220).min(chars.len());
            (
                chars[from..to].iter().collect(),
                chars[snippet_from..snippet_to].iter().collect(),
                true,
            )
        }
    }
}

pub fn clean_text_str(s: &str, max: usize) -> String {
    let cleaned = s.split_whitespace().collect::<Vec<_>>().join(" ");
    cleaned.chars().take(max).collect()
}

pub fn str_val<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}

pub fn bool_val(v: &Value, key: &str) -> bool {
    v.get(key).and_then(|x| x.as_bool()).unwrap_or(false)
}

pub fn num_val(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(|x| x.as_f64()).unwrap_or(0.0)
}

pub fn obj() -> Value {
    Value::Object(Map::new())
}

pub fn arr() -> Value {
    Value::Array(Vec::new())
}

pub fn unique_strings(list: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut set = HashSet::new();
    let mut out = Vec::new();
    for s in list {
        if set.insert(s.clone()) {
            out.push(s);
        }
    }
    out
}
