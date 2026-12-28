use crate::*;

pub(crate) fn get_suggestions(query: &str, bookmarks: &Bookmarks, history: &History) -> Vec<(String, String)> {
    let q = query.to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut results: Vec<(String, String)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for (url, title) in bookmarks.list_all() {
        if seen.contains(&url) {
            continue;
        }
        let url_lc = url.to_lowercase();
        let title_lc = title.as_deref().unwrap_or("").to_lowercase();
        if url_lc.contains(&q) || title_lc.contains(&q) {
            let display = title.unwrap_or_else(|| url.clone());
            results.push((url.clone(), display));
            seen.insert(url);
        }
    }

    for (url, title, _) in history.recent(200) {
        if seen.contains(&url) {
            continue;
        }
        let url_lc = url.to_lowercase();
        let title_lc = title.as_deref().unwrap_or("").to_lowercase();
        if url_lc.contains(&q) || title_lc.contains(&q) {
            let display = title.unwrap_or_else(|| url.clone());
            results.push((url.clone(), display));
            seen.insert(url);
        }
    }

    results.truncate(8);
    results
}


pub(crate) fn make_suggestion_button(
    url: &str,
    title: &str,
    popover: &Popover,
    url_entry: &Entry,
    suppress: Rc<Cell<bool>>,
    notebook: &Notebook,
) -> Button {
    let btn = Button::new();
    btn.add_css_class("flat");
    btn.set_halign(Align::Fill);
    btn.set_hexpand(true);
    btn.set_size_request(500, -1);
    btn.set_can_focus(false);

    let inner = GtkBox::new(Orientation::Vertical, 2);
    inner.set_margin_top(6);
    inner.set_margin_bottom(6);
    inner.set_margin_start(8);
    inner.set_margin_end(8);
    inner.set_hexpand(true);

    let title_label = Label::new(Some(title));
    title_label.set_xalign(0.0);
    title_label.set_ellipsize(EllipsizeMode::End);
    title_label.set_hexpand(true);
    inner.append(&title_label);

    let url_label = Label::new(Some(url));
    url_label.set_xalign(0.0);
    url_label.set_ellipsize(EllipsizeMode::End);
    url_label.add_css_class("dim-label");
    url_label.set_hexpand(true);
    inner.append(&url_label);

    btn.set_child(Some(&inner));

    let popover_clone = popover.clone();
    let url_entry_clone = url_entry.clone();
    let url_str = url.to_string();
    let suppress_clone = suppress;
    let notebook_clone = notebook.clone();

    btn.connect_clicked(move |_| {
        popover_clone.popdown();
        suppress_clone.set(true);
        url_entry_clone.set_text(&url_str);
        suppress_clone.set(false);
        if let Some(wv) = get_current_webview(&notebook_clone) {
            wv.load_uri(&url_str);
        }
    });

    btn
}


pub(crate) fn fill_sidebar_list(
    listbox: &ListBox,
    rows: &[(String, Option<String>)],
    filter_text: &str,
    empty_text: &str,
    empty_filtered_text: &str,
    notebook: &Notebook,
    remove_fn: Rc<dyn Fn(&str)>,
    remove_menu_label: &str,
    create_tab_fn: Rc<dyn Fn(&str)>,
    refresh_fn: Rc<dyn Fn()>,
) {
    while let Some(child) = listbox.first_child() {
        listbox.remove(&child);
    }

    let filtered: Vec<&(String, Option<String>)> = if filter_text.is_empty() {
        rows.iter().collect()
    } else {
        rows.iter()
            .filter(|(url, title)| {
                url.to_lowercase().contains(filter_text)
                    || title
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(filter_text)
            })
            .collect()
    };

    if filtered.is_empty() {
        let empty = Label::new(Some(if filter_text.is_empty() {
            empty_text
        } else {
            empty_filtered_text
        }));
        empty.add_css_class("dim-label");
        empty.set_margin_top(8);
        empty.set_margin_bottom(8);
        empty.set_margin_start(8);
        listbox.append(&empty);
        return;
    }

    for (url, title) in filtered {
        let label_text = title.clone().unwrap_or_else(|| url.clone());

        let label = Label::new(Some(&label_text));
        label.set_xalign(0.0);
        label.set_hexpand(true);
        label.set_ellipsize(EllipsizeMode::End);

        let btn = Button::new();
        btn.set_child(Some(&label));
        btn.add_css_class("flat");
        btn.set_halign(Align::Fill);
        btn.set_hexpand(true);

        let (popover_menu, context_box, context_picture) = create_frosted_context_menu(&btn);
        {
            let url_c = url.clone();
            let ctf = create_tab_fn.clone();
            add_context_item(
                &context_box,
                &popover_menu,
                tr("Открыть в новой вкладке", "Open in New Tab"),
                true,
                move || ctf(&url_c),
            );
        }
        {
            let url_c = url.clone();
            let rmf = remove_fn.clone();
            let rf = refresh_fn.clone();
            add_context_item(
                &context_box,
                &popover_menu,
                remove_menu_label,
                true,
                move || {
                    rmf(&url_c);
                    rf();
                },
            );
        }

        let gesture = GestureClick::new();
        gesture.set_button(3);
        let pm = popover_menu.clone();
        let pic = context_picture.clone();
        let nb_menu = notebook.clone();
        gesture.connect_pressed(move |_, x, y, _| {
            if let Some(win) = nb_menu
                .root()
                .and_then(|root| root.downcast::<ApplicationWindow>().ok())
            {
                let rect = gdk::Rectangle::new(x as i32, y as i32, 1, 1);
                show_frosted_context_menu(&pm, &context_box, &pic, win.upcast_ref::<Window>(), Some(&rect));
            } else {
                pm.popup();
            }
        });
        btn.add_controller(gesture);

        let url_clone = url.clone();
        let notebook_clone = notebook.clone();
        btn.connect_clicked(move |_| {
            if let Some(wv) = get_current_webview(&notebook_clone) {
                wv.load_uri(&url_clone);
            }
        });

        listbox.append(&btn);
    }
}


