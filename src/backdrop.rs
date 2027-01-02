//! On-demand blurred backdrop generation for the shell's frosted glass.
//!
//! The active page snapshot is downloaded as raw RGB pixels, scaled/blurred on
//! a worker thread (pure Rust, no PNG round-trip) and encoded to a small JPEG
//! on the main thread. Snapshots are only taken when glass actually overlaps
//! page pixels (full-bleed internal pages or open overlays); otherwise a tiny
//! solid window-color backdrop is used.

use crate::defaults;
use crate::state::{current_state, AppState};
use serde_json::json;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;
use webkit::prelude::*;

#[derive(Clone)]
struct BackdropSpec {
    view_w: f64,
    view_h: f64,
    frame: f64,
    sidebar_open: bool,
    full_bleed: bool,
    chrome_bottom: f64,
    dark: bool,
    private: bool,
    page_tint: Option<[u8; 3]>,
    width: usize,
    passes: usize,
    need_soft: bool,
    band: bool,
    band_page_h: f64,
    band_window_h: f64,
    scroll_ref: f64,
    max_shift: f64,
}

struct BackdropResult {
    url: String,
    soft_url: String,
    band: bool,
    band_height: f64,
    scroll_ref: f64,
    max_shift: f64,
}

fn backdrop_mode() -> &'static str {
    match std::env::var("SERENGETI_BACKDROP").ok().as_deref() {
        Some("off") | Some("0") | Some("OFF") => "off",
        Some("eco") | Some("ECO") | Some("low") => "eco",
        _ => "on",
    }
}

const BACKDROP_MIN_INTERVAL_MS: i64 = 8;

impl AppState {
    /// Called on layout changes, navigation, scroll and tab switches.
    /// Coalesces bursts while a snapshot is in flight and schedules a follow-up
    /// so scrolling updates the frosted backdrop on every available frame.
    pub fn kick_backdrop(&self, window_id: u32) {
        if !self.shell_bridge_ready.borrow().contains(&window_id) {
            return;
        }
        let now = defaults::now_ms();
        let (should, retry_delay) = {
            let mut windows = self.windows.borrow_mut();
            match windows.get_mut(&window_id) {
                Some(win) => {
                    if win.backdrop_in_flight {
                        win.backdrop_pending = true;
                        (false, None)
                    } else {
                        let elapsed = now - win.backdrop_last_ms;
                        if elapsed >= BACKDROP_MIN_INTERVAL_MS {
                            (true, None)
                        } else {
                            win.backdrop_pending = true;
                            (false, Some((BACKDROP_MIN_INTERVAL_MS - elapsed) as u64 + 1))
                        }
                    }
                }
                None => (false, None),
            }
        };
        if should {
            if let Some(state) = current_state() {
                state.refresh_backdrop_if_needed(window_id);
            }
        } else if let Some(delay) = retry_delay {
            if let Some(state) = current_state() {
                state.schedule_backdrop_retry(window_id, delay);
            }
        }
    }

