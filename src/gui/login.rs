use gtk4::prelude::*;
use libadwaita::Application;
use gtk4::{ApplicationWindow, Box, Button, Orientation, PasswordEntry, Label};
use crate::config::settings::Settings;

pub fn show_login_window(app: &Application, target_app: String, app_args: Vec<String>) {
    let window = ApplicationWindow::builder()
        .application(app)
        .title("App Protegida")
        .default_width(350)
        .default_height(200)
        .build();

    let vbox = Box::new(Orientation::Vertical, 12);
    vbox.set_margin_top(24);
    vbox.set_margin_bottom(24);
    vbox.set_margin_start(24);
    vbox.set_margin_end(24);

    let kind = Settings::load().credential_kind;
    let label = Label::new(Some(&format!("Desbloquear el acceso a: {}", target_app)));

    let pin_entry = PasswordEntry::new();
    pin_entry.set_placeholder_text(Some(kind.title()));
    pin_entry.set_activates_default(true);

    let message = Label::new(None);
    message.add_css_class("error");

    let unlock_btn = Button::with_label("Desbloquear");
    window.set_default_widget(Some(&unlock_btn));

    let window_clone = window.clone();
    let app_clone = app.clone();
    let value = pin_entry.clone();
    let message_clone = message.clone();

    unlock_btn.connect_clicked(move |_| {
        let pin = value.text().to_string();

        if crate::security::validate_pin(&pin) {
            // El supervisor lanza la app y mantiene el monitor que corresponda al
            // modo configurado (también si cambia mientras la app está abierta).
            match crate::monitor::supervisor::launch(&app_clone, &target_app, &app_args) {
                Ok(()) => window_clone.close(),
                Err(e) => {
                    eprintln!("Error al lanzar {}: {}", target_app, e);
                    message_clone.set_text(&format!("No se pudo lanzar {target_app}: {e}"));
                }
            }
        } else {
            value.set_text("");
            message_clone.set_text(&format!("{} incorrecto", kind.title()));
        }
    });

    vbox.append(&label);
    vbox.append(&pin_entry);
    vbox.append(&message);
    vbox.append(&unlock_btn);
    window.set_child(Some(&vbox));
    window.present();
}
