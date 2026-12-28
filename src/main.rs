// src/main.rs
mod bookmarks;
mod downloads;
mod history;
mod privacy;
mod reading_list;
mod settings;

#[cfg(test)]
mod test_support;

pub(crate) use bookmarks::Bookmarks;
pub(crate) use downloads::{DownloadStatus, Downloads};
pub(crate) use gtk4::gdk::{self, Key};
pub(crate) use gtk4::gio;
pub(crate) use gtk4::glib;
pub(crate) use gtk4::pango::EllipsizeMode;
pub(crate) use gtk4::prelude::*;
pub(crate) use gtk4::gio::prelude::{ActionGroupExt, AppInfoExt, SettingsExtManual};
pub(crate) use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CenterBox, Entry,
    EventControllerKey, EventControllerLegacy, EventControllerMotion, FileDialog, GestureClick,
    HeaderBar, Image, Label, ListBox, Notebook, Orientation, Overlay, Paned, PickFlags, Picture,
    PolicyType, Popover, PositionType, PropagationPhase, Revealer, RevealerTransitionType,
    ScrolledWindow, SelectionMode, Separator, Spinner, Window,
};
pub(crate) use history::History;
pub(crate) use reading_list::ReadingList;
pub(crate) use settings::Settings;
pub(crate) use std::cell::{Cell, RefCell};
pub(crate) use std::collections::{HashMap, HashSet};
pub(crate) use std::rc::Rc;
pub(crate) use std::sync::OnceLock;
pub(crate) use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
pub(crate) use webkit6::prelude::*;
pub(crate) use webkit6::{
    CookieAcceptPolicy, FindOptions, GeolocationPermissionRequest, LoadEvent,
    NavigationPolicyDecision, NavigationType, NetworkError, NetworkProxyMode,
    NetworkProxySettings, NetworkSession, NotificationPermissionRequest, PermissionRequest,
    PointerLockPermissionRequest, PolicyDecisionType, SnapshotOptions, SnapshotRegion,
    UserContentFilter, UserContentFilterStore, UserContentInjectedFrames,
    UserMediaPermissionRequest, UserScript, UserScriptInjectionTime, WebView,
    WebViewSessionState, WebsiteDataTypes,
};

mod app_env;
mod content_scripts;
mod dialogs;
mod downloads_ui;
mod frosted;
mod i18n;
mod menus;
mod navigation;
mod pages;
mod reader;
mod security;
mod sidebar;
mod tabs;
mod theme;
mod toolbar;
mod window;

pub(crate) use app_env::*;
pub(crate) use content_scripts::*;
pub(crate) use dialogs::*;
pub(crate) use downloads_ui::*;
pub(crate) use frosted::*;
pub(crate) use i18n::*;
pub(crate) use menus::*;
pub(crate) use navigation::*;
pub(crate) use pages::*;
pub(crate) use reader::*;
pub(crate) use security::*;
pub(crate) use sidebar::*;
pub(crate) use tabs::*;
pub(crate) use theme::*;
pub(crate) use toolbar::*;
pub(crate) use window::*;

thread_local! {
    static DEFAULT_NETWORK_SESSION: RefCell<Option<NetworkSession>> = RefCell::new(None);
    static HIDDEN_WINDOWS: RefCell<Vec<Window>> = RefCell::new(Vec::new());
}


thread_local! {
    static TOOLBAR_WINDOWS: RefCell<Vec<Rc<RefCell<ToolbarWindowState>>>> = const { RefCell::new(Vec::new()) };
}


thread_local! {
    static FULLSCREEN_TOOLBARS: RefCell<Vec<(glib::WeakRef<ApplicationWindow>, glib::WeakRef<CenterBox>)>> = const { RefCell::new(Vec::new()) };
    static TAB_NOTEBOOKS: RefCell<Vec<glib::WeakRef<Notebook>>> = const { RefCell::new(Vec::new()) };
    static FAVORITES_BARS: RefCell<Vec<(glib::WeakRef<ScrolledWindow>, glib::WeakRef<GtkBox>, glib::WeakRef<Notebook>)>> = const { RefCell::new(Vec::new()) };
    static STATUS_BARS: RefCell<Vec<glib::WeakRef<GtkBox>>> = const { RefCell::new(Vec::new()) };
}


thread_local! {
    static TRACKER_FILTER: RefCell<Option<UserContentFilter>> = const { RefCell::new(None) };
    static TAB_THUMBNAILS: RefCell<HashMap<usize, gdk::Texture>> = RefCell::new(HashMap::new());
    static READER_MODE_TABS: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
}


thread_local! {
    static LANGUAGE_REFRESHERS: RefCell<Vec<(usize, Rc<dyn Fn()>)>> =
        const { RefCell::new(Vec::new()) };
    static NEXT_LANGUAGE_REFRESHER_ID: Cell<usize> = const { Cell::new(1) };
}


thread_local! {
    static THEME_PROVIDER: RefCell<Option<gtk4::CssProvider>> = RefCell::new(None);
    static TRANSPARENCY_PROVIDER: RefCell<Option<gtk4::CssProvider>> = RefCell::new(None);
}


fn main() {
    let app = Application::builder()
        .application_id("com.ilya.Serengeti")
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    app.connect_startup(|app| {
        setup_theme(app);
    });

    app.connect_activate(|app| {
        build_window(app, false);
    });

    app.connect_open(|app, files, _hint| {
        if files.is_empty() {
            build_window(app, false);
            return;
        }
        for file in files {
            build_window_with_url(app, false, Some(file.uri().to_string()), None);
        }
    });

    app.run();
}
