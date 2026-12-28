use crate::*;

pub(crate) fn add_context_item<F: Fn() + 'static>(
    menu_box: &GtkBox,
    popover: &Popover,
    label: &str,
    enabled: bool,
    action: F,
) -> Button {
    let button = Button::new();
    button.add_css_class("flat");
    button.add_css_class("menubar-item");
    button.set_halign(Align::Fill);
    button.set_hexpand(true);
    button.set_can_focus(false);
    button.set_sensitive(enabled);

    let label_widget = Label::new(Some(label));
    label_widget.set_xalign(0.0);
    label_widget.set_hexpand(true);
    button.set_child(Some(&label_widget));

    let popover_clone = popover.clone();
    button.connect_clicked(move |_| {
        popover_clone.popdown();
        action();
    });

    menu_box.append(&button);
    button
}


pub(crate) fn set_context_item_label(button: &Button, text: &str) {
    if let Some(child) = button.child() {
        if let Some(label) = child.downcast_ref::<Label>() {
            label.set_text(text);
        }
    }
}


pub(crate) fn add_context_separator(menu_box: &GtkBox) {
    let separator = Separator::new(Orientation::Horizontal);
    separator.add_css_class("menubar-separator");
    menu_box.append(&separator);
}


/// Пункт меню «Поделиться» с иконкой слева, как в меню Safari.
pub(crate) fn add_share_item<F: Fn() + 'static>(
    menu_box: &GtkBox,
    popover: &Popover,
    icon_name: &str,
    label: &str,
    enabled: bool,
    action: F,
) -> Button {
    let button = Button::new();
    button.add_css_class("flat");
    button.add_css_class("menubar-item");
    button.add_css_class("share-item");
    button.set_halign(Align::Fill);
    button.set_hexpand(true);
    button.set_can_focus(false);
    button.set_sensitive(enabled);

    let row = GtkBox::new(Orientation::Horizontal, 10);
    row.set_valign(Align::Center);
    let icon = symbolic_icon(icon_name, 16);
    icon.add_css_class("share-item-icon");
    row.append(&icon);
    let label_widget = Label::new(Some(label));
    label_widget.set_xalign(0.0);
    label_widget.set_hexpand(true);
    label_widget.set_ellipsize(EllipsizeMode::End);
    row.append(&label_widget);
    button.set_child(Some(&row));

    let popover_clone = popover.clone();
    button.connect_clicked(move |_| {
        popover_clone.popdown();
        action();
    });

    menu_box.append(&button);
    button
}


pub(crate) fn rounded_corner_alpha(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let cx = if x < r {
        r
    } else if x > w - r {
        w - r
    } else {
        x
    };
    let cy = if y < r {
        r
    } else if y > h - r {
        h - r
    } else {
        y
    };
    let dx = x - cx;
    let dy = y - cy;
    let dist = (dx * dx + dy * dy).sqrt();
    (r - dist + 0.5).clamp(0.0, 1.0)
}


pub(crate) fn box_blur_horizontal(src: &[u8], dst: &mut [u8], w: usize, h: usize, radius: usize) {
    let window = (radius * 2 + 1) as u32;
    let wi = w as isize;
    for y in 0..h {
        let row = y * w * 4;
        let mut sums = [0u32; 4];
        for i in -(radius as isize)..=(radius as isize) {
            let x = i.clamp(0, wi - 1) as usize;
            let idx = row + x * 4;
            for c in 0..4 {
                sums[c] += src[idx + c] as u32;
            }
        }
        for x in 0..w {
            let d = row + x * 4;
            for c in 0..4 {
                dst[d + c] = (sums[c] / window) as u8;
            }
            let out_x = (x as isize - radius as isize).clamp(0, wi - 1) as usize;
            let in_x = (x as isize + radius as isize + 1).clamp(0, wi - 1) as usize;
            let io = row + out_x * 4;
            let ii = row + in_x * 4;
            for c in 0..4 {
                sums[c] = sums[c].saturating_sub(src[io + c] as u32) + src[ii + c] as u32;
            }
        }
    }
}