    fn schedule_backdrop_retry(self: &Rc<Self>, window_id: u32, delay_ms: u64) {
        {
            let mut windows = self.windows.borrow_mut();
            let Some(win) = windows.get_mut(&window_id) else { return };
            if win.backdrop_retry_scheduled {
                return;
            }
            win.backdrop_retry_scheduled = true;
        }
        let state_cb = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(delay_ms), move || {
            let should = {
                let mut windows = state_cb.windows.borrow_mut();
                match windows.get_mut(&window_id) {
                    Some(win) => {
                        win.backdrop_retry_scheduled = false;
                        if win.backdrop_in_flight {
                            win.backdrop_pending = true;
                            false
                        } else {
                            win.backdrop_pending && win.backdrop_last_ms >= 0
                        }
                    }
                    None => false,
                }
            };
            if should {
                state_cb.refresh_backdrop_if_needed(window_id);
            }
        });
    }

    /// Periodic tick: only refresh full-bleed pages / active overlays.
    pub fn refresh_backdrop_if_needed(self: &Rc<Self>, window_id: u32) {
        if !self.shell_bridge_ready.borrow().contains(&window_id) {
            return;
        }
        if !self
            .settings()
            .get("liquidGlass")
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
        {
            return;
        }
        let (needs, visible, in_flight, native_skip) = {
            let windows = self.windows.borrow();
            let Some(win) = windows.get(&window_id) else { return };
            let needs = win.layout.full_bleed
                || win.layout.capture_all
                || win.layout.find_bar.is_some();
            let native_skip = win.layout.native_glass || win.layout.native_top_blur_only();
            (needs, win.window.is_visible(), win.backdrop_in_flight, native_skip)
        };
        if !visible {
            return;
        }
        if native_skip {
            return;
        }
        if backdrop_mode() == "off" || !needs {
            self.ensure_solid_backdrop(window_id);
            return;
        }
        if in_flight {
            return;
        }
        self.start_backdrop(window_id);
    }

    fn ensure_solid_backdrop(&self, window_id: u32) {
        let (dark, private, visible, page_tint, view_w, view_h) = {
            let windows = self.windows.borrow();
            let Some(win) = windows.get(&window_id) else { return };
            (
                self.dark_mode(),
                win.is_private,
                win.window.is_visible(),
                win.layout.page_tint,
                win.layout.viewport_w,
                win.layout.viewport_h,
            )
        };
        if !visible {
            return;
        }
        let kind = if private {
            "private"
        } else if dark {
            "dark"
        } else {
            "light"
        };
        let tint_key = match page_tint {
            Some([r, g, b]) if !private => format!("{},{},{}", r, g, b),
            _ => "none".to_string(),
        };
        let key = format!(
            "{}-{}-{}x{}",
            kind,
            tint_key,
            (view_w / 8.0).round() as i32,
            (view_h / 8.0).round() as i32
        );
        {
            let mut windows = self.windows.borrow_mut();
            let Some(win) = windows.get_mut(&window_id) else { return };
            if win.backdrop_solid_key == key {
                return;
            }
            win.backdrop_solid_key = key;
        }
        let url = ambient_backdrop(dark, private, page_tint, view_w, view_h);
        self.send_shell_event(
            window_id,
            "shell:backdrop",
            &json!({"url": url, "softUrl": url, "solid": true}),
        );
    }

    fn start_backdrop(self: &Rc<Self>, window_id: u32) {
        {
            let windows = self.windows.borrow();
            if let Some(win) = windows.get(&window_id) {
                if win.layout.native_glass || win.layout.native_top_blur_only() {
                    return;
                }
            }
        }
        let mode = backdrop_mode();
        if mode == "off" {
            self.ensure_solid_backdrop(window_id);
            return;
        }
        let (webview, spec, seq) = {
            let mut windows = self.windows.borrow_mut();
            let Some(win) = windows.get_mut(&window_id) else { return };
            if win.backdrop_in_flight {
                return;
            }
            if !win.window.is_visible() {
                return;
            }
            let maximized = win.window.is_maximized()
                || win.window.is_fullscreen()
                || win.layout.maximized
                || win.layout.full_screen;
            let frame = if maximized { 0.0 } else { 10.0 };
            let view_w = if win.layout.viewport_w > 0.0 { win.layout.viewport_w } else { 1440.0 };
            let view_h = if win.layout.viewport_h > 0.0 { win.layout.viewport_h } else { 920.0 };
            // Top-strip mode: when no overlay/sidebar/find bar needs full-page
            // blur, only the band behind the chrome is downloaded and processed.
            let page_h = (view_h - 2.0 * frame).max(1.0);
            let band = win.layout.full_bleed
                && !win.layout.capture_all
                && !win.layout.sidebar_open
                && win.layout.find_bar.is_none()
                && win.layout.chrome_bottom > 0.0
                && page_h > 1.0;
            // Extra rows below the chrome allow the shell to slide the band with
            // the scroll position between snapshots without hitting the image edge.
            let band_page_h = if band {
                (win.layout.chrome_bottom + 300.0).min(page_h).max(1.0)
            } else {
                page_h
            };
            let band_window_h = frame + band_page_h;
            let max_shift = if band {
                (band_page_h - win.layout.chrome_bottom - 4.0).max(0.0)
            } else {
                0.0
            };
            let spec = BackdropSpec {
                view_w,
                view_h,
                frame,
                sidebar_open: win.layout.sidebar_open,
                full_bleed: win.layout.full_bleed,
                chrome_bottom: win.layout.chrome_bottom,
                dark: self.dark_mode(),
                private: win.is_private,
                page_tint: win.layout.page_tint,
                width: if mode == "eco" { 280 } else { 360 },
                passes: 2,
                need_soft: win.layout.capture_all,
                band,
                band_page_h,
                band_window_h,
                scroll_ref: win.scroll_y,
                max_shift,
            };
            let active_webview = win
                .active_guest_id
                .and_then(|gid| win.guests.get(&gid))
                .filter(|g| !g.suspended)
                .map(|g| g.webview.clone());
            win.backdrop_in_flight = true;
            win.backdrop_pending = false;
            win.backdrop_last_ms = defaults::now_ms();
            win.backdrop_seq += 1;
            let seq = win.backdrop_seq;
            (active_webview, spec, seq)
        };

        let Some(webview) = webview else {
            {
                let mut windows = self.windows.borrow_mut();
                if let Some(win) = windows.get_mut(&window_id) {
                    win.backdrop_in_flight = false;
                }
            }
            self.finish_backdrop(window_id, seq, None);
            self.maybe_continue_backdrop(window_id);
            return;
        };
        let state_cb = self.clone();
        webview.snapshot(
            webkit::SnapshotRegion::Visible,
            webkit::SnapshotOptions::NONE,
            None::<&gio::Cancellable>,
            move |res| {
                {
                    let mut windows = state_cb.windows.borrow_mut();
                    if let Some(win) = windows.get_mut(&window_id) {
                        win.backdrop_in_flight = false;
                    }
                }
                let Some(texture) = res.ok() else {
                    state_cb.finish_backdrop(window_id, seq, None);
                    state_cb.maybe_continue_backdrop(window_id);
                    return;
                };
                let tex_w = texture.width().max(1) as usize;
                let tex_h = texture.height().max(1) as usize;
                let mut downloader = gdk::TextureDownloader::new(&texture);
                downloader.set_format(gdk::MemoryFormat::R8g8b8);
                let (bytes, stride) = downloader.download_bytes();
                let stride = stride.max(tex_w * 3);
                let cur_scroll = {
                    let windows = state_cb.windows.borrow();
                    windows
                        .get(&window_id)
                        .map(|w| w.scroll_y)
                        .unwrap_or(spec.scroll_ref)
                };
                let capture_scroll = if (cur_scroll - spec.scroll_ref).abs() <= 300.0 {
                    (spec.scroll_ref + cur_scroll) * 0.5
                } else {
                    spec.scroll_ref
                };
                let mut spec_worker = spec.clone();
                spec_worker.scroll_ref = capture_scroll;
                let src_rows = if spec_worker.band {
                    let page_h = (spec_worker.view_h - 2.0 * spec_worker.frame).max(1.0);
                    let crop = ((spec_worker.band_page_h / page_h) * tex_h as f64).ceil() as usize;
                    crop.clamp(1, tex_h)
                } else {
                    tex_h
                };
                let (tx, rx) = mpsc::channel::<Option<BackdropResult>>();
                std::thread::spawn(move || {
                    let source = bytes;
                    let data = source.as_ref();
                    let raw = if spec_worker.band {
                        build_band_rgb(data, stride, tex_w, src_rows, &spec_worker)
                    } else {
                        build_blurred_rgb(data, stride, tex_w, src_rows, &spec_worker)
                    };
                    let out = raw.and_then(|(buf, soft, w, h)| {
                        encode_backdrop_result(buf, soft, w, h, &spec_worker)
                    });
                    let _ = tx.send(out);
                });
                // Allow the next snapshot request to overlap blur/JPEG work.
                state_cb.maybe_continue_backdrop(window_id);
                let state_poll = state_cb.clone();
                glib::timeout_add_local(Duration::from_millis(3), move || {
                    match rx.try_recv() {
                        Ok(Some(result)) => {
                            state_poll.finish_backdrop(window_id, seq, Some(result));
                            glib::ControlFlow::Break
                        }
                        Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                            state_poll.finish_backdrop(window_id, seq, None);
                            glib::ControlFlow::Break
                        }
                        Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                    }
                });
            },
        );
    }

    fn maybe_continue_backdrop(self: &Rc<Self>, window_id: u32) {
        let (should, delay) = {
            let mut windows = self.windows.borrow_mut();
            let Some(win) = windows.get_mut(&window_id) else { return };
            if win.backdrop_in_flight || !win.backdrop_pending {
                (false, None)
            } else {
                let elapsed = defaults::now_ms() - win.backdrop_last_ms;
                if elapsed >= BACKDROP_MIN_INTERVAL_MS {
                    (true, None)
                } else {
                    (false, Some((BACKDROP_MIN_INTERVAL_MS - elapsed) as u64 + 1))
                }
            }
        };
        if should {
            self.start_backdrop(window_id);
        } else if let Some(delay) = delay {
            self.schedule_backdrop_retry(window_id, delay);
        }
    }

    fn finish_backdrop(self: &Rc<Self>, window_id: u32, seq: u64, result: Option<BackdropResult>) {
        let apply = {
            let mut windows = self.windows.borrow_mut();
            let Some(win) = windows.get_mut(&window_id) else { return };
            if seq < win.backdrop_sent_seq {
                false
            } else {
                win.backdrop_sent_seq = seq;
                if result.is_some() {
                    win.backdrop_solid_key.clear();
                }
                true
            }
        };
        if apply {
            match result {
                Some(res) => {
                    let value = if res.band {
                        json!({
                            "url": res.url,
                            "softUrl": res.soft_url,
                            "solid": false,
                            "band": true,
                            "bandHeight": res.band_height,
                            "scrollY": res.scroll_ref,
                            "maxShift": res.max_shift
                        })
                    } else {
                        json!({
                            "url": res.url,
                            "softUrl": res.soft_url,
                            "solid": false,
                            "scrollY": res.scroll_ref,
                            "maxShift": 0.0
                        })
                    };
                    self.send_shell_event(window_id, "shell:backdrop", &value);
                }
                None => {
                    self.ensure_solid_backdrop(window_id);
                }
            }
        }
        self.maybe_continue_backdrop(window_id);
    }
}

