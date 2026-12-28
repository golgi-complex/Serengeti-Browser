use crate::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn create_tab(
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
    attach_script_message_handler(
        &webview,
        window,
        &settings,
        &session_opt,
        &history,
        &bookmarks,
        &reading_list,
        &downloads,
        &tls_warning_state,
    );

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

    attach_context_menu_handler(
        &webview,
        window,
        pointer_pos.clone(),
        open_in_new_tab.clone(),
        is_private,
    );

    if !url.is_empty() {
        webview.load_uri(url);
    }

    webview
}


fn attach_script_message_handler(
    webview: &WebView,
    window: &ApplicationWindow,
    settings: &Rc<Settings>,
    session_opt: &Rc<Option<NetworkSession>>,
    history: &Rc<History>,
    bookmarks: &Rc<Bookmarks>,
    reading_list: &Rc<ReadingList>,
    downloads: &Rc<RefCell<Downloads>>,
    tls_warning_state: &Rc<RefCell<Option<(String, gio::TlsCertificate)>>>,
) {
    let Some(manager) = webview.user_content_manager() else {
        return;
    };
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

fn attach_context_menu_handler(
    webview: &WebView,
    window: &ApplicationWindow,
    pointer_pos: Rc<Cell<(f64, f64)>>,
    open_new_tab: Rc<dyn Fn(&str, bool)>,
    is_private: bool,
) {
    let app_for_menu = window.application();
    let app = app_for_menu;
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