pub(crate) fn box_blur_vertical(src: &[u8], dst: &mut [u8], w: usize, h: usize, radius: usize) {
    let window = (radius * 2 + 1) as u32;
    let hi = h as isize;
    for x in 0..w {
        let mut sums = [0u32; 4];
        for i in -(radius as isize)..=(radius as isize) {
            let y = i.clamp(0, hi - 1) as usize;
            let idx = (y * w + x) * 4;
            for c in 0..4 {
                sums[c] += src[idx + c] as u32;
            }
        }
        for y in 0..h {
            let d = (y * w + x) * 4;
            for c in 0..4 {
                dst[d + c] = (sums[c] / window) as u8;
            }
            let out_y = (y as isize - radius as isize).clamp(0, hi - 1) as usize;
            let in_y = (y as isize + radius as isize + 1).clamp(0, hi - 1) as usize;
            let io = (out_y * w + x) * 4;
            let ii = (in_y * w + x) * 4;
            for c in 0..4 {
                sums[c] = sums[c].saturating_sub(src[io + c] as u32) + src[ii + c] as u32;
            }
        }
    }
}


/// Во сколько раз уменьшается область под меню перед размытием.
pub(crate) const FROSTED_DOWNSAMPLE: f64 = 3.0;

/// Радиус box-blur в пикселях уменьшенной текстуры (≈18 px в исходном масштабе).
pub(crate) const FROSTED_BLUR_RADIUS: usize = 7;

/// Двух проходов при уменьшении достаточно для визуально близкого к трём проходам результата.
pub(crate) const FROSTED_BLUR_PASSES: usize = 2;


/// Создаёт размытую и тонированную текстуру уменьшенной области под меню.
pub(crate) fn make_frosted_texture(
    source: &gdk::Texture,
    out_w: i32,
    out_h: i32,
    dark: bool,
) -> Option<gdk::Texture> {
    let w = source.width() as usize;
    let h = source.height() as usize;
    if w == 0 || h == 0 || out_w <= 1 || out_h <= 1 {
        return None;
    }

    let mut img = vec![0u8; w * h * 4];
    source.download(&mut img, w * 4);

    // Меньшее разрешение области меню + два прохода вместо трёх.
    let mut tmp = vec![0u8; w * h * 4];
    for _ in 0..FROSTED_BLUR_PASSES {
        box_blur_horizontal(&img, &mut tmp, w, h, FROSTED_BLUR_RADIUS);
        box_blur_vertical(&tmp, &mut img, w, h, FROSTED_BLUR_RADIUS);
    }

    // Safari-стекло: повышенная насыщенность (vibrancy) и лёгкая тонировка.
    let (tb, tg, tr, ta): (f32, f32, f32, f32) = if dark {
        (34.0, 34.0, 37.0, 0.744)
    } else {
        (248.0, 249.0, 252.0, 0.672)
    };
    let saturation = 1.85f32;
    let scale_x = w as f32 / out_w as f32;
    let scale_y = h as f32 / out_h as f32;
    let corner_radius = 12.0 * ((scale_x + scale_y) * 0.5);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let mut b = img[i] as f32;
            let mut g = img[i + 1] as f32;
            let mut r = img[i + 2] as f32;
            // Насыщенность вокруг яркости — цвета из-под стекла становятся живее.
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            r = (luma + (r - luma) * saturation).clamp(0.0, 255.0);
            g = (luma + (g - luma) * saturation).clamp(0.0, 255.0);
            b = (luma + (b - luma) * saturation).clamp(0.0, 255.0);
            let b = b * (1.0 - ta) + tb * ta;
            let g = g * (1.0 - ta) + tg * ta;
            let r = r * (1.0 - ta) + tr * ta;
            let a = img[i + 3] as f32 * (1.0 - ta) + 255.0 * ta;
            let mask = rounded_corner_alpha(
                x as f32 + 0.5,
                y as f32 + 0.5,
                w as f32,
                h as f32,
                corner_radius,
            );
            img[i] = (b * mask).round().clamp(0.0, 255.0) as u8;
            img[i + 1] = (g * mask).round().clamp(0.0, 255.0) as u8;
            img[i + 2] = (r * mask).round().clamp(0.0, 255.0) as u8;
            img[i + 3] = (a * mask).round().clamp(0.0, 255.0) as u8;
        }
    }

    let bytes = glib::Bytes::from_owned(img);
    let texture = gdk::MemoryTexture::new(
        w as i32,
        h as i32,
        gdk::MemoryFormat::B8g8r8a8Premultiplied,
        &bytes,
        w * 4,
    );
    Some(texture.upcast())
}


