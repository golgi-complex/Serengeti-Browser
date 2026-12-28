use crate::*;

pub(crate) fn show_text_window(parent: &ApplicationWindow, title: &str, text: &str) {
    let window = gtk4::Window::new();
    window.set_title(Some(title));
    window.set_transient_for(Some(parent));
    window.set_default_size(820, 620);
    let scroller = ScrolledWindow::new();
    scroller.set_hexpand(true);
    scroller.set_vexpand(true);
    let view = gtk4::TextView::new();
    view.set_editable(false);
    view.set_cursor_visible(false);
    view.set_monospace(true);
    view.set_wrap_mode(gtk4::WrapMode::Char);
    view.buffer().set_text(text);
    scroller.set_child(Some(&view));
    window.set_child(Some(&scroller));
    window.present();
}


pub(crate) fn get_current_webview(notebook: &Notebook) -> Option<WebView> {
    notebook
        .current_page()
        .and_then(|page_num| notebook.nth_page(Some(page_num)))
        .and_then(|w| w.downcast::<WebView>().ok())
}


pub(crate) fn latin_keyval(keycode: u32) -> Option<Key> {
    let display = gdk::Display::default()?;
    let entries = display.map_keycode(keycode)?;
    for (key, keyval) in entries {
        if key.group() == 0 {
            return Some(keyval);
        }
    }
    None
}


pub(crate) fn initial_tab_url(settings: &Settings) -> String {
    let home = settings.get("home_page", "");
    if home.trim().is_empty() {
        start_page_uri().to_string()
    } else {
        home
    }
}


pub(crate) fn url_from_input(input: &str, search_engine: &str) -> String {
    let input = input.trim();
    if input.is_empty() {
        return String::new();
    }
    if input.contains("://") {
        return input.to_string();
    }
    if input.contains('.') && !input.contains(' ') {
        return format!("https://{}", input);
    }
    let encoded: String = url::form_urlencoded::byte_serialize(input.as_bytes()).collect();
    match search_engine {
        "duckduckgo" => format!("https://duckduckgo.com/?q={}", encoded),
        "yandex" => format!("https://yandex.ru/search/?text={}", encoded),
        "bing" => format!("https://www.bing.com/search?q={}", encoded),
        _ => format!("https://www.google.com/search?q={}", encoded),
    }
}


pub(crate) fn symbolic_icon(icon_name: &str, pixel_size: i32) -> Image {
    let image = Image::new();
    image.set_icon_name(Some(icon_name));
    image.set_pixel_size(pixel_size);
    image
}


pub(crate) fn share_icon_file(dark: bool) -> std::path::PathBuf {
    let name = if dark {
        "share-up-dark.svg"
    } else {
        "share-up.svg"
    };
    resource_file("icons").join(name)
}


pub(crate) fn share_icon(dark: bool) -> Image {
    let image = gtk4::Image::from_file(&share_icon_file(dark));
    image.set_pixel_size(16);
    image.add_css_class("share-icon");
    image
}


pub(crate) fn share_button(dark: bool) -> Button {
    let button = Button::new();
    button.add_css_class("flat");
    button.set_child(Some(&share_icon(dark)));
    button
}


pub(crate) fn update_share_icons(window: &Window, dark: bool) {
    let texture = gdk::Texture::from_filename(&share_icon_file(dark)).ok();
    let mut stack = vec![window.clone().upcast::<gtk4::Widget>()];
    while let Some(widget) = stack.pop() {
        if widget.has_css_class("share-icon") {
            if let Some(image) = widget.downcast_ref::<Image>() {
                match texture.as_ref() {
                    Some(texture) => image.set_paintable(Some(texture)),
                    None => image.set_paintable(None::<&gdk::Texture>),
                }
            }
        }
        let mut child = widget.first_child();
        while let Some(current) = child {
            stack.push(current.clone());
            child = current.next_sibling();
        }
    }
}


pub(crate) fn crop_transparent_texture(source: &gdk::Texture) -> Option<gdk::Texture> {
    let sw = source.width() as usize;
    let sh = source.height() as usize;
    if sw == 0 || sh == 0 {
        return None;
    }
    let mut data = vec![0u8; sw * sh * 4];
    source.download(&mut data, sw * 4);
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (sw, sh, 0usize, 0usize);
    let mut found = false;
    for y in 0..sh {
        for x in 0..sw {
            if data[(y * sw + x) * 4 + 3] > 8 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                found = true;
            }
        }
    }
    if !found || (min_x == 0 && min_y == 0 && max_x + 1 == sw && max_y + 1 == sh) {
        return None;
    }
    let cw = max_x - min_x + 1;
    let ch = max_y - min_y + 1;
    let mut out = vec![0u8; cw * ch * 4];
    for y in 0..ch {
        let src_start = ((min_y + y) * sw + min_x) * 4;
        out[y * cw * 4..(y + 1) * cw * 4]
            .copy_from_slice(&data[src_start..src_start + cw * 4]);
    }
    let bytes = glib::Bytes::from_owned(out);
    let texture = gdk::MemoryTexture::new(
        cw as i32,
        ch as i32,
        source.format(),
        &bytes,
        cw * 4,
    );
    Some(texture.upcast())
}


pub(crate) fn icon_button(icon_name: &str) -> Button {
    let button = Button::new();
    button.add_css_class("flat");
    button.set_child(Some(&symbolic_icon(icon_name, 16)));
    button
}


