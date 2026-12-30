//! Default settings, profile data, backgrounds and the bundled tracker list.

use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

pub const START_URL: &str = "serengeti://start/";

pub const COMPAT_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.3 Safari/605.1.15";
pub const WEBKIT_LINUX_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.3 Safari/605.1.15";

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn default_settings() -> Value {
    json!({
        "language": "ru",
        "theme": "auto",
        "liquidGlass": 0.72,
        "tabLayout": "compact",
        "showFavoritesBar": false,
        "autoTopics": true,
        "restoreSession": true,
        "searchEngine": "google",
        "homepage": "start",
        "adaptiveDarkMode": false,
        "blockTrackers": true,
        "blockPopups": true,
        "showStatusBar": true,
        "askDownloadLocation": false,
        "showMenuBar": false,
        "startBackground": "none",
        "startBackgroundCustom": "",
        "startSections": {
            "favorites": true,
            "reading": true,
            "privacy": true,
            "resume": true
        },
        "readerTheme": "auto",
        "readerFontSize": 18,
        "autofillPasswords": true,
        "quickNoteEnabled": true,
        "showFullUrl": false,
        "alwaysShowTabBar": false,
        "showSidebar": false,
        "sidebarSection": "tabs",
        "zoomLevels": {},
        "siteSettings": {}
    })
}

pub fn backgrounds() -> Vec<Value> {
    vec![
        json!({"id": "none", "name": "Без обоев", "kind": "solid"}),
        json!({"id": "wallpaper-1", "name": "Бабочка", "file": "1.jpg"}),
        json!({"id": "wallpaper-2", "name": "Облака", "file": "2.jpg"}),
        json!({"id": "wallpaper-3", "name": "Волны", "file": "3.jpg"}),
        json!({"id": "wallpaper-4", "name": "Бриз", "file": "4.jpg"}),
        json!({"id": "wallpaper-5", "name": "Сумерки", "file": "5.jpg"}),
        json!({"id": "wallpaper-6", "name": "Закат", "file": "6.jpg"}),
        json!({"id": "wallpaper-7", "name": "Апельсин", "file": "7.jpg"}),
        json!({"id": "wallpaper-8", "name": "Лайм", "file": "8.jpg"}),
        json!({"id": "wallpaper-9", "name": "Лазурь", "file": "9.jpg"}),
    ]
}

pub fn default_favorites() -> Value {
    json!([
        {"id": "fav_wikipedia", "title": "Википедия", "url": "https://www.wikipedia.org/", "color": "#f5f5f7", "textColor": "#1d1d1f", "glyph": "W", "favicon": true},
        {"id": "fav_youtube", "title": "YouTube", "url": "https://www.youtube.com/", "color": "#ff2d55", "textColor": "#ffffff", "glyph": "▶", "favicon": true},
        {"id": "fav_github", "title": "GitHub", "url": "https://github.com/", "color": "#24292f", "textColor": "#ffffff", "glyph": "GH", "favicon": true},
        {"id": "fav_reddit", "title": "Reddit", "url": "https://www.reddit.com/", "color": "#ff4500", "textColor": "#ffffff", "glyph": "R", "favicon": true},
        {"id": "fav_habr", "title": "Хабр", "url": "https://habr.com/ru/", "color": "#2f6fb3", "textColor": "#ffffff", "glyph": "H", "favicon": true},
        {"id": "fav_x", "title": "X", "url": "https://x.com/", "color": "#0b0b0c", "textColor": "#ffffff", "glyph": "X", "favicon": true},
        {"id": "fav_figma", "title": "Figma", "url": "https://www.figma.com/", "color": "#a259ff", "textColor": "#ffffff", "glyph": "F", "favicon": true},
        {"id": "fav_notion", "title": "Notion", "url": "https://www.notion.so/", "color": "#f7f6f3", "textColor": "#1d1d1f", "glyph": "N", "favicon": true}
    ])
}