/// Создаёт непрозрачную текстуру поповера для режима без прозрачности.
pub(crate) fn make_opaque_popover_texture(out_w: i32, out_h: i32, dark: bool) -> Option<gdk::Texture> {
    if out_w <= 1 || out_h <= 1 {
        return None;
    }
    let w = out_w as usize;
    let h = out_h as usize;
    let (tb, tg, tr): (f32, f32, f32) = if dark {
        (34.0, 34.0, 37.0)
    } else {
        (248.0, 249.0, 252.0)
    };
    let corner_radius = 12.0f32;
    let mut img = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let mask = rounded_corner_alpha(
                x as f32 + 0.5,
                y as f32 + 0.5,
                w as f32,
                h as f32,
                corner_radius,
            );
            img[i] = (tb * mask).round().clamp(0.0, 255.0) as u8;
            img[i + 1] = (tg * mask).round().clamp(0.0, 255.0) as u8;
            img[i + 2] = (tr * mask).round().clamp(0.0, 255.0) as u8;
            img[i + 3] = (255.0 * mask).round().clamp(0.0, 255.0) as u8;
        }
    }
    let bytes = glib::Bytes::from_owned(img);
    let texture = gdk::MemoryTexture::new(
        out_w,
        out_h,
        gdk::MemoryFormat::B8g8r8a8Premultiplied,
        &bytes,
        w * 4,
    );
    Some(texture.upcast())
}


pub(crate) fn apply_opaque_background(popover: &Popover, picture: &Picture, dark: bool) -> bool {
    let out_w = picture.width();
    let out_h = picture.height();
    if out_w <= 1 || out_h <= 1 {
        return false;
    }
    let Some(texture) = make_opaque_popover_texture(out_w, out_h, dark) else {
        return false;
    };
    popover.add_css_class("frosted-popover");
    picture.set_paintable(Some(&texture));
    true
}


#[derive(Clone)]
pub(crate) struct FrostedCapture {
    texture: gdk::Texture,
    region_x: f64,
    region_y: f64,
    region_w: f64,
    region_h: f64,
}


/// Координаты области под меню в системе координат содержимого окна.
pub(crate) fn frosted_content_region(
    popover: &Popover,
    picture: &Picture,
    window: &Window,
) -> Option<(f64, f64, f64, f64)> {
    let out_w = picture.width();
    let out_h = picture.height();
    if out_w <= 1 || out_h <= 1 {
        return None;
    }
    let surface = popover.surface()?;
    let popup = surface.downcast_ref::<gdk::Popup>()?;
    let pic_pos = picture.compute_point(popover, &gtk4::graphene::Point::new(0.0, 0.0))?;
    let content = window.child()?;
    let origin = content.compute_point(window, &gtk4::graphene::Point::new(0.0, 0.0))?;
    Some((
        popup.position_x() as f64 + pic_pos.x() as f64 - origin.x() as f64,
        popup.position_y() as f64 + pic_pos.y() as f64 - origin.y() as f64,
        out_w as f64,
        out_h as f64,
    ))
}


/// Снимает только область под меню и сразу в уменьшенном разрешении.
pub(crate) fn capture_content_region(
    window: &Window,
    region_x: f64,
    region_y: f64,
    region_w: f64,
    region_h: f64,
) -> Option<FrostedCapture> {
    let content = window.child()?;
    let width = content.width();
    let height = content.height();
    if width <= 0 || height <= 0 || region_w <= 0.0 || region_h <= 0.0 {
        return None;
    }
    let dark = Settings::new()
        .map(|s| theme_prefers_dark(&s))
        .unwrap_or_else(|_| system_prefers_dark());
    let (bg_r, bg_g, bg_b) = if dark {
        (31.0, 32.0, 35.0)
    } else {
        (233.0, 235.0, 239.0)
    };
    let background = gdk::RGBA::new(bg_r / 255.0, bg_g / 255.0, bg_b / 255.0, 1.0);
    let paintable = gtk4::WidgetPaintable::new(Some(&content));
    let snapshot = gtk4::Snapshot::new();
    snapshot.save();
    let inv = (1.0 / FROSTED_DOWNSAMPLE) as f32;
    snapshot.scale(inv, inv);
    snapshot.append_color(
        &background,
        &gtk4::graphene::Rect::new(0.0, 0.0, width as f32, height as f32),
    );
    paintable.snapshot(&snapshot, width as f64, height as f64);
    snapshot.restore();
    let node = snapshot.to_node()?;
    let renderer = content.native()?.renderer()?;
    let viewport = gtk4::graphene::Rect::new(
        (region_x / FROSTED_DOWNSAMPLE) as f32,
        (region_y / FROSTED_DOWNSAMPLE) as f32,
        (region_w / FROSTED_DOWNSAMPLE) as f32,
        (region_h / FROSTED_DOWNSAMPLE) as f32,
    );
    let texture = renderer.render_texture(&node, Some(&viewport));
    Some(FrostedCapture {
        texture,
        region_x,
        region_y,
        region_w,
        region_h,
    })
}


