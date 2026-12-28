use crate::*;

pub(crate) fn menubar_logo() -> ScrolledWindow {
    let path = resource_file("logo").join("white-logo.png");
    let picture = Picture::new();
    if let Ok(texture) = gdk::Texture::from_filename(&path) {
        let texture = crop_transparent_texture(&texture).unwrap_or(texture);
        picture.set_paintable(Some(&texture));
    }
    picture.set_content_fit(gtk4::ContentFit::Contain);
    picture.set_can_shrink(true);
    picture.set_halign(Align::Fill);
    picture.set_valign(Align::Fill);
    picture.set_hexpand(true);
    picture.set_vexpand(true);

    let scroller = ScrolledWindow::new();
    scroller.set_policy(PolicyType::Never, PolicyType::Never);
    scroller.set_min_content_width(22);
    scroller.set_max_content_width(22);
    scroller.set_min_content_height(18);
    scroller.set_max_content_height(18);
    scroller.set_propagate_natural_width(false);
    scroller.set_propagate_natural_height(false);
    scroller.set_size_request(22, 18);
    scroller.set_halign(Align::Center);
    scroller.set_valign(Align::Center);
    scroller.set_hexpand(false);
    scroller.set_vexpand(false);
    scroller.set_can_target(false);
    scroller.set_can_focus(false);
    scroller.set_child(Some(&picture));
    scroller.add_css_class("menubar-logo");
    scroller
}


pub(crate) type MenuAction = Rc<dyn Fn()>;


pub(crate) struct OpenMenubarMenu {
    menu_id: usize,
    popover: Popover,
}


pub(crate) type MenubarOpenState = Rc<RefCell<Option<OpenMenubarMenu>>>;


pub(crate) fn next_menubar_menu_id() -> usize {
    static NEXT_MENUBAR_MENU_ID: AtomicUsize = AtomicUsize::new(1);
    NEXT_MENUBAR_MENU_ID.fetch_add(1, Ordering::Relaxed)
}


#[derive(Clone)]
pub(crate) struct MenubarItem {
    label: String,
    action: Option<MenuAction>,
    shortcut: Option<String>,
    submenu: bool,
    checked: Option<Rc<dyn Fn() -> bool>>,
    children: Option<Rc<dyn Fn() -> Vec<MenubarItem>>>,
}


pub(crate) fn menu_item(
    label: &str,
    action: Option<MenuAction>,
    shortcut: Option<&str>,
    submenu: bool,
) -> MenubarItem {
    MenubarItem {
        label: label.to_string(),
        action,
        shortcut: shortcut.map(|s| s.to_string()),
        submenu,
        checked: None,
        children: None,
    }
}


pub(crate) fn menu_checked(
    label: &str,
    checked: Rc<dyn Fn() -> bool>,
    action: Option<MenuAction>,
) -> MenubarItem {
    MenubarItem {
        label: label.to_string(),
        action,
        shortcut: None,
        submenu: false,
        checked: Some(checked),
        children: None,
    }
}


pub(crate) fn menu_checked_with_shortcut(
    label: &str,
    checked: Rc<dyn Fn() -> bool>,
    action: Option<MenuAction>,
    shortcut: &str,
) -> MenubarItem {
    let mut item = menu_checked(label, checked, action);
    item.shortcut = Some(shortcut.to_string());
    item
}


pub(crate) fn menu_submenu(label: &str, children: Rc<dyn Fn() -> Vec<MenubarItem>>) -> MenubarItem {
    MenubarItem {
        label: label.to_string(),
        action: None,
        shortcut: None,
        submenu: true,
        checked: None,
        children: Some(children),
    }
}


pub(crate) fn menu_separator() -> MenubarItem {
    MenubarItem {
        label: "-".to_string(),
        action: None,
        shortcut: None,
        submenu: false,
        checked: None,
        children: None,
    }
}


pub(crate) fn add_menubar_menu(
    menubar: &GtkBox,
    open_state: &MenubarOpenState,
    title: &str,
    is_app_menu: bool,
    items: Vec<(&str, Option<MenuAction>)>,
) -> Button {
    let entries = items
        .into_iter()
        .map(|(label, action)| MenubarItem {
            label: label.to_string(),
            action,
            shortcut: None,
            submenu: false,
            checked: None,
            children: None,
        })
        .collect();
    add_menubar_menu_items(menubar, open_state, title, is_app_menu, entries)
}


