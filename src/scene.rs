//! Unified GTK/GSK compositing helpers.
//!
//! The shell (chrome + menus) and the active page live in separate native
//! WebKitGTK widgets. The shell's transparent surface cannot sample the page
//! widget, and WebKitGTK does not blur sibling shell layers with
//! `backdrop-filter`. To get one coherent scene, `MenuFrost` snapshots the
//! complete base scene (page + browser chrome) into a render node and paints a
//! GPU-blurred copy of it, clipped to the rounded menu rectangles, above the
//! base and below the mirrored menu overlay.

use gtk::gdk::prelude::*;
use gtk::glib;
use gtk::graphene;
use gtk::gsk;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use std::cell::RefCell;

#[derive(Clone, Debug, Default)]
pub struct MenuGlassRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub radius: f64,
    pub blur: f64,
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct MenuFrost {
        pub base: RefCell<Option<gtk::Widget>>,
        pub rects: RefCell<Vec<MenuGlassRect>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MenuFrost {
        const NAME: &'static str = "SerengetiMenuFrost";
        type Type = super::MenuFrost;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for MenuFrost {}

    impl WidgetImpl for MenuFrost {
        fn measure(
            &self,
            _orientation: gtk::Orientation,
            _for_size: i32,
        ) -> (i32, i32, i32, i32) {
            (0, 0, -1, -1)
        }

        fn size_allocate(&self, _width: i32, _height: i32, _baseline: i32) {}

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let rects = self.rects.borrow();
            if rects.is_empty() {
                return;
            }
            let Some(base) = self.base.borrow().clone() else {
                return;
            };
            let widget = self.obj();
            let width = widget.width();
            let height = widget.height();
            if width <= 0 || height <= 0 {
                return;
            }
            let w = width as f64;
            let h = height as f64;

            // Capture the complete base scene (page + shell chrome, without the
            // mirrored menu overlay) once; the same immutable render node is
            // then blurred into each menu rectangle on the GPU.
            let paintable = gtk::WidgetPaintable::new(Some(&base));
            let base_snapshot = gtk::Snapshot::new();
            paintable.snapshot(&base_snapshot, w, h);
            let Some(node) = base_snapshot.to_node() else {
                return;
            };

            for rect in rects.iter() {
                if rect.w <= 0.5 || rect.h <= 0.5 {
                    continue;
                }
                let bounds = graphene::Rect::new(
                    rect.x as f32,
                    rect.y as f32,
                    rect.w as f32,
                    rect.h as f32,
                );
                let rounded = gsk::RoundedRect::from_rect(bounds, rect.radius.max(0.0) as f32);
                snapshot.push_rounded_clip(&rounded);
                if rect.blur > 0.0 {
                    snapshot.push_blur(rect.blur * 2.0);
                    snapshot.append_node(&node);
                    snapshot.pop();
                } else {
                    snapshot.append_node(&node);
                }
                snapshot.pop();
            }
        }
    }
}

glib::wrapper! {
    pub struct MenuFrost(ObjectSubclass<imp::MenuFrost>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl MenuFrost {
    pub fn new() -> Self {
        let obj: Self = glib::Object::builder().build();
        obj.set_hexpand(true);
        obj.set_vexpand(true);
        obj.set_halign(gtk::Align::Fill);
        obj.set_valign(gtk::Align::Fill);
        obj.set_can_target(false);
        obj.set_can_focus(false);
        obj
    }

    pub fn set_base(&self, base: &impl IsA<gtk::Widget>) {
        *self.imp().base.borrow_mut() = Some(base.clone().upcast());
    }

    pub fn set_rects(&self, rects: Vec<MenuGlassRect>) {
        *self.imp().rects.borrow_mut() = rects;
        self.queue_draw();
    }
}

impl Default for MenuFrost {
    fn default() -> Self {
        Self::new()
    }
}