pub(crate) fn set_button_icon(button: &Button, icon_name: &str) {
    if let Some(child) = button.child() {
        if let Some(image) = child.downcast_ref::<Image>() {
            image.set_icon_name(Some(icon_name));
            return;
        }
    }
    button.set_child(Some(&symbolic_icon(icon_name, 16)));
}


pub(crate) fn update_bookmark_button(button: &Button, uri: Option<&str>, bookmarks: &Bookmarks) {
    match uri {
        Some(u) if !u.is_empty() && !is_internal_page(u) && bookmarks.is_bookmarked(u) => {
            set_button_icon(button, "starred-symbolic");
            button.set_tooltip_text(Some(tr("Удалить из закладок (Ctrl+D)", "Remove Bookmark (Ctrl+D)")));
        }
        _ => {
            set_button_icon(button, "non-starred-symbolic");
            button.set_tooltip_text(Some(tr("Добавить в закладки (Ctrl+D)", "Add Bookmark (Ctrl+D)")));
        }
    }
}


pub(crate) fn update_reading_list_button(button: &Button, uri: Option<&str>, reading_list: &ReadingList) {
    set_button_icon(button, "user-bookmarks-symbolic");
    match uri {
        Some(u) if !u.is_empty() && !is_internal_page(u) && reading_list.is_in_list(u) => {
            button.add_css_class("active");
            button.set_tooltip_text(Some(tr("Удалить из списка для чтения (Ctrl+Shift+L)", "Remove from Reading List (Ctrl+Shift+L)")));
        }
        _ => {
            button.remove_css_class("active");
            button.set_tooltip_text(Some(tr("Добавить в список для чтения (Ctrl+Shift+L)", "Add to Reading List (Ctrl+Shift+L)")));
        }
    }
}


pub(crate) fn copy_text_to_clipboard(text: &str) {
    if let Some(display) = gdk::Display::default() {
        display.clipboard().set_text(text);
    }
}


pub(crate) fn copy_image_to_clipboard(uri: &str) {
    let file = gio::File::for_uri(uri);
    file.load_bytes_async(None::<&gio::Cancellable>, move |result| {
        let Ok((bytes, _etag)) = result else {
            return;
        };
        if let Ok(texture) = gdk::Texture::from_bytes(&bytes) {
            if let Some(display) = gdk::Display::default() {
                display.clipboard().set_texture(&texture);
            }
        }
    });
}


pub(crate) fn clear_container(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}


pub(crate) fn percent_encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{:02X}", byte)),
        }
    }
    out
}


pub(crate) fn open_mailto(subject: &str, body: &str) {
    let uri = format!(
        "mailto:?subject={}&body={}",
        percent_encode_uri_component(subject),
        percent_encode_uri_component(body)
    );
    let _ = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>);
}


pub(crate) fn sanitize_filename(name: &str, fallback: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim().to_string();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}


/// Локализованное имя виртуального принтера «Print to File» из GTK 4.
pub(crate) fn print_to_file_printer_name() -> String {
    use std::ffi::{CStr, c_char};
    unsafe extern "C" {
        fn dgettext(domain: *const c_char, msgid: *const c_char) -> *mut c_char;
    }
    let translated = unsafe {
        dgettext(
            b"gtk40\0".as_ptr() as *const c_char,
            b"Print to File\0".as_ptr() as *const c_char,
        )
    };
    if translated.is_null() {
        "Print to File".to_string()
    } else {
        unsafe { CStr::from_ptr(translated) }
            .to_string_lossy()
            .to_string()
    }
}


pub(crate) fn page_suggested_filename(webview: &WebView, extension: &str) -> String {
    let title = webview
        .title()
        .map(|t| t.to_string())
        .unwrap_or_default();
    let host = webview
        .uri()
        .and_then(|uri| site_host_from_uri(&uri.to_string()))
        .unwrap_or_default();
    let base = if !title.trim().is_empty() {
        title
    } else if !host.is_empty() {
        host
    } else {
        "page".to_string()
    };
    format!("{}.{}", sanitize_filename(&base, "page"), extension)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_url_and_search_inputs() {
        assert_eq!(url_from_input("", "google"), "");
        assert_eq!(
            url_from_input("  https://example.com/a b  ", "google"),
            "https://example.com/a b"
        );
        assert_eq!(
            url_from_input("example.com", "google"),
            "https://example.com"
        );
        assert_eq!(
            url_from_input("hello world", "google"),
            "https://www.google.com/search?q=hello+world"
        );
        assert_eq!(
            url_from_input("hello", "duckduckgo"),
            "https://duckduckgo.com/?q=hello"
        );
        assert_eq!(
            url_from_input("hello", "yandex"),
            "https://yandex.ru/search/?text=hello"
        );
        assert_eq!(
            url_from_input("hello", "bing"),
            "https://www.bing.com/search?q=hello"
        );
    }

    #[test]
    fn sanitizes_filenames() {
        assert_eq!(
            sanitize_filename("  report:2026?.pdf  ", "download"),
            "report_2026_.pdf"
        );
        assert_eq!(sanitize_filename("a/b\\c", "download"), "a_b_c");
        assert_eq!(sanitize_filename("...", "download"), "download");
    }
}