pub(crate) fn build_menubar_row(item: &MenubarItem) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 0);
    if let Some(checked) = &item.checked {
        let is_checked = checked();
        let mark = Label::new(Some(if is_checked { "✓" } else { " " }));
        mark.add_css_class("menubar-check");
        mark.set_xalign(0.0);
        mark.set_visible(is_checked);
        row.append(&mark);
    }
    let label_widget = Label::new(Some(&item.label));
    label_widget.set_xalign(0.0);
    label_widget.set_hexpand(true);
    row.append(&label_widget);
    if let Some(shortcut) = &item.shortcut {
        let shortcut_label = Label::new(Some(shortcut));
        shortcut_label.add_css_class("menubar-shortcut");
        shortcut_label.set_xalign(1.0);
        row.append(&shortcut_label);
    } else if item.submenu || item.children.is_some() {
        let arrow = Label::new(Some("›"));
        arrow.add_css_class("menubar-arrow");
        arrow.set_xalign(1.0);
        row.append(&arrow);
    }
    row
}


pub(crate) fn populate_submenu(
    content: &GtkBox,
    submenu_popover: &Popover,
    parent_popover: &Popover,
    items: Vec<MenubarItem>,
) {
    clear_container(content);
    for item in items {
        if item.label == "-" {
            let separator = Separator::new(Orientation::Horizontal);
            separator.add_css_class("menubar-separator");
            content.append(&separator);
            continue;
        }
        let item_button = Button::new();
        item_button.add_css_class("flat");
        item_button.add_css_class("menubar-item");
        item_button.set_halign(Align::Fill);
        let row = build_menubar_row(&item);
        item_button.set_child(Some(&row));
        match item.action {
            Some(action) => {
                let sub_pop = submenu_popover.clone();
                let parent_pop = parent_popover.clone();
                item_button.connect_clicked(move |_| {
                    sub_pop.popdown();
                    parent_pop.popdown();
                    action();
                });
            }
            None => item_button.set_sensitive(false),
        }
        content.append(&item_button);
    }
}


