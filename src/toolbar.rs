use crate::*;

pub(crate) const TOOLBAR_ITEMS: [(&str, &str, &str); 8] = [
    ("sidebar", "Боковая панель", "Sidebar"),
    ("reader", "Режим чтения", "Reader Mode"),
    ("bookmarks", "Закладки", "Bookmarks"),
    ("reading_list", "Список для чтения", "Reading List"),
    ("search", "Поиск по странице", "Find on Page"),
    ("downloads", "Загрузки", "Downloads"),
    ("settings", "Настройки", "Settings"),
    ("private", "Приватное окно", "Private Window"),
];


pub(crate) const TOOLBAR_LAYOUT_KEY: &str = "toolbar_layout";

pub(crate) const TOOLBAR_CUSTOM_ITEMS: [(&str, &str, &str, &str); 11] = [
    ("sidebar", "Боковая панель", "Sidebar", "sidebar-show-symbolic"),
    ("reader", "Режим чтения", "Reader Mode", "x-office-document-symbolic"),
    ("bookmarks", "Закладки", "Bookmarks", "non-starred-symbolic"),
    ("reading_list", "Список для чтения", "Reading List", "user-bookmarks-symbolic"),
    ("search", "Поиск по странице", "Find on Page", "edit-find-symbolic"),
    ("downloads", "Загрузки", "Downloads", "folder-download-symbolic"),
    ("settings", "Настройки", "Settings", "preferences-system-symbolic"),
    ("private", "Приватное окно", "Private Window", "view-conceal-symbolic"),
    ("share", "Поделиться", "Share", ""),
    ("new_tab", "Новая вкладка", "New Tab", "list-add-symbolic"),
    ("tab_overview", "Обзор вкладок", "Show All Tabs", "view-grid-symbolic"),
];


pub(crate) fn toolbar_item_key(id: &str) -> String {
    format!("toolbar_show_{}", id)
}


pub(crate) fn toolbar_item_enabled(settings: &Settings, id: &str) -> bool {
    setting_enabled(settings, &toolbar_item_key(id), false)
}


pub(crate) fn toolbar_item_hidden_in_private(id: &str, private_window: bool) -> bool {
    private_window && matches!(id, "bookmarks" | "reading_list" | "sidebar")
}


pub(crate) fn toolbar_item_known(id: &str) -> bool {
    TOOLBAR_CUSTOM_ITEMS
        .iter()
        .any(|(item_id, _, _, _)| *item_id == id)
}


#[derive(Clone, Default)]
pub(crate) struct ToolbarLayout {
    left: Vec<String>,
    right: Vec<String>,
}


impl ToolbarLayout {
    pub(crate) fn contains(&self, id: &str) -> bool {
        self.left.iter().any(|item| item == id) || self.right.iter().any(|item| item == id)
    }

    pub(crate) fn remove(&mut self, id: &str) -> bool {
        let left_len = self.left.len();
        let right_len = self.right.len();
        self.left.retain(|item| item != id);
        self.right.retain(|item| item != id);
        self.left.len() != left_len || self.right.len() != right_len
    }

    pub(crate) fn set_membership(&mut self, id: &str, visible: bool) -> bool {
        if !toolbar_item_known(id) {
            return false;
        }
        if !visible {
            return self.remove(id);
        }
        if self.contains(id) {
            return false;
        }
        if id == "sidebar" {
            self.left.insert(0, id.to_string());
        } else {
            self.right.push(id.to_string());
        }
        true
    }

    pub(crate) fn sanitize(&mut self) {
        let mut seen = HashSet::new();
        self.left
            .retain(|id| toolbar_item_known(id) && seen.insert(id.clone()));
        self.right
            .retain(|id| toolbar_item_known(id) && seen.insert(id.clone()));
    }

    pub(crate) fn encode(&self) -> String {
        format!("left={};right={}", self.left.join(","), self.right.join(","))
    }