/// Smooth window ambient gradient (matching the shell's `--ambient` radial
/// gradients in light/dark/private themes) with an optional weak page tint.
/// Used when a regular website starts below the chrome (hybrid layout), so the
/// glass panels stay translucent and lightly connected to the page without
/// blurring or overlapping the site's own header.
fn ambient_pixel(
    fx: f64,
    fy: f64,
    vw: f64,
    vh: f64,
    dark: bool,
    private: bool,
    page_tint: Option<[u8; 3]>,
) -> [u8; 3] {
    let (base, c1, c2) = if private {
        ([26.0, 21.0, 32.0], [46.0, 32.0, 64.0], [44.0, 28.0, 56.0])
    } else if dark {
        ([23.0, 23.0, 26.0], [29.0, 43.0, 69.0], [52.0, 33.0, 58.0])
    } else {
        ([238.0, 240.0, 244.0], [232.0, 238.0, 251.0], [245.0, 233.0, 241.0])
    };
    // Layer 1: radial-gradient(1200px 700px at 15% -10%, c1 0%, transparent 55%)
    let t1 = (((fx - 0.15 * vw) / 1200.0).powi(2)
        + ((fy + 0.10 * vh) / 700.0).powi(2))
    .sqrt();
    let a1 = (1.0 - t1 / 0.55).clamp(0.0, 1.0);
    // Layer 2: radial-gradient(900px 600px at 110% 110%, c2 0%, transparent 60%)
    let t2 = (((fx - 1.10 * vw) / 900.0).powi(2)
        + ((fy - 1.10 * vh) / 600.0).powi(2))
    .sqrt();
    let a2 = (1.0 - t2 / 0.60).clamp(0.0, 1.0);
    let mut r = base[0];
    let mut g = base[1];
    let mut b = base[2];
    r = r * (1.0 - a1) + c1[0] * a1;
    g = g * (1.0 - a1) + c1[1] * a1;
    b = b * (1.0 - a1) + c1[2] * a1;
    r = r * (1.0 - a2) + c2[0] * a2;
    g = g * (1.0 - a2) + c2[1] * a2;
    b = b * (1.0 - a2) + c2[2] * a2;
    if !private {
        if let Some(t) = page_tint {
            // Weak top-center page tint (radial 130% x 300px at 50% 0%).
            let tint_top = if dark { 0.16 } else { 0.12 };
            let tint_mid = tint_top * 0.45;
            let dx = (fx - 0.5 * vw) / (1.3 * vw);
            let dy = fy / 300.0;
            let d = (dx * dx + dy * dy).sqrt();
            let a = if d <= 0.48 {
                let k = d / 0.48;
                tint_top * (1.0 - k) + tint_mid * k
            } else if d < 0.82 {
                let k = (d - 0.48) / (0.82 - 0.48);
                tint_mid * (1.0 - k)
            } else {
                0.0
            };
            if a > 0.0 {
                r = r * (1.0 - a) + t[0] as f64 * a;
                g = g * (1.0 - a) + t[1] as f64 * a;
                b = b * (1.0 - a) + t[2] as f64 * a;
            }
        }
    }
    [
        r.round().clamp(0.0, 255.0) as u8,
        g.round().clamp(0.0, 255.0) as u8,
        b.round().clamp(0.0, 255.0) as u8,
    ]
}