pub(crate) fn add_menubar_menu_items(
    menubar: &GtkBox,
    open_state: &MenubarOpenState,
    title: &str,
    is_app_menu: bool,
    items: Vec<MenubarItem>,
) -> Button {
    let menu_button = Button::new();
    menu_button.add_css_class("flat");
    menu_button.add_css_class("menubar-button");
    if is_app_menu {
        menu_button.add_css_class("app-menu");
    }
    let title_label = Label::new(Some(title));
    menu_button.set_child(Some(&title_label));
    let menu_id = next_menubar_menu_id();

    let (popover, overlay, picture) = create_frosted_popover(&menu_button, "frosted-popover");
    // Меню раскрывается от левого края кнопки и остаётся внутри окна,
    // чтобы фон под ним целиком попадал в снимок окна для размытия.
    popover.set_halign(Align::Start);
    let content = GtkBox::new(Orientation::Vertical, 0);
    content.add_css_class("menubar-popover-box");
    let open_submenu_state: Rc<RefCell<Option<(usize, Popover)>>> =
        Rc::new(RefCell::new(None));
    let mut check_marks_vec: Vec<(glib::WeakRef<Label>, Rc<dyn Fn() -> bool>)> =
        Vec::new();

    for (item_index, item) in items.into_iter().enumerate() {
        if item.label == "-" {
            let separator = Separator::new(Orientation::Horizontal);
            separator.add_css_class("menubar-separator");
            content.append(&separator);
            continue;
        }
        let item_button = Button::new();
        item_button.add_css_class("flat");
        item_button.add_css_class("menubar-item");
        item_button.set_halign(Align::Fill);
        let row = build_menubar_row(&item);
        if let Some(checked) = item.checked.clone() {
            if let Some(mark) = row
                .first_child()
                .and_then(|child| child.downcast::<Label>().ok())
            {
                check_marks_vec.push((mark.downgrade(), checked));
            }
        }
        item_button.set_child(Some(&row));
        if let Some(children_factory) = item.children.clone() {
            let (sub_popover, sub_overlay, sub_picture) =
                create_frosted_popover(&item_button, "frosted-popover");
            sub_popover.set_position(PositionType::Right);
            sub_popover.set_halign(Align::Start);
            let sub_content = GtkBox::new(Orientation::Vertical, 0);
            sub_content.add_css_class("menubar-popover-box");
            sub_overlay.add_overlay(&sub_content);
            let state_for_sub = open_submenu_state.clone();
            sub_popover.connect_closed(move |_| {
                let matches = {
                    let state = state_for_sub.borrow();
                    state
                        .as_ref()
                        .map(|(idx, _)| *idx == item_index)
                        .unwrap_or(false)
                };
                if matches {
                    let _ = state_for_sub.borrow_mut().take();
                }
            });
            let open_submenu: Rc<dyn Fn()> = {
                let state = open_submenu_state.clone();
                let sub_popover = sub_popover.clone();
                let sub_content = sub_content.clone();
                let sub_picture = sub_picture.clone();
                let item_button = item_button.clone();
                let parent_popover = popover.clone();
                let children_factory = children_factory.clone();
                Rc::new(move || {
                    let already_open = {
                        let state_ref = state.borrow();
                        state_ref
                            .as_ref()
                            .map(|(idx, p)| *idx == item_index && p.is_visible())
                            .unwrap_or(false)
                    };
                    if already_open {
                        return;
                    }
                    let previous = state.borrow_mut().take();
                    if let Some((_, prev_popover)) = previous {
                        prev_popover.popdown();
                    }
                    let children = children_factory();
                    populate_submenu(
                        &sub_content,
                        &sub_popover,
                        &parent_popover,
                        children,
                    );
                    *state.borrow_mut() = Some((item_index, sub_popover.clone()));
                    if let Some(root) = item_button.root() {
                        if let Ok(window) = root.downcast::<Window>() {
                            show_frosted_context_menu(
                                &sub_popover,
                                &sub_content,
                                &sub_picture,
                                &window,
                                None,
                            );
                        }
                    }
                })
            };
            let open_for_motion = open_submenu.clone();
            let motion = EventControllerMotion::new();
            motion.connect_enter(move |_, _, _| open_for_motion());
            item_button.add_controller(motion);
            let open_for_click = open_submenu.clone();
            item_button.connect_clicked(move |_| open_for_click());
        } else {
            let state_for_motion = open_submenu_state.clone();
            let motion = EventControllerMotion::new();
            motion.connect_enter(move |_, _, _| {
                let previous = state_for_motion.borrow_mut().take();
                if let Some((_, prev_popover)) = previous {
                    prev_popover.popdown();
                }
            });
            item_button.add_controller(motion);
            match item.action {
                Some(action) => {
                    let pop = popover.clone();
                    item_button.connect_clicked(move |_| {
                        pop.popdown();
                        action();
                    });
                }
                None => item_button.set_sensitive(false),
            }
        }
        content.append(&item_button);
    }
    overlay.add_overlay(&content);
    let check_marks: Rc<Vec<(glib::WeakRef<Label>, Rc<dyn Fn() -> bool>)>> =
        Rc::new(check_marks_vec);

    let state_for_parent_closed = open_submenu_state.clone();
    popover.connect_closed(move |_| {
        let previous = state_for_parent_closed.borrow_mut().take();
        if let Some((_, sub_popover)) = previous {
            sub_popover.popdown();
        }
    });
    let state_for_closed = open_state.clone();
    popover.connect_closed(move |_| {
        let mut state = state_for_closed.borrow_mut();
        if state.as_ref().map(|open| open.menu_id) == Some(menu_id) {
            *state = None;
        }
    });

    let open_this_menu: Rc<dyn Fn()> = {
        let state = open_state.clone();
        let button = menu_button.clone();
        let popover = popover.clone();
        let content = content.clone();
        let picture = picture.clone();
        let check_marks = check_marks.clone();
        Rc::new(move || {
            for (mark, checked) in check_marks.iter() {
                if let Some(mark) = mark.upgrade() {
                    let is_checked = checked();
                    mark.set_text(if is_checked { "✓" } else { " " });
                    mark.set_visible(is_checked);
                }
            }
            let previous = state.borrow_mut().take();
            if let Some(previous) = previous {
                if previous.menu_id == menu_id {
                    *state.borrow_mut() = Some(previous);
                    return;
                }
                previous.popover.popdown();
            }
            *state.borrow_mut() = Some(OpenMenubarMenu {
                menu_id,
                popover: popover.clone(),
            });
            if let Some(root) = button.root() {
                if let Ok(window) = root.downcast::<Window>() {
                    show_frosted_context_menu(
                        &popover,
                        &content,
                        &picture,
                        &window,
                        None,
                    );
                }
            }
        })
    };

    let motion = EventControllerMotion::new();
    let state_for_motion = open_state.clone();
    let open_for_motion = open_this_menu.clone();
    motion.connect_enter(move |_controller, _x, _y| {
        let should_switch = {
            let state = state_for_motion.borrow();
            state
                .as_ref()
                .map(|open| open.menu_id != menu_id)
                .unwrap_or(false)
        };
        if should_switch {
            open_for_motion();
        }
    });
    menu_button.add_controller(motion);

    let pop_for_click = popover.clone();
    let open_for_click = open_this_menu.clone();
    menu_button.connect_clicked(move |_btn| {
        if pop_for_click.is_visible() {
            pop_for_click.popdown();
            return;
        }
        open_for_click();
    });

    menubar.append(&menu_button);
    menu_button
}
