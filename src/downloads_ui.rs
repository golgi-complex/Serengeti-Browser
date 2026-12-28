use crate::*;

pub(crate) fn is_risky_download(filename: &str) -> bool {
    let lower = filename.to_lowercase();
    [
        ".exe", ".msi", ".bat", ".cmd", ".com", ".scr", ".ps1", ".sh", ".appimage", ".dmg",
        ".pkg", ".deb", ".rpm", ".apk", ".jar", ".zip", ".rar", ".7z",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}


pub(crate) fn start_download_save(
    download: webkit6::Download,
    suggested_filename: String,
    window: ApplicationWindow,
    downloads_signal: Rc<RefCell<Downloads>>,
    settings_for_downloads: Rc<Settings>,
    app_for_downloads: Application,
) {
    // Спрашиваем пользователя, куда сохранить файл (как «Сохранить как…» в Safari).
    let dialog = FileDialog::new();
    dialog.set_title(tr("Сохранить файл", "Save File"));
    dialog.set_modal(true);
    dialog.set_initial_name(Some(&suggested_filename));
    let initial_folder = gio::File::for_path(downloads::downloads_dir());
    dialog.set_initial_folder(Some(&initial_folder));

    dialog.save(
        Some(&window),
        None::<&gio::Cancellable>,
        move |result| {
            let file = match result {
                Ok(file) => file,
                Err(_) => {
                    download.cancel();
                    return;
                }
            };
            let Some(path) = file.path() else {
                download.cancel();
                return;
            };
            let filename = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("download")
                .to_string();

            download.set_allow_overwrite(true);
            download.set_destination(&path.to_string_lossy());

            let id = downloads_signal.borrow_mut().add(filename, path);
            write_downloads_page(&settings_for_downloads, &downloads_signal.borrow());
            refresh_downloads_tabs(Some(&app_for_downloads), &downloads_signal);

            let downloads_progress = downloads_signal.clone();
            let app_progress = app_for_downloads.clone();
            download.connect_received_data(move |d, _length| {
                let progress = d.estimated_progress();
                downloads_progress
                    .borrow_mut()
                    .update_progress(id, progress);
                refresh_downloads_tabs(Some(&app_progress), &downloads_progress);
            });

            let downloads_finished = downloads_signal.clone();
            let settings_finished = settings_for_downloads.clone();
            let app_finished = app_for_downloads.clone();
            download.connect_finished(move |_d| {
                downloads_finished.borrow_mut().mark_finished(id);
                write_downloads_page(&settings_finished, &downloads_finished.borrow());
                refresh_downloads_tabs(Some(&app_finished), &downloads_finished);
            });

            let downloads_failed = downloads_signal.clone();
            let settings_failed = settings_for_downloads.clone();
            let app_failed = app_for_downloads.clone();
            download.connect_failed(move |_d, _err| {
                downloads_failed.borrow_mut().mark_failed(id);
                write_downloads_page(&settings_failed, &downloads_failed.borrow());
                refresh_downloads_tabs(Some(&app_failed), &downloads_failed);
            });
        },
    );
}


pub(crate) fn downloads_json(downloads: &Downloads) -> String {
    let mut out = String::from("[");
    for (index, item) in downloads.items.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let status = match item.status {
            DownloadStatus::InProgress => "in_progress",
            DownloadStatus::Completed => "completed",
            DownloadStatus::Failed => "failed",
        };
        out.push_str(&format!("{{\"id\":{},\"filename\":", item.id));
        out.push_str(&json_string(&item.filename));
        out.push_str(",\"path\":");
        out.push_str(&json_string(&item.path.to_string_lossy()));
        out.push_str(",\"progress\":");
        out.push_str(&format!("{:.4}", item.progress.clamp(0.0, 1.0)));
        out.push_str(",\"status\":");
        out.push_str(&json_string(status));
        out.push('}');
    }
    out.push(']');
    out
}


/// Генерирует внутреннюю страницу загрузок downloads.html в папке пользовательских данных.
pub(crate) fn write_downloads_page(settings: &Settings, downloads: &Downloads) {
    let template_path = template_file("downloads.html");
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

    let html = template
        .replace("__LANG__", language_code(settings))
        .replace("__PAGE_TITLE__", tr("Загрузки", "Downloads"))
        .replace("__THEME__", theme)
        .replace(
            "__TRANSPARENCY__",
            if transparency_enabled(settings) { "on" } else { "off" },
        )
        .replace("__DOWNLOADS_JSON__", &downloads_json(downloads));

    let output_path = downloads_page_output_path();
    if let Some(parent) = output_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(output_path, html);
}


/// Обновляет открытые вкладки «Загрузки» без перезагрузки страницы.
pub(crate) fn refresh_downloads_tabs(app: Option<&Application>, downloads: &Rc<RefCell<Downloads>>) {
    let Some(app) = app else {
        return;
    };
    let json = downloads_json(&downloads.borrow());
    let script = format!(
        "window.serengetiUpdateDownloads && window.serengetiUpdateDownloads({});",
        json
    );
    for window in app.windows() {
        let mut webviews = Vec::new();
        collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut webviews);
        for webview in webviews {
            if webview
                .uri()
                .map(|uri| is_downloads_page(&uri))
                .unwrap_or(false)
            {
                webview.evaluate_javascript(
                    &script,
                    None,
                    None,
                    None::<&gio::Cancellable>,
                    |_| {},
                );
            }
        }
    }
}