/// Smooth window ambient gradient (matching the shell's `--ambient` radial
/// gradients in light/dark/private themes) with an optional weak page tint.
/// Used when a regular website starts below the chrome (hybrid layout), so the
/// glass panels stay translucent and lightly connected to the page without
/// blurring or overlapping the site's own header.
fn ambient_backdrop(
    dark: bool,
    private: bool,
    page_tint: Option<[u8; 3]>,
    view_w: f64,
    view_h: f64,
) -> String {
    let vw = view_w.max(1.0);
    let vh = view_h.max(1.0);
    let w = 320usize;
    let aspect = (vh / vw).clamp(0.3, 2.0);
    let h = ((w as f64 * aspect).round() as usize).clamp(96, 640);
    let mut buf = vec![0u8; w * h * 3];
    for y in 0..h {
        let fy = (y as f64 + 0.5) / h as f64 * vh;
        for x in 0..w {
            let fx = (x as f64 + 0.5) / w as f64 * vw;
            let px = ambient_pixel(fx, fy, vw, vh, dark, private, page_tint);
            let i = (y * w + x) * 3;
            buf[i] = px[0];
            buf[i + 1] = px[1];
            buf[i + 2] = px[2];
        }
    }
    encode_jpeg_quality(&buf, w, h, 82).unwrap_or_default()
}

