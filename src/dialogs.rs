use crate::*;
use gtk4::{ButtonsType, DialogFlags, MessageType, ResponseType};

#[allow(deprecated)]
fn show_message(
    parent: &impl IsA<Window>,
    message_type: MessageType,
    buttons: ButtonsType,
    title: Option<&str>,
    message: &str,
    on_response: impl Fn(ResponseType) + 'static,
) {
    let dialog = gtk4::MessageDialog::new(
        Some(parent),
        DialogFlags::MODAL,
        message_type,
        buttons,
        message,
    );
    if let Some(title) = title {
        dialog.set_title(Some(title));
    }
    dialog.connect_response(move |dialog, response| {
        on_response(response);
        dialog.close();
    });
    dialog.present();
}

pub(crate) fn show_info(parent: &impl IsA<Window>, title: Option<&str>, message: &str) {
    show_message(
        parent,
        MessageType::Info,
        ButtonsType::Ok,
        title,
        message,
        |_| {},
    );
}

pub(crate) fn show_error(parent: &impl IsA<Window>, title: Option<&str>, message: &str) {
    show_message(
        parent,
        MessageType::Error,
        ButtonsType::Ok,
        title,
        message,
        |_| {},
    );
}

#[allow(deprecated)]
pub(crate) fn show_startup_error(app: &Application, message: &str) {
    let dialog = gtk4::MessageDialog::new(
        None::<&Window>,
        DialogFlags::MODAL,
        MessageType::Error,
        ButtonsType::Ok,
        message,
    );
    dialog.set_title(Some(tr("Ошибка запуска", "Startup Error")));
    let app = app.clone();
    dialog.connect_response(move |dialog, _| {
        dialog.close();
        app.quit();
    });
    dialog.present();
}

pub(crate) fn show_confirm(
    parent: &impl IsA<Window>,
    warning: bool,
    title: Option<&str>,
    message: &str,
    on_response: impl Fn(bool) + 'static,
) {
    let message_type = if warning {
        MessageType::Warning
    } else {
        MessageType::Question
    };
    show_message(
        parent,
        message_type,
        ButtonsType::YesNo,
        title,
        message,
        move |response| on_response(response == ResponseType::Yes),
    );
}
