use crate::*;

pub(crate) const DEFAULT_FAVORITES: [(&str, &str); 8] = [
    ("https://www.google.com/", "Google"),
    ("https://www.youtube.com/", "YouTube"),
    ("https://github.com/", "GitHub"),
    ("https://www.wikipedia.org/", "Wikipedia"),
    ("https://news.ycombinator.com/", "Hacker News"),
    ("https://www.reddit.com/", "Reddit"),
    ("https://duckduckgo.com/", "DuckDuckGo"),
    ("https://t.me/", "Telegram"),
];


pub(crate) const FALLBACK_COLORS: [&str; 8] = [
    "#007aff", "#34c759", "#ff9500", "#ff3b30", "#5856d6", "#ff2d55", "#00c7be", "#af52de",
];


pub(crate) const WALLPAPER_SETTING_KEY: &str = "start_page_wallpaper";

pub(crate) fn start_page_output_path() -> std::path::PathBuf {
    user_data_file("start_page.html")
}


pub(crate) fn start_page_uri() -> &'static str {
    static START_PAGE: OnceLock<String> = OnceLock::new();
    START_PAGE.get_or_init(|| {
        let path = start_page_output_path();
        url::Url::from_file_path(&path)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| "about:blank".to_string())
    })
}


pub(crate) fn is_start_page(uri: &str) -> bool {
    uri == start_page_uri()
}


pub(crate) fn settings_page_output_path() -> std::path::PathBuf {
    let mut path = start_page_output_path();
    path.set_file_name("settings.html");
    path
}


pub(crate) fn settings_page_uri() -> &'static str {
    static SETTINGS_PAGE: OnceLock<String> = OnceLock::new();
    SETTINGS_PAGE.get_or_init(|| {
        let path = settings_page_output_path();
        url::Url::from_file_path(&path)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| "about:blank".to_string())
    })
}


pub(crate) fn is_settings_page(uri: &str) -> bool {
    uri == settings_page_uri()
}


pub(crate) fn downloads_page_output_path() -> std::path::PathBuf {
    let mut path = start_page_output_path();
    path.set_file_name("downloads.html");
    path
}


pub(crate) fn downloads_page_uri() -> &'static str {
    static DOWNLOADS_PAGE: OnceLock<String> = OnceLock::new();
    DOWNLOADS_PAGE.get_or_init(|| {
        let path = downloads_page_output_path();
        url::Url::from_file_path(&path)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| "about:blank".to_string())
    })
}


pub(crate) fn is_downloads_page(uri: &str) -> bool {
    uri == downloads_page_uri()
}


pub(crate) fn bookmarks_page_output_path() -> std::path::PathBuf {
    let mut path = start_page_output_path();
    path.set_file_name("bookmarks.html");
    path
}


pub(crate) fn bookmarks_page_uri() -> &'static str {
    static BOOKMARKS_PAGE: OnceLock<String> = OnceLock::new();
    BOOKMARKS_PAGE.get_or_init(|| {
        let path = bookmarks_page_output_path();
        url::Url::from_file_path(&path)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| "about:blank".to_string())
    })
}


pub(crate) fn is_bookmarks_page(uri: &str) -> bool {
    uri == bookmarks_page_uri()
}


pub(crate) fn history_page_output_path() -> std::path::PathBuf {
    let mut path = start_page_output_path();
    path.set_file_name("history.html");
    path
}


pub(crate) fn history_page_uri() -> &'static str {
    static HISTORY_PAGE: OnceLock<String> = OnceLock::new();
    HISTORY_PAGE.get_or_init(|| {
        let path = history_page_output_path();
        url::Url::from_file_path(&path)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| "about:blank".to_string())
    })
}


pub(crate) fn is_history_page(uri: &str) -> bool {
    uri == history_page_uri()
}


pub(crate) fn is_internal_page(uri: &str) -> bool {
    is_start_page(uri)
        || is_settings_page(uri)
        || is_downloads_page(uri)
        || is_bookmarks_page(uri)
        || is_history_page(uri)
}