fn build_blurred_rgb(
    src: &[u8],
    src_stride: usize,
    src_w: usize,
    src_h: usize,
    spec: &BackdropSpec,
) -> Option<(Vec<u8>, Option<Vec<u8>>, usize, usize)> {
    if src_w == 0 || src_h == 0 {
        return None;
    }
    let cw = spec.width.max(120);
    let ch = ((cw as f64) * spec.view_h / spec.view_w.max(1.0)).round().max(24.0) as usize;
    let mut canvas = vec![0u8; cw * ch * 3];
    let vw = spec.view_w.max(1.0);
    let vh = spec.view_h.max(1.0);
    for y in 0..ch {
        let fy = (y as f64 + 0.5) / ch as f64 * vh;
        for x in 0..cw {
            let fx = (x as f64 + 0.5) / cw as f64 * vw;
            let px = ambient_pixel(fx, fy, vw, vh, spec.dark, spec.private, spec.page_tint);
            let i = (y * cw + x) * 3;
            canvas[i] = px[0];
            canvas[i + 1] = px[1];
            canvas[i + 2] = px[2];
        }
    }

    let gx = spec.frame + if spec.sidebar_open { 308.0 } else { 0.0 };
    let gy = if spec.full_bleed {
        spec.frame
    } else {
        spec.frame + spec.chrome_bottom.round()
    };
    let gw = (spec.view_w - gx - spec.frame).max(0.0);
    let gh = (spec.view_h - gy - spec.frame).max(0.0);
    if gw > 2.0 && gh > 2.0 {
        let dx0 = ((gx / spec.view_w) * cw as f64).round() as isize;
        let dy0 = ((gy / spec.view_h) * ch as f64).round() as isize;
        let dw = (((gw / spec.view_w) * cw as f64).round() as isize).max(1);
        let dh = (((gh / spec.view_h) * ch as f64).round() as isize).max(1);
        let x_start = dx0.max(0) as usize;
        let y_start = dy0.max(0) as usize;
        let x_end = ((dx0 + dw).min(cw as isize)).max(0) as usize;
        let y_end = ((dy0 + dh).min(ch as isize)).max(0) as usize;
        if x_end > x_start && y_end > y_start {
            for y in y_start..y_end {
                let gy_rel = (y as isize - dy0) as usize;
                let sy = ((gy_rel * src_h) / dh.max(1) as usize).min(src_h - 1);
                let src_row = sy * src_stride;
                let dst_row = y * cw * 3;
                for x in x_start..x_end {
                    let gx_rel = (x as isize - dx0) as usize;
                    let sx = ((gx_rel * src_w) / dw.max(1) as usize).min(src_w - 1);
                    let si = src_row + sx * 3;
                    let di = dst_row + x * 3;
                    if si + 2 < src.len() {
                        canvas[di] = src[si];
                        canvas[di + 1] = src[si + 1];
                        canvas[di + 2] = src[si + 2];
                    }
                }
            }
        }
    }

    // ~20px effective blur on a 1440px-wide window (was ~30px): keeps shapes
    // recognisable under the frosted panels instead of averaging them to a flat tint.
    let strong_radius = ((cw as f64 * 0.0145).round() as usize).max(2);
    let soft_radius = ((cw as f64 * 0.0065).round() as usize).max(1);
    let mut strong = canvas.clone();
    box_blur_rgb(&mut strong, cw, ch, strong_radius, spec.passes);
    saturate_rgb(&mut strong, 1.28);
    let soft = if spec.need_soft {
        let mut soft = canvas;
        box_blur_rgb(&mut soft, cw, ch, soft_radius, spec.passes);
        saturate_rgb(&mut soft, 1.12);
        Some(soft)
    } else {
        None
    };
    Some((strong, soft, cw, ch))
}

