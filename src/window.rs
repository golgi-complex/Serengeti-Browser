use crate::*;

pub(crate) fn build_window(app: &Application, private: bool) {
    build_window_with_url(app, private, None, None);
}


struct WindowShell {
    window: ApplicationWindow,
    history: Rc<History>,
    bookmarks: Rc<Bookmarks>,
    reading_list: Rc<ReadingList>,
    settings: Rc<Settings>,
    downloads: Rc<RefCell<Downloads>>,
    session_opt: Rc<Option<NetworkSession>>,
    suppress_suggestions: Rc<Cell<bool>>,
    root: GtkBox,
    favorites_content: GtkBox,
    groups_button: Button,
    sidebar_button: Button,
    back_button: Button,
    forward_button: Button,
    url_entry: Entry,
    security_button: Button,
    spinner: Spinner,
    reload_button: Button,
    reader_button: Button,
    bookmark_button: Button,
    reading_list_button: Button,
    go_button: Button,
    page_search_button: Button,
    downloads_button: Button,
    settings_button: Button,
    private_button: Button,
    share_button: Button,
    new_tab_button: Button,
    tab_overview_button: Button,
    bookmarks_search: Entry,
    bookmarks_header: Label,
    bookmarks_import_button: Button,
    bookmarks_import_label: Label,
    bookmarks_manager_button: Button,
    history_nav_button: Button,
    bookmarks_list: ListBox,
    reading_list_header: Label,
    reading_list_box: ListBox,
    sidebar_revealer: Revealer,
    sidebar_mode: Rc<Cell<&'static str>>,
    notebook: Notebook,
    search_bar: GtkBox,
    status_label: Label,
}

fn build_window_shell(app: &Application, private: bool) -> WindowShell {
    let window = ApplicationWindow::builder()
        .application(app)
        .title(if private {
            tr("Serengeti — Приватный режим", "Serengeti — Private Mode")
        } else {
            "Serengeti"
        })
        .default_width(1200)
        .default_height(800)
        .build();

    let history = Rc::new(History::new().expect("Не удалось открыть БД истории"));
    let bookmarks = Rc::new(Bookmarks::new().expect("Не удалось открыть БД закладок"));
    let reading_list =
        Rc::new(ReadingList::new().expect("Не удалось открыть БД списка для чтения"));
    let settings = Rc::new(Settings::new().expect("Не удалось открыть БД настроек"));
    apply_language_from_settings(settings.as_ref());
    apply_spell_checking(settings.as_ref());
    let downloads = Rc::new(RefCell::new(Downloads::new()));

    let session_opt: Rc<Option<NetworkSession>> = Rc::new(Some(if private {
        NetworkSession::new_ephemeral()
    } else {
        default_network_session()
    }));
    init_tracker_filter(settings.clone(), window.clone());

    let suppress_suggestions: Rc<Cell<bool>> = Rc::new(Cell::new(false));

    let root = GtkBox::new(Orientation::Vertical, 0);
    window.set_child(Some(&root));

    let toolbar = CenterBox::new();
    toolbar.add_css_class("safari-toolbar");
    toolbar.set_margin_top(8);
    toolbar.set_margin_bottom(6);
    toolbar.set_margin_start(12);
    toolbar.set_margin_end(12);
    root.append(&toolbar);

    FULLSCREEN_TOOLBARS.with(|list| {
        list.borrow_mut()
            .push((window.downgrade(), toolbar.downgrade()));
    });

    let favorites_bar = ScrolledWindow::new();
    favorites_bar.add_css_class("favorites-bar");
    favorites_bar.set_policy(PolicyType::Automatic, PolicyType::Never);
    favorites_bar.set_vexpand(false);
    favorites_bar.set_hexpand(true);
    favorites_bar.set_visible(false);
    let favorites_content = GtkBox::new(Orientation::Horizontal, 4);
    favorites_content.add_css_class("favorites-bar-content");
    favorites_bar.set_child(Some(&favorites_content));
    root.append(&favorites_bar);

    let left_box = GtkBox::new(Orientation::Horizontal, 6);
    left_box.set_valign(Align::Center);
    toolbar.set_start_widget(Some(&left_box));

    let groups_pill = GtkBox::new(Orientation::Horizontal, 0);
    groups_pill.add_css_class("toolbar-pill");
    groups_pill.set_valign(Align::Center);

    let groups_button = Button::new();
    groups_button.add_css_class("flat");
    let groups_button_box = GtkBox::new(Orientation::Horizontal, 3);
    groups_button_box.set_valign(Align::Center);
    groups_button_box.append(&symbolic_icon("view-dual-symbolic", 16));
    groups_button_box.append(&symbolic_icon("pan-down-symbolic", 9));
    groups_button.set_child(Some(&groups_button_box));
    groups_button.set_tooltip_text(Some(tr("Группы вкладок", "Tab Groups")));
    groups_pill.append(&groups_button);
    left_box.append(&groups_pill);

    let left_items_box = GtkBox::new(Orientation::Horizontal, 4);
    left_items_box.set_valign(Align::Center);
    left_box.append(&left_items_box);

    let right_box = GtkBox::new(Orientation::Horizontal, 4);
    right_box.set_valign(Align::Center);
    toolbar.set_end_widget(Some(&right_box));
    let right_items_box = GtkBox::new(Orientation::Horizontal, 2);
    right_items_box.add_css_class("toolbar-group");
    right_items_box.set_valign(Align::Center);
    right_box.append(&right_items_box);

    let toolbar_state = Rc::new(RefCell::new(ToolbarWindowState {
        left_box: left_items_box.downgrade(),
        right_box: right_items_box.downgrade(),
        private_window: private,
        items: Vec::new(),
    }));
    TOOLBAR_WINDOWS.with(|list| {
        list.borrow_mut().push(toolbar_state.clone());
    });

    let sidebar_button = icon_button("sidebar-show-symbolic");
    sidebar_button.set_tooltip_text(Some(tr("Боковая панель (Ctrl+B)", "Sidebar (Ctrl+B)")));
    register_toolbar_button(&toolbar_state, "sidebar", &sidebar_button);

    let nav_group = GtkBox::new(Orientation::Horizontal, 0);
    nav_group.add_css_class("nav-group");
    nav_group.set_valign(Align::Center);

    let back_button = icon_button("go-previous-symbolic");
    nav_group.append(&back_button);

    let forward_button = icon_button("go-next-symbolic");
    nav_group.append(&forward_button);
    left_box.append(&nav_group);

    let url_entry = Entry::new();
    attach_frosted_edit_menu(&url_entry, window.upcast_ref::<Window>());
    url_entry.add_css_class("url-entry");
    url_entry.set_width_request(520);
    url_entry.set_hexpand(false);
    url_entry.set_valign(Align::Center);
    url_entry.set_placeholder_text(Some(tr("Поиск или введите адрес сайта", "Search or enter website name")));

    let url_overlay = Overlay::new();
    url_overlay.set_valign(Align::Center);
    let url_search_icon = symbolic_icon("system-search-symbolic", 14);
    url_search_icon.set_halign(Align::Start);
    url_search_icon.set_valign(Align::Center);
    url_search_icon.set_margin_start(14);
    url_search_icon.set_can_target(false);
    url_search_icon.add_css_class("url-search-icon");
    url_overlay.set_child(Some(&url_entry));
    url_overlay.add_overlay(&url_search_icon);

    let security_button = Button::new();
    security_button.add_css_class("flat");
    security_button.add_css_class("site-security-button");
    security_button.set_valign(Align::Center);
    security_button.set_halign(Align::Start);
    security_button.set_margin_start(8);
    security_button.set_child(Some(&symbolic_icon("changes-prevent-symbolic", 14)));
    security_button.set_tooltip_text(Some(tr("Сведения о сайте", "Site Info")));
    security_button.set_visible(false);
    url_overlay.add_overlay(&security_button);

    let url_right_box = GtkBox::new(Orientation::Horizontal, 4);
    url_right_box.set_valign(Align::Center);
    url_right_box.set_halign(Align::End);
    url_right_box.set_margin_end(8);

    let spinner = Spinner::new();
    spinner.set_visible(false);
    spinner.add_css_class("url-spinner");
    spinner.set_valign(Align::Center);
    url_right_box.append(&spinner);

    let reload_button = icon_button("view-refresh-symbolic");
    reload_button.add_css_class("url-reload-button");
    reload_button.set_valign(Align::Center);
    reload_button.set_tooltip_text(Some(tr("Обновить страницу (Ctrl+R)", "Reload Page (Ctrl+R)")));
    reload_button.set_visible(false);
    url_right_box.append(&reload_button);
    url_overlay.add_overlay(&url_right_box);
    toolbar.set_center_widget(Some(&url_overlay));

    let reader_button = icon_button("x-office-document-symbolic");
    reader_button.set_tooltip_text(Some(tr("Режим чтения (Ctrl+Shift+R)", "Reader Mode (Ctrl+Shift+R)")));
    register_toolbar_button(&toolbar_state, "reader", &reader_button);

    let bookmark_button = icon_button("non-starred-symbolic");
    bookmark_button.set_tooltip_text(Some(tr("Добавить в закладки (Ctrl+D)", "Add Bookmark (Ctrl+D)")));
    register_toolbar_button(&toolbar_state, "bookmarks", &bookmark_button);

    let reading_list_button = icon_button("user-bookmarks-symbolic");
    reading_list_button.set_tooltip_text(Some(tr("Добавить в список для чтения (Ctrl+Shift+L)", "Add to Reading List (Ctrl+Shift+L)")));
    register_toolbar_button(&toolbar_state, "reading_list", &reading_list_button);

    let go_button = Button::with_label("Go");
    go_button.set_visible(false);
    right_box.append(&go_button);

    let page_search_button = icon_button("edit-find-symbolic");
    page_search_button.set_tooltip_text(Some(tr("Поиск по странице (Ctrl+F)", "Find on Page (Ctrl+F)")));
    register_toolbar_button(&toolbar_state, "search", &page_search_button);

    let downloads_button = icon_button("folder-download-symbolic");
    downloads_button.set_tooltip_text(Some(tr("Загрузки", "Downloads")));
    register_toolbar_button(&toolbar_state, "downloads", &downloads_button);

    let settings_button = icon_button("preferences-system-symbolic");
    settings_button.set_tooltip_text(Some(tr("Настройки (Ctrl+,)", "Settings (Ctrl+,)")));
    register_toolbar_button(&toolbar_state, "settings", &settings_button);

    let private_button = icon_button("view-conceal-symbolic");
    private_button.set_tooltip_text(Some(tr("Новое приватное окно (Ctrl+Shift+P)", "New Private Window (Ctrl+Shift+P)")));
    register_toolbar_button(&toolbar_state, "private", &private_button);

    let share_button = share_button(theme_prefers_dark(settings.as_ref()));
    share_button.set_tooltip_text(Some(tr("Поделиться", "Share")));
    register_toolbar_button(&toolbar_state, "share", &share_button);

    let new_tab_button = icon_button("list-add-symbolic");
    new_tab_button.add_css_class("new-tab-button");
    register_toolbar_button(&toolbar_state, "new_tab", &new_tab_button);

    let tab_overview_button = icon_button("view-grid-symbolic");
    tab_overview_button.set_tooltip_text(Some(tr("Обзор вкладок", "Show All Tabs")));
    register_toolbar_button(&toolbar_state, "tab_overview", &tab_overview_button);

    let paned = Paned::new(Orientation::Horizontal);
    paned.set_vexpand(true);
    paned.set_resize_start_child(false);
    paned.set_shrink_start_child(false);
    root.append(&paned);

    let sidebar = GtkBox::new(Orientation::Vertical, 0);
    sidebar.set_size_request(240, -1);

    let bookmarks_search = Entry::new();
    attach_frosted_edit_menu(&bookmarks_search, window.upcast_ref::<Window>());
    bookmarks_search.set_placeholder_text(Some(tr("Поиск по закладкам…", "Search bookmarks…")));
    bookmarks_search.set_margin_top(8);
    bookmarks_search.set_margin_start(8);
    bookmarks_search.set_margin_end(8);
    bookmarks_search.set_margin_bottom(8);
    sidebar.append(&bookmarks_search);

    let sidebar_scrolled = ScrolledWindow::new();
    sidebar_scrolled.set_vexpand(true);
    sidebar_scrolled.set_hexpand(true);
    sidebar.append(&sidebar_scrolled);

    let sidebar_inner = GtkBox::new(Orientation::Vertical, 0);
    sidebar_scrolled.set_child(Some(&sidebar_inner));

    let bookmarks_header = Label::new(Some(tr("Закладки", "Bookmarks")));
    bookmarks_header.add_css_class("title-4");
    bookmarks_header.set_xalign(0.0);
    bookmarks_header.set_margin_top(8);
    bookmarks_header.set_margin_bottom(4);
    bookmarks_header.set_margin_start(12);
    bookmarks_header.set_margin_end(12);
    sidebar_inner.append(&bookmarks_header);

    let bookmarks_import_button = Button::new();
    bookmarks_import_button.add_css_class("flat");
    bookmarks_import_button.add_css_class("sidebar-import-button");
    bookmarks_import_button.set_halign(Align::Start);
    bookmarks_import_button.set_margin_start(8);
    bookmarks_import_button.set_margin_end(8);
    bookmarks_import_button.set_margin_bottom(6);
    let bookmarks_import_box = GtkBox::new(Orientation::Horizontal, 6);
    bookmarks_import_box.append(&symbolic_icon("folder-download-symbolic", 14));
    let bookmarks_import_label = Label::new(Some(tr("Импорт закладок", "Import Bookmarks")));
    bookmarks_import_box.append(&bookmarks_import_label);
    bookmarks_import_button.set_child(Some(&bookmarks_import_box));
    bookmarks_import_button.set_tooltip_text(Some(tr(
        "Импортировать закладки из HTML-файла",
        "Import bookmarks from an HTML file",
    )));
    sidebar_inner.append(&bookmarks_import_button);

    let bookmarks_manager_button = Button::new();
    bookmarks_manager_button.add_css_class("flat");
    bookmarks_manager_button.add_css_class("sidebar-import-button");
    bookmarks_manager_button.set_halign(Align::Start);
    bookmarks_manager_button.set_margin_start(8);
    bookmarks_manager_button.set_margin_end(8);
    bookmarks_manager_button.set_margin_bottom(4);
    let bookmarks_manager_box = GtkBox::new(Orientation::Horizontal, 6);
    bookmarks_manager_box.append(&symbolic_icon("view-grid-symbolic", 14));
    let bookmarks_manager_label = Label::new(Some(tr("Все закладки", "All Bookmarks")));
    bookmarks_manager_box.append(&bookmarks_manager_label);
    bookmarks_manager_button.set_child(Some(&bookmarks_manager_box));
    bookmarks_manager_button.set_tooltip_text(Some(tr(
        "Открыть менеджер закладок",
        "Open Bookmarks Manager",
    )));
    sidebar_inner.append(&bookmarks_manager_button);

    let history_nav_button = Button::new();
    history_nav_button.add_css_class("flat");
    history_nav_button.add_css_class("sidebar-import-button");
    history_nav_button.set_halign(Align::Start);
    history_nav_button.set_margin_start(8);
    history_nav_button.set_margin_end(8);
    history_nav_button.set_margin_bottom(6);
    let history_nav_box = GtkBox::new(Orientation::Horizontal, 6);
    history_nav_box.append(&symbolic_icon("document-open-recent-symbolic", 14));
    let history_nav_label = Label::new(Some(tr("История", "History")));
    history_nav_box.append(&history_nav_label);
    history_nav_button.set_child(Some(&history_nav_box));
    history_nav_button.set_tooltip_text(Some(tr(
        "Открыть историю посещений",
        "Open Browsing History",
    )));
    sidebar_inner.append(&history_nav_button);

    let bookmarks_list = ListBox::new();
    bookmarks_list.set_selection_mode(SelectionMode::None);
    sidebar_inner.append(&bookmarks_list);

    let reading_list_header = Label::new(Some(tr("Список для чтения", "Reading List")));
    reading_list_header.add_css_class("title-4");
    reading_list_header.set_xalign(0.0);
    reading_list_header.set_margin_top(16);
    reading_list_header.set_margin_bottom(4);
    reading_list_header.set_margin_start(12);
    reading_list_header.set_margin_end(12);
    sidebar_inner.append(&reading_list_header);

    let reading_list_box = ListBox::new();
    reading_list_box.set_selection_mode(SelectionMode::None);
    sidebar_inner.append(&reading_list_box);

    let sidebar_revealer = Revealer::new();
    sidebar_revealer.set_transition_type(RevealerTransitionType::SlideRight);
    sidebar_revealer.set_transition_duration(180);
    sidebar_revealer.set_reveal_child(false);
    sidebar_revealer.set_child(Some(&sidebar));
    paned.set_start_child(Some(&sidebar_revealer));
    let sidebar_mode: Rc<Cell<&'static str>> = Rc::new(Cell::new("all"));

    let notebook = Notebook::new();
    notebook.set_vexpand(true);
    notebook.set_hexpand(true);
    notebook.set_scrollable(true);
    paned.set_end_child(Some(&notebook));

    TAB_NOTEBOOKS.with(|list| {
        list.borrow_mut().push(notebook.downgrade());
    });
    FAVORITES_BARS.with(|list| {
        list.borrow_mut().push((
            favorites_bar.downgrade(),
            favorites_content.downgrade(),
            notebook.downgrade(),
        ));
    });

    let (site_popover, site_overlay, site_picture) =
        create_frosted_popover(&security_button, "site-info-popover");
    let site_box = GtkBox::new(Orientation::Vertical, 6);
    site_box.add_css_class("site-panel-box");
    site_box.set_size_request(300, -1);
    site_box.set_halign(Align::Fill);
    site_box.set_valign(Align::Fill);
    site_overlay.add_overlay(&site_box);
    {
        let pop = site_popover.clone();
        let box_ref = site_box.clone();
        let pic_ref = site_picture.clone();
        let win_ref = window.clone().upcast::<Window>();
        let nb_ref = notebook.clone();
        let st_ref = settings.clone();
        security_button.connect_clicked(move |_| {
            fill_site_panel(&box_ref, &pop, &win_ref, &nb_ref, &st_ref);
            show_frosted_context_menu(&pop, &box_ref, &pic_ref, &win_ref, None);
        });
    }

    let search_bar = GtkBox::new(Orientation::Horizontal, 6);
    search_bar.set_margin_top(6);
    search_bar.set_margin_bottom(6);
    search_bar.set_margin_start(6);
    search_bar.set_margin_end(6);
    search_bar.set_visible(false);
    root.append(&search_bar);

    let status_bar = GtkBox::new(Orientation::Horizontal, 0);
    status_bar.add_css_class("browser-status-bar");
    status_bar.set_visible(false);
    let status_label = Label::new(Some(""));
    status_label.set_widget_name("browser-status-label");
    status_label.add_css_class("browser-status-label");
    status_label.set_xalign(0.0);
    status_label.set_hexpand(true);
    status_label.set_ellipsize(EllipsizeMode::End);
    status_bar.append(&status_label);
    root.append(&status_bar);
    STATUS_BARS.with(|list| {
        list.borrow_mut().push(status_bar.downgrade());
    });

    WindowShell {
        window,
        history,
        bookmarks,
        reading_list,
        settings,
        downloads,
        session_opt,
        suppress_suggestions,
        root,
        favorites_content,
        groups_button,
        sidebar_button,
        back_button,
        forward_button,
        url_entry,
        security_button,
        spinner,
        reload_button,
        reader_button,
        bookmark_button,
        reading_list_button,
        go_button,
        page_search_button,
        downloads_button,
        settings_button,
        private_button,
        share_button,
        new_tab_button,
        tab_overview_button,
        bookmarks_search,
        bookmarks_header,
        bookmarks_import_button,
        bookmarks_import_label,
        bookmarks_manager_button,
        history_nav_button,
        bookmarks_list,
        reading_list_header,
        reading_list_box,
        sidebar_revealer,
        sidebar_mode,
        notebook,
        search_bar,
        status_label,
    }
}