pub fn default_reading_list() -> Value {
    let now = now_ms();
    json!([
        {
            "id": "read_web_standards",
            "title": "Веб-стандарты — MDN",
            "url": "https://developer.mozilla.org/ru/docs/Web",
            "excerpt": "Справочник по HTML, CSS и JavaScript для современных сайтов.",
            "domain": "developer.mozilla.org",
            "color": "#0a84ff",
            "glyph": "M",
            "addedAt": now - 1000 * 60 * 42,
            "read": false
        },
        {
            "id": "read_browser",
            "title": "Браузер — Википедия",
            "url": "https://ru.wikipedia.org/wiki/Браузер",
            "excerpt": "Как появились веб-браузеры и как они работают.",
            "domain": "ru.wikipedia.org",
            "color": "#3b82f6",
            "glyph": "Б",
            "addedAt": now - 1000 * 60 * 60 * 5,
            "read": false
        },
        {
            "id": "read_privacy",
            "title": "Конфиденциальность — Википедия",
            "url": "https://ru.wikipedia.org/wiki/Конфиденциальность",
            "excerpt": "Что такое приватность в интернете и как защитить свои данные.",
            "domain": "ru.wikipedia.org",
            "color": "#14b8a6",
            "glyph": "К",
            "addedAt": now - 1000 * 60 * 60 * 26,
            "read": false
        },
        {
            "id": "read_webkit",
            "title": "WebKit — Википедия",
            "url": "https://ru.wikipedia.org/wiki/WebKit",
            "excerpt": "Открытый браузерный движок для современных веб-страниц.",
            "domain": "ru.wikipedia.org",
            "color": "#f97316",
            "glyph": "W",
            "addedAt": now - 1000 * 60 * 60 * 49,
            "read": false
        }
    ])
}

pub fn default_profile_data() -> Value {
    json!({
        "favorites": default_favorites(),
        "bookmarks": [],
        "history": [],
        "readingList": default_reading_list(),
        "closedTabs": [],
        "downloads": [],
        "groups": [],
        "monitors": [],
        "notes": [],
        "passwords": [],
        "privacy": {"total": 0, "byDomain": {}, "byDay": {}, "bySite": {}},
        "siteSettings": {},
        "session": null,
        "recentTopics": []
    })
}

pub fn default_profiles() -> Value {
    json!([
        {"id": "personal", "name": "Личный", "color": "#0a84ff", "icon": "person"},
        {"id": "work", "name": "Работа", "color": "#5e5ce6", "icon": "briefcase"}
    ])
}

pub fn create_default_store() -> Value {
    let mut settings = default_settings();
    if let Some(sec) = settings.get("startSections").cloned() {
        settings["startSections"] = sec;
    }
    json!({
        "version": 2,
        "settings": settings,
        "activeProfile": "personal",
        "profiles": default_profiles(),
        "data": {
            "personal": default_profile_data(),
            "work": default_profile_data()
        }
    })
}

/* ------------------------------------------------------------------------- */
/* Tracker list (mirrors src/shared/trackers.js)                              */
/* ------------------------------------------------------------------------- */

