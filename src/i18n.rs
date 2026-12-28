use crate::*;

pub(crate) const LANGUAGE_SETTING_KEY: &str = "language";

pub(crate) static UI_LANGUAGE: AtomicU8 = AtomicU8::new(0);


pub(crate) fn apply_language_from_settings(settings: &Settings) {
    let en = settings.get(LANGUAGE_SETTING_KEY, "ru") == "en";
    UI_LANGUAGE.store(if en { 1 } else { 0 }, Ordering::Relaxed);
}


pub(crate) fn tr(ru: &'static str, en: &'static str) -> &'static str {
    if UI_LANGUAGE.load(Ordering::Relaxed) == 1 { en } else { ru }
}


pub(crate) fn language_code(settings: &Settings) -> &'static str {
    if settings.get(LANGUAGE_SETTING_KEY, "ru") == "en" { "en" } else { "ru" }
}


pub(crate) fn register_language_refresher(refresher: Rc<dyn Fn()>) -> usize {
    let id = NEXT_LANGUAGE_REFRESHER_ID.with(|next| {
        let id = next.get();
        next.set(id + 1);
        id
    });
    LANGUAGE_REFRESHERS.with(|list| list.borrow_mut().push((id, refresher)));
    id
}


pub(crate) fn unregister_language_refresher(id: usize) {
    LANGUAGE_REFRESHERS.with(|list| {
        list.borrow_mut().retain(|(item_id, _)| *item_id != id);
    });
}


pub(crate) fn refresh_language_ui() {
    let refreshers: Vec<Rc<dyn Fn()>> = LANGUAGE_REFRESHERS.with(|list| {
        list.borrow().iter().map(|(_, f)| f.clone()).collect()
    });
    for refresher in refreshers {
        refresher();
    }
}