fn attach_share_button(
    notebook: Notebook,
    share_button: Button,
    window: ApplicationWindow,
    bookmarks: Rc<Bookmarks>,
    reading_list: Rc<ReadingList>,
    bookmark_button: Button,
    reading_list_button: Button,
    open_settings_tab: Rc<dyn Fn()>,
    refresh_fn_holder: Rc<RefCell<Option<Rc<dyn Fn()>>>>, 
) {
    // Кнопка «Поделиться» открывает матовое меню в стиле Safari:
    // шапка с иконкой и адресом сайта, действия и «Изменить дополнения…».
    {
        let nb = notebook.clone();
        let button_ref = share_button.clone();
        let win_ref = window.clone().upcast::<Window>();
        let bookmarks_ref = bookmarks.clone();
        let reading_list_ref = reading_list.clone();
        let bookmark_button_ref = bookmark_button.clone();
        let reading_list_button_ref = reading_list_button.clone();
        let open_settings_ref = open_settings_tab.clone();
        let refresh_holder = refresh_fn_holder.clone();
        share_button.connect_clicked(move |_| {
            let wv_opt = get_current_webview(&nb);
            let uri = wv_opt
                .as_ref()
                .and_then(|wv| wv.uri())
                .map(|u| u.to_string())
                .unwrap_or_default();
            let host = site_host_from_uri(&uri)
                .map(|h| h.trim_start_matches("www.").to_string())
                .unwrap_or_default();
            let title = wv_opt
                .as_ref()
                .and_then(|wv| wv.title())
                .map(|t| t.to_string())
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| {
                    if host.is_empty() {
                        tr("Страница", "Page").to_string()
                    } else {
                        host.clone()
                    }
                });
            let shareable =
                !uri.is_empty() && !is_internal_page(&uri) && !is_tls_warning_page(&uri);

            let (pop, overlay, pic_ref) =
                create_frosted_popover(&button_ref, "frosted-popover");
            let content = GtkBox::new(Orientation::Vertical, 0);
            content.add_css_class("share-popover-box");
            content.set_halign(Align::Fill);
            content.set_valign(Align::Fill);
            overlay.add_overlay(&content);

            // Шапка: значок сайта, название страницы и домен.
            let header = GtkBox::new(Orientation::Horizontal, 12);
            header.add_css_class("share-header");
            header.set_valign(Align::Center);
            let favicon_tile = GtkBox::new(Orientation::Vertical, 0);
            favicon_tile.add_css_class("share-favicon-tile");
            favicon_tile.set_halign(Align::Start);
            favicon_tile.set_valign(Align::Center);
            favicon_tile.set_size_request(40, 40);
            if let Some(texture) = wv_opt.as_ref().and_then(|wv| wv.favicon()) {
                let favicon_image = Image::new();
                favicon_image.set_paintable(Some(&texture));
                favicon_image.set_pixel_size(26);
                favicon_image.set_halign(Align::Center);
                favicon_image.set_valign(Align::Center);
                favicon_image.set_vexpand(true);
                favicon_tile.append(&favicon_image);
            } else {
                let fallback_icon = symbolic_icon("web-browser-symbolic", 22);
                fallback_icon.set_halign(Align::Center);
                fallback_icon.set_valign(Align::Center);
                fallback_icon.set_vexpand(true);
                fallback_icon.add_css_class("share-favicon-fallback");
                favicon_tile.append(&fallback_icon);
            }
            header.append(&favicon_tile);

            let header_text = GtkBox::new(Orientation::Vertical, 2);
            header_text.set_valign(Align::Center);
            header_text.set_hexpand(true);
            let title_label = Label::new(Some(&title));
            title_label.add_css_class("share-title");
            title_label.set_xalign(0.0);
            title_label.set_hexpand(true);
            title_label.set_ellipsize(EllipsizeMode::End);
            title_label.set_max_width_chars(30);
            header_text.append(&title_label);
            if !host.is_empty() {
                let host_label = Label::new(Some(&host));
                host_label.add_css_class("share-host");
                host_label.set_xalign(0.0);
                host_label.set_hexpand(true);
                host_label.set_ellipsize(EllipsizeMode::End);
                host_label.set_max_width_chars(30);
                header_text.append(&host_label);
            }
            header.append(&header_text);
            content.append(&header);
            add_context_separator(&content);

            let in_reading_list = shareable && reading_list_ref.is_in_list(&uri);
            {
                let rl = reading_list_ref.clone();
                let rl_button = reading_list_button_ref.clone();
                let refresh = refresh_holder.clone();
                let nb_click = nb.clone();
                add_share_item(
                    &content,
                    &pop,
                    "user-bookmarks-symbolic",
                    if in_reading_list {
                        tr("Удалить из списка для чтения", "Remove from Reading List")
                    } else {
                        tr("Добавить в список для чтения", "Add to Reading List")
                    },
                    shareable,
                    move || {
                        if let Some(wv) = get_current_webview(&nb_click) {
                            if let Some(uri) = wv.uri() {
                                let uri_string = uri.to_string();
                                if is_internal_page(&uri_string) {
                                    return;
                                }
                                if rl.is_in_list(&uri_string) {
                                    rl.remove(&uri_string);
                                } else {
                                    let title_string = wv.title().map(|t| t.to_string());
                                    rl.add(&uri_string, title_string.as_deref());
                                }
                                update_reading_list_button(
                                    &rl_button,
                                    Some(&uri_string),
                                    rl.as_ref(),
                                );
                                if let Some(refresh) = refresh.borrow().as_ref() {
                                    refresh();
                                }
                            }
                        }
                    },
                );
            }

            let bookmarked = shareable && bookmarks_ref.is_bookmarked(&uri);
            {
                let bm = bookmarks_ref.clone();
                let bm_button = bookmark_button_ref.clone();
                let refresh = refresh_holder.clone();
                let nb_click = nb.clone();
                add_share_item(
                    &content,
                    &pop,
                    if bookmarked {
                        "starred-symbolic"
                    } else {
                        "non-starred-symbolic"
                    },
                    if bookmarked {
                        tr("Удалить из закладок", "Remove Bookmark")
                    } else {
                        tr("Добавить закладку", "Add Bookmark")
                    },
                    shareable,
                    move || {
                        if let Some(wv) = get_current_webview(&nb_click) {
                            if let Some(uri) = wv.uri() {
                                let uri_string = uri.to_string();
                                if is_internal_page(&uri_string) {
                                    return;
                                }
                                if bm.is_bookmarked(&uri_string) {
                                    bm.remove(&uri_string);
                                } else {
                                    let title_string = wv.title().map(|t| t.to_string());
                                    bm.add(&uri_string, title_string.as_deref());
                                }
                                update_bookmark_button(
                                    &bm_button,
                                    Some(&uri_string),
                                    bm.as_ref(),
                                );
                                if let Some(refresh) = refresh.borrow().as_ref() {
                                    refresh();
                                }
                            }
                        }
                    },
                );
            }

            {
                let uri_copy = uri.clone();
                add_share_item(
                    &content,
                    &pop,
                    "edit-copy-symbolic",
                    tr("Копировать ссылку", "Copy Link"),
                    !uri.is_empty(),
                    move || {
                        copy_text_to_clipboard(&uri_copy);
                    },
                );
            }

            {
                let uri_email = uri.clone();
                let title_email = title.clone();
                let nb_email = nb.clone();
                add_share_item(
                    &content,
                    &pop,
                    "mail-send-symbolic",
                    tr("Отправить страницу по почте", "Email This Page"),
                    shareable,
                    move || {
                        let Some(wv) = get_current_webview(&nb_email) else {
                            return;
                        };
                        let uri = uri_email.clone();
                        let title = title_email.clone();
                        wv.evaluate_javascript(
                            "document.body ? document.body.innerText.slice(0, 1200) : ''",
                            None,
                            None,
                            None::<&gio::Cancellable>,
                            move |result| {
                                let text = result
                                    .ok()
                                    .map(|v| v.to_str().trim().to_string())
                                    .unwrap_or_default();
                                let mut body = uri.clone();
                                if !text.is_empty() {
                                    body.push_str("\n\n");
                                    body.push_str(&text);
                                }
                                open_mailto(&title, &body);
                            },
                        );
                    },
                );
            }

            {
                let uri_link = uri.clone();
                let title_link = title.clone();
                add_share_item(
                    &content,
                    &pop,
                    "internet-mail-symbolic",
                    tr("Отправить ссылку по почте", "Email Link to This Page"),
                    shareable,
                    move || {
                        open_mailto(&title_link, &uri_link);
                    },
                );
            }

            add_context_separator(&content);
            {
                let open_settings_click = open_settings_ref.clone();
                let nb_settings = nb.clone();
                add_share_item(
                    &content,
                    &pop,
                    "extensions-symbolic",
                    tr("Изменить дополнения…", "Edit Extensions…"),
                    true,
                    move || {
                        open_settings_click();
                        let Some(wv) = get_current_webview(&nb_settings) else {
                            return;
                        };
                        if !wv
                            .uri()
                            .map(|u| is_settings_page(&u.to_string()))
                            .unwrap_or(false)
                        {
                            return;
                        }
                        let click_addons =
                            "var b=document.querySelector('[data-panel=\"addons\"]'); if (b) b.click();";
                        if wv.is_loading() {
                            let applied = Rc::new(Cell::new(false));
                            wv.connect_load_changed(move |webview, event| {
                                if event == LoadEvent::Finished && !applied.replace(true) {
                                    webview.evaluate_javascript(
                                        click_addons,
                                        None,
                                        None,
                                        None::<&gio::Cancellable>,
                                        |_| {},
                                    );
                                }
                            });
                        } else {
                            wv.evaluate_javascript(
                                click_addons,
                                None,
                                None,
                                None::<&gio::Cancellable>,
                                |_| {},
                            );
                        }
                    },
                );
            }

            let pop_cleanup = pop.clone();
            pop.connect_closed(move |pop| {
                let pop = pop.clone();
                glib::idle_add_local_once(move || {
                    pop.unparent();
                });
            });
            show_frosted_context_menu(&pop, &content, &pic_ref, &win_ref, None);
        });
    }
}


fn attach_tab_overview_button(
    notebook: Notebook,
    tab_overview_button: Button,
    window: ApplicationWindow,
    settings: Rc<Settings>,
    private: bool,
    tab_overview_open: Rc<Cell<bool>>,
) {
    {
        let nb = notebook.clone();
        let button_ref = tab_overview_button.clone();
        let win_ref = window.clone().upcast::<Window>();
        let st_ref = settings.clone();
        let private_ref = private;
        let tab_overview_open_click = tab_overview_open.clone();
        tab_overview_button.connect_clicked(move |_| {
            tab_overview_open_click.set(true);
            let (pop, overlay, pic_ref) =
                create_frosted_popover(&button_ref, "tab-overview-popover");
            let scroll = ScrolledWindow::new();
            scroll.add_css_class("tab-overview-scroll");
            scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
            scroll.set_max_content_width(656);
            scroll.set_max_content_height(480);
            scroll.set_propagate_natural_height(true);
            scroll.set_propagate_natural_width(true);
            scroll.set_min_content_width(0);
            scroll.set_halign(Align::Center);
            scroll.set_valign(Align::Fill);
            overlay.add_overlay(&scroll);
            let grid = gtk4::Grid::new();
            grid.add_css_class("tab-overview-grid");
            grid.set_column_spacing(14);
            grid.set_row_spacing(14);
            grid.set_column_homogeneous(true);
            grid.set_halign(Align::Center);
            grid.set_valign(Align::Start);
            let n = nb.n_pages();
            if n == 0 {
                let empty = Label::new(Some(tr("Нет открытых вкладок", "No Open Tabs")));
                empty.add_css_class("dim-label");
                empty.set_margin_top(24);
                empty.set_margin_bottom(24);
                grid.attach(&empty, 0, 0, 1, 1);
            }
            let current = nb.current_page().unwrap_or(0);
            for i in 0..n {
                let Some(page) = nb.nth_page(Some(i)) else {
                    continue;
                };
                let Some(page_wv) = page.downcast_ref::<WebView>().cloned() else {
                    continue;
                };
                let title = page_wv
                    .title()
                    .map(|t| t.to_string())
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| tr("Новая вкладка", "New Tab").to_string());
                let uri = page_wv.uri().map(|u| u.to_string()).unwrap_or_default();
                let host = site_host_from_uri(&uri).unwrap_or_default();

                let tile = GtkBox::new(Orientation::Vertical, 6);
                tile.add_css_class("tab-overview-tile");
                if i == current {
                    tile.add_css_class("current");
                }
                tile.set_size_request(190, -1);

                let preview = Button::new();
                preview.add_css_class("flat");
                preview.add_css_class("tab-overview-preview");
                preview.set_halign(Align::Fill);
                preview.set_valign(Align::Start);
                let thumb_overlay = Overlay::new();
                thumb_overlay.add_css_class("tab-overview-thumb");
                thumb_overlay.set_overflow(gtk4::Overflow::Hidden);
                thumb_overlay.set_size_request(184, 112);

                let placeholder = GtkBox::new(Orientation::Vertical, 4);
                placeholder.add_css_class("tab-overview-placeholder");
                placeholder.set_halign(Align::Center);
                placeholder.set_valign(Align::Center);
                placeholder.append(&symbolic_icon("web-browser-symbolic", 22));
                let ph_label = Label::new(Some(if host.is_empty() {
                    &title
                } else {
                    &host
                }));
                ph_label.set_max_width_chars(20);
                ph_label.set_ellipsize(EllipsizeMode::End);
                placeholder.append(&ph_label);
                thumb_overlay.set_child(Some(&placeholder));

                let thumb = Picture::new();
                thumb.add_css_class("tab-overview-picture");
                thumb.set_content_fit(gtk4::ContentFit::Cover);
                thumb.set_can_shrink(true);
                thumb.set_hexpand(true);
                thumb.set_vexpand(true);
                thumb.set_size_request(184, 112);
                if let Some(texture) = cached_tab_thumbnail(&page_wv) {
                    thumb.set_paintable(Some(&texture));
                    thumb.set_visible(true);
                    placeholder.set_visible(false);
                } else {
                    thumb.set_visible(false);
                    capture_tab_thumbnail(&page_wv);
                }
                thumb_overlay.add_overlay(&thumb);
                preview.set_child(Some(&thumb_overlay));
                tile.append(&preview);

                let footer = GtkBox::new(Orientation::Horizontal, 6);
                let text_box = GtkBox::new(Orientation::Vertical, 1);
                text_box.set_hexpand(true);
                let title_label = Label::new(Some(&title));
                title_label.add_css_class("tab-overview-title");
                title_label.set_xalign(0.0);
                title_label.set_ellipsize(EllipsizeMode::End);
                title_label.set_max_width_chars(20);
                text_box.append(&title_label);
                if !host.is_empty() {
                    let host_label = Label::new(Some(&host));
                    host_label.add_css_class("tab-overview-host");
                    host_label.set_xalign(0.0);
                    host_label.set_ellipsize(EllipsizeMode::End);
                    host_label.set_max_width_chars(20);
                    text_box.append(&host_label);
                }
                footer.append(&text_box);

                let close_button = Button::with_label("×");
                close_button.add_css_class("flat");
                close_button.add_css_class("tab-overview-close");
                close_button.set_valign(Align::Center);
                close_button.set_tooltip_text(Some(tr("Закрыть вкладку", "Close Tab")));
                footer.append(&close_button);
                tile.append(&footer);

                {
                    let nb2 = nb.clone();
                    let pop2 = pop.clone();
                    preview.connect_clicked(move |_| {
                        nb2.set_current_page(Some(i));
                        pop2.popdown();
                    });
                }
                {
                    let nb_close = nb.clone();
                    let pop_close = pop.clone();
                    let win_close = win_ref.clone();
                    let st_close = st_ref.clone();
                    let page_close = page_wv.clone();
                    let private_close = private_ref;
                    close_button.connect_clicked(move |_| {
                        if let Some(pos) = nb_close.page_num(&page_close) {
                            if !private_close {
                                remember_closed_tab(&st_close, &page_close, false);
                            }
                            page_close.terminate_web_process();
                            nb_close.remove_page(Some(pos));
                            refresh_tab_bar_visibility(&nb_close);
                            if nb_close.n_pages() == 0 {
                                win_close.close();
                            }
                        }
                        pop_close.popdown();
                    });
                }

                let row = (i / 3) as i32;
                let col = (i % 3) as i32;
                grid.attach(&tile, col, row, 1, 1);
            }
            scroll.set_child(Some(&grid));
            let pop_cleanup = pop.clone();
            let tab_overview_open_closed = tab_overview_open_click.clone();
            pop.connect_closed(move |pop| {
                tab_overview_open_closed.set(false);
                let pop = pop.clone();
                glib::idle_add_local_once(move || {
                    pop.unparent();
                });
            });
            show_frosted_context_menu(&pop, &scroll, &pic_ref, &win_ref, None);
        });
    }
}