/// Blurred backdrop for the top chrome strip only. `src_rows` is the cropped
/// number of source rows (page top) needed to cover the chrome band; the result
/// is a wide short image mapped 1:1 to the window width by the shell.
fn build_band_rgb(
    src: &[u8],
    src_stride: usize,
    src_w: usize,
    src_rows: usize,
    spec: &BackdropSpec,
) -> Option<(Vec<u8>, Option<Vec<u8>>, usize, usize)> {
    if src_w == 0 || src_rows == 0 {
        return None;
    }
    let cw = spec.width.max(120);
    let vw = spec.view_w.max(1.0);
    let vh = spec.view_h.max(1.0);
    let band_h = spec.band_window_h.max(8.0);
    let ch = ((cw as f64 * band_h / vw).round() as usize).max(8);
    let mut canvas = vec![0u8; cw * ch * 3];
    for y in 0..ch {
        let wy = (y as f64 + 0.5) / ch as f64 * band_h;
        for x in 0..cw {
            let wx = (x as f64 + 0.5) / cw as f64 * vw;
            let px = ambient_pixel(wx, wy, vw, vh, spec.dark, spec.private, spec.page_tint);
            let i = (y * cw + x) * 3;
            canvas[i] = px[0];
            canvas[i + 1] = px[1];
            canvas[i + 2] = px[2];
        }
    }
    let gx = spec.frame;
    let gy = spec.frame;
    let gw = (vw - 2.0 * gx).max(0.0);
    let gh = spec.band_page_h.min(band_h - gy).max(0.0);
    if gw > 2.0 && gh > 2.0 {
        let dx0 = ((gx / vw) * cw as f64).round() as isize;
        let dy0 = ((gy / band_h) * ch as f64).round() as isize;
        let dw = (((gw / vw) * cw as f64).round() as isize).max(1);
        let dh = (((gh / band_h) * ch as f64).round() as isize).max(1);
        let x_start = dx0.max(0) as usize;
        let y_start = dy0.max(0) as usize;
        let x_end = ((dx0 + dw).min(cw as isize)).max(0) as usize;
        let y_end = ((dy0 + dh).min(ch as isize)).max(0) as usize;
        if x_end > x_start && y_end > y_start {
            for y in y_start..y_end {
                let gy_rel = (y as isize - dy0) as usize;
                let sy = ((gy_rel * src_rows) / dh.max(1) as usize).min(src_rows - 1);
                let src_row = sy * src_stride;
                let dst_row = y * cw * 3;
                for x in x_start..x_end {
                    let gx_rel = (x as isize - dx0) as usize;
                    let sx = ((gx_rel * src_w) / dw.max(1) as usize).min(src_w - 1);
                    let si = src_row + sx * 3;
                    let di = dst_row + x * 3;
                    if si + 2 < src.len() {
                        canvas[di] = src[si];
                        canvas[di + 1] = src[si + 1];
                        canvas[di + 2] = src[si + 2];
                    }
                }
            }
        }
    }
    let strong_radius = ((cw as f64 * 0.0145).round() as usize).max(2);
    let mut strong = canvas;
    box_blur_rgb(&mut strong, cw, ch, strong_radius, spec.passes);
    saturate_rgb(&mut strong, 1.28);
    Some((strong, None, cw, ch))
}