pub(crate) fn apply_frosted_background(
    popover: &Popover,
    picture: &Picture,
    capture: &FrostedCapture,
) -> bool {
    let out_w = picture.width();
    let out_h = picture.height();
    if out_w <= 1 || out_h <= 1 || popover.surface().is_none() {
        return false;
    }
    let dark = Settings::new()
        .map(|s| theme_prefers_dark(&s))
        .unwrap_or_else(|_| system_prefers_dark());
    let Some(texture) = make_frosted_texture(&capture.texture, out_w, out_h, dark) else {
        return false;
    };
    picture.set_paintable(Some(&texture));
    true
}


pub(crate) fn schedule_frosted_background(
    popover: Popover,
    picture: Picture,
    window: Window,
    captured: Option<FrostedCapture>,
    attempt: u32,
) {
    let delay = if attempt == 0 { 0 } else { 16 };
    glib::timeout_add_local_once(
        std::time::Duration::from_millis(delay),
        move || {
            let ready = popover.is_visible()
                && picture.width() > 1
                && picture.height() > 1
                && popover.surface().is_some();
            if !ready {
                if attempt < 40 {
                    schedule_frosted_background(popover, picture, window, captured, attempt + 1);
                }
                return;
            }
            let settings = Settings::new().ok();
            let transparency = settings
                .as_ref()
                .map(transparency_enabled)
                .unwrap_or(true);
            if !transparency {
                let dark = settings
                    .as_ref()
                    .map(theme_prefers_dark)
                    .unwrap_or_else(system_prefers_dark);
                if apply_opaque_background(&popover, &picture, dark) {
                    return;
                }
                if attempt < 40 {
                    schedule_frosted_background(popover, picture, window, captured, attempt + 1);
                }
                return;
            }
            let capture = match captured {
                Some(capture) => capture,
                None => {
                    let Some((rx, ry, rw, rh)) =
                        frosted_content_region(&popover, &picture, &window)
                    else {
                        if attempt < 40 {
                            schedule_frosted_background(popover, picture, window, None, attempt + 1);
                        }
                        return;
                    };
                    let Some(base) = capture_content_region(&window, rx, ry, rw, rh) else {
                        if attempt < 40 {
                            schedule_frosted_background(popover, picture, window, None, attempt + 1);
                        }
                        return;
                    };
                    if apply_frosted_background(&popover, &picture, &base) {
                        schedule_page_frosted_background(
                            popover.clone(),
                            picture.clone(),
                            window.clone(),
                            base,
                        );
                        return;
                    }
                    if attempt < 40 {
                        schedule_frosted_background(
                            popover,
                            picture,
                            window,
                            Some(base),
                            attempt + 1,
                        );
                    }
                    return;
                }
            };
            if apply_frosted_background(&popover, &picture, &capture) {
                return;
            }
            if attempt < 40 {
                schedule_frosted_background(
                    popover,
                    picture,
                    window,
                    Some(capture),
                    attempt + 1,
                );
            }
        },
    );
}