/// Определяет расширение изображения по расширению файла или сигнатуре.
pub(crate) fn image_extension(path: &std::path::Path) -> Option<String> {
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


pub(crate) fn base64_encode(data: &[u8]) -> String {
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


pub(crate) fn wallpaper_mime(path: &std::path::Path) -> &'static str {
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


pub(crate) fn stock_wallpapers_dir() -> std::path::PathBuf {
    resource_file("backgrounds")
}


pub(crate) fn stock_wallpaper_name(value: &str) -> Option<String> {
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


pub(crate) fn stock_wallpaper_path(name: &str) -> Option<std::path::PathBuf> {
    let name = stock_wallpaper_name(name)?;
    let path = stock_wallpapers_dir().join(&name);
    path.is_file().then_some(path)
}


pub(crate) fn stock_wallpapers() -> Vec<(String, std::path::PathBuf)> {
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


pub(crate) fn stock_wallpaper_thumbnail_data(path: &std::path::Path) -> Option<String> {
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


pub(crate) fn clear_start_page_wallpaper(settings: &Settings) {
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
pub(crate) fn save_start_page_wallpaper(settings: &Settings, source: &std::path::Path) -> Result<(), String> {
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
pub(crate) fn reload_start_pages(app: Option<&Application>) {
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


pub(crate) fn reload_settings_pages(app: Option<&Application>) {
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


pub(crate) fn reload_downloads_pages(app: Option<&Application>) {
    reload_pages_matching(app, is_downloads_page);
}


pub(crate) fn reload_bookmarks_pages(app: Option<&Application>) {
    reload_pages_matching(app, is_bookmarks_page);
}


pub(crate) fn reload_history_pages(app: Option<&Application>) {
    reload_pages_matching(app, is_history_page);
}


pub(crate) fn reload_pages_matching(app: Option<&Application>, predicate: fn(&str) -> bool) {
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


pub(crate) fn choose_start_page_wallpaper(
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


pub(crate) fn html_escape(value: &str) -> String {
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


pub(crate) fn site_host(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_string()))
        .unwrap_or_default()
}


pub(crate) fn site_label(title: Option<&str>, host: &str) -> String {
    match title {
        Some(t) if !t.trim().is_empty() => t.trim().to_string(),
        _ => host.trim_start_matches("www.").to_string(),
    }
}


pub(crate) fn site_letter(label: &str, host: &str) -> String {
    label
        .chars()
        .find(|c| c.is_alphanumeric())
        .or_else(|| host.chars().find(|c| c.is_alphanumeric()))
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "•".to_string())
}


pub(crate) fn site_color(host: &str) -> &'static str {
    let sum: usize = host.bytes().map(|b| b as usize).sum();
    FALLBACK_COLORS[sum % FALLBACK_COLORS.len()]
}


pub(crate) fn favicon_url(host: &str) -> String {
    format!("https://www.google.com/s2/favicons?domain={}&sz=64", host)
}


pub(crate) fn start_page_tile(url: &str, title: Option<&str>) -> String {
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


pub(crate) fn remember_closed_tab(settings: &Settings, webview: &WebView, is_private: bool) {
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


pub(crate) fn start_page_recent_card(url: &str, title: Option<&str>) -> String {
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


pub(crate) fn start_page_reading_card(url: &str, title: Option<&str>) -> String {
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
/// и списка для чтения в start_page.html в папке пользовательских данных.
pub(crate) fn write_start_page(
    history: &History,
    bookmarks: &Bookmarks,
    reading_list: &ReadingList,
    settings: &Settings,
) {
    let template_path = template_file("start_page.html");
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


/// Генерирует внутреннюю страницу настроек settings.html в папке пользовательских данных.
pub(crate) fn write_settings_page(settings: &Settings) {
    let template_path = template_file("settings.html");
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


pub(crate) fn json_string(value: &str) -> String {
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


pub(crate) fn parse_form_fields(raw: &str) -> HashMap<String, String> {
    url::form_urlencoded::parse(raw.as_bytes())
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect()
}


pub(crate) fn bookmarks_json(bookmarks: &Bookmarks) -> String {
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


pub(crate) fn history_json(history: &History) -> String {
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


/// Генерирует внутреннюю страницу менеджера закладок bookmarks.html в папке пользовательских данных.
pub(crate) fn write_bookmarks_page(settings: &Settings, bookmarks: &Bookmarks) {
    let template_path = template_file("bookmarks.html");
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


/// Генерирует внутреннюю страницу истории history.html в папке пользовательских данных.
pub(crate) fn write_history_page(settings: &Settings, history: &History) {
    let template_path = template_file("history.html");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_html_and_json() {
        assert_eq!(
            html_escape("</a> & 'x' \"y\""),
            "&lt;/a&gt; &amp; &#39;x&#39; &quot;y&quot;"
        );
        assert_eq!(
            json_string("a\"b\\c\n<&>"),
            r#""a\"b\\c\n\u003c\u0026\u003e""#
        );
    }

    #[test]
    fn extracts_site_host_and_labels() {
        assert_eq!(
            site_host("https://www.example.com:8080/path"),
            "www.example.com"
        );
        assert_eq!(site_host("not a url"), "");
        assert_eq!(site_label(Some("  Title  "), "www.example.com"), "Title");
        assert_eq!(site_label(None, "www.example.com"), "example.com");
        assert_eq!(site_letter("", "example.com"), "E");
        assert_eq!(site_letter("123", ""), "1");
    }

    #[test]
    fn parses_form_fields() {
        let fields = parse_form_fields("q=hello+world&lang=ru&empty=");
        assert_eq!(fields.get("q").map(String::as_str), Some("hello world"));
        assert_eq!(fields.get("lang").map(String::as_str), Some("ru"));
        assert_eq!(fields.get("empty").map(String::as_str), Some(""));
    }
}