fn encode_backdrop_result(
    strong: Vec<u8>,
    soft: Option<Vec<u8>>,
    w: usize,
    h: usize,
    spec: &BackdropSpec,
) -> Option<BackdropResult> {
    let quality = if spec.band { 72 } else { 52 };
    let url = encode_jpeg_quality(&strong, w, h, quality)?;
    let soft_url = if let Some(soft_buf) = soft {
        encode_jpeg_quality(&soft_buf, w, h, 52).unwrap_or_else(|| url.clone())
    } else {
        url.clone()
    };
    Some(BackdropResult {
        url,
        soft_url,
        band: spec.band,
        band_height: spec.band_window_h,
        scroll_ref: spec.scroll_ref,
        max_shift: spec.max_shift,
    })
}

fn saturate_rgb(buf: &mut [u8], factor: f32) {
    for px in buf.chunks_exact_mut(3) {
        let r = px[0] as f32;
        let g = px[1] as f32;
        let b = px[2] as f32;
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        px[0] = (luma + (r - luma) * factor).clamp(0.0, 255.0) as u8;
        px[1] = (luma + (g - luma) * factor).clamp(0.0, 255.0) as u8;
        px[2] = (luma + (b - luma) * factor).clamp(0.0, 255.0) as u8;
    }
}

fn encode_jpeg_quality(buf: &[u8], w: usize, h: usize, quality: u8) -> Option<String> {
    let bytes = glib::Bytes::from(buf);
    let pixbuf = gdk_pixbuf::Pixbuf::from_bytes(
        &bytes,
        gdk_pixbuf::Colorspace::Rgb,
        false,
        8,
        w as i32,
        h as i32,
        (w * 3) as i32,
    );
    let quality = quality.to_string();
    let jpeg = pixbuf.save_to_bufferv("jpeg", &[("quality", quality.as_str())]).ok()?;
    Some(format!("data:image/jpeg;base64,{}", crate::core::base64_encode(&jpeg)))
}

fn box_blur_rgb(buf: &mut [u8], w: usize, h: usize, radius: usize, passes: usize) {
    if w == 0 || h == 0 || radius == 0 {
        return;
    }
    let mut tmp = vec![0u8; w * h * 3];
    let r = radius as i32;
    let win = (2 * radius + 1) as i32;
    for _ in 0..passes {
        for y in 0..h {
            let row = y * w * 3;
            for c in 0..3 {
                let mut sum: i32 = 0;
                for k in -r..=r {
                    let x = k.clamp(0, (w as i32) - 1) as usize;
                    sum += buf[row + x * 3 + c] as i32;
                }
                for x in 0..w {
                    tmp[row + x * 3 + c] = (sum / win).clamp(0, 255) as u8;
                    let x_out = (x as i32 - r).clamp(0, (w as i32) - 1) as usize;
                    let x_in = (x as i32 + r + 1).clamp(0, (w as i32) - 1) as usize;
                    sum += buf[row + x_in * 3 + c] as i32 - buf[row + x_out * 3 + c] as i32;
                }
            }
        }
        for x in 0..w {
            for c in 0..3 {
                let mut sum: i32 = 0;
                for k in -r..=r {
                    let y = k.clamp(0, (h as i32) - 1) as usize;
                    sum += tmp[(y * w + x) * 3 + c] as i32;
                }
                for y in 0..h {
                    buf[(y * w + x) * 3 + c] = (sum / win).clamp(0, 255) as u8;
                    let y_out = (y as i32 - r).clamp(0, (h as i32) - 1) as usize;
                    let y_in = (y as i32 + r + 1).clamp(0, (h as i32) - 1) as usize;
                    sum += tmp[(y_in * w + x) * 3 + c] as i32 - tmp[(y_out * w + x) * 3 + c] as i32;
                }
            }
        }
    }
}