pub const TRACKER_COMPANIES: &[(&str, &str)] = &[
    ("google-analytics.com", "Google Analytics"),
    ("googletagmanager.com", "Google Tag Manager"),
    ("doubleclick.net", "Google DoubleClick"),
    ("googlesyndication.com", "Google Ads"),
    ("googleadservices.com", "Google Ads"),
    ("google-analytics.l.google.com", "Google Analytics"),
    ("facebook.net", "Meta Pixel"),
    ("connect.facebook.net", "Meta Pixel"),
    ("scorecardresearch.com", "Comscore"),
    ("hotjar.com", "Hotjar"),
    ("mixpanel.com", "Mixpanel"),
    ("segment.io", "Twilio Segment"),
    ("segment.com", "Twilio Segment"),
    ("amplitude.com", "Amplitude"),
    ("fullstory.com", "FullStory"),
    ("clarity.ms", "Microsoft Clarity"),
    ("criteo.com", "Criteo"),
    ("criteo.net", "Criteo"),
    ("taboola.com", "Taboola"),
    ("outbrain.com", "Outbrain"),
    ("adnxs.com", "Xandr"),
    ("pubmatic.com", "PubMatic"),
    ("rubiconproject.com", "Magnite"),
    ("casalemedia.com", "Index Exchange"),
    ("openx.net", "OpenX"),
    ("adsrvr.org", "The Trade Desk"),
    ("quantserve.com", "Quantcast"),
    ("quantcount.com", "Quantcast"),
    ("moatads.com", "Oracle Moat"),
    ("branch.io", "Branch Metrics"),
    ("adjust.com", "Adjust"),
    ("appsflyer.com", "AppsFlyer"),
    ("kochava.com", "Kochava"),
    ("newrelic.com", "New Relic"),
    ("nr-data.net", "New Relic"),
    ("bugsnag.com", "Bugsnag"),
    ("sentry.io", "Sentry"),
    ("yandex.ru/metrika", "Яндекс Метрика"),
    ("mc.yandex.ru", "Яндекс Метрика"),
    ("top-fwz1.mail.ru", "Mail.ru"),
    ("ad.mail.ru", "Mail.ru"),
    ("vk.com/rtrg", "VK Ретаргетинг"),
    ("top.mail.ru", "Mail.ru"),
    ("analytics.tiktok.com", "TikTok Ads"),
    ("sc-static.net", "Snap Pixel"),
    ("ct.pinterest.com", "Pinterest Ads"),
    ("ads-twitter.com", "X Ads"),
    ("analytics.twitter.com", "X Ads"),
    ("ads.linkedin.com", "LinkedIn Ads"),
    ("snap.licdn.com", "LinkedIn Ads"),
    ("amazon-adsystem.com", "Amazon Ads"),
    ("assoc-amazon.com", "Amazon Associates"),
    ("bat.bing.com", "Microsoft Ads"),
    ("ads.microsoft.com", "Microsoft Ads"),
    ("yieldmo.com", "Yieldmo"),
    ("sharethrough.com", "Sharethrough"),
    ("teads.tv", "Teads"),
    ("smartadserver.com", "Equativ"),
    ("flashtalking.com", "Flashtalking"),
    ("simpli.fi", "Simpli.fi"),
    ("zeotap.com", "Zeotap"),
    ("id5-sync.com", "ID5"),
    ("crwdcntrl.net", "Lotame"),
    ("demdex.net", "Adobe Audience Manager"),
    ("omtrdc.net", "Adobe Analytics"),
    ("2o7.net", "Adobe Analytics"),
    ("everesttech.net", "Adobe Advertising"),
    ("adsafeprotected.com", "Integral Ad Science"),
    ("doubleverify.com", "DoubleVerify"),
    ("moatpixel.com", "Oracle Moat"),
    ("chartbeat.com", "Chartbeat"),
    ("parsely.com", "Parse.ly"),
    ("optimizely.com", "Optimizely"),
    ("vwo.com", "VWO"),
    ("crazyegg.com", "Crazy Egg"),
    ("mouseflow.com", "Mouseflow"),
    ("inspectlet.com", "Inspectlet"),
    ("luckyorange.com", "Lucky Orange"),
    ("clicktale.net", "ClickTale"),
    ("hs-analytics.net", "HubSpot"),
    ("hs-scripts.com", "HubSpot"),
    ("marketo.net", "Marketo"),
    ("mktoresp.com", "Marketo"),
    ("pardot.com", "Salesforce Pardot"),
    ("intercomcdn.com", "Intercom"),
    ("js.driftt.com", "Drift"),
    ("zdassets.com", "Zendesk"),
    ("cloudflareinsights.com", "Cloudflare Insights"),
    ("static.cloudflareinsights.com", "Cloudflare Insights"),
    ("onesignal.com", "OneSignal"),
    ("pushwoosh.com", "Pushwoosh"),
    ("cleverpush.com", "CleverPush"),
    ("sailthru.com", "Sailthru"),
    ("bluekai.com", "Oracle BlueKai"),
    ("krxd.net", "Salesforce Krux"),
    ("mathtag.com", "MediaMath"),
    ("turn.com", "Amobee"),
    ("adform.net", "Adform"),
    ("fls.doubleclick.net", "Google DoubleClick"),
    ("googletagservices.com", "Google Publisher Tag"),
    ("2mdn.net", "Google Marketing Platform"),
    ("serving-sys.com", "Amazon Sizmek"),
    ("cdn.krxd.net", "Salesforce Krux"),
    ("btstatic.com", "Signal"),
    ("thebrighttag.com", "Signal"),
    ("agkn.com", "Neustar"),
    ("exelator.com", "Nielsen"),
    ("imrworldwide.com", "Nielsen"),
    ("cdn.onesignal.com", "OneSignal"),
];

/// Sorted by descending length like `TRACKER_DOMAINS` in trackers.js.
pub fn tracker_domains() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = TRACKER_COMPANIES
        .iter()
        .map(|(d, _)| *d)
        .filter(|d| !d.contains('/'))
        .collect();
    out.sort();
    out.dedup();
    out.sort_by(|a, b| b.len().cmp(&a.len()));
    out
}

pub fn tracker_company(domain: &str) -> Option<&'static str> {
    TRACKER_COMPANIES
        .iter()
        .find(|(d, _)| *d == domain)
        .map(|(_, c)| *c)
}

pub fn trackable_domain(hostname: &str) -> Option<&'static str> {
    let host = hostname.to_lowercase();
    let host = host.trim_end_matches('.');
    for (domain, _) in TRACKER_COMPANIES {
        if domain.contains('/') {
            continue;
        }
        if host == *domain || host.ends_with(&format!(".{}", domain)) {
            return Some(domain);
        }
    }
    None
}