pub(crate) fn refresh_sidebar(
    bookmarks_list: &ListBox,
    reading_list_box: &ListBox,
    search: &Entry,
    bookmarks: Rc<Bookmarks>,
    reading_list: Rc<ReadingList>,
    notebook: &Notebook,
    create_tab_fn: Rc<dyn Fn(&str)>,
    refresh_fn: Rc<dyn Fn()>,
) {
    let filter_text = search.text().to_string().to_lowercase();

    let remove_bookmark_fn: Rc<dyn Fn(&str)> = {
        let b = bookmarks.clone();
        Rc::new(move |url: &str| b.remove(url))
    };
    fill_sidebar_list(
        bookmarks_list,
        &bookmarks.list_all(),
        &filter_text,
        tr("Закладок пока нет", "No bookmarks yet"),
        tr(tr("Ничего не найдено", "Nothing found"), "Nothing found"),
        notebook,
        remove_bookmark_fn,
        tr("Удалить из закладок", "Remove Bookmark"),
        create_tab_fn.clone(),
        refresh_fn.clone(),
    );

    let remove_reading_fn: Rc<dyn Fn(&str)> = {
        let r = reading_list.clone();
        Rc::new(move |url: &str| r.remove(url))
    };
    fill_sidebar_list(
        reading_list_box,
        &reading_list.list_all(),
        &filter_text,
        tr("Список для чтения пуст", "Reading list is empty"),
        tr("Ничего не найдено", "Nothing found"),
        notebook,
        remove_reading_fn,
        tr("Удалить из списка для чтения", "Remove from Reading List"),
        create_tab_fn,
        refresh_fn,
    );
}


pub(crate) fn render_history_list(
    listbox: &ListBox,
    all_rows: &[(String, Option<String>, String)],
    filter: &str,
    notebook: &Notebook,
    dialog: &Window,
) {
    while let Some(child) = listbox.first_child() {
        listbox.remove(&child);
    }

    let f = filter.trim().to_lowercase();
    let filtered: Vec<&(String, Option<String>, String)> = if f.is_empty() {
        all_rows.iter().collect()
    } else {
        all_rows
            .iter()
            .filter(|(url, title, _)| {
                url.to_lowercase().contains(f.as_str())
                    || title
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(f.as_str())
            })
            .collect()
    };

    if filtered.is_empty() {
        let empty = Label::new(Some(if f.is_empty() {
            tr("История пуста", "History is empty")
        } else {
            tr("Ничего не найдено", "Nothing found")
        }));
        empty.set_margin_top(20);
        empty.set_margin_bottom(20);
        listbox.append(&empty);
        return;
    }

    for (url, title, _visited_at) in filtered {
        let label_text = format!("{} — {}", title.as_deref().unwrap_or(tr("Без названия", "Untitled")), url);
        let row_button = Button::with_label(&label_text);
        row_button.add_css_class("flat");
        row_button.set_halign(Align::Start);

        let url_clone = url.clone();
        let notebook_clone = notebook.clone();
        let dialog_clone = dialog.clone();
        row_button.connect_clicked(move |_| {
            if let Some(wv) = get_current_webview(&notebook_clone) {
                wv.load_uri(&url_clone);
            }
            dialog_clone.close();
        });

        listbox.append(&row_button);
    }
}


pub(crate) fn show_history(parent: &ApplicationWindow, notebook: &Notebook, history: &History) {
    let dialog = Window::new();
    dialog.set_title(Some(tr("История посещений", "History")));
    dialog.set_default_size(700, 500);
    dialog.set_transient_for(Some(parent));
    dialog.set_modal(true);

    let vbox = GtkBox::new(Orientation::Vertical, 0);
    dialog.set_child(Some(&vbox));

    let search_entry = Entry::new();
    attach_frosted_edit_menu(&search_entry, &dialog);
    search_entry.set_placeholder_text(Some(tr("Поиск по истории…", "Search history…")));
    search_entry.set_margin_top(8);
    search_entry.set_margin_bottom(8);
    search_entry.set_margin_start(8);
    search_entry.set_margin_end(8);
    vbox.append(&search_entry);

    let scrolled = ScrolledWindow::new();
    scrolled.set_vexpand(true);
    scrolled.set_hexpand(true);
    vbox.append(&scrolled);

    let listbox = ListBox::new();
    listbox.set_selection_mode(SelectionMode::None);
    scrolled.set_child(Some(&listbox));

    let all_rows = history.recent(200);
    render_history_list(&listbox, &all_rows, "", notebook, &dialog);

    let listbox_clone = listbox.clone();
    let all_rows_clone = all_rows.clone();
    let notebook_clone = notebook.clone();
    let dialog_clone = dialog.clone();
    search_entry.connect_changed(move |entry| {
        render_history_list(
            &listbox_clone,
            &all_rows_clone,
            &entry.text().to_string(),
            &notebook_clone,
            &dialog_clone,
        );
    });

    dialog.present();
}