    pub(crate) fn decode(raw: &str) -> Option<Self> {
        if raw.trim().is_empty() {
            return None;
        }
        let mut layout = ToolbarLayout::default();
        for part in raw.split(';') {
            if let Some(rest) = part.strip_prefix("left=") {
                layout.left = rest
                    .split(',')
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(str::to_string)
                    .collect();
            } else if let Some(rest) = part.strip_prefix("right=") {
                layout.right = rest
                    .split(',')
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(str::to_string)
                    .collect();
            } else if !part.trim().is_empty() {
                return None;
            }
        }
        layout.sanitize();
        Some(layout)
    }

    pub(crate) fn drop_item(&mut self, id: &str, target_left: Option<bool>, index: usize) {
        if !toolbar_item_known(id) {
            return;
        }
        self.remove(id);
        if let Some(target_left) = target_left {
            let list = if target_left {
                &mut self.left
            } else {
                &mut self.right
            };
            let position = index.min(list.len());
            list.insert(position, id.to_string());
        }
    }
}


pub(crate) fn default_toolbar_layout(settings: &Settings) -> ToolbarLayout {
    let mut layout = ToolbarLayout::default();
    for (id, _, _, _) in TOOLBAR_CUSTOM_ITEMS {
        let visible = if TOOLBAR_ITEMS.iter().any(|(legacy_id, _, _)| *legacy_id == id) {
            toolbar_item_enabled(settings, id)
        } else {
            true
        };
        if visible {
            layout.set_membership(id, true);
        }
    }
    layout
}


pub(crate) fn factory_toolbar_layout() -> ToolbarLayout {
    let mut layout = ToolbarLayout::default();
    for id in ["share", "new_tab", "tab_overview"] {
        layout.right.push(id.to_string());
    }
    layout
}


pub(crate) fn toolbar_layout(settings: &Settings) -> ToolbarLayout {
    ToolbarLayout::decode(&settings.get(TOOLBAR_LAYOUT_KEY, ""))
        .unwrap_or_else(|| default_toolbar_layout(settings))
}


pub(crate) fn save_toolbar_layout(settings: &Settings, layout: &ToolbarLayout) {
    settings.set(TOOLBAR_LAYOUT_KEY, &layout.encode());
    for (id, _, _) in TOOLBAR_ITEMS {
        settings.set(
            &toolbar_item_key(id),
            if layout.contains(id) { "1" } else { "0" },
        );
    }
}


pub(crate) fn toolbar_set_item_visible(settings: &Settings, id: &str, visible: bool) {
    let mut layout = toolbar_layout(settings);
    layout.set_membership(id, visible);
    save_toolbar_layout(settings, &layout);
}