pub(crate) fn compose_page_into_capture(
    base: &FrostedCapture,
    window: &Window,
    wv_x: f64,
    wv_y: f64,
    wv_w: f64,
    wv_h: f64,
    page: &gdk::Texture,
) -> Option<FrostedCapture> {
    let bw = base.texture.width();
    let bh = base.texture.height();
    if bw <= 0 || bh <= 0 || base.region_w <= 0.0 || base.region_h <= 0.0 || wv_w <= 0.0 || wv_h <= 0.0 {
        return None;
    }
    let sx = bw as f64 / base.region_w;
    let sy = bh as f64 / base.region_h;
    let page_x = ((wv_x - base.region_x) * sx) as f32;
    let page_y = ((wv_y - base.region_y) * sy) as f32;
    let page_w = (wv_w * sx) as f32;
    let page_h = (wv_h * sy) as f32;

    let snapshot = gtk4::Snapshot::new();
    let bounds = gtk4::graphene::Rect::new(0.0, 0.0, bw as f32, bh as f32);
    snapshot.push_clip(&bounds);
    snapshot.append_texture(&base.texture, &bounds);
    snapshot.append_texture(
        page,
        &gtk4::graphene::Rect::new(page_x, page_y, page_w, page_h),
    );
    snapshot.pop();
    let node = snapshot.to_node()?;
    let content = window.child()?;
    let renderer = content.native()?.renderer()?;
    let texture = renderer.render_texture(&node, None);
    Some(FrostedCapture {
        texture,
        region_x: base.region_x,
        region_y: base.region_y,
        region_w: base.region_w,
        region_h: base.region_h,
    })
}


pub(crate) fn schedule_page_frosted_background(
    popover: Popover,
    picture: Picture,
    window: Window,
    base_capture: FrostedCapture,
) {
    let mut webviews = Vec::new();
    collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut webviews);
    let Some(webview) = webviews
        .into_iter()
        .find(|wv| wv.is_mapped() && wv.width() > 0 && wv.height() > 0)
    else {
        return;
    };
    let Some(content) = window.child() else {
        return;
    };
    let Some(origin) = webview.compute_point(
        &content,
        &gtk4::graphene::Point::new(0.0, 0.0),
    ) else {
        return;
    };
    let wv_x = origin.x() as f64;
    let wv_y = origin.y() as f64;
    let wv_w = webview.width() as f64;
    let wv_h = webview.height() as f64;
    let overlaps = base_capture.region_x < wv_x + wv_w
        && base_capture.region_x + base_capture.region_w > wv_x
        && base_capture.region_y < wv_y + wv_h
        && base_capture.region_y + base_capture.region_h > wv_y;
    if !overlaps {
        return;
    }

    webview.snapshot(
        SnapshotRegion::Visible,
        SnapshotOptions::NONE,
        None::<&gio::Cancellable>,
        move |result| {
            let Ok(page_texture) = result else {
                return;
            };
            if !popover.is_visible() {
                return;
            }
            let Some(composed) = compose_page_into_capture(
                &base_capture,
                &window,
                wv_x,
                wv_y,
                wv_w,
                wv_h,
                &page_texture,
            ) else {
                return;
            };
            schedule_frosted_background(
                popover.clone(),
                picture.clone(),
                window.clone(),
                Some(composed),
                0,
            );
        },
    );
}


pub(crate) fn create_frosted_popover(
    anchor: &impl IsA<gtk4::Widget>,
    css_class: &str,
) -> (Popover, gtk4::Overlay, Picture) {
    let popover = Popover::new();
    popover.set_parent(anchor);
    popover.set_has_arrow(false);
    popover.set_autohide(true);
    popover.set_position(PositionType::Bottom);
    popover.add_css_class(css_class);

    let overlay = gtk4::Overlay::new();
    overlay.set_overflow(gtk4::Overflow::Hidden);

    let picture = Picture::new();
    picture.set_content_fit(gtk4::ContentFit::Fill);
    picture.set_can_shrink(true);
    picture.set_hexpand(true);
    picture.set_vexpand(true);
    picture.set_halign(Align::Fill);
    picture.set_valign(Align::Fill);
    picture.set_can_target(false);
    overlay.set_child(Some(&picture));
    popover.set_child(Some(&overlay));
    (popover, overlay, picture)
}


pub(crate) fn create_frosted_context_menu(
    anchor: &impl IsA<gtk4::Widget>,
) -> (Popover, GtkBox, Picture) {
    let (popover, overlay, picture) = create_frosted_popover(anchor, "context-menu");
    // Контекстное меню использует то же стекло, рамку и тень, что и меню Serengeti.
    popover.add_css_class("frosted-popover");

    let menu_box = GtkBox::new(Orientation::Vertical, 0);
    menu_box.add_css_class("menubar-popover-box");
    menu_box.set_halign(Align::Fill);
    menu_box.set_valign(Align::Fill);
    overlay.add_overlay(&menu_box);

    (popover, menu_box, picture)
}