fn build_menubar_block(
    share_button: Button,
    active_tab_group: Rc<RefCell<String>>,
    app: Application,
    bookmark_button: Button,
    bookmarks: Rc<Bookmarks>,
    bookmarks_header: Label,
    bookmarks_import_button: Button,
    bookmarks_list: ListBox,
    bookmarks_manager_button: Button,
    bookmarks_search: Entry,
    build_group_row: fn(&str, &str, bool) -> (Button, Label, Label),
    create_tab_fn: Rc<dyn Fn(&str)>,
    group_checks: Rc<RefCell<HashMap<String, Label>>>,
    group_rows: Rc<RefCell<HashMap<String, Button>>>,
    groups_box: GtkBox,
    groups_button: Button,
    groups_popover: Popover,
    history: Rc<History>,
    history_nav_button: Button,
    new_tab_button: Button,
    notebook: Notebook,
    open_bookmarks_tab: Rc<dyn Fn()>,
    open_downloads_tab: Rc<dyn Fn()>,
    open_history_tab: Rc<dyn Fn()>,
    open_settings_tab: Rc<dyn Fn()>,
    page_search_button: Button,
    private: bool,
    private_button: Button,
    reader_button: Button,
    reading_list: Rc<ReadingList>,
    reading_list_box: ListBox,
    reading_list_button: Button,
    reading_list_header: Label,
    root: GtkBox,
    security_button: Button,
    settings: Rc<Settings>,
    sidebar_button: Button,
    sidebar_mode: Rc<Cell<&'static str>>,
    sidebar_revealer: Revealer,
    switch_tab_group: Rc<dyn Fn(&str)>,
    tab_groups: Rc<RefCell<HashMap<String, Vec<(gtk4::Widget, gtk4::Widget)>>>>,
    tab_overview_button: Button,
    tab_overview_open: Rc<Cell<bool>>,
    update_group_checks: Rc<dyn Fn()>,
    url_entry: Entry,
    window: ApplicationWindow,
) {
    // --- Верхняя панель в стиле Safari: меню слева, кнопки окна справа ---
    let menubar = GtkBox::new(Orientation::Horizontal, 0);
    menubar.add_css_class("menubar");
    menubar.set_valign(Align::Center);
    let menubar_open_state: MenubarOpenState = Rc::new(RefCell::new(None));
    menubar.append(&menubar_logo());

    let open_about: MenuAction = {
        let open = open_settings_tab.clone();
        let nb = notebook.clone();
        Rc::new(move || {
            open();
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            if !wv
                .uri()
                .map(|u| is_settings_page(&u.to_string()))
                .unwrap_or(false)
            {
                return;
            }
            let click_about = "var b=document.querySelector('[data-panel=\"about\"]'); if (b) b.click();";
            if wv.is_loading() {
                let applied = Rc::new(Cell::new(false));
                wv.connect_load_changed(move |webview, event| {
                    if event == LoadEvent::Finished && !applied.replace(true) {
                        webview.evaluate_javascript(
                            click_about,
                            None,
                            None,
                            None::<&gio::Cancellable>,
                            |_| {},
                        );
                    }
                });
            } else {
                wv.evaluate_javascript(
                    click_about,
                    None,
                    None,
                    None::<&gio::Cancellable>,
                    |_| {},
                );
            }
        })
    };
    let open_settings_action: MenuAction = open_settings_tab.clone();
    let open_downloads_action: MenuAction = open_downloads_tab.clone();
    let open_bookmarks_action: MenuAction = open_bookmarks_tab.clone();
    let open_history_action: MenuAction = open_history_tab.clone();

    let new_tab_action: MenuAction = {
        let b = new_tab_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let private_action: MenuAction = {
        let b = private_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let close_window_action: MenuAction = {
        let win = window.clone();
        Rc::new(move || win.close())
    };
    let close_tab_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        let st = settings.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                if let Some(page_num) = nb.page_num(&wv) {
                    remember_closed_tab(&st, &wv, private);
                    wv.terminate_web_process();
                    nb.remove_page(Some(page_num));
                    refresh_tab_bar_visibility(&nb);
                    if nb.n_pages() == 0 {
                        win.close();
                    }
                }
            }
        })
    };
    let editing_action = |command: &'static str| -> MenuAction {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                wv.execute_editing_command(command);
            }
        })
    };
    let undo_action = editing_action("Undo");
    let redo_action = editing_action("Redo");
    let cut_action = editing_action("Cut");
    let copy_action = editing_action("Copy");
    let paste_action = editing_action("Paste");
    let paste_and_match_style_action = editing_action("PasteAndMatchStyle");
    let delete_action = editing_action("Delete");
    let select_all_action = editing_action("SelectAll");
    let transform_text_action = |mode: &'static str| -> MenuAction {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                let script = transform_selection_script(mode);
                wv.evaluate_javascript(
                    script.as_str(),
                    None,
                    None,
                    None::<&gio::Cancellable>,
                    |_| {},
                );
            }
        })
    };
    let transform_upper_action = transform_text_action("upper");
    let transform_lower_action = transform_text_action("lower");
    let transform_capitalize_action = transform_text_action("capitalize");
    let transform_submenu_items: Rc<dyn Fn() -> Vec<MenubarItem>> = {
        let upper = transform_upper_action.clone();
        let lower = transform_lower_action.clone();
        let capitalize = transform_capitalize_action.clone();
        Rc::new(move || {
            vec![
                menu_item(
                    tr(
                        "Сделать текст прописными",
                        "Make Upper Case",
                    ),
                    Some(upper.clone()),
                    None,
                    false,
                ),
                menu_item(
                    tr("Сделать текст строчными", "Make Lower Case"),
                    Some(lower.clone()),
                    None,
                    false,
                ),
                menu_item(
                    tr(
                        "Сделать текст с заглавными буквами",
                        "Capitalize",
                    ),
                    Some(capitalize.clone()),
                    None,
                    false,
                ),
            ]
        })
    };
    let placeholder_action: MenuAction = Rc::new(|| {});
    let view_setting_checked = |key: &'static str, default: bool| -> Rc<dyn Fn() -> bool> {
        let st = settings.clone();
        Rc::new(move || setting_enabled(&st, key, default))
    };
    let view_setting_toggle = |key: &'static str, default: bool| -> MenuAction {
        let st = settings.clone();
        Rc::new(move || {
            let next = !setting_enabled(&st, key, default);
            st.set(key, if next { "1" } else { "0" });
            refresh_view_chrome();
        })
    };
    let fullscreen_toolbar_checked =
        view_setting_checked(VIEW_ALWAYS_SHOW_TOOLBAR_FULLSCREEN_KEY, true);
    let fullscreen_toolbar_toggle =
        view_setting_toggle(VIEW_ALWAYS_SHOW_TOOLBAR_FULLSCREEN_KEY, true);
    let tab_bar_checked = view_setting_checked(VIEW_ALWAYS_SHOW_TAB_BAR_KEY, true);
    let tab_bar_toggle = view_setting_toggle(VIEW_ALWAYS_SHOW_TAB_BAR_KEY, true);
    let favorites_bar_checked = view_setting_checked(VIEW_SHOW_FAVORITES_BAR_KEY, false);
    let favorites_bar_toggle = view_setting_toggle(VIEW_SHOW_FAVORITES_BAR_KEY, false);
    let status_bar_checked = view_setting_checked(VIEW_SHOW_STATUS_BAR_KEY, false);
    let status_bar_toggle = view_setting_toggle(VIEW_SHOW_STATUS_BAR_KEY, false);
    let stop_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                wv.stop_loading();
            }
        })
    };
    let reload_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                wv.reload();
            }
        })
    };
    let reader_action: MenuAction = {
        let b = reader_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let sidebar_action: MenuAction = {
        let b = sidebar_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let customize_toolbar_action: MenuAction = {
        let win = window.clone();
        let st = settings.clone();
        Rc::new(move || show_toolbar_customizer(&win, st.clone()))
    };
    let bookmarks_sidebar_action: MenuAction = {
        let revealer = sidebar_revealer.clone();
        let mode = sidebar_mode.clone();
        let search = bookmarks_search.clone();
        let header = bookmarks_header.clone();
        let import = bookmarks_import_button.clone();
        let manager = bookmarks_manager_button.clone();
        let history_button = history_nav_button.clone();
        let list = bookmarks_list.clone();
        let reading_header = reading_list_header.clone();
        let reading_box = reading_list_box.clone();
        Rc::new(move || {
            search.set_visible(true);
            header.set_visible(true);
            import.set_visible(true);
            manager.set_visible(true);
            history_button.set_visible(true);
            list.set_visible(true);
            reading_header.set_visible(false);
            reading_box.set_visible(false);
            mode.set("bookmarks");
            revealer.set_reveal_child(true);
        })
    };
    let reading_list_sidebar_action: MenuAction = {
        let revealer = sidebar_revealer.clone();
        let mode = sidebar_mode.clone();
        let search = bookmarks_search.clone();
        let header = bookmarks_header.clone();
        let import = bookmarks_import_button.clone();
        let manager = bookmarks_manager_button.clone();
        let history_button = history_nav_button.clone();
        let list = bookmarks_list.clone();
        let reading_header = reading_list_header.clone();
        let reading_box = reading_list_box.clone();
        Rc::new(move || {
            if !search.text().is_empty() {
                search.set_text("");
            }
            search.set_visible(false);
            header.set_visible(false);
            import.set_visible(false);
            manager.set_visible(false);
            history_button.set_visible(false);
            list.set_visible(false);
            reading_header.set_visible(true);
            reading_box.set_visible(true);
            mode.set("reading_list");
            revealer.set_reveal_child(true);
        })
    };
    let sidebar_checked: Rc<dyn Fn() -> bool> = {
        let revealer = sidebar_revealer.clone();
        Rc::new(move || revealer.reveals_child())
    };
    let bookmarks_sidebar_checked: Rc<dyn Fn() -> bool> = {
        let revealer = sidebar_revealer.clone();
        let mode = sidebar_mode.clone();
        Rc::new(move || revealer.reveals_child() && mode.get() == "bookmarks")
    };
    let reading_list_sidebar_checked: Rc<dyn Fn() -> bool> = {
        let revealer = sidebar_revealer.clone();
        let mode = sidebar_mode.clone();
        Rc::new(move || revealer.reveals_child() && mode.get() == "reading_list")
    };
    let reader_mode_checked: Rc<dyn Fn() -> bool> = {
        let nb = notebook.clone();
        Rc::new(move || {
            get_current_webview(&nb)
                .map(|webview| reader_mode_active(&webview))
                .unwrap_or(false)
        })
    };
    let tab_overview_checked: Rc<dyn Fn() -> bool> = {
        let open = tab_overview_open.clone();
        Rc::new(move || open.get())
    };
    let downloads_checked: Rc<dyn Fn() -> bool> = {
        let nb = notebook.clone();
        Rc::new(move || {
            get_current_webview(&nb)
                .and_then(|webview| webview.uri().map(|uri| uri.to_string()))
                .map(|uri| is_downloads_page(&uri))
                .unwrap_or(false)
        })
    };
    let encoding_submenu_items: Rc<dyn Fn() -> Vec<MenubarItem>> = {
        let nb = notebook.clone();
        Rc::new(move || {
            let encodings: [(Option<&str>, &str, &str); 8] = [
                (None, "Авто (по умолчанию)", "Auto (Default)"),
                (Some("UTF-8"), "Unicode (UTF-8)", "Unicode (UTF-8)"),
                (
                    Some("windows-1251"),
                    "Кириллица (Windows-1251)",
                    "Cyrillic (Windows-1251)",
                ),
                (
                    Some("KOI8-R"),
                    "Кириллица (KOI8-R)",
                    "Cyrillic (KOI8-R)",
                ),
                (
                    Some("windows-1252"),
                    "Западноевропейская (Windows-1252)",
                    "Western (Windows-1252)",
                ),
                (
                    Some("ISO-8859-1"),
                    "Западноевропейская (ISO-8859-1)",
                    "Western (ISO-8859-1)",
                ),
                (
                    Some("GBK"),
                    "Китайская упрощённая (GBK)",
                    "Chinese Simplified (GBK)",
                ),
                (
                    Some("Shift_JIS"),
                    "Японская (Shift_JIS)",
                    "Japanese (Shift_JIS)",
                ),
            ];
            encodings
                .into_iter()
                .map(|(charset, ru, en)| {
                    let checked_value = charset.map(|value| value.to_ascii_lowercase());
                    let nb_checked = nb.clone();
                    let checked: Rc<dyn Fn() -> bool> = Rc::new(move || {
                        let current = get_current_webview(&nb_checked)
                            .and_then(|webview| webview.custom_charset())
                            .map(|value| value.to_string().to_ascii_lowercase());
                        match &checked_value {
                            Some(value) => current.as_deref() == Some(value.as_str()),
                            None => current.is_none(),
                        }
                    });
                    let action_value = charset.map(str::to_string);
                    let nb_action = nb.clone();
                    let action: MenuAction = Rc::new(move || {
                        if let Some(webview) = get_current_webview(&nb_action) {
                            webview.set_custom_charset(action_value.as_deref());
                        }
                    });
                    menu_checked(tr(ru, en), checked, Some(action))
                })
                .collect()
        })
    };
    let page_search_action: MenuAction = {
        let b = page_search_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let spell_submenu_items: Rc<dyn Fn() -> Vec<MenubarItem>> = {
        let st = settings.clone();
        Rc::new(move || {
            let st_enabled = st.clone();
            let enabled_checked: Rc<dyn Fn() -> bool> =
                Rc::new(move || spell_checking_enabled(&st_enabled));
            let st_toggle = st.clone();
            let toggle_action: MenuAction = Rc::new(move || {
                let current = spell_checking_enabled(&st_toggle);
                st_toggle.set(SPELL_CHECKING_KEY, if current { "0" } else { "1" });
                apply_spell_checking(&st_toggle);
            });
            let mut items = vec![
                menu_checked(
                    tr(
                        "Проверять орфографию при вводе",
                        "Check Spelling While Typing",
                    ),
                    enabled_checked,
                    Some(toggle_action),
                ),
                menu_separator(),
            ];
            for (code, label_ru, label_en) in [
                ("ru_RU", "Русский", "Russian"),
                ("en_US", "Английский", "English"),
            ] {
                let st_checked = st.clone();
                let code_for_checked = code.to_string();
                let checked: Rc<dyn Fn() -> bool> = Rc::new(move || {
                    spell_languages(&st_checked)
                        .iter()
                        .any(|language| language == &code_for_checked)
                });
                let st_for_toggle = st.clone();
                let code_for_toggle = code.to_string();
                let action: MenuAction = Rc::new(move || {
                    toggle_spell_language(&st_for_toggle, &code_for_toggle);
                });
                items.push(menu_checked(
                    tr(label_ru, label_en),
                    checked,
                    Some(action),
                ));
            }
            items
        })
    };
    let substitutions_submenu_items: Rc<dyn Fn() -> Vec<MenubarItem>> = {
        let st = settings.clone();
        let app_for_subs = app.clone();
        let win_for_subs = window.clone();
        Rc::new(move || {
            let st_quotes_checked = st.clone();
            let quotes_checked: Rc<dyn Fn() -> bool> =
                Rc::new(move || setting_enabled(&st_quotes_checked, SMART_QUOTES_KEY, true));
            let st_quotes_toggle = st.clone();
            let app_quotes = app_for_subs.clone();
            let quotes_toggle: MenuAction = Rc::new(move || {
                let next = !setting_enabled(&st_quotes_toggle, SMART_QUOTES_KEY, true);
                st_quotes_toggle.set(SMART_QUOTES_KEY, if next { "1" } else { "0" });
                refresh_substitutions(&app_quotes, &st_quotes_toggle);
            });

            let st_dashes_checked = st.clone();
            let dashes_checked: Rc<dyn Fn() -> bool> =
                Rc::new(move || setting_enabled(&st_dashes_checked, SMART_DASHES_KEY, true));
            let st_dashes_toggle = st.clone();
            let app_dashes = app_for_subs.clone();
            let dashes_toggle: MenuAction = Rc::new(move || {
                let next = !setting_enabled(&st_dashes_toggle, SMART_DASHES_KEY, true);
                st_dashes_toggle.set(SMART_DASHES_KEY, if next { "1" } else { "0" });
                refresh_substitutions(&app_dashes, &st_dashes_toggle);
            });

            let st_dialog = st.clone();
            let app_dialog = app_for_subs.clone();
            let win_dialog = win_for_subs.clone();
            let replacements_dialog: MenuAction = Rc::new(move || {
                show_text_replacements_dialog(&win_dialog, &st_dialog, &app_dialog);
            });

            vec![
                menu_checked(
                    tr("Умные кавычки", "Smart Quotes"),
                    quotes_checked,
                    Some(quotes_toggle),
                ),
                menu_checked(
                    tr("Умные тире", "Smart Dashes"),
                    dashes_checked,
                    Some(dashes_toggle),
                ),
                menu_separator(),
                menu_item(
                    tr(
                        "Настроить текстовые замены…",
                        "Text Replacements…",
                    ),
                    Some(replacements_dialog),
                    None,
                    false,
                ),
            ]
        })
    };
    let autofill_form_action: MenuAction = {
        let nb = notebook.clone();
        let st = settings.clone();
        let win = window.clone();
        Rc::new(move || {
            let name = st.get(AUTOFILL_NAME_KEY, "");
            let email = st.get(AUTOFILL_EMAIL_KEY, "");
            let phone = st.get(AUTOFILL_PHONE_KEY, "");
            let address = st.get(AUTOFILL_ADDRESS_KEY, "");
            if [name.trim(), email.trim(), phone.trim(), address.trim()]
                .iter()
                .all(|value| value.is_empty())
            {
                let dialog = MessageDialog::new(
                    Some(&win),
                    DialogFlags::MODAL,
                    MessageType::Info,
                    ButtonsType::Ok,
                    tr(
                        "Заполните профиль в настройках: Автозаполнение.",
                        "Fill in your profile in Settings: AutoFill.",
                    ),
                );
                dialog.connect_response(|dialog, _| dialog.close());
                dialog.present();
                return;
            }
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let script = autofill_script(&name, &email, &phone, &address);
            wv.evaluate_javascript(
                script.as_str(),
                None,
                None,
                None::<&gio::Cancellable>,
                |_| {},
            );
        })
    };
    let autofill_submenu_items: Rc<dyn Fn() -> Vec<MenubarItem>> = {
        let fill = autofill_form_action.clone();
        let open_settings = open_settings_action.clone();
        Rc::new(move || {
            vec![
                menu_item(
                    tr("Заполнить форму", "Fill Form"),
                    Some(fill.clone()),
                    None,
                    false,
                ),
                menu_item(
                    tr("Настройки автозаполнения…", "AutoFill Settings…"),
                    Some(open_settings.clone()),
                    None,
                    false,
                ),
            ]
        })
    };
    let emoji_action: MenuAction = {
        let root_for_emoji = root.clone();
        let nb_for_emoji = notebook.clone();
        let chooser_cell: Rc<RefCell<Option<gtk4::EmojiChooser>>> =
            Rc::new(RefCell::new(None));
        Rc::new(move || {
            let chooser = {
                let mut slot = chooser_cell.borrow_mut();
                if slot.is_none() {
                    let chooser = gtk4::EmojiChooser::new();
                    chooser.set_parent(&root_for_emoji);
                    chooser.set_has_arrow(false);
                    chooser.set_position(PositionType::Bottom);
                    chooser.set_halign(Align::End);
                    chooser.set_valign(Align::Start);
                    let nb_emoji = nb_for_emoji.clone();
                    chooser.connect_emoji_picked(move |_chooser, emoji| {
                        let emoji = emoji.to_string();
                        if let Some(wv) = get_current_webview(&nb_emoji) {
                            wv.grab_focus();
                            let wv_after = wv.clone();
                            glib::timeout_add_local_once(
                                std::time::Duration::from_millis(0),
                                move || {
                                    wv_after.execute_editing_command_with_argument(
                                        "InsertText",
                                        &emoji,
                                    );
                                },
                            );
                        }
                    });
                    *slot = Some(chooser);
                }
                slot.as_ref().unwrap().clone()
            };
            if chooser.is_visible() {
                chooser.popdown();
            } else {
                chooser.popup();
            }
        })
    };
    let inspector_action: MenuAction = {
        let nb = notebook.clone();
        let st = settings.clone();
        let win = window.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                if !setting_enabled(&st, DEVELOPER_EXTRAS_KEY, false) {
                    st.set(DEVELOPER_EXTRAS_KEY, "1");
                }
                refresh_webview_settings(win.application().as_ref(), &st);
                if let Some(inspector) = wv.inspector() {
                    inspector.show();
                }
            }
        })
    };
    let page_source_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let win_c = win.clone();
            wv.evaluate_javascript(
                "(document.documentElement ? document.documentElement.outerHTML : '')",
                None,
                None,
                None::<&gio::Cancellable>,
                move |result| {
                    if let Ok(value) = result {
                        show_text_window(
                            &win_c,
                            tr("Исходный код страницы", "Page Source"),
                            &value.to_str(),
                        );
                    }
                },
            );
        })
    };
    let page_resources_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let win_c = win.clone();
            let script = r#"performance.getEntriesByType('resource').map(function(e){return e.initiatorType + '\t' + e.name + '\t' + Math.round(e.duration) + ' ms';}).join('\n')"#;
            wv.evaluate_javascript(
                script,
                None,
                None,
                None::<&gio::Cancellable>,
                move |result| {
                    if let Ok(value) = result {
                        show_text_window(
                            &win_c,
                            tr("Ресурсы страницы", "Page Resources"),
                            &value.to_str(),
                        );
                    }
                },
            );
        })
    };
    let empty_caches_action: MenuAction = Rc::new(|| {
        let session = default_network_session();
        if let Some(manager) = session.website_data_manager() {
            manager.clear(
                WebsiteDataTypes::MEMORY_CACHE
                    | WebsiteDataTypes::DISK_CACHE
                    | WebsiteDataTypes::HSTS_CACHE
                    | WebsiteDataTypes::DOM_CACHE,
                glib::TimeSpan(0),
                None::<&gio::Cancellable>,
                |_| {},
            );
        }
    });
    let user_agent_items: Rc<dyn Fn() -> Vec<MenubarItem>> = {
        let st = settings.clone();
        let win = window.clone();
        Rc::new(move || {
            let presets: [(&'static str, &'static str, &'static str); 5] = [
                ("", "По умолчанию", "Default"),
                (
                    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15",
                    "Safari (macOS)",
                    "Safari (macOS)",
                ),
                (
                    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1",
                    "Safari (iPhone)",
                    "Safari (iPhone)",
                ),
                (
                    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Mobile Safari/537.36",
                    "Chrome (Android)",
                    "Chrome (Android)",
                ),
                (
                    "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
                    "Googlebot",
                    "Googlebot",
                ),
            ];
            presets
                .into_iter()
                .map(|(ua, ru, en)| {
                    let st_c = st.clone();
                    let value = ua.to_string();
                    let checked: Rc<dyn Fn() -> bool> =
                        Rc::new(move || st_c.get(USER_AGENT_KEY, "") == value);
                    let st_a = st.clone();
                    let win_a = win.clone();
                    let ua_value = ua.to_string();
                    let action: MenuAction = Rc::new(move || {
                        st_a.set(USER_AGENT_KEY, &ua_value);
                        refresh_webview_settings(win_a.application().as_ref(), &st_a);
                    });
                    menu_checked(tr(ru, en), checked, Some(action))
                })
                .collect()
        })
    };
    let developer_settings_action: MenuAction = {
        let win = window.clone();
        let st = settings.clone();
        Rc::new(move || {
            let dialog = gtk4::Window::new();
            dialog.set_title(Some(tr("Настройки разработчика", "Developer Settings")));
            dialog.set_transient_for(Some(&win));
            dialog.set_default_size(360, 130);
            let content = GtkBox::new(Orientation::Vertical, 6);
            content.set_margin_top(14);
            content.set_margin_bottom(14);
            content.set_margin_start(14);
            content.set_margin_end(14);
            let check = gtk4::CheckButton::with_label(tr(
                "Включить Web Inspector",
                "Enable Web Inspector",
            ));
            check.set_active(setting_enabled(&st, DEVELOPER_EXTRAS_KEY, false));
            let st_t = st.clone();
            let win_t = win.clone();
            check.connect_toggled(move |btn| {
                st_t.set(
                    DEVELOPER_EXTRAS_KEY,
                    if btn.is_active() { "1" } else { "0" },
                );
                refresh_webview_settings(win_t.application().as_ref(), &st_t);
            });
            content.append(&check);
            dialog.set_child(Some(&content));
            dialog.present();
        })
    };
    let feature_flags_action: MenuAction = {
        let win = window.clone();
        let nb = notebook.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let Some(current) = webkit6::prelude::WebViewExt::settings(&wv) else {
                return;
            };
            let Some(features) = webkit6::Settings::experimental_features() else {
                return;
            };
            let dialog = gtk4::Window::new();
            dialog.set_title(Some(tr("Экспериментальные функции", "Feature Flags")));
            dialog.set_transient_for(Some(&win));
            dialog.set_default_size(520, 620);
            let scroller = ScrolledWindow::new();
            scroller.set_hexpand(true);
            scroller.set_vexpand(true);
            let list = GtkBox::new(Orientation::Vertical, 4);
            list.set_margin_top(10);
            list.set_margin_bottom(10);
            list.set_margin_start(14);
            list.set_margin_end(14);
            for index in 0..features.length() {
                let Some(feature) = features.get(index) else {
                    continue;
                };
                let Some(feature_name) = feature.name() else {
                    continue;
                };
                let name_text = feature_name.to_string();
                let check = gtk4::CheckButton::with_label(&name_text);
                check.set_active(current.is_feature_enabled(&feature));
                let feature_c = feature.clone();
                let win_c = win.clone();
                check.connect_toggled(move |btn| {
                    if let Some(app) = win_c.application() {
                        for window in app.windows() {
                            let mut wvs = Vec::new();
                            collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut wvs);
                            for w in wvs {
                                if let Some(ws) = webkit6::prelude::WebViewExt::settings(&w) {
                                    ws.set_feature_enabled(&feature_c, btn.is_active());
                                }
                            }
                        }
                    }
                });
                list.append(&check);
            }
            scroller.set_child(Some(&list));
            dialog.set_child(Some(&scroller));
            dialog.present();
        })
    };
    let open_page_with_items: Rc<dyn Fn() -> Vec<MenubarItem>> = {
        let nb = notebook.clone();
        Rc::new(move || {
            let Some(uri) = get_current_webview(&nb).and_then(|wv| wv.uri().map(|u| u.to_string())) else {
                return vec![menu_item(tr("Нет открытой страницы", "No Page Open"), None, None, false)];
            };
            let mut items = Vec::new();
            let uri_default = uri.clone();
            items.push(menu_item(
                tr("Браузер по умолчанию", "Default Browser"),
                Some(Rc::new(move || {
                    let _ = gio::AppInfo::launch_default_for_uri(
                        &uri_default,
                        None::<&gio::AppLaunchContext>,
                    );
                })),
                None,
                false,
            ));
            for app in gio::AppInfo::all_for_type("x-scheme-handler/http") {
                let name = app.name().to_string();
                let app_c = app.clone();
                let uri_c = uri.clone();
                items.push(menu_item(
                    &name,
                    Some(Rc::new(move || {
                        let _ = app_c.launch_uris(&[uri_c.as_str()], None::<&gio::AppLaunchContext>);
                    })),
                    None,
                    false,
                ));
            }
            items
        })
    };
    let element_selection_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let script = r#"(function(){
                if (window.__serengetiElementSelection) { window.__serengetiElementSelection(); return; }
                var style=document.createElement('style');
                style.textContent='.__sg-hover{outline:2px solid #0a84ff !important;outline-offset:1px !important;background:rgba(10,132,255,.15)!important;}';
                document.documentElement.appendChild(style);
                var current=null;
                function selector(el){
                    if(!el||el.nodeType!==1) return '';
                    if(el.id) return '#'+CSS.escape(el.id);
                    var path=[]; while(el&&el.nodeType===1&&path.length<5){
                        var n=el.tagName.toLowerCase();
                        if(el.id){n+='#'+CSS.escape(el.id);path.unshift(n);break;}
                        var sib=1,s=el; while((s=s.previousElementSibling)){if(s.tagName===el.tagName)sib++;}
                        n+=':nth-of-type('+sib+')'; path.unshift(n); el=el.parentElement;
                    }
                    return path.join(' > ');
                }
                function cleanup(){
                    document.querySelectorAll('.__sg-hover').forEach(function(e){e.classList.remove('__sg-hover');});
                    document.removeEventListener('mousemove', onMove, true);
                    document.removeEventListener('click', onClick, true);
                    document.removeEventListener('keydown', onKey, true);
                    if(style) style.remove();
                    window.__serengetiElementSelection=null;
                }
                function onMove(ev){var el=ev.target;if(current===el)return;if(current)current.classList.remove('__sg-hover');current=el;if(current&&current.classList)current.classList.add('__sg-hover');}
                function onClick(ev){ev.preventDefault();ev.stopPropagation();var el=ev.target;var info='Selector: '+selector(el)+'\n\n'+el.outerHTML.slice(0,1500);cleanup();window.alert(info);}
                function onKey(ev){if(ev.key==='Escape')cleanup();}
                document.addEventListener('mousemove', onMove, true);
                document.addEventListener('click', onClick, true);
                document.addEventListener('keydown', onKey, true);
                window.__serengetiElementSelection=cleanup;
            })();"#;
            wv.evaluate_javascript(script, None, None, None::<&gio::Cancellable>, |_| {});
        })
    };
    let service_workers_action: MenuAction = Rc::new(|| {
        let session = default_network_session();
        if let Some(manager) = session.website_data_manager() {
            manager.clear(
                WebsiteDataTypes::SERVICE_WORKER_REGISTRATIONS,
                glib::TimeSpan(0),
                None::<&gio::Cancellable>,
                |_| {},
            );
        }
    });
    let service_workers_items: Rc<dyn Fn() -> Vec<MenubarItem>> = Rc::new(move || {
        vec![menu_item(
            tr("Очистить данные Service Workers", "Clear Service Worker Data"),
            Some(service_workers_action.clone()),
            None,
            false,
        )]
    });
    let responsive_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        let st = settings.clone();
        Rc::new(move || {
            let Some(source) = get_current_webview(&nb) else {
                return;
            };
            let Some(uri) = source.uri().map(|u| u.to_string()) else {
                return;
            };
            let preview = ApplicationWindow::builder()
                .title(tr("Режим адаптивной вёрстки", "Responsive Design Mode"))
                .default_width(390)
                .default_height(844)
                .build();
            preview.set_transient_for(Some(&win));
            let wv = WebView::builder()
                .network_session(&default_network_session())
                .build();
            apply_web_security_settings(&wv, &st);
            wv.load_uri(&uri);
            preview.set_child(Some(&wv));
            preview.present();
        })
    };
    let zoom_action = |factor: f64| -> MenuAction {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                let current = wv.zoom_level();
                wv.set_zoom_level((current * factor).clamp(0.25, 5.0));
            }
        })
    };
    let zoom_in_action = zoom_action(1.1);
    let zoom_out_action = zoom_action(1.0 / 1.1);
    let zoom_reset_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                wv.set_zoom_level(1.0);
            }
        })
    };
    let fullscreen_action: MenuAction = {
        let win = window.clone();
        Rc::new(move || {
            if win.is_fullscreen() {
                win.unfullscreen();
            } else {
                win.fullscreen();
            }
        })
    };
    let back_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                if wv.can_go_back() {
                    wv.go_back();
                }
            }
        })
    };
    let forward_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                if wv.can_go_forward() {
                    wv.go_forward();
                }
            }
        })
    };
    let home_action: MenuAction = {
        let nb = notebook.clone();
        let st = settings.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                let target = initial_tab_url(&st);
                if !target.trim().is_empty() {
                    wv.load_uri(&target);
                }
            }
        })
    };
    let show_start_page_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            if let Some(wv) = get_current_webview(&nb) {
                wv.load_uri(start_page_uri());
            }
        })
    };
    let bookmark_action: MenuAction = {
        let b = bookmark_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let reading_list_action: MenuAction = {
        let b = reading_list_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let security_action: MenuAction = {
        let b = security_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let tab_overview_action: MenuAction = {
        let b = tab_overview_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let groups_action: MenuAction = {
        let b = groups_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let next_tab_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            let total = nb.n_pages();
            if total > 1 {
                let current = nb.current_page().unwrap_or(0);
                nb.set_current_page(Some((current + 1) % total));
            }
        })
    };
    let previous_tab_action: MenuAction = {
        let nb = notebook.clone();
        Rc::new(move || {
            let total = nb.n_pages();
            if total > 1 {
                let current = nb.current_page().unwrap_or(0);
                nb.set_current_page(Some((current + total - 1) % total));
            }
        })
    };

    let site_settings_action: MenuAction = security_action.clone();
    let security_details_action: MenuAction = security_action.clone();
    let open_privacy_report: MenuAction = {
        let ctf = create_tab_fn.clone();
        let hist = history.clone();
        let bm = bookmarks.clone();
        let rl = reading_list.clone();
        let st = settings.clone();
        Rc::new(move || {
            write_start_page(&hist, &bm, &rl, &st);
            ctf(start_page_uri());
        })
    };
    let clear_history_action: MenuAction = {
        let win = window.clone();
        let hist = history.clone();
        let bm = bookmarks.clone();
        let rl = reading_list.clone();
        let st = settings.clone();
        Rc::new(move || {
            let dialog = MessageDialog::new(
                Some(&win),
                DialogFlags::MODAL,
                MessageType::Question,
                ButtonsType::YesNo,
                tr(
                    "Очистить всю историю посещений?",
                    "Clear all browsing history?",
                ),
            );
            dialog.set_title(Some(tr("Очистить историю", "Clear History")));
            let hist_c = hist.clone();
            let bm_c = bm.clone();
            let rl_c = rl.clone();
            let st_c = st.clone();
            let win_c = win.clone();
            dialog.connect_response(move |dialog, response| {
                if response == ResponseType::Yes {
                    hist_c.clear();
                    st_c.clear_closed_tabs();
                    write_start_page(&hist_c, &bm_c, &rl_c, &st_c);
                    let app = win_c.application();
                    reload_start_pages(app.as_ref());
                    reload_history_pages(app.as_ref());
                }
                dialog.close();
            });
            dialog.present();
        })
    };
    let hide_action: MenuAction = {
        let win = window.clone();
        Rc::new(move || win.minimize())
    };
    let hide_others_action: MenuAction = {
        let win = window.clone();
        Rc::new(move || {
            let Some(app) = win.application() else {
                return;
            };
            let current = win.clone().upcast::<Window>();
            HIDDEN_WINDOWS.with(|cell| {
                let mut hidden = cell.borrow_mut();
                for other in app.windows() {
                    if other == current || !other.is_visible() {
                        continue;
                    }
                    other.set_visible(false);
                    if !hidden.iter().any(|item| item == &other) {
                        hidden.push(other);
                    }
                }
            });
        })
    };
    let show_all_action: MenuAction = Rc::new(|| {
        let hidden = HIDDEN_WINDOWS.with(|cell| cell.borrow_mut().split_off(0));
        for other in hidden {
            other.present();
        }
    });
    let zoom_window_action: MenuAction = {
        let win = window.clone();
        Rc::new(move || {
            if win.is_maximized() {
                win.unmaximize();
            } else {
                win.maximize();
            }
        })
    };
    let bring_all_to_front_action: MenuAction = {
        let win = window.clone();
        Rc::new(move || {
            if let Some(app) = win.application() {
                for window in app.windows() {
                    window.present();
                }
            } else {
                win.present();
            }
        })
    };
    let quit_action: MenuAction = {
        let win = window.clone();
        Rc::new(move || {
            if let Some(app) = win.application() {
                app.quit();
            }
        })
    };

    let _ = add_menubar_menu(
        &menubar,
        &menubar_open_state,
        "Serengeti",
        true,
        vec![
            (
                tr("О браузере Serengeti", "About Serengeti"),
                Some(open_about.clone()),
            ),
            ("-", None),
            (
                tr("Настройки…", "Settings…"),
                Some(open_settings_action.clone()),
            ),
            (
                tr("Отчёт о конфиденциальности…", "Privacy Report…"),
                Some(open_privacy_report.clone()),
            ),
            ("-", None),
            (
                tr("Настройки для сайта…", "Settings for This Website…"),
                Some(site_settings_action.clone()),
            ),
            (
                tr(
                    "Сведения о безопасности соединения…",
                    "Connection Security Details…",
                ),
                Some(security_details_action.clone()),
            ),
            ("-", None),
            (
                tr("Очистить историю…", "Clear History…"),
                Some(clear_history_action.clone()),
            ),
            ("-", None),
            (
                tr("Скрыть Serengeti", "Hide Serengeti"),
                Some(hide_action.clone()),
            ),
            (tr("Скрыть остальные", "Hide Others"), Some(hide_others_action.clone())),
            (tr("Показать все", "Show All"), Some(show_all_action.clone())),
            ("-", None),
            (
                tr("Завершить Serengeti", "Quit Serengeti"),
                Some(quit_action.clone()),
            ),
        ],
    );
    let new_window_action: MenuAction = {
        let app_new = app.clone();
        Rc::new(move || build_window(&app_new, false))
    };
    let new_empty_group_action: MenuAction = {
        let sw = switch_tab_group.clone();
        let upd = update_group_checks.clone();
        Rc::new(move || {
            sw("New Empty Tab Group");
            upd();
        })
    };
    let new_group_with_tab_action: MenuAction = {
        let nb = notebook.clone();
        let sw = switch_tab_group.clone();
        let upd = update_group_checks.clone();
        let ctf = create_tab_fn.clone();
        let checks = group_checks.clone();
        let rows = group_rows.clone();
        let gbox = groups_box.clone();
        let gpop = groups_popover.clone();
        let next_group = Rc::new(Cell::new(1usize));
        let build_row = build_group_row;
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let Some(page_num) = nb.page_num(&wv) else {
                return;
            };
            let Some(uri) = wv.uri().map(|u| u.to_string()) else {
                return;
            };
            let n = next_group.get();
            next_group.set(n + 1);
            let name = format!("{} {}", tr("Группа вкладок", "Tab Group"), n);
            wv.terminate_web_process();
            nb.remove_page(Some(page_num));
            refresh_tab_bar_visibility(&nb);
            sw(&name);
            let auto_page = get_current_webview(&nb);
            ctf(&uri);
            if let Some(auto_wv) = auto_page {
                if let Some(auto_num) = nb.page_num(&auto_wv) {
                    auto_wv.terminate_web_process();
                    nb.remove_page(Some(auto_num));
                    refresh_tab_bar_visibility(&nb);
                }
            }
            let (row, check, _label) = build_row(&name, "▦", false);
            gbox.append(&row);
            checks.borrow_mut().insert(name.clone(), check);
            rows.borrow_mut().insert(name.clone(), row.clone());
            let pop = gpop.clone();
            let sw_click = sw.clone();
            let upd_click = upd.clone();
            let name_click = name.clone();
            row.connect_clicked(move |_| {
                pop.popdown();
                sw_click(&name_click);
                upd_click();
            });
            upd();
        })
    };
    let delete_tab_group_action: MenuAction = {
        let active = active_tab_group.clone();
        let groups = tab_groups.clone();
        let rows = group_rows.clone();
        let checks = group_checks.clone();
        let gbox = groups_box.clone();
        let sw = switch_tab_group.clone();
        let upd = update_group_checks.clone();
        let win = window.clone();
        Rc::new(move || {
            let name = active.borrow().clone();
            if name == "Start Page" {
                let dialog = MessageDialog::new(
                    Some(&win),
                    DialogFlags::MODAL,
                    MessageType::Info,
                    ButtonsType::Ok,
                    tr(
                        "Нельзя удалить группу «Стартовая страница».",
                        "The Start Page group cannot be deleted.",
                    ),
                );
                dialog.connect_response(|dialog, _| dialog.close());
                dialog.present();
                return;
            }

            sw("Start Page");
            let removed = groups.borrow_mut().remove(&name).unwrap_or_default();
            for (page, _label) in removed {
                let mut webviews = Vec::new();
                collect_webviews(&page, &mut webviews);
                for webview in webviews {
                    webview.terminate_web_process();
                }
            }
            if name != "New Empty Tab Group" {
                if let Some(row) = rows.borrow_mut().remove(&name) {
                    gbox.remove(&row);
                }
                checks.borrow_mut().remove(&name);
            }
            upd();
        })
    };
    let open_file_action: MenuAction = {
        let win = window.clone();
        let ctf = create_tab_fn.clone();
        Rc::new(move || {
            let dialog = FileDialog::new();
            dialog.set_title(tr("Открыть файл", "Open File"));
            dialog.set_modal(true);
            let ictf = ctf.clone();
            let win_parent = win.clone();
            dialog.open(
                Some(&win_parent),
                None::<&gio::Cancellable>,
                move |result| {
                    let Ok(file) = result else {
                        return;
                    };
                    let Some(path) = file.path() else {
                        return;
                    };
                    let uri = url::Url::from_file_path(&path)
                        .map(|u| u.to_string())
                        .unwrap_or_else(|_| format!("file://{}", path.display()));
                    ictf(&uri);
                },
            );
        })
    };
    let open_location_action: MenuAction = {
        let entry = url_entry.clone();
        Rc::new(move || {
            entry.grab_focus();
            entry.select_region(0, -1);
        })
    };
    let close_all_windows_action: MenuAction = {
        let app_close = app.clone();
        Rc::new(move || {
            for win in app_close.windows() {
                win.close();
            }
        })
    };
    let save_as_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let filename = page_suggested_filename(&wv, "html");
            let dialog = FileDialog::new();
            dialog.set_title(tr("Сохранить как", "Save As"));
            dialog.set_modal(true);
            dialog.set_initial_name(Some(&filename));
            let wv_save = wv.clone();
            let win_parent = win.clone();
            dialog.save(
                Some(&win_parent),
                None::<&gio::Cancellable>,
                move |result| {
                    let Ok(file) = result else {
                        return;
                    };
                    let Some(path) = file.path() else {
                        return;
                    };
                    wv_save.evaluate_javascript(
                        "document.documentElement ? document.documentElement.outerHTML : ''",
                        None,
                        None,
                        None::<&gio::Cancellable>,
                        move |result| {
                            let Ok(value) = result else {
                                return;
                            };
                            let html = value.to_str().to_string();
                            if let Err(err) = std::fs::write(&path, html) {
                                eprintln!("Не удалось сохранить страницу: {}", err);
                            }
                        },
                    );
                },
            );
        })
    };
    let share_action: MenuAction = {
        let b = share_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let export_pdf_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let filename = page_suggested_filename(&wv, "pdf");
            let dialog = FileDialog::new();
            dialog.set_title(tr("Экспортировать как PDF", "Export as PDF"));
            dialog.set_modal(true);
            dialog.set_initial_name(Some(&filename));
            let wv_save = wv.clone();
            let win_parent = win.clone();
            dialog.save(
                Some(&win_parent),
                None::<&gio::Cancellable>,
                move |result| {
                    let Ok(file) = result else {
                        return;
                    };
                    let Some(path) = file.path() else {
                        return;
                    };
                    let Ok(uri) = url::Url::from_file_path(&path) else {
                        return;
                    };
                    let op = webkit6::PrintOperation::new(&wv_save);
                    let print_settings = gtk4::PrintSettings::new();
                    print_settings.set_printer(&print_to_file_printer_name());
                    print_settings.set("output-uri", Some(uri.as_str()));
                    print_settings.set("output-file-format", Some("pdf"));
                    op.set_print_settings(&print_settings);
                    op.connect_failed(|_, err| {
                        eprintln!("Не удалось экспортировать PDF: {}", err);
                    });
                    op.print();
                },
            );
        })
    };
    let add_to_dock_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let uri = wv.uri().map(|u| u.to_string()).unwrap_or_default();
            let valid_url = url::Url::parse(&uri)
                .ok()
                .map(|parsed| matches!(parsed.scheme(), "http" | "https"))
                .unwrap_or(false);
            if !valid_url {
                let dialog = MessageDialog::new(
                    Some(&win),
                    DialogFlags::MODAL,
                    MessageType::Info,
                    ButtonsType::Ok,
                    tr(
                        "Откройте веб-страницу, чтобы добавить её на панель.",
                        "Open a web page to add it to the Dock.",
                    ),
                );
                dialog.connect_response(|dialog, _| dialog.close());
                dialog.present();
                return;
            }
            let host =
                site_host_from_uri(&uri).unwrap_or_else(|| tr("Сайт", "Site").to_string());
            let default_name = wv
                .title()
                .map(|title| title.to_string())
                .filter(|title| !title.trim().is_empty())
                .unwrap_or_else(|| host.clone());

            let dialog = Window::builder()
                .title(tr("Добавить на панель", "Add to Dock"))
                .modal(true)
                .default_width(380)
                .build();
            dialog.set_transient_for(Some(&win));

            let content = GtkBox::new(Orientation::Vertical, 10);
            content.set_margin_top(18);
            content.set_margin_bottom(18);
            content.set_margin_start(18);
            content.set_margin_end(18);

            let heading = Label::new(Some(tr(
                "Добавить сайт на панель",
                "Add Website to Dock",
            )));
            heading.add_css_class("title-4");
            heading.set_xalign(0.0);
            content.append(&heading);

            let hint = Label::new(Some(&host));
            hint.add_css_class("dim-label");
            hint.set_xalign(0.0);
            content.append(&hint);

            let entry = Entry::new();
            entry.set_text(&default_name);
            entry.set_hexpand(true);
            content.append(&entry);

            let buttons = GtkBox::new(Orientation::Horizontal, 8);
            buttons.set_halign(Align::End);
            let cancel_button = Button::with_label(tr("Отмена", "Cancel"));
            let add_button = Button::with_label(tr("Добавить", "Add"));
            add_button.add_css_class("suggested-action");
            buttons.append(&cancel_button);
            buttons.append(&add_button);
            content.append(&buttons);
            dialog.set_child(Some(&content));

            {
                let d = dialog.clone();
                cancel_button.connect_clicked(move |_| d.close());
            }
            {
                let d = dialog.clone();
                let entry_for_add = entry.clone();
                let url_for_add = uri.clone();
                let parent_for_add = win.clone();
                add_button.connect_clicked(move |_| {
                    let name = entry_for_add.text().to_string();
                    match write_dock_shortcut(&url_for_add, &name) {
                        Ok((_project_path, installed_path)) => {
                            d.close();
                            let message = format!(
                                "{}: {}",
                                tr("Сайт добавлен на панель", "Website added to Dock"),
                                installed_path.display()
                            );
                            let info = MessageDialog::new(
                                Some(&parent_for_add),
                                DialogFlags::MODAL,
                                MessageType::Info,
                                ButtonsType::Ok,
                                message.as_str(),
                            );
                            info.set_title(Some(tr("Добавлено на панель", "Added to Dock")));
                            info.connect_response(|dlg, _| dlg.close());
                            info.present();
                        }
                        Err(err) => {
                            let message = format!(
                                "{}: {}",
                                tr("Не удалось добавить на панель", "Could not add to Dock"),
                                err
                            );
                            let error = MessageDialog::new(
                                Some(&d),
                                DialogFlags::MODAL,
                                MessageType::Error,
                                ButtonsType::Ok,
                                message.as_str(),
                            );
                            error.connect_response(|dlg, _| dlg.close());
                            error.present();
                        }
                    }
                });
            }
            {
                let add_click = add_button.clone();
                entry.connect_activate(move |_| add_click.emit_clicked());
            }

            dialog.present();
            entry.grab_focus();
        })
    };
    let import_browsing_data_action: MenuAction = {
        let b = bookmarks_import_button.clone();
        Rc::new(move || b.emit_clicked())
    };
    let export_browsing_data_action: MenuAction = {
        let win = window.clone();
        let bm = bookmarks.clone();
        Rc::new(move || {
            let dialog = FileDialog::new();
            dialog.set_title(tr("Экспорт данных просмотра", "Export Browsing Data"));
            dialog.set_modal(true);
            dialog.set_initial_name(Some("serengeti-browsing-data.html"));
            let bm_save = bm.clone();
            let win_parent = win.clone();
            dialog.save(
                Some(&win_parent),
                None::<&gio::Cancellable>,
                move |result| {
                    let Ok(file) = result else {
                        return;
                    };
                    let Some(path) = file.path() else {
                        return;
                    };
                    if let Err(err) = std::fs::write(&path, bm_save.export_html()) {
                        eprintln!("Не удалось экспортировать данные просмотра: {}", err);
                    }
                },
            );
        })
    };
    let print_action: MenuAction = {
        let nb = notebook.clone();
        let win = window.clone();
        Rc::new(move || {
            let Some(wv) = get_current_webview(&nb) else {
                return;
            };
            let op = webkit6::PrintOperation::new(&wv);
            let response = op.run_dialog(Some(&win));
            if response == webkit6::PrintOperationResponse::Print {
                op.print();
            }
        })
    };

    let _ = add_menubar_menu(
        &menubar,
        &menubar_open_state,
        tr("Файл", "File"),
        false,
        vec![
            (
                tr("Новое окно", "New Window"),
                Some(new_window_action.clone()),
            ),
            (
                tr("Новое приватное окно", "New Private Window"),
                Some(private_action.clone()),
            ),
            (
                tr("Новая вкладка", "New Tab"),
                Some(new_tab_action.clone()),
            ),
            (
                tr("Новая пустая группа вкладок", "New Empty Tab Group"),
                Some(new_empty_group_action.clone()),
            ),
            (
                tr(
                    "Новая группа вкладок с этой вкладкой",
                    "New Tab Group with This Tab",
                ),
                Some(new_group_with_tab_action.clone()),
            ),
            (
                tr("Открыть файл…", "Open File…"),
                Some(open_file_action.clone()),
            ),
            (
                tr("Открыть адрес…", "Open Location…"),
                Some(open_location_action.clone()),
            ),
            ("-", None),
            (
                tr("Закрыть окно", "Close Window"),
                Some(close_window_action.clone()),
            ),
            (
                tr("Закрыть все окна", "Close All Windows"),
                Some(close_all_windows_action.clone()),
            ),
            (
                tr("Закрыть вкладку", "Close Tab"),
                Some(close_tab_action.clone()),
            ),
            (
                tr("Удалить группу вкладок", "Delete Tab Group"),
                Some(delete_tab_group_action.clone()),
            ),
            (
                tr("Сохранить как…", "Save As…"),
                Some(save_as_action.clone()),
            ),
            ("-", None),
            (
                tr("Поделиться…", "Share…"),
                Some(share_action.clone()),
            ),
            (
                tr("Экспортировать как PDF…", "Export as PDF…"),
                Some(export_pdf_action.clone()),
            ),
            (
                tr("Добавить на панель…", "Add to Dock…"),
                Some(add_to_dock_action.clone()),
            ),
            ("-", None),
            (
                tr(
                    "Импорт данных просмотра из файла или папки…",
                    "Import Browsing Data from File or Folder…",
                ),
                Some(import_browsing_data_action.clone()),
            ),
            (
                tr(
                    "Экспорт данных просмотра в файл…",
                    "Export Browsing Data to File…",
                ),
                Some(export_browsing_data_action.clone()),
            ),
            ("-", None),
            (tr("Печать…", "Print…"), Some(print_action.clone())),
        ],
    );
    let _ = add_menubar_menu_items(
        &menubar,
        &menubar_open_state,
        tr("Правка", "Edit"),
        false,
        vec![
            menu_item(
                tr("Отменить", "Undo"),
                Some(undo_action.clone()),
                Some("⌘Z"),
                false,
            ),
            menu_item(
                tr("Повторить", "Redo"),
                Some(redo_action.clone()),
                Some("⇧⌘Z"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Вырезать", "Cut"),
                Some(cut_action.clone()),
                Some("⌘X"),
                false,
            ),
            menu_item(
                tr("Копировать", "Copy"),
                Some(copy_action.clone()),
                Some("⌘C"),
                false,
            ),
            menu_item(
                tr("Вставить", "Paste"),
                Some(paste_action.clone()),
                Some("⌘V"),
                false,
            ),
            menu_item(
                tr("Вставить и сопоставить стиль", "Paste and Match Style"),
                Some(paste_and_match_style_action.clone()),
                Some("⌥⇧⌘V"),
                false,
            ),
            menu_item(
                tr("Удалить", "Delete"),
                Some(delete_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Выделить всё", "Select All"),
                Some(select_all_action.clone()),
                Some("⌘A"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Автозаполнение формы", "AutoFill Form"),
                Some(autofill_form_action.clone()),
                Some("⇧⌘A"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Найти", "Find"),
                Some(page_search_action.clone()),
                None,
                true,
            ),
            menu_submenu(
                tr("Проверка орфографии и грамматики", "Spelling and Grammar"),
                spell_submenu_items.clone(),
            ),
            menu_submenu(
                tr("Замены", "Substitutions"),
                substitutions_submenu_items.clone(),
            ),
            menu_submenu(
                tr("Преобразования", "Transformations"),
                transform_submenu_items.clone(),
            ),
            menu_separator(),
            menu_submenu(
                tr("Автозаполнение", "AutoFill"),
                autofill_submenu_items.clone(),
            ),
            menu_item(
                tr("Эмодзи и символы", "Emoji & Symbols"),
                Some(emoji_action.clone()),
                Some("fn E"),
                false,
            ),
        ],
    );
    let _ = add_menubar_menu_items(
        &menubar,
        &menubar_open_state,
        tr("Вид", "View"),
        false,
        vec![
            menu_checked(
                tr(
                    "Всегда показывать панель инструментов в полноэкранном режиме",
                    "Always Show Toolbar in Full Screen",
                ),
                fullscreen_toolbar_checked.clone(),
                Some(fullscreen_toolbar_toggle.clone()),
            ),
            menu_item(
                tr("Настроить панель инструментов…", "Customize Toolbar…"),
                Some(customize_toolbar_action.clone()),
                None,
                false,
            ),
            menu_separator(),
            menu_checked(
                tr("Всегда показывать панель вкладок", "Always Show Tab Bar"),
                tab_bar_checked.clone(),
                Some(tab_bar_toggle.clone()),
            ),
            menu_checked_with_shortcut(
                tr("Показывать панель избранного", "Show Favorites Bar"),
                favorites_bar_checked.clone(),
                Some(favorites_bar_toggle.clone()),
                "⇧⌘B",
            ),
            menu_checked_with_shortcut(
                tr("Показывать строку состояния", "Show Status Bar"),
                status_bar_checked.clone(),
                Some(status_bar_toggle.clone()),
                "⌘/",
            ),
            menu_separator(),
            menu_checked_with_shortcut(
                tr("Показать боковую панель", "Show Sidebar"),
                sidebar_checked.clone(),
                Some(sidebar_action.clone()),
                "⇧⌘L",
            ),
            menu_checked_with_shortcut(
                tr("Показать боковую панель закладок", "Show Bookmarks Sidebar"),
                bookmarks_sidebar_checked.clone(),
                Some(bookmarks_sidebar_action.clone()),
                "⌃⌘1",
            ),
            menu_checked_with_shortcut(
                tr(
                    "Показать боковую панель списка для чтения",
                    "Show Reading List Sidebar",
                ),
                reading_list_sidebar_checked.clone(),
                Some(reading_list_sidebar_action.clone()),
                "⌃⌘2",
            ),
            menu_separator(),
            menu_checked_with_shortcut(
                tr("Показать режим чтения", "Show Reader"),
                reader_mode_checked.clone(),
                Some(reader_action.clone()),
                "⇧⌘R",
            ),
            menu_checked_with_shortcut(
                tr("Показать обзор вкладок", "Show Tab Overview"),
                tab_overview_checked.clone(),
                Some(tab_overview_action.clone()),
                "⇧⌘\\",
            ),
            menu_checked_with_shortcut(
                tr("Показать загрузки", "Show Downloads"),
                downloads_checked.clone(),
                Some(open_downloads_action.clone()),
                "⌥⌘L",
            ),
            menu_separator(),
            menu_item(
                tr("Остановить", "Stop"),
                Some(stop_action.clone()),
                Some("⌘."),
                false,
            ),
            menu_item(
                tr("Обновить страницу", "Reload Page"),
                Some(reload_action.clone()),
                Some("⌘R"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Фактический размер", "Actual Size"),
                Some(zoom_reset_action.clone()),
                Some("⌘0"),
                false,
            ),
            menu_item(
                tr("Увеличить", "Zoom In"),
                Some(zoom_in_action.clone()),
                Some("⌘+"),
                false,
            ),
            menu_item(
                tr("Уменьшить", "Zoom Out"),
                Some(zoom_out_action.clone()),
                Some("⌘-"),
                false,
            ),
            menu_separator(),
            menu_submenu(
                tr("Кодировка текста", "Text Encoding"),
                encoding_submenu_items.clone(),
            ),
            menu_separator(),
            menu_item(
                tr("Во весь экран", "Enter Full Screen"),
                Some(fullscreen_action.clone()),
                Some("fn F"),
                false,
            ),
        ],
    );
    let _ = add_menubar_menu_items(
        &menubar,
        &menubar_open_state,
        tr("История", "History"),
        false,
        vec![
            menu_item(
                tr("Показать всю историю", "Show All History"),
                Some(open_history_action.clone()),
                Some("⌘Y"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Назад", "Back"),
                Some(back_action.clone()),
                Some("⌘["),
                false,
            ),
            menu_item(
                tr("Вперёд", "Forward"),
                Some(forward_action.clone()),
                Some("⌘]"),
                false,
            ),
            menu_item(
                tr("Домой", "Home"),
                Some(home_action.clone()),
                Some("⇧⌘H"),
                false,
            ),
            menu_item(
                tr("Вернуться к результатам поиска", "Return to Search Results"),
                None,
                Some("⌥⌘S"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Недавно закрытые", "Recently Closed"),
                None,
                None,
                true,
            ),
            menu_item(
                tr(
                    "Открыть последнюю закрытую вкладку или окно",
                    "Reopen Last Closed Window or Tab",
                ),
                None,
                Some("⇧⌘T"),
                false,
            ),
            menu_item(
                tr(
                    "Открыть все окна из прошлого сеанса",
                    "Reopen All Windows from Last Session",
                ),
                None,
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Очистить историю…", "Clear History…"),
                Some(clear_history_action.clone()),
                None,
                false,
            ),
        ],
    );
    let _ = add_menubar_menu_items(
        &menubar,
        &menubar_open_state,
        tr("Закладки", "Bookmarks"),
        false,
        vec![
            menu_item(
                tr("Показать стартовую страницу", "Show Start Page"),
                Some(show_start_page_action.clone()),
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Показать закладки", "Show Bookmarks"),
                Some(open_bookmarks_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Редактировать закладки", "Edit Bookmarks"),
                Some(open_bookmarks_action.clone()),
                Some("⌥⌘B"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Добавить закладку…", "Add Bookmark…"),
                Some(bookmark_action.clone()),
                Some("⌘D"),
                false,
            ),
            menu_item(
                tr(
                    "Добавить закладки для открытых вкладок…",
                    "Add Bookmarks for Open Tabs…",
                ),
                None,
                None,
                false,
            ),
            menu_item(
                tr("Добавить папку закладок", "Add Bookmark Folder"),
                Some(placeholder_action.clone()),
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Добавить в список для чтения", "Add to Reading List"),
                Some(reading_list_action.clone()),
                Some("⇧⌘D"),
                false,
            ),
            menu_item(
                tr(
                    "Добавить открытые вкладки в список для чтения",
                    "Add Open Tabs to Reading List",
                ),
                None,
                None,
                false,
            ),
            menu_item(
                tr(
                    "Выбрать предыдущий пункт списка для чтения",
                    "Select Previous Item in Reading List",
                ),
                None,
                None,
                false,
            ),
            menu_item(
                tr(
                    "Выбрать следующий пункт списка для чтения",
                    "Select Next Item in Reading List",
                ),
                None,
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("☆ Избранное", "☆ Favorites"),
                Some(placeholder_action.clone()),
                None,
                true,
            ),
            menu_item(
                tr("▣ Избранное группы вкладок", "▣ Tab Group Favorites"),
                Some(placeholder_action.clone()),
                None,
                true,
            ),
        ],
    );
    let _ = add_menubar_menu_items(
        &menubar,
        &menubar_open_state,
        tr("Разработка", "Develop"),
        false,
        vec![
            menu_submenu(
                tr("Открыть страницу в…", "Open Page With"),
                open_page_with_items.clone(),
            ),
            menu_submenu(
                tr("Пользовательский агент", "User Agent"),
                user_agent_items.clone(),
            ),
            menu_separator(),
            menu_submenu(
                tr("Сервис-воркеры", "Service Workers"),
                service_workers_items.clone(),
            ),
            menu_item(
                tr("Режим адаптивной вёрстки", "Enter Responsive Design Mode"),
                Some(responsive_action.clone()),
                Some("⌃⌘R"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Показать веб-инспектор", "Show Web Inspector"),
                Some(inspector_action.clone()),
                Some("⌥⌘I"),
                false,
            ),
            menu_item(
                tr("Показать консоль JavaScript", "Show JavaScript Console"),
                Some(inspector_action.clone()),
                Some("⌥⌘C"),
                false,
            ),
            menu_item(
                tr("Показать исходный код страницы", "Show Page Source"),
                Some(page_source_action.clone()),
                Some("⌥⌘U"),
                false,
            ),
            menu_item(
                tr("Показать ресурсы страницы", "Show Page Resources"),
                Some(page_resources_action.clone()),
                Some("⌥⌘A"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Выбрать элемент на странице", "Start Element Selection"),
                Some(element_selection_action.clone()),
                Some("⇧⌘C"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Очистить кэш", "Empty Caches"),
                Some(empty_caches_action.clone()),
                Some("⌥⌘E"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Настройки разработчика…", "Developer Settings…"),
                Some(developer_settings_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Экспериментальные функции…", "Feature Flags…"),
                Some(feature_flags_action.clone()),
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Сведения о сайте", "Site Information"),
                Some(security_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Обзор вкладок", "Show All Tabs"),
                Some(tab_overview_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Группы вкладок", "Tab Groups"),
                Some(groups_action.clone()),
                None,
                false,
            ),
        ],
    );
    let _ = add_menubar_menu_items(
        &menubar,
        &menubar_open_state,
        tr("Окно", "Window"),
        false,
        vec![
            menu_item(
                tr("Свернуть", "Minimize"),
                Some(hide_action.clone()),
                Some("⌘M"),
                false,
            ),
            menu_item(
                tr("Масштабировать", "Zoom"),
                Some(zoom_window_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Заполнить", "Fill"),
                Some(placeholder_action.clone()),
                Some("⌃⌘F"),
                false,
            ),
            menu_item(
                tr("По центру", "Center"),
                Some(placeholder_action.clone()),
                Some("⌃⌘C"),
                false,
            ),
            menu_separator(),
            menu_item(
                tr(
                    "Переместить и изменить размер",
                    "Move & Resize",
                ),
                Some(placeholder_action.clone()),
                None,
                true,
            ),
            menu_item(
                tr("Плитка на весь экран", "Full Screen Tile"),
                Some(placeholder_action.clone()),
                None,
                true,
            ),
            menu_item(
                tr("Убрать окно из набора", "Remove Window from Set"),
                None,
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Упорядочить вкладки по", "Arrange Tabs By"),
                Some(placeholder_action.clone()),
                None,
                true,
            ),
            menu_item(
                tr("Показать предыдущую вкладку", "Show Previous Tab"),
                None,
                Some("⌃⇧⇥"),
                false,
            ),
            menu_item(
                tr("Показать следующую вкладку", "Show Next Tab"),
                None,
                Some("⌃⇥"),
                false,
            ),
            menu_item(
                tr(
                    "Перейти к предыдущей группе вкладок",
                    "Go to Previous Tab Group",
                ),
                None,
                Some("⇧⌘["),
                false,
            ),
            menu_item(
                tr(
                    "Перейти к следующей группе вкладок",
                    "Go to Next Tab Group",
                ),
                None,
                Some("⇧⌘]"),
                false,
            ),
            menu_item(
                tr("Закрепить вкладку", "Pin Tab"),
                Some(placeholder_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Дублировать вкладку", "Duplicate Tab"),
                Some(placeholder_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr(
                    "Переместить вкладку в новое окно",
                    "Move Tab to New Window",
                ),
                None,
                None,
                false,
            ),
            menu_item(
                tr("Объединить все окна", "Merge All Windows"),
                None,
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Выключить звук этой вкладки", "Mute This Tab"),
                Some(placeholder_action.clone()),
                None,
                false,
            ),
            menu_item(
                tr("Выключить звук других вкладок", "Mute Other Tabs"),
                None,
                None,
                false,
            ),
            menu_separator(),
            menu_item(
                tr("Вывести все на передний план", "Bring All to Front"),
                Some(bring_all_to_front_action.clone()),
                None,
                false,
            ),
        ],
    );
    let _ = add_menubar_menu(
        &menubar,
        &menubar_open_state,
        tr("Справка", "Help"),
        false,
        vec![
            (tr("Поиск", "Search"), Some(page_search_action.clone())),
            (tr("О браузере", "About Serengeti"), Some(open_about.clone())),
        ],
    );
    let header_bar = HeaderBar::new();
    header_bar.add_css_class("serengeti-menubar");
    header_bar.set_show_title_buttons(true);
    header_bar.set_decoration_layout(Some(":minimize,maximize,close"));
    let title_spacer = GtkBox::new(Orientation::Horizontal, 0);
    title_spacer.set_hexpand(true);
    header_bar.set_title_widget(Some(&title_spacer));
    header_bar.pack_start(&menubar);
    window.set_titlebar(Some(&header_bar));
}

pub(crate) fn build_window_with_url(
    app: &Application,
    private: bool,
    start_url: Option<String>,
    session_state: Option<glib::Bytes>,
) {
    let WindowShell { window, history, bookmarks, reading_list, settings, downloads, session_opt, suppress_suggestions, root, favorites_content, groups_button, sidebar_button, back_button, forward_button, url_entry, security_button, spinner, reload_button, reader_button, bookmark_button, reading_list_button, go_button, page_search_button, downloads_button, settings_button, private_button, share_button, new_tab_button, tab_overview_button, bookmarks_search, bookmarks_header, bookmarks_import_button, bookmarks_import_label, bookmarks_manager_button, history_nav_button, bookmarks_list, reading_list_header, reading_list_box, sidebar_revealer, sidebar_mode, notebook, search_bar, status_label } = build_window_shell(app, private);

    let page_search_entry = Entry::new();
    page_search_entry.set_placeholder_text(Some(tr("Найти на странице…", "Find on page…")));
    page_search_entry.set_hexpand(true);
    search_bar.append(&page_search_entry);

    let search_close_button = Button::with_label("×");
    search_close_button.add_css_class("flat");
    search_bar.append(&search_close_button);

    let notebook_search = notebook.clone();
    page_search_entry.connect_changed(move |entry| {
        if let Some(wv) = get_current_webview(&notebook_search) {
            if let Some(fc) = wv.find_controller() {
                let text = entry.text().to_string();
                if text.is_empty() {
                    fc.search_finish();
                } else {
                    let options = (FindOptions::CASE_INSENSITIVE | FindOptions::WRAP_AROUND).bits();
                    fc.search(&text, options, 0);
                }
            }
        }
    });

    let search_entry_key = EventControllerKey::new();
    let search_bar_for_key = search_bar.clone();
    let notebook_for_key = notebook.clone();
    search_entry_key.connect_key_pressed(move |_ctrl, keyval, _keycode, state| {
        if keyval == Key::Return || keyval == Key::KP_Enter {
            if let Some(wv) = get_current_webview(&notebook_for_key) {
                if let Some(fc) = wv.find_controller() {
                    if state.contains(gdk::ModifierType::SHIFT_MASK) {
                        fc.search_previous();
                    } else {
                        fc.search_next();
                    }
                }
            }
            return glib::Propagation::Stop;
        }
        if keyval == Key::Escape {
            search_bar_for_key.set_visible(false);
            if let Some(wv) = get_current_webview(&notebook_for_key) {
                if let Some(fc) = wv.find_controller() {
                    fc.search_finish();
                }
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    page_search_entry.add_controller(search_entry_key);

    let search_bar_for_close = search_bar.clone();
    let notebook_for_close = notebook.clone();
    search_close_button.connect_clicked(move |_| {
        search_bar_for_close.set_visible(false);
        if let Some(wv) = get_current_webview(&notebook_for_close) {
            if let Some(fc) = wv.find_controller() {
                fc.search_finish();
            }
        }
    });

    let search_bar_for_button = search_bar.clone();
    let page_search_entry_for_button = page_search_entry.clone();
    page_search_button.connect_clicked(move |_| {
        search_bar_for_button.set_visible(true);
        page_search_entry_for_button.grab_focus();
        page_search_entry_for_button.select_region(0, -1);
    });

    // --- Подключаем сигнал начала загрузки ---
    let session_for_downloads = match session_opt.as_ref() {
        Some(s) => s.clone(),
        None => default_network_session(),
    };
    let downloads_signal = downloads.clone();
    let window_for_downloads = window.clone();
    let settings_for_downloads = settings.clone();
    let app_for_downloads = app.clone();
    session_for_downloads.connect_download_started(move |_session, download| {
        let downloads_signal = downloads_signal.clone();
        let window_for_downloads = window_for_downloads.clone();
        let settings_for_downloads = settings_for_downloads.clone();
        let app_for_downloads = app_for_downloads.clone();
        download.connect_decide_destination(move |download, suggested_filename| {
            let filename = suggested_filename.to_string();
            let download_save = download.clone();
            let downloads_save = downloads_signal.clone();
            let settings_save = settings_for_downloads.clone();
            let app_save = app_for_downloads.clone();
            if is_risky_download(&filename) {
                let prompt = format!(
                    "{} «{}»?",
                    tr(
                        "Файл может быть опасен. Всё равно сохранить",
                        "This file may be dangerous. Save anyway"
                    ),
                    filename
                );
                let warning = MessageDialog::new(
                    Some(&window_for_downloads),
                    DialogFlags::MODAL,
                    MessageType::Warning,
                    ButtonsType::YesNo,
                    prompt.as_str(),
                );
                warning.set_title(Some(tr("Опасная загрузка", "Dangerous Download")));
                let window_save = window_for_downloads.clone();
                warning.connect_response(move |dialog, response| {
                    if response == ResponseType::Yes {
                        start_download_save(
                            download_save.clone(),
                            filename.clone(),
                            window_save.clone(),
                            downloads_save.clone(),
                            settings_save.clone(),
                            app_save.clone(),
                        );
                    } else {
                        download_save.cancel();
                    }
                    dialog.close();
                });
                warning.present();
            } else {
                start_download_save(
                    download_save,
                    filename,
                    window_for_downloads.clone(),
                    downloads_save,
                    settings_save,
                    app_save,
                );
            }

            // TRUE — обрабатываем асинхронно: WebKit ждёт set_destination() или cancel().
            true
        });
    });

    // create_tab_fn
    let create_tab_fn: Rc<dyn Fn(&str)> = {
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
        Rc::new(move |url: &str| {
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
                private,
                ss.clone(),
                url,
                None,
            );
        })
    };

    // Открытие вкладки «Настройки» (повторный вызов переключает на уже открытую).
    let open_settings_tab: Rc<dyn Fn()> = {
        let nb = notebook.clone();
        let ctf = create_tab_fn.clone();
        let st = settings.clone();
        Rc::new(move || {
            let settings_uri = settings_page_uri();
            for i in 0..nb.n_pages() {
                if let Some(page) = nb.nth_page(Some(i)) {
                    if let Some(wv) = page.downcast_ref::<WebView>() {
                        if wv.uri().map(|u| is_settings_page(&u)).unwrap_or(false) {
                            nb.set_current_page(Some(i));
                            write_settings_page(&st);
                            wv.reload();
                            return;
                        }
                    }
                }
            }
            write_settings_page(&st);
            ctf(settings_uri);
        })
    };

    // Открытие вкладки «Загрузки» (повторный вызов переключает на уже открытую).
    let open_downloads_tab: Rc<dyn Fn()> = {
        let nb = notebook.clone();
        let ctf = create_tab_fn.clone();
        let st = settings.clone();
        let dl = downloads.clone();
        Rc::new(move || {
            let downloads_uri = downloads_page_uri();
            for i in 0..nb.n_pages() {
                if let Some(page) = nb.nth_page(Some(i)) {
                    if let Some(wv) = page.downcast_ref::<WebView>() {
                        if wv.uri().map(|u| is_downloads_page(&u)).unwrap_or(false) {
                            nb.set_current_page(Some(i));
                            write_downloads_page(&st, &dl.borrow());
                            wv.reload();
                            return;
                        }
                    }
                }
            }
            write_downloads_page(&st, &dl.borrow());
            ctf(downloads_uri);
        })
    };

    // Открытие вкладки «Закладки» (менеджер закладок).
    let open_bookmarks_tab: Rc<dyn Fn()> = {
        let nb = notebook.clone();
        let ctf = create_tab_fn.clone();
        let st = settings.clone();
        let bm = bookmarks.clone();
        Rc::new(move || {
            let bookmarks_uri = bookmarks_page_uri();
            for i in 0..nb.n_pages() {
                if let Some(page) = nb.nth_page(Some(i)) {
                    if let Some(wv) = page.downcast_ref::<WebView>() {
                        if wv.uri().map(|u| is_bookmarks_page(&u)).unwrap_or(false) {
                            nb.set_current_page(Some(i));
                            write_bookmarks_page(&st, &bm);
                            wv.reload();
                            return;
                        }
                    }
                }
            }
            write_bookmarks_page(&st, &bm);
            ctf(bookmarks_uri);
        })
    };

    // Открытие вкладки «История».
    let open_history_tab: Rc<dyn Fn()> = {
        let nb = notebook.clone();
        let ctf = create_tab_fn.clone();
        let st = settings.clone();
        let hist = history.clone();
        Rc::new(move || {
            let history_uri = history_page_uri();
            for i in 0..nb.n_pages() {
                if let Some(page) = nb.nth_page(Some(i)) {
                    if let Some(wv) = page.downcast_ref::<WebView>() {
                        if wv.uri().map(|u| is_history_page(&u)).unwrap_or(false) {
                            nb.set_current_page(Some(i));
                            write_history_page(&st, &hist);
                            wv.reload();
                            return;
                        }
                    }
                }
            }
            write_history_page(&st, &hist);
            ctf(history_uri);
        })
    };

    let open_downloads_for_button = open_downloads_tab.clone();
    downloads_button.connect_clicked(move |_| {
        open_downloads_for_button();
    });
    {
        let open_bookmarks_for_button = open_bookmarks_tab.clone();
        bookmarks_manager_button.connect_clicked(move |_| {
            open_bookmarks_for_button();
        });
        let open_history_for_button = open_history_tab.clone();
        history_nav_button.connect_clicked(move |_| {
            open_history_for_button();
        });
    }

    // --- Группы вкладок (Start Page / New Empty Tab Group) ---
    let tab_groups: Rc<RefCell<HashMap<String, Vec<(gtk4::Widget, gtk4::Widget)>>>> =
        Rc::new(RefCell::new(HashMap::new()));
    let active_tab_group: Rc<RefCell<String>> = Rc::new(RefCell::new("Start Page".to_string()));
    let switch_tab_group: Rc<dyn Fn(&str)> = {
        let nb = notebook.clone();
        let groups = tab_groups.clone();
        let active = active_tab_group.clone();
        let ctf = create_tab_fn.clone();
        let settings_switch = settings.clone();
        Rc::new(move |target: &str| {
            let current = active.borrow().clone();
            if current == target {
                return;
            }
            let mut saved = Vec::new();
            let n = nb.n_pages();
            for _ in 0..n {
                if let Some(page) = nb.nth_page(Some(0)) {
                    let label = nb.tab_label(&page);
                    nb.remove_page(Some(0));
                    if let Some(label) = label {
                        saved.push((page, label));
                    }
                }
            }
            refresh_tab_bar_visibility(&nb);
            groups.borrow_mut().insert(current, saved);
            *active.borrow_mut() = target.to_string();

            let mut restore = groups.borrow_mut().remove(target).unwrap_or_default();
            if restore.is_empty() {
                let url = initial_tab_url(settings_switch.as_ref());
                ctf(&url);
            } else {
                for (page, label) in restore.drain(..) {
                    nb.append_page(&page, Some(&label));
                    nb.set_tab_reorderable(&page, true);
                }
                nb.set_current_page(Some(0));
                refresh_tab_bar_visibility(&nb);
            }
        })
    };

    let (groups_popover, groups_overlay, groups_picture) =
        create_frosted_popover(&groups_button, "tab-groups-menu");
    let groups_box = GtkBox::new(Orientation::Vertical, 2);
    groups_box.add_css_class("tab-groups-box");
    groups_box.set_halign(Align::Fill);
    groups_box.set_valign(Align::Fill);
    groups_overlay.add_overlay(&groups_box);

    let build_group_row = |title: &str, icon_text: &str, new_icon: bool| -> (Button, Label, Label) {
        let button = Button::new();
        button.add_css_class("tab-group-item");
        button.set_halign(Align::Fill);
        let row = GtkBox::new(Orientation::Horizontal, 10);
        let icon = Label::new(Some(icon_text));
        icon.add_css_class("tab-group-icon");
        if new_icon {
            icon.add_css_class("tab-group-new-icon");
        }
        row.append(&icon);
        let label = Label::new(Some(title));
        label.set_xalign(0.0);
        label.set_hexpand(true);
        row.append(&label);
        let check = Label::new(Some("✓"));
        check.add_css_class("tab-group-check");
        row.append(&check);
        button.set_child(Some(&row));
        (button, check, label)
    };

    let (row_start, check_start, label_start) =
        build_group_row(tr("Стартовая страница", "Start Page"), "▦", false);
    let (row_new, check_new, label_new) = build_group_row(
        tr("Новая пустая группа вкладок", "New Empty Tab Group"),
        "＋",
        true,
    );
    groups_box.append(&row_start);
    groups_box.append(&row_new);

    let group_checks: Rc<RefCell<HashMap<String, Label>>> =
        Rc::new(RefCell::new(HashMap::new()));
    let group_rows: Rc<RefCell<HashMap<String, Button>>> =
        Rc::new(RefCell::new(HashMap::new()));
    group_checks
        .borrow_mut()
        .insert("Start Page".to_string(), check_start.clone());
    group_checks
        .borrow_mut()
        .insert("New Empty Tab Group".to_string(), check_new.clone());

    let update_group_checks: Rc<dyn Fn()> = {
        let active = active_tab_group.clone();
        let checks = group_checks.clone();
        Rc::new(move || {
            let current = active.borrow().clone();
            for (name, check) in checks.borrow().iter() {
                check.set_visible(*name == current);
            }
        })
    };
    update_group_checks();

    {
        let pop = groups_popover.clone();
        let sw = switch_tab_group.clone();
        let upd = update_group_checks.clone();
        row_start.connect_clicked(move |_| {
            pop.popdown();
            sw("Start Page");
            upd();
        });
    }
    {
        let pop = groups_popover.clone();
        let sw = switch_tab_group.clone();
        let upd = update_group_checks.clone();
        row_new.connect_clicked(move |_| {
            pop.popdown();
            sw("New Empty Tab Group");
            upd();
        });
    }
    {
        let pop = groups_popover.clone();
        let upd = update_group_checks.clone();
        let box_ref = groups_box.clone();
        let pic_ref = groups_picture.clone();
        let win_ref = window.clone().upcast::<Window>();
        groups_button.connect_clicked(move |_| {
            upd();
            show_frosted_context_menu(&pop, &box_ref, &pic_ref, &win_ref, None);
        });
    }

    // Общая ячейка для функции обновления боковой панели (определяется ниже).
    let refresh_fn_holder: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    attach_share_button(
        notebook.clone(),
        share_button.clone(),
        window.clone(),
        bookmarks.clone(),
        reading_list.clone(),
        bookmark_button.clone(),
        reading_list_button.clone(),
        open_settings_tab.clone(),
        refresh_fn_holder.clone(),
    );

    // Поповер обзора вкладок: сетка миниатюр в стиле Safari.
    let tab_overview_open = Rc::new(Cell::new(false));
    attach_tab_overview_button(
        notebook.clone(),
        tab_overview_button.clone(),
        window.clone(),
        settings.clone(),
        private,
        tab_overview_open.clone(),
    );

    // refresh_fn
    let refresh_fn: Rc<dyn Fn()> = {
        let bl = bookmarks_list.clone();
        let rl = reading_list_box.clone();
        let bs = bookmarks_search.clone();
        let b = bookmarks.clone();
        let r = reading_list.clone();
        let nb = notebook.clone();
        let ctf = create_tab_fn.clone();
        let holder = refresh_fn_holder.clone();
        let fav_content = favorites_content.clone();
        Rc::new(move || {
            if let Some(inner) = holder.borrow().as_ref() {
                refresh_sidebar(
                    &bl,
                    &rl,
                    &bs,
                    b.clone(),
                    r.clone(),
                    &nb,
                    ctf.clone(),
                    inner.clone(),
                );
            }
            rebuild_favorites_bar(&fav_content, &nb);
        })
    };
    *refresh_fn_holder.borrow_mut() = Some(refresh_fn.clone());

    write_bookmarks_page(&settings, &bookmarks);
    write_history_page(&settings, &history);
    refresh_fn();

    {
        let dialog_window = window.clone();
        let bookmarks_import = bookmarks.clone();
        let refresh_import = refresh_fn.clone();
        let app_import = app.clone();
        bookmarks_import_button.connect_clicked(move |_| {
            let dialog = FileDialog::new();
            dialog.set_title(tr("Импорт закладок", "Import Bookmarks"));
            dialog.set_modal(true);
            let bookmarks_dialog = bookmarks_import.clone();
            let refresh_dialog = refresh_import.clone();
            let app_dialog = app_import.clone();
            let window_dialog = dialog_window.clone();
            let dialog_parent = window_dialog.clone();
            dialog.open(
                Some(&dialog_parent),
                None::<&gio::Cancellable>,
                move |result| {
                    let Ok(file) = result else {
                        return;
                    };
                    let Some(path) = file.path() else {
                        return;
                    };
                    let html = match std::fs::read_to_string(&path) {
                        Ok(html) => html,
                        Err(_) => {
                            let error = MessageDialog::new(
                                Some(&window_dialog),
                                DialogFlags::MODAL,
                                MessageType::Error,
                                ButtonsType::Ok,
                                tr(
                                    "Не удалось прочитать HTML-файл закладок",
                                    "Could not read the bookmarks HTML file",
                                ),
                            );
                            error.set_title(Some(tr("Импорт закладок", "Import Bookmarks")));
                            error.connect_response(|dialog, _| dialog.close());
                            error.present();
                            return;
                        }
                    };
                    let imported = bookmarks_dialog.import_html(&html);
                    refresh_dialog();
                    reload_start_pages(Some(&app_dialog));
                    let message = format!(
                        "{}: {}",
                        tr("Импортировано закладок", "Bookmarks imported"),
                        imported
                    );
                    let done = MessageDialog::new(
                        Some(&window_dialog),
                        DialogFlags::MODAL,
                        MessageType::Info,
                        ButtonsType::Ok,
                        message.as_str(),
                    );
                    done.set_title(Some(tr("Импорт закладок", "Import Bookmarks")));
                    done.connect_response(|dialog, _| dialog.close());
                    done.present();
                },
            );
        });
    }

    // Popover с подсказками
    let (suggestion_popover, suggestion_overlay, suggestion_picture) =
        create_frosted_popover(&url_entry, "frosted-popover");
    suggestion_popover.set_autohide(false);
    suggestion_popover.set_size_request(560, -1);

    let suggestion_scrolled = ScrolledWindow::new();
    suggestion_scrolled.add_css_class("frosted-popover-content");
    suggestion_scrolled.set_policy(PolicyType::Never, PolicyType::Automatic);
    suggestion_scrolled.set_max_content_height(400);
    suggestion_scrolled.set_propagate_natural_height(true);
    suggestion_scrolled.set_min_content_width(500);
    suggestion_scrolled.set_hexpand(true);

    let suggestion_box = GtkBox::new(Orientation::Vertical, 0);
    suggestion_box.set_hexpand(true);
    suggestion_scrolled.set_child(Some(&suggestion_box));
    suggestion_overlay.add_overlay(&suggestion_scrolled);

    let entry_key_ctrl = EventControllerKey::new();
    let popover_for_esc = suggestion_popover.clone();
    entry_key_ctrl.connect_key_pressed(move |_ctrl, keyval, _keycode, _state| {
        if keyval == Key::Escape {
            popover_for_esc.popdown();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    url_entry.add_controller(entry_key_ctrl);

    if !private {
        let popover_changed = suggestion_popover.clone();
        let popover_pic_changed = suggestion_picture.clone();
        let popover_scrolled_changed = suggestion_scrolled.clone();
        let popover_window_changed = window.clone().upcast::<Window>();
        let box_changed = suggestion_box.clone();
        let entry_changed = url_entry.clone();
        let bookmarks_changed = bookmarks.clone();
        let history_changed = history.clone();
        let suppress_changed = suppress_suggestions.clone();
        let notebook_changed = notebook.clone();

        url_entry.connect_changed(move |entry| {
            if suppress_changed.get() {
                return;
            }
            let query = entry.text().to_string().trim().to_string();
            if query.is_empty() {
                popover_changed.popdown();
                return;
            }
            let suggestions =
                get_suggestions(&query, bookmarks_changed.as_ref(), history_changed.as_ref());
            if suggestions.is_empty() {
                popover_changed.popdown();
                return;
            }

            while let Some(child) = box_changed.first_child() {
                box_changed.remove(&child);
            }

            for (url, title) in suggestions {
                let btn = make_suggestion_button(
                    &url,
                    &title,
                    &popover_changed,
                    &entry_changed,
                    suppress_changed.clone(),
                    &notebook_changed,
                );
                box_changed.append(&btn);
            }

            show_frosted_context_menu(
                &popover_changed,
                &popover_scrolled_changed,
                &popover_pic_changed,
                &popover_window_changed,
                None,
            );
            entry_changed.grab_focus_without_selecting();
        });
    }

    let sidebar_for_toggle = sidebar_revealer.clone();
    sidebar_button.connect_clicked(move |_| {
        sidebar_for_toggle.set_reveal_child(!sidebar_for_toggle.reveals_child());
    });

    let refresh_fn_for_search = refresh_fn.clone();
    bookmarks_search.connect_changed(move |_entry| {
        refresh_fn_for_search();
    });

    // Кнопки навигации
    let notebook_back = notebook.clone();
    back_button.connect_clicked(move |_| {
        if let Some(wv) = get_current_webview(&notebook_back) {
            wv.go_back();
        }
    });

    let notebook_forward = notebook.clone();
    forward_button.connect_clicked(move |_| {
        if let Some(wv) = get_current_webview(&notebook_forward) {
            wv.go_forward();
        }
    });

    let notebook_reload = notebook.clone();
    reload_button.connect_clicked(move |_| {
        if let Some(wv) = get_current_webview(&notebook_reload) {
            wv.reload();
        }
    });

    let notebook_reader = notebook.clone();
    let settings_reader = settings.clone();
    reader_button.connect_clicked(move |_| {
        if let Some(wv) = get_current_webview(&notebook_reader) {
            toggle_reader(&wv, settings_reader.as_ref());
        }
    });

    let notebook_bm = notebook.clone();
    let bookmark_button_bm = bookmark_button.clone();
    let bookmarks_bm = bookmarks.clone();
    let refresh_fn_bm = refresh_fn.clone();
    bookmark_button.connect_clicked(move |_| {
        if let Some(wv) = get_current_webview(&notebook_bm) {
            if let Some(uri) = wv.uri() {
                let uri_string = uri.to_string();
                if is_internal_page(&uri_string) {
                    return;
                }
                if bookmarks_bm.is_bookmarked(&uri_string) {
                    bookmarks_bm.remove(&uri_string);
                } else {
                    let title_string = wv.title().map(|t| t.to_string());
                    bookmarks_bm.add(&uri_string, title_string.as_deref());
                }
                update_bookmark_button(
                    &bookmark_button_bm,
                    Some(&uri_string),
                    bookmarks_bm.as_ref(),
                );
                refresh_fn_bm();
            }
        }
    });

    let notebook_rl = notebook.clone();
    let reading_list_button_rl = reading_list_button.clone();
    let reading_list_rl = reading_list.clone();
    let refresh_fn_rl = refresh_fn.clone();
    reading_list_button.connect_clicked(move |_| {
        if let Some(wv) = get_current_webview(&notebook_rl) {
            if let Some(uri) = wv.uri() {
                let uri_string = uri.to_string();
                if is_internal_page(&uri_string) {
                    return;
                }
                if reading_list_rl.is_in_list(&uri_string) {
                    reading_list_rl.remove(&uri_string);
                } else {
                    let title_string = wv.title().map(|t| t.to_string());
                    reading_list_rl.add(&uri_string, title_string.as_deref());
                }
                update_reading_list_button(
                    &reading_list_button_rl,
                    Some(&uri_string),
                    reading_list_rl.as_ref(),
                );
                refresh_fn_rl();
            }
        }
    });

    let open_settings_for_button = open_settings_tab.clone();
    settings_button.connect_clicked(move |_| {
        open_settings_for_button();
    });

    let app_for_private = app.clone();
    private_button.connect_clicked(move |_| {
        build_window(&app_for_private, true);
    });

    let notebook_entry = notebook.clone();
    let popover_entry = suggestion_popover.clone();
    let settings_entry = settings.clone();
    url_entry.connect_activate(move |entry| {
        popover_entry.popdown();
        let engine = settings_entry.get("search_engine", "google");
        let url = url_from_input(&entry.text().to_string(), &engine);
        if url.is_empty() {
            return;
        }
        if let Some(wv) = get_current_webview(&notebook_entry) {
            wv.load_uri(&url);
        }
    });

    let notebook_go = notebook.clone();
    let entry_go = url_entry.clone();
    let popover_go = suggestion_popover.clone();
    let settings_go = settings.clone();
    go_button.connect_clicked(move |_| {
        popover_go.popdown();
        let engine = settings_go.get("search_engine", "google");
        let url = url_from_input(&entry_go.text().to_string(), &engine);
        if url.is_empty() {
            return;
        }
        if let Some(wv) = get_current_webview(&notebook_go) {
            wv.load_uri(&url);
        }
    });

    let notebook_plus = notebook.clone();
    let back_plus = back_button.clone();
    let forward_plus = forward_button.clone();
    let spinner_plus = spinner.clone();
    let url_entry_plus = url_entry.clone();
    let bookmark_button_plus = bookmark_button.clone();
    let reading_list_button_plus = reading_list_button.clone();
    let window_plus = window.clone();
    let history_plus = history.clone();
    let bookmarks_plus = bookmarks.clone();
    let reading_list_plus = reading_list.clone();
    let downloads_plus = downloads.clone();
    let settings_plus = settings.clone();
    let session_plus = session_opt.clone();
    let suppress_plus = suppress_suggestions.clone();
    new_tab_button.connect_clicked(move |_| {
        let url = initial_tab_url(settings_plus.as_ref());
        create_tab(
            &notebook_plus,
            &back_plus,
            &forward_plus,
            &spinner_plus,
            &url_entry_plus,
            &bookmark_button_plus,
            &reading_list_button_plus,
            &window_plus,
            history_plus.clone(),
            bookmarks_plus.clone(),
            reading_list_plus.clone(),
            downloads_plus.clone(),
            settings_plus.clone(),
            session_plus.clone(),
            private,
            suppress_plus.clone(),
            &url,
            None,
        );
    });

    let url_entry_switch = url_entry.clone();
    let back_switch = back_button.clone();
    let forward_switch = forward_button.clone();
    let spinner_switch = spinner.clone();
    let bookmark_button_switch = bookmark_button.clone();
    let reading_list_button_switch = reading_list_button.clone();
    let reload_button_switch = reload_button.clone();
    let bookmarks_switch = bookmarks.clone();
    let reading_list_switch = reading_list.clone();
    let suppress_switch = suppress_suggestions.clone();
    let search_bar_for_switch = search_bar.clone();
    let status_label_switch = status_label.clone();
    notebook.connect_switch_page(move |_notebook, page, _page_num| {
        search_bar_for_switch.set_visible(false);
        status_label_switch.set_text("");

        if let Some(webview) = page.downcast_ref::<WebView>() {
            let uri_opt = webview.uri().map(|s| s.to_string());
            if let Some(uri) = uri_opt.as_deref() {
                suppress_switch.set(true);
                if is_internal_page(uri) {
                    url_entry_switch.set_text("");
                } else {
                    url_entry_switch.set_text(uri);
                }
                suppress_switch.set(false);
            }
            if !private {
                update_bookmark_button(
                    &bookmark_button_switch,
                    uri_opt.as_deref(),
                    bookmarks_switch.as_ref(),
                );
                update_reading_list_button(
                    &reading_list_button_switch,
                    uri_opt.as_deref(),
                    reading_list_switch.as_ref(),
                );
            }
            update_url_reload_button(&reload_button_switch, uri_opt.as_deref());
            back_switch.set_sensitive(webview.can_go_back());
            forward_switch.set_sensitive(webview.can_go_forward());
            if webview.is_loading() {
                spinner_switch.set_visible(true);
                spinner_switch.start();
            } else {
                spinner_switch.stop();
                spinner_switch.set_visible(false);
            }
        }
    });

    // ГОРЯЧИЕ КЛАВИШИ
    let key_controller = EventControllerKey::new();
    key_controller.set_propagation_phase(PropagationPhase::Capture);

    let notebook_k = notebook.clone();
    let url_entry_k = url_entry.clone();
    let back_k = back_button.clone();
    let forward_k = forward_button.clone();
    let spinner_k = spinner.clone();
    let bookmark_button_k = bookmark_button.clone();
    let reading_list_button_k = reading_list_button.clone();
    let window_k = window.clone();
    let history_k = history.clone();
    let bookmarks_k = bookmarks.clone();
    let reading_list_k = reading_list.clone();
    let downloads_k = downloads.clone();
    let settings_k = settings.clone();
    let sidebar_k = sidebar_revealer.clone();
    let session_k = session_opt.clone();
    let app_k = app.clone();
    let suppress_k = suppress_suggestions.clone();
    let search_bar_k = search_bar.clone();
    let page_search_entry_k = page_search_entry.clone();
    let refresh_fn_k = refresh_fn.clone();
    let open_settings_tab_k = open_settings_tab.clone();
    let open_history_tab_k = open_history_tab.clone();

    key_controller.connect_key_pressed(move |_ctrl, keyval, keycode, state| {
        if !state.contains(gdk::ModifierType::CONTROL_MASK) {
            return glib::Propagation::Proceed;
        }

        let latin = latin_keyval(keycode);
        let matches_key = |target: Key| -> bool { keyval == target || latin == Some(target) };

        let t_key = Key::from_name("t").unwrap();
        let w_key = Key::from_name("w").unwrap();
        let r_key = Key::from_name("r").unwrap();
        let l_key = Key::from_name("l").unwrap();
        let h_key = Key::from_name("h").unwrap();
        let d_key = Key::from_name("d").unwrap();
        let b_key = Key::from_name("b").unwrap();
        let p_key = Key::from_name("p").unwrap();
        let f_key = Key::from_name("f").unwrap();
        let equal_key = Key::from_name("equal").unwrap();
        let plus_key = Key::from_name("plus").unwrap();
        let minus_key = Key::from_name("minus").unwrap();
        let zero_key = Key::from_name("0").unwrap();

        if matches_key(f_key) {
            search_bar_k.set_visible(true);
            page_search_entry_k.grab_focus();
            page_search_entry_k.select_region(0, -1);
            return glib::Propagation::Stop;
        }

        if matches_key(equal_key) || matches_key(plus_key) {
            if let Some(wv) = get_current_webview(&notebook_k) {
                let current = wv.zoom_level();
                wv.set_zoom_level((current * 1.1).min(5.0));
            }
            return glib::Propagation::Stop;
        }

        if matches_key(minus_key) {
            if let Some(wv) = get_current_webview(&notebook_k) {
                let current = wv.zoom_level();
                wv.set_zoom_level((current / 1.1).max(0.25));
            }
            return glib::Propagation::Stop;
        }

        if matches_key(zero_key) {
            if let Some(wv) = get_current_webview(&notebook_k) {
                wv.set_zoom_level(1.0);
            }
            return glib::Propagation::Stop;
        }

        if matches_key(Key::comma) {
            open_settings_tab_k();
            return glib::Propagation::Stop;
        }

        if matches_key(t_key) {
            let url = initial_tab_url(settings_k.as_ref());
            create_tab(
                &notebook_k,
                &back_k,
                &forward_k,
                &spinner_k,
                &url_entry_k,
                &bookmark_button_k,
                &reading_list_button_k,
                &window_k,
                history_k.clone(),
                bookmarks_k.clone(),
                reading_list_k.clone(),
                downloads_k.clone(),
                settings_k.clone(),
                session_k.clone(),
                private,
                suppress_k.clone(),
                &url,
                None,
            );
            return glib::Propagation::Stop;
        }

        if matches_key(w_key) {
            if let Some(wv) = get_current_webview(&notebook_k) {
                if let Some(page_num) = notebook_k.page_num(&wv) {
                    remember_closed_tab(&settings_k, &wv, private);
                    wv.terminate_web_process();
                    notebook_k.remove_page(Some(page_num));
                    refresh_tab_bar_visibility(&notebook_k);
                    if notebook_k.n_pages() == 0 {
                        window_k.close();
                    }
                }
            }
            return glib::Propagation::Stop;
        }

        if matches_key(r_key) {
            if state.contains(gdk::ModifierType::SHIFT_MASK) {
                if let Some(wv) = get_current_webview(&notebook_k) {
                    toggle_reader(&wv, settings_k.as_ref());
                }
            } else {
                if let Some(wv) = get_current_webview(&notebook_k) {
                    wv.reload();
                }
            }
            return glib::Propagation::Stop;
        }

        if matches_key(l_key) && state.contains(gdk::ModifierType::SHIFT_MASK) && !private {
            if let Some(wv) = get_current_webview(&notebook_k) {
                if let Some(uri) = wv.uri() {
                    let uri_string = uri.to_string();
                    if is_internal_page(&uri_string) {
                        return glib::Propagation::Stop;
                    }
                    if reading_list_k.is_in_list(&uri_string) {
                        reading_list_k.remove(&uri_string);
                    } else {
                        let title_string = wv.title().map(|t| t.to_string());
                        reading_list_k.add(&uri_string, title_string.as_deref());
                    }
                    update_reading_list_button(
                        &reading_list_button_k,
                        Some(&uri_string),
                        reading_list_k.as_ref(),
                    );
                    refresh_fn_k();
                }
            }
            return glib::Propagation::Stop;
        }

        if matches_key(l_key) {
            url_entry_k.grab_focus_without_selecting();
            return glib::Propagation::Stop;
        }

        if matches_key(h_key) {
            if private {
                show_history(&window_k, &notebook_k, history_k.as_ref());
            } else {
                open_history_tab_k();
            }
            return glib::Propagation::Stop;
        }

        if matches_key(b_key) && !private {
            sidebar_k.set_reveal_child(!sidebar_k.reveals_child());
            return glib::Propagation::Stop;
        }

        if matches_key(d_key) && !private {
            if let Some(wv) = get_current_webview(&notebook_k) {
                if let Some(uri) = wv.uri() {
                    let uri_string = uri.to_string();
                    if is_internal_page(&uri_string) {
                        return glib::Propagation::Stop;
                    }
                    if bookmarks_k.is_bookmarked(&uri_string) {
                        bookmarks_k.remove(&uri_string);
                    } else {
                        let title_string = wv.title().map(|t| t.to_string());
                        bookmarks_k.add(&uri_string, title_string.as_deref());
                    }
                    update_bookmark_button(
                        &bookmark_button_k,
                        Some(&uri_string),
                        bookmarks_k.as_ref(),
                    );
                    refresh_fn_k();
                }
            }
            return glib::Propagation::Stop;
        }

        if matches_key(p_key) && state.contains(gdk::ModifierType::SHIFT_MASK) {
            build_window(&app_k, true);
            return glib::Propagation::Stop;
        }

        glib::Propagation::Proceed
    });

    window.add_controller(key_controller);

    // --- Отрыв вкладки за пределы окна → новое окно ---
    // Слушаем сырые события указателя на окне: при отпускании левой кнопки
    // за пределами окна открываем вкладку в новом окне и закрываем её здесь.
    let dragged_tab: Rc<RefCell<Option<WebView>>> = Rc::new(RefCell::new(None));
    let drag_controller = EventControllerLegacy::new();
    drag_controller.set_propagation_phase(PropagationPhase::Capture);
    {
        let nb = notebook.clone();
        let win = window.clone();
        let app = window.application();
        let dragged_tab = dragged_tab.clone();
        drag_controller.connect_event(move |_controller, event| {
            match event.event_type() {
                gdk::EventType::ButtonPress => {
                    if let Some(btn) = event.downcast_ref::<gdk::ButtonEvent>() {
                        if btn.button() == 1 {
                            if let Some((x, y)) = event.position() {
                                let mut found: Option<WebView> = None;
                                let mut current = win.pick(x, y, PickFlags::DEFAULT);
                                while let Some(widget) = current {
                                    for i in 0..nb.n_pages() {
                                        if let Some(page) = nb.nth_page(Some(i)) {
                                            if let Some(tab_label) = nb.tab_label(&page) {
                                                if tab_label == widget {
                                                    found = page.downcast::<WebView>().ok();
                                                    break;
                                                }
                                            }
                                        }
                                    }
                                    if found.is_some() {
                                        break;
                                    }
                                    current = widget.parent();
                                }
                                *dragged_tab.borrow_mut() = found;
                            }
                        }
                    }
                }
                gdk::EventType::ButtonRelease => {
                    if let Some(btn) = event.downcast_ref::<gdk::ButtonEvent>() {
                        if btn.button() == 1 {
                            let page_wv = dragged_tab.borrow_mut().take();
                            if let Some(page_wv) = page_wv {
                                if let Some((x, y)) = event.position() {
                                    let outside = x < 0.0
                                        || y < 0.0
                                        || x >= win.width() as f64
                                        || y >= win.height() as f64;
                                    if outside {
                                        let app = app.clone();
                                        let nb = nb.clone();
                                        let win = win.clone();
                                        glib::idle_add_local_once(move || {
                                            // Сохраняем историю навигации и состояние
                                            // текущей страницы (включая прокрутку)
                                            // до закрытия старого WebView.
                                            let state = page_wv
                                                .session_state()
                                                .and_then(|s| s.serialize());
                                            if let Some(app) = app {
                                                if state.is_some() {
                                                    build_window_with_url(
                                                        &app,
                                                        private,
                                                        None,
                                                        state,
                                                    );
                                                } else if let Some(uri) =
                                                    page_wv.uri().map(|u| u.to_string())
                                                {
                                                    build_window_with_url(
                                                        &app,
                                                        private,
                                                        Some(uri),
                                                        None,
                                                    );
                                                }
                                            }
                                            if let Some(page_num) = nb.page_num(&page_wv) {
                                                page_wv.terminate_web_process();
                                                nb.remove_page(Some(page_num));
                                                refresh_tab_bar_visibility(&nb);
                                            }
                                            if nb.n_pages() == 0 {
                                                win.close();
                                            }
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(drag_controller);

    // При восстановлении состояния (отрыв вкладки) не грузим URL отдельно —
    // WebKit восстановит историю и сам откроет текущую страницу с её состоянием.
    let initial_url = if session_state.is_some() {
        String::new()
    } else {
        start_url.unwrap_or_else(|| initial_tab_url(settings.as_ref()))
    };
    let initial_webview = create_tab(
        &notebook,
        &back_button,
        &forward_button,
        &spinner,
        &url_entry,
        &bookmark_button,
        &reading_list_button,
        &window,
        history.clone(),
        bookmarks.clone(),
        reading_list.clone(),
        downloads.clone(),
        settings.clone(),
        session_opt.clone(),
        private,
        suppress_suggestions.clone(),
        &initial_url,
        None,
    );

    if let Some(state_bytes) = session_state {
        let state = WebViewSessionState::new(&state_bytes);
        initial_webview.restore_session_state(&state);
        // restore_session_state только восстанавливает список истории и не
        // открывает страницу — переходим к восстановленному текущему элементу.
        if let Some(bf_list) = initial_webview.back_forward_list() {
            if let Some(current) = bf_list.current_item() {
                initial_webview.go_to_back_forward_list_item(&current);
            }
        }
    }

    // Обновление подписей и подсказок окна при смене языка без перезапуска.
    let language_refresher: Rc<dyn Fn()> = {
        let window_r = window.clone();
        let groups_button_r = groups_button.clone();
        let sidebar_button_r = sidebar_button.clone();
        let url_entry_r = url_entry.clone();
        let reader_button_r = reader_button.clone();
        let bookmark_button_r = bookmark_button.clone();
        let reading_list_button_r = reading_list_button.clone();
        let page_search_button_r = page_search_button.clone();
        let downloads_button_r = downloads_button.clone();
        let settings_button_r = settings_button.clone();
        let private_button_r = private_button.clone();
        let share_button_r = share_button.clone();
        let tab_overview_button_r = tab_overview_button.clone();
        let bookmarks_search_r = bookmarks_search.clone();
        let page_search_entry_r = page_search_entry.clone();
        let bookmarks_header_r = bookmarks_header.clone();
        let bookmarks_import_label_r = bookmarks_import_label.clone();
        let bookmarks_import_button_r = bookmarks_import_button.clone();
        let reading_list_header_r = reading_list_header.clone();
        let label_start_r = label_start.clone();
        let label_new_r = label_new.clone();
        let refresh_fn_r = refresh_fn.clone();
        let notebook_r = notebook.clone();
        let bookmarks_r = bookmarks.clone();
        let reading_list_r = reading_list.clone();
        Rc::new(move || {
            window_r.set_title(Some(if private {
                tr("Serengeti — Приватный режим", "Serengeti — Private Mode")
            } else {
                "Serengeti"
            }));
            groups_button_r.set_tooltip_text(Some(tr("Группы вкладок", "Tab Groups")));
            sidebar_button_r.set_tooltip_text(Some(tr(
                "Боковая панель (Ctrl+B)",
                "Sidebar (Ctrl+B)",
            )));
            url_entry_r.set_placeholder_text(Some(tr(
                "Поиск или введите адрес сайта",
                "Search or enter website name",
            )));
            reader_button_r.set_tooltip_text(Some(tr(
                "Режим чтения (Ctrl+Shift+R)",
                "Reader Mode (Ctrl+Shift+R)",
            )));
            page_search_button_r.set_tooltip_text(Some(tr(
                "Поиск по странице (Ctrl+F)",
                "Find on Page (Ctrl+F)",
            )));
            downloads_button_r.set_tooltip_text(Some(tr("Загрузки", "Downloads")));
            settings_button_r.set_tooltip_text(Some(tr(
                "Настройки (Ctrl+,)",
                "Settings (Ctrl+,)",
            )));
            private_button_r.set_tooltip_text(Some(tr(
                "Новое приватное окно (Ctrl+Shift+P)",
                "New Private Window (Ctrl+Shift+P)",
            )));
            share_button_r.set_tooltip_text(Some(tr("Поделиться", "Share")));
            tab_overview_button_r.set_tooltip_text(Some(tr(
                "Обзор вкладок",
                "Show All Tabs",
            )));
            bookmarks_search_r.set_placeholder_text(Some(tr(
                "Поиск по закладкам…",
                "Search bookmarks…",
            )));
            page_search_entry_r.set_placeholder_text(Some(tr(
                "Найти на странице…",
                "Find on page…",
            )));
            bookmarks_header_r.set_text(tr("Закладки", "Bookmarks"));
            bookmarks_import_label_r.set_text(tr("Импорт закладок", "Import Bookmarks"));
            bookmarks_import_button_r.set_tooltip_text(Some(tr(
                "Импортировать закладки из HTML-файла",
                "Import bookmarks from an HTML file",
            )));
            reading_list_header_r.set_text(tr("Список для чтения", "Reading List"));
            label_start_r.set_text(tr("Стартовая страница", "Start Page"));
            label_new_r.set_text(tr("Новая пустая группа вкладок", "New Empty Tab Group"));

            let current_uri = get_current_webview(&notebook_r)
                .and_then(|wv| wv.uri().map(|uri| uri.to_string()));
            update_bookmark_button(
                &bookmark_button_r,
                current_uri.as_deref(),
                bookmarks_r.as_ref(),
            );
            update_reading_list_button(
                &reading_list_button_r,
                current_uri.as_deref(),
                reading_list_r.as_ref(),
            );
            refresh_fn_r();
        })
    };
    let language_refresher_id = register_language_refresher(language_refresher);
    window.connect_close_request(move |_| {
        unregister_language_refresher(language_refresher_id);
        glib::Propagation::Proceed
    });

    let settings_exit = settings.clone();
    let session_exit = session_opt.clone();
    let private_exit = private;
    window.connect_close_request(move |_| {
        if !private_exit && setting_enabled(&settings_exit, CLEAR_ON_EXIT_KEY, false) {
            if let Ok(history_clear) = History::new() {
                history_clear.clear();
            }
            settings_exit.clear_closed_tabs();
            if let Some(session) = session_exit
                .as_ref()
                .clone()
                .or_else(|| Some(default_network_session()))
            {
                clear_session_data(&session);
            }
        }
        glib::Propagation::Proceed
    });

    build_menubar_block(
        share_button.clone(),
        active_tab_group.clone(),
        app.clone(),
        bookmark_button.clone(),
        bookmarks.clone(),
        bookmarks_header.clone(),
        bookmarks_import_button.clone(),
        bookmarks_list.clone(),
        bookmarks_manager_button.clone(),
        bookmarks_search.clone(),
        build_group_row,
        create_tab_fn.clone(),
        group_checks.clone(),
        group_rows.clone(),
        groups_box.clone(),
        groups_button.clone(),
        groups_popover.clone(),
        history.clone(),
        history_nav_button.clone(),
        new_tab_button.clone(),
        notebook.clone(),
        open_bookmarks_tab.clone(),
        open_downloads_tab.clone(),
        open_history_tab.clone(),
        open_settings_tab.clone(),
        page_search_button.clone(),
        private,
        private_button.clone(),
        reader_button.clone(),
        reading_list.clone(),
        reading_list_box.clone(),
        reading_list_button.clone(),
        reading_list_header.clone(),
        root.clone(),
        security_button.clone(),
        settings.clone(),
        sidebar_button.clone(),
        sidebar_mode.clone(),
        sidebar_revealer.clone(),
        switch_tab_group.clone(),
        tab_groups.clone(),
        tab_overview_button.clone(),
        tab_overview_open.clone(),
        update_group_checks.clone(),
        url_entry.clone(),
        window.clone(),
    );

    window.connect_fullscreened_notify(|_| {
        refresh_view_chrome();
    });
    refresh_toolbar_buttons_with(settings.as_ref());
    refresh_view_chrome();
    window.present();
}


pub(crate) fn collect_webviews(widget: &gtk4::Widget, out: &mut Vec<WebView>) {
    if let Some(webview) = widget.downcast_ref::<WebView>() {
        out.push(webview.clone());
    }
    let mut child = widget.first_child();
    while let Some(current) = child {
        collect_webviews(&current, out);
        child = current.next_sibling();
    }
}