pub(crate) struct ToolbarWindowState {
    pub(crate) left_box: glib::WeakRef<GtkBox>,
    pub(crate) right_box: glib::WeakRef<GtkBox>,
    pub(crate) private_window: bool,
    pub(crate) items: Vec<(&'static str, glib::WeakRef<Button>)>,
}


pub(crate) fn register_toolbar_button(
    state: &Rc<RefCell<ToolbarWindowState>>,
    id: &'static str,
    button: &Button,
) {
    button.set_visible(false);
    state
        .borrow_mut()
        .items
        .push((id, button.downgrade()));
}


pub(crate) fn apply_toolbar_layout(
    state: &Rc<RefCell<ToolbarWindowState>>,
    settings: &Settings,
) {
    let layout = toolbar_layout(settings);
    let state = state.borrow();
    let Some(left_box) = state.left_box.upgrade() else {
        return;
    };
    let Some(right_box) = state.right_box.upgrade() else {
        return;
    };
    for (_, weak) in &state.items {
        if let Some(button) = weak.upgrade() {
            if let Some(parent) = button.parent() {
                if let Ok(parent_box) = parent.downcast::<GtkBox>() {
                    parent_box.remove(&button);
                }
            }
        }
    }
    let mut placed: Vec<&'static str> = Vec::new();
    let mut placed_left = false;
    let mut placed_right = false;
    for (is_left, ids) in [(true, &layout.left), (false, &layout.right)] {
        for id in ids {
            if toolbar_item_hidden_in_private(id, state.private_window) {
                continue;
            }
            let Some((item_id, weak)) = state
                .items
                .iter()
                .find(|(item_id, _)| *item_id == id.as_str())
            else {
                continue;
            };
            let Some(button) = weak.upgrade() else {
                continue;
            };
            if is_left {
                left_box.append(&button);
                placed_left = true;
            } else {
                right_box.append(&button);
                placed_right = true;
            }
            button.set_visible(true);
            placed.push(*item_id);
        }
    }
    left_box.set_visible(placed_left);
    right_box.set_visible(placed_right);
    for (id, weak) in &state.items {
        if let Some(button) = weak.upgrade() {
            if !placed.iter().any(|placed_id| *placed_id == *id) {
                button.set_visible(false);
            }
        }
    }
}


pub(crate) fn refresh_toolbar_buttons() {
    let Ok(settings) = Settings::new() else {
        return;
    };
    refresh_toolbar_buttons_with(&settings);
}


pub(crate) fn refresh_toolbar_buttons_with(settings: &Settings) {
    TOOLBAR_WINDOWS.with(|list| {
        list.borrow_mut().retain(|state| {
            let state = state.borrow();
            state.left_box.upgrade().is_some() && state.right_box.upgrade().is_some()
        });
        let states = list.borrow().clone();
        for state in states {
            apply_toolbar_layout(&state, settings);
        }
    });
}


pub(crate) fn toolbar_customizer_icon(id: &str, icon_name: &str, dark: bool) -> Image {
    if id == "share" {
        share_icon(dark)
    } else {
        symbolic_icon(icon_name, 16)
    }
}


pub(crate) fn attach_toolbar_drag_source(button: &Button, id: &str) {
    let drag_id = id.to_string();
    let source = gtk4::DragSource::new();
    source.set_actions(gdk::DragAction::MOVE);
    source.connect_prepare(move |_source, _x, _y| {
        let value = drag_id.to_value();
        Some(gdk::ContentProvider::for_value(&value))
    });
    button.add_controller(source);
}


pub(crate) fn attach_toolbar_zone_drop_target(
    zone: &GtkBox,
    is_left: bool,
    settings: Rc<Settings>,
    schedule_refresh: Rc<dyn Fn()>,
) {
    let drop = gtk4::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
    drop.connect_drop(move |_target, value, _x, _y| {
        let Ok(drag_id) = value.get::<String>() else {
            return false;
        };
        let mut layout = toolbar_layout(&settings);
        layout.drop_item(&drag_id, Some(is_left), usize::MAX);
        save_toolbar_layout(&settings, &layout);
        refresh_toolbar_buttons();
        schedule_refresh();
        true
    });
    zone.add_controller(drop);
}


pub(crate) fn attach_toolbar_item_drop_target(
    button: &Button,
    target_id: &str,
    is_left: bool,
    settings: Rc<Settings>,
    schedule_refresh: Rc<dyn Fn()>,
) {
    let drop = gtk4::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
    let target_id = target_id.to_string();
    let geometry_source = button.clone();
    drop.connect_drop(move |_target, value, x, _y| {
        let Ok(drag_id) = value.get::<String>() else {
            return false;
        };
        if drag_id == target_id {
            return false;
        }
        let insert_before = x < geometry_source.width() as f64 / 2.0;
        let mut layout = toolbar_layout(&settings);
        layout.remove(&drag_id);
        let position = {
            let list = if is_left {
                &mut layout.left
            } else {
                &mut layout.right
            };
            let Some(target_pos) = list.iter().position(|id| id == &target_id) else {
                list.push(drag_id.clone());
                save_toolbar_layout(&settings, &layout);
                refresh_toolbar_buttons();
                schedule_refresh();
                return true;
            };
            if insert_before {
                target_pos
            } else {
                target_pos + 1
            }
            .min(list.len())
        };
        {
            let list = if is_left {
                &mut layout.left
            } else {
                &mut layout.right
            };
            list.insert(position, drag_id);
        }
        save_toolbar_layout(&settings, &layout);
        refresh_toolbar_buttons();
        schedule_refresh();
        true
    });
    button.add_controller(drop);
}


pub(crate) fn attach_toolbar_palette_drop_target(
    palette: &GtkBox,
    settings: Rc<Settings>,
    schedule_refresh: Rc<dyn Fn()>,
) {
    let drop = gtk4::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
    drop.connect_drop(move |_target, value, _x, _y| {
        let Ok(drag_id) = value.get::<String>() else {
            return false;
        };
        let mut layout = toolbar_layout(&settings);
        if layout.remove(&drag_id) {
            save_toolbar_layout(&settings, &layout);
            refresh_toolbar_buttons();
            schedule_refresh();
            true
        } else {
            false
        }
    });
    palette.add_controller(drop);
}


pub(crate) fn make_customizer_preview_item(
    id: &str,
    icon_name: &str,
    ru: &'static str,
    en: &'static str,
    dark: bool,
    is_left: bool,
    settings: Rc<Settings>,
    schedule_refresh: Rc<dyn Fn()>,
) -> Button {
    let button = Button::new();
    button.add_css_class("flat");
    button.add_css_class("toolbar-customizer-item");
    button.set_tooltip_text(Some(&tr(ru, en)));
    button.set_child(Some(&toolbar_customizer_icon(id, icon_name, dark)));
    attach_toolbar_drag_source(&button, id);
    attach_toolbar_item_drop_target(
        &button,
        id,
        is_left,
        settings,
        schedule_refresh,
    );
    button
}


pub(crate) fn make_customizer_palette_item(
    id: &str,
    icon_name: &str,
    ru: &'static str,
    en: &'static str,
    dark: bool,
) -> Button {
    let button = Button::new();
    button.add_css_class("flat");
    button.add_css_class("toolbar-customizer-item");
    button.add_css_class("toolbar-customizer-palette-item");
    button.set_tooltip_text(Some(&tr(ru, en)));
    let content = GtkBox::new(Orientation::Horizontal, 6);
    content.append(&toolbar_customizer_icon(id, icon_name, dark));
    let label = Label::new(Some(&tr(ru, en)));
    label.set_ellipsize(EllipsizeMode::End);
    label.set_max_width_chars(18);
    content.append(&label);
    button.set_child(Some(&content));
    attach_toolbar_drag_source(&button, id);
    button
}


pub(crate) fn make_customizer_zone(
    ids: &[String],
    is_left: bool,
    dark: bool,
    settings: Rc<Settings>,
    schedule_refresh: Rc<dyn Fn()>,
) -> GtkBox {
    let zone = GtkBox::new(Orientation::Horizontal, 4);
    zone.add_css_class("toolbar-customizer-zone");
    zone.set_size_request(170, 54);
    zone.set_hexpand(true);
    zone.set_valign(Align::Center);
    attach_toolbar_zone_drop_target(
        &zone,
        is_left,
        settings.clone(),
        schedule_refresh.clone(),
    );
    if ids.is_empty() {
        let placeholder = Label::new(Some(if is_left {
            tr("Слева от адресной строки", "Left of address bar")
        } else {
            tr("Справа от адресной строки", "Right of address bar")
        }));
        placeholder.add_css_class("toolbar-customizer-placeholder");
        placeholder.set_can_target(false);
        placeholder.set_wrap(true);
        zone.append(&placeholder);
    } else {
        for id in ids {
            let Some((item_id, ru, en, icon_name)) = TOOLBAR_CUSTOM_ITEMS
                .iter()
                .find(|(item_id, _, _, _)| *item_id == id.as_str())
                .copied()
            else {
                continue;
            };
            let item = make_customizer_preview_item(
                item_id,
                icon_name,
                ru,
                en,
                dark,
                is_left,
                settings.clone(),
                schedule_refresh.clone(),
            );
            zone.append(&item);
        }
    }
    zone
}


pub(crate) fn show_toolbar_customizer(parent: &ApplicationWindow, settings: Rc<Settings>) {
    let dark = theme_prefers_dark(settings.as_ref());
    let window = Window::new();
    window.set_title(Some(tr("Настроить панель инструментов", "Customize Toolbar")));
    window.set_transient_for(Some(parent));
    window.set_modal(true);
    window.set_default_size(780, 440);

    let root = GtkBox::new(Orientation::Vertical, 12);
    root.add_css_class("toolbar-customizer");
    root.set_margin_top(18);
    root.set_margin_bottom(18);
    root.set_margin_start(20);
    root.set_margin_end(20);

    let title = Label::new(Some(tr(
        "Настроить панель инструментов",
        "Customize Toolbar",
    )));
    title.add_css_class("title-2");
    title.set_xalign(0.0);
    root.append(&title);

    let hint = Label::new(Some(tr(
        "Перетаскивайте кнопки, чтобы менять порядок и размещение слева и справа от адресной строки. Перетащите кнопку вниз, чтобы скрыть её.",
        "Drag buttons to reorder them and move them left or right of the address bar. Drag a button down to hide it.",
    )));
    hint.set_wrap(true);
    hint.set_xalign(0.0);
    hint.add_css_class("dim-label");
    root.append(&hint);

    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_vexpand(true);
    root.append(&content);

    let footer = GtkBox::new(Orientation::Horizontal, 8);
    footer.set_halign(Align::End);
    let reset_button = Button::with_label(tr("Сбросить по умолчанию", "Reset to Default"));
    let done_button = Button::with_label(tr("Готово", "Done"));
    done_button.add_css_class("suggested-action");
    footer.append(&reset_button);
    footer.append(&done_button);
    root.append(&footer);
    window.set_child(Some(&root));

    let refresh_holder: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let render: Rc<dyn Fn()> = {
        let content_r = content.clone();
        let settings_r = settings.clone();
        let refresh_holder_r = refresh_holder.clone();
        Rc::new(move || {
            clear_container(&content_r);
            let layout = toolbar_layout(&settings_r);
            let schedule_refresh: Rc<dyn Fn()> = {
                let holder = refresh_holder_r.clone();
                Rc::new(move || {
                    let holder = holder.clone();
                    glib::idle_add_local_once(move || {
                        let callback = holder.borrow().as_ref().cloned();
                        if let Some(callback) = callback {
                            callback();
                        }
                    });
                })
            };

            let preview = GtkBox::new(Orientation::Horizontal, 10);
            preview.add_css_class("toolbar-customizer-preview");
            preview.set_valign(Align::Center);
            let left_zone = make_customizer_zone(
                &layout.left,
                true,
                dark,
                settings_r.clone(),
                schedule_refresh.clone(),
            );
            preview.append(&left_zone);

            let url_preview = GtkBox::new(Orientation::Horizontal, 6);
            url_preview.add_css_class("toolbar-customizer-url");
            url_preview.set_valign(Align::Center);
            url_preview.set_width_request(230);
            url_preview.append(&symbolic_icon("system-search-symbolic", 14));
            let url_label = Label::new(Some(tr(
                "Поиск или введите адрес сайта",
                "Search or enter website name",
            )));
            url_label.set_ellipsize(EllipsizeMode::End);
            url_label.set_xalign(0.0);
            url_label.set_hexpand(true);
            url_preview.append(&url_label);
            preview.append(&url_preview);

            let right_zone = make_customizer_zone(
                &layout.right,
                false,
                dark,
                settings_r.clone(),
                schedule_refresh.clone(),
            );
            preview.append(&right_zone);
            content_r.append(&preview);

            let palette_title = Label::new(Some(tr(
                "Доступные кнопки",
                "Available Buttons",
            )));
            palette_title.add_css_class("heading");
            palette_title.set_xalign(0.0);
            content_r.append(&palette_title);

            let palette = GtkBox::new(Orientation::Vertical, 8);
            palette.add_css_class("toolbar-customizer-palette");
            palette.set_hexpand(true);
            palette.set_vexpand(true);
            attach_toolbar_palette_drop_target(
                &palette,
                settings_r.clone(),
                schedule_refresh.clone(),
            );

            let available: Vec<_> = TOOLBAR_CUSTOM_ITEMS
                .iter()
                .filter(|(id, _, _, _)| !layout.contains(id))
                .collect();
            if available.is_empty() {
                let empty = Label::new(Some(tr(
                    "Все кнопки уже на панели инструментов",
                    "All buttons are already on the toolbar",
                )));
                empty.add_css_class("toolbar-customizer-placeholder");
                empty.set_margin_top(12);
                empty.set_margin_bottom(12);
                palette.append(&empty);
            } else {
                let flow = gtk4::FlowBox::new();
                flow.set_selection_mode(SelectionMode::None);
                flow.set_max_children_per_line(4);
                flow.set_min_children_per_line(1);
                flow.set_column_spacing(8);
                flow.set_row_spacing(8);
                flow.set_homogeneous(false);
                for (id, ru, en, icon_name) in available {
                    let item = make_customizer_palette_item(
                        id,
                        icon_name,
                        ru,
                        en,
                        dark,
                    );
                    flow.append(&item);
                }
                palette.append(&flow);
            }
            content_r.append(&palette);
        })
    };
    *refresh_holder.borrow_mut() = Some(render.clone());
    render();

    let reset_holder = refresh_holder.clone();
    let reset_settings = settings.clone();
    reset_button.connect_clicked(move |_| {
        let layout = factory_toolbar_layout();
        save_toolbar_layout(&reset_settings, &layout);
        refresh_toolbar_buttons();
        if let Some(callback) = reset_holder.borrow().as_ref().cloned() {
            callback();
        }
    });
    let close_window = window.clone();
    done_button.connect_clicked(move |_| close_window.close());
    window.present();
}


pub(crate) const VIEW_ALWAYS_SHOW_TOOLBAR_FULLSCREEN_KEY: &str = "view_always_show_toolbar_fullscreen";

pub(crate) const VIEW_ALWAYS_SHOW_TAB_BAR_KEY: &str = "view_always_show_tab_bar";

pub(crate) const VIEW_SHOW_FAVORITES_BAR_KEY: &str = "view_show_favorites_bar";

pub(crate) const VIEW_SHOW_STATUS_BAR_KEY: &str = "view_show_status_bar";


pub(crate) fn update_tab_bar_visibility(notebook: &Notebook, settings: &Settings) {
    let always_show = setting_enabled(settings, VIEW_ALWAYS_SHOW_TAB_BAR_KEY, true);
    notebook.set_show_tabs(always_show || notebook.n_pages() > 1);
}


pub(crate) fn refresh_tab_bar_visibility(notebook: &Notebook) {
    if let Ok(settings) = Settings::new() {
        update_tab_bar_visibility(notebook, &settings);
    }
}


pub(crate) fn favorites_bar_entries() -> Vec<(String, Option<String>)> {
    let mut entries = Bookmarks::new()
        .map(|bookmarks| bookmarks.list_all())
        .unwrap_or_default();
    if entries.is_empty() {
        entries = DEFAULT_FAVORITES
            .iter()
            .map(|(url, title)| (url.to_string(), Some(title.to_string())))
            .collect();
    }
    entries
}


pub(crate) fn rebuild_favorites_bar(content: &GtkBox, notebook: &Notebook) {
    clear_container(content);
    for (url, title) in favorites_bar_entries() {
        let label_text = title
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .unwrap_or(url.as_str())
            .to_string();
        let button = Button::new();
        button.add_css_class("flat");
        button.add_css_class("favorites-bar-item");
        let label = Label::new(Some(&label_text));
        label.set_ellipsize(EllipsizeMode::End);
        label.set_max_width_chars(28);
        button.set_child(Some(&label));
        button.set_tooltip_text(Some(&url));
        let target_url = url.clone();
        let notebook_for_click = notebook.clone();
        button.connect_clicked(move |_| {
            if let Some(webview) = get_current_webview(&notebook_for_click) {
                webview.load_uri(&target_url);
            }
        });
        content.append(&button);
    }
}


pub(crate) fn refresh_view_chrome() {
    let Ok(settings) = Settings::new() else {
        return;
    };
    let always_show_toolbar = setting_enabled(
        &settings,
        VIEW_ALWAYS_SHOW_TOOLBAR_FULLSCREEN_KEY,
        true,
    );
    FULLSCREEN_TOOLBARS.with(|list| {
        list.borrow_mut().retain(|(window, toolbar)| {
            if let (Some(window), Some(toolbar)) = (window.upgrade(), toolbar.upgrade()) {
                toolbar.set_visible(!window.is_fullscreen() || always_show_toolbar);
                true
            } else {
                false
            }
        });
    });
    let always_show_tabs = setting_enabled(&settings, VIEW_ALWAYS_SHOW_TAB_BAR_KEY, true);
    TAB_NOTEBOOKS.with(|list| {
        list.borrow_mut().retain(|notebook| {
            if let Some(notebook) = notebook.upgrade() {
                notebook.set_show_tabs(always_show_tabs || notebook.n_pages() > 1);
                true
            } else {
                false
            }
        });
    });
    let show_favorites = setting_enabled(&settings, VIEW_SHOW_FAVORITES_BAR_KEY, false);
    FAVORITES_BARS.with(|list| {
        list.borrow_mut().retain(|(bar, content, notebook)| {
            match (bar.upgrade(), content.upgrade(), notebook.upgrade()) {
                (Some(bar), Some(content), Some(notebook)) => {
                    bar.set_visible(show_favorites);
                    if show_favorites {
                        rebuild_favorites_bar(&content, &notebook);
                    }
                    true
                }
                _ => false,
            }
        });
    });
    let show_status_bar = setting_enabled(&settings, VIEW_SHOW_STATUS_BAR_KEY, false);
    STATUS_BARS.with(|list| {
        list.borrow_mut().retain(|bar| {
            if let Some(bar) = bar.upgrade() {
                bar.set_visible(show_status_bar);
                true
            } else {
                false
            }
        });
    });
}


pub(crate) fn find_status_label(window: &ApplicationWindow) -> Option<Label> {
    fn find(widget: &gtk4::Widget) -> Option<Label> {
        if widget.widget_name().as_str() == "browser-status-label" {
            if let Some(label) = widget.downcast_ref::<Label>() {
                return Some(label.clone());
            }
        }
        let mut child = widget.first_child();
        while let Some(current) = child {
            if let Some(label) = find(&current) {
                return Some(label);
            }
            child = current.next_sibling();
        }
        None
    }
    window
        .child()
        .and_then(|child| find(child.upcast_ref::<gtk4::Widget>()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_roundtrip_and_sanitize() {
        let mut layout = ToolbarLayout::default();
        assert!(layout.set_membership("sidebar", true));
        assert!(!layout.set_membership("sidebar", true));
        assert!(layout.set_membership("share", true));
        assert!(!layout.set_membership("unknown", true));
        assert_eq!(layout.encode(), "left=sidebar;right=share");

        let decoded = ToolbarLayout::decode("left=sidebar,bad,sidebar;right=share").unwrap();
        assert_eq!(decoded.encode(), "left=sidebar;right=share");
        assert!(ToolbarLayout::decode("").is_none());
        assert!(ToolbarLayout::decode("garbage").is_none());

        let mut moved = decoded;
        moved.drop_item("share", Some(true), 0);
        assert_eq!(moved.encode(), "left=share,sidebar;right=");
    }
}