pub(crate) fn show_frosted_context_menu(
    popover: &Popover,
    content: &impl IsA<gtk4::Widget>,
    picture: &Picture,
    window: &Window,
    rect: Option<&gdk::Rectangle>,
) {
    let widget = content.upcast_ref::<gtk4::Widget>();
    let (_, nat_w, _, _) = widget.measure(Orientation::Horizontal, -1);
    let (_, nat_h, _, _) = widget.measure(Orientation::Vertical, nat_w.max(1));
    picture.set_size_request(nat_w.max(1), nat_h.max(1));

    if let Some(rect) = rect {
        popover.set_pointing_to(Some(rect));
    }
    popover.popup();
    schedule_frosted_background(
        popover.clone(),
        picture.clone(),
        window.clone(),
        None,
        0,
    );
}


pub(crate) fn editable_selection<E: IsA<gtk4::Editable>>(editable: &E) -> Option<(i32, i32, String)> {
    let (start, end) = editable.selection_bounds()?;
    if start == end {
        return None;
    }
    let (s, e) = if start < end { (start, end) } else { (end, start) };
    let text = editable.text();
    let len = text.chars().count() as i32;
    let s = s.clamp(0, len);
    let e = e.clamp(0, len);
    if s == e {
        return None;
    }
    let selected: String = text
        .chars()
        .skip(s as usize)
        .take((e - s) as usize)
        .collect();
    Some((s, e, selected))
}


/// Контекстное меню ПКМ для полей ввода: стандартное меню GTK не умеет
/// размывать фон, поэтому используем собственное матовое меню.
pub(crate) fn attach_frosted_edit_menu<E>(editable: &E, window: &Window)
where
    E: IsA<gtk4::Editable> + IsA<gtk4::Widget> + Clone + 'static,
{
    let (popover, menu_box, picture) = create_frosted_context_menu(editable);

    let cut_button = {
        let ed = editable.clone();
        add_context_item(
            &menu_box,
            &popover,
            tr("Вырезать", "Cut"),
            true,
            move || {
                if let Some((start, end, text)) = editable_selection(&ed) {
                    copy_text_to_clipboard(&text);
                    ed.delete_text(start, end);
                }
            },
        )
    };
    let copy_button = {
        let ed = editable.clone();
        add_context_item(
            &menu_box,
            &popover,
            tr("Копировать", "Copy"),
            true,
            move || {
                if let Some((_, _, text)) = editable_selection(&ed) {
                    copy_text_to_clipboard(&text);
                }
            },
        )
    };
    let paste_button = {
        let ed = editable.clone();
        add_context_item(
            &menu_box,
            &popover,
            tr("Вставить", "Paste"),
            true,
            move || {
                let ed2 = ed.clone();
                let clipboard = ed.clipboard();
                clipboard.read_text_async(None::<&gio::Cancellable>, move |res| {
                    if let Ok(Some(text)) = res {
                        let mut pos = if let Some((start, end, _)) = editable_selection(&ed2) {
                            ed2.delete_text(start, end);
                            start
                        } else {
                            ed2.position()
                        };
                        ed2.insert_text(text.as_str(), &mut pos);
                    }
                });
            },
        )
    };
    add_context_separator(&menu_box);
    let select_button = {
        let ed = editable.clone();
        add_context_item(
            &menu_box,
            &popover,
            tr("Выделить всё", "Select All"),
            true,
            move || {
                let len = ed.text().chars().count() as i32;
                ed.select_region(0, len);
            },
        )
    };

    let gesture = GestureClick::new();
    gesture.set_button(3);
    gesture.set_propagation_phase(PropagationPhase::Capture);
    let pm = popover.clone();
    let box_ref = menu_box.clone();
    let pic = picture.clone();
    let win = window.clone();
    let ed_focus = editable.clone();
    gesture.connect_pressed(move |gesture, _n, x, y| {
        gesture.set_state(gtk4::EventSequenceState::Claimed);
        ed_focus.grab_focus();
        set_context_item_label(&cut_button, tr("Вырезать", "Cut"));
        set_context_item_label(&copy_button, tr("Копировать", "Copy"));
        set_context_item_label(&paste_button, tr("Вставить", "Paste"));
        set_context_item_label(&select_button, tr("Выделить всё", "Select All"));
        let rect = gdk::Rectangle::new(x as i32, y as i32, 1, 1);
        show_frosted_context_menu(&pm, &box_ref, &pic, &win, Some(&rect));
    });
    editable.add_controller(gesture);
}
