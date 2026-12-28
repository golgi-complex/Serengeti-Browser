use crate::*;

pub(crate) const HTTPS_FIRST_KEY: &str = "https_first";

pub(crate) const BLOCK_THIRD_PARTY_COOKIES_KEY: &str = "block_third_party_cookies";

pub(crate) const ITP_ENABLED_KEY: &str = "itp_enabled";

pub(crate) const BLOCK_WEBRTC_KEY: &str = "block_webrtc";

pub(crate) const RESTRICT_CLIPBOARD_KEY: &str = "restrict_clipboard";

pub(crate) const CLEAR_ON_EXIT_KEY: &str = "clear_on_exit";

pub(crate) const TRACKER_BLOCKING_KEY: &str = "tracker_blocking";

pub(crate) const GEOLOCATION_ALLOWED_KEY: &str = "allow_geolocation";

pub(crate) const TRACKER_FILTER_ID: &str = "serengeti-trackers";


pub(crate) const TRACKER_RULES: &str = r#"[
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


pub(crate) fn setting_enabled(settings: &Settings, key: &str, default: bool) -> bool {
    match settings.get(key, if default { "1" } else { "0" }).as_str() {
        "1" | "true" | "yes" => true,
        "0" | "false" | "no" => false,
        _ => default,
    }
}


pub(crate) fn transparency_enabled(settings: &Settings) -> bool {
    setting_enabled(settings, TRANSPARENCY_SETTING_KEY, true)
}


pub(crate) const SPELL_CHECKING_KEY: &str = "spell_checking";

pub(crate) const SPELL_LANGUAGES_KEY: &str = "spell_languages";

pub(crate) const SMART_QUOTES_KEY: &str = "smart_quotes";

pub(crate) const SMART_DASHES_KEY: &str = "smart_dashes";

pub(crate) const TEXT_REPLACEMENTS_KEY: &str = "text_replacements";

pub(crate) const AUTOFILL_NAME_KEY: &str = "autofill_name";

pub(crate) const AUTOFILL_EMAIL_KEY: &str = "autofill_email";

pub(crate) const AUTOFILL_PHONE_KEY: &str = "autofill_phone";

pub(crate) const AUTOFILL_ADDRESS_KEY: &str = "autofill_address";


pub(crate) fn spell_checking_enabled(settings: &Settings) -> bool {
    setting_enabled(settings, SPELL_CHECKING_KEY, true)
}


pub(crate) fn spell_languages(settings: &Settings) -> Vec<String> {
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


pub(crate) fn apply_spell_checking(settings: &Settings) {
    if let Some(context) = webkit6::WebContext::default() {
        context.set_spell_checking_enabled(spell_checking_enabled(settings));
        let languages = spell_languages(settings);
        let refs: Vec<&str> = languages.iter().map(|language| language.as_str()).collect();
        context.set_spell_checking_languages(&refs);
    }
}


pub(crate) fn toggle_spell_language(settings: &Settings, language: &str) {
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


pub(crate) fn apply_web_security_settings(webview: &WebView, settings: &Settings) {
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


pub(crate) const USER_AGENT_KEY: &str = "developer_user_agent";

pub(crate) const DEVELOPER_EXTRAS_KEY: &str = "developer_extras";


pub(crate) fn refresh_webview_settings(app: Option<&Application>, settings: &Settings) {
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


pub(crate) fn configure_network_session(session: &NetworkSession, settings: &Settings) {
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


pub(crate) fn permission_info(request: &PermissionRequest) -> Option<(&'static str, &'static str, &'static str)> {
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


pub(crate) fn attach_permission_handler(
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


pub(crate) fn apply_tracker_filter(manager: &webkit6::UserContentManager, _settings: &Settings) {
    // Трекеры блокируются на сетевом уровне локальным прокси, чтобы запросы
    // не доходили до трекера и при этом могли быть посчитаны в WebView.
    manager.remove_filter_by_id(TRACKER_FILTER_ID);
}


pub(crate) fn refresh_security_settings(app: Option<&Application>, settings: &Settings) {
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


pub(crate) fn init_tracker_filter(settings: Rc<Settings>, window: ApplicationWindow) {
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


pub(crate) fn clear_session_data(session: &NetworkSession) {
    if let Some(data_manager) = session.website_data_manager() {
        data_manager.clear(
            WebsiteDataTypes::ALL,
            glib::TimeSpan(0),
            None::<&gio::Cancellable>,
            |_| {},
        );
    }
}


pub(crate) fn is_tls_warning_page(uri: &str) -> bool {
    uri.starts_with("serengeti://tls-warning")
}


pub(crate) fn site_host_from_uri(uri: &str) -> Option<String> {
    url::Url::parse(uri)
        .ok()
        .and_then(|parsed| parsed.host_str().map(|host| host.to_string()))
}


pub(crate) fn find_widget_by_class(widget: &gtk4::Widget, class: &str) -> Option<gtk4::Widget> {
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


pub(crate) fn update_url_reload_button(button: &Button, uri: Option<&str>) {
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


pub(crate) fn update_site_security_indicator(widget: Option<&gtk4::Widget>, uri: Option<&str>) {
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


pub(crate) fn permission_kind_label(kind: &str) -> &'static str {
    match kind {
        "geolocation" => tr("геолокация", "location"),
        "notifications" => tr("уведомления", "notifications"),
        "media" => tr("камера и микрофон", "camera and microphone"),
        "pointer" => tr("захват указателя", "pointer lock"),
        _ => tr("разрешение", "permission"),
    }
}


pub(crate) fn site_permissions_summary(settings: &Settings, host: &str) -> String {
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


pub(crate) fn clear_site_data_for_host(session: &NetworkSession, host: &str) {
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


pub(crate) fn fill_site_panel(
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


pub(crate) fn tls_warning_html(host: &str, uri: &str) -> String {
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
