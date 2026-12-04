use crate::config::settings::{CredentialKind, Settings};
use gtk4::prelude::*;
use gtk4::{ApplicationWindow, Box, Button, CheckButton, Label, Orientation, PasswordEntry};
use libadwaita::Application;
use std::rc::Rc;

/// Primer arranque: crea la clave de acceso, a elegir entre PIN numérico y contraseña.
pub fn show_setup_window(app: &Application) {
    let window = ApplicationWindow::builder()
        .application(app)
        .title("Crear clave de acceso")
        .default_width(380)
        .default_height(320)
        .build();

    let vbox = Box::new(Orientation::Vertical, 12);
    vbox.set_margin_top(24);
    vbox.set_margin_bottom(24);
    vbox.set_margin_start(24);
    vbox.set_margin_end(24);

    let intro = Label::new(Some("Elige cómo quieres proteger tus aplicaciones."));
    intro.set_xalign(0.0);
    let pin_radio = CheckButton::with_label("PIN numérico (4 a 12 dígitos)");
    let pass_radio = CheckButton::with_label("Contraseña (8 caracteres o más)");
    pass_radio.set_group(Some(&pin_radio));
    pin_radio.set_active(true);

    let entry = PasswordEntry::new();
    let confirm = PasswordEntry::new();
    confirm.set_placeholder_text(Some("Repite la clave"));
    confirm.set_activates_default(true);
    let message = Label::new(None);
    message.set_wrap(true);
    message.add_css_class("error");
    let save_btn = Button::with_label("Guardar clave");
    save_btn.add_css_class("suggested-action");
    window.set_default_widget(Some(&save_btn));

    let selected_kind = {
        let pass_radio = pass_radio.clone();
        Rc::new(move || if pass_radio.is_active() { CredentialKind::Password } else { CredentialKind::Pin })
    };
    let refresh_placeholder = {
        let (entry, selected_kind) = (entry.clone(), selected_kind.clone());
        Rc::new(move || {
            entry.set_placeholder_text(Some(match selected_kind() {
                CredentialKind::Pin => "Nuevo PIN",
                CredentialKind::Password => "Nueva contraseña",
            }));
        })
    };
    refresh_placeholder();
    {
        let refresh_placeholder = refresh_placeholder.clone();
        pass_radio.connect_toggled(move |_| refresh_placeholder());
    }

    {
        let (window, entry, confirm, message) = (window.clone(), entry.clone(), confirm.clone(), message.clone());
        save_btn.connect_clicked(move |_| {
            let (secret, repeat) = (entry.text().to_string(), confirm.text().to_string());
            let kind = selected_kind();
            let result: Result<(), String> = (|| {
                if secret != repeat {
                    return Err("Las dos claves no coinciden.".to_string());
                }
                kind.validate_new(&secret)?;
                crate::security::setup_new_pin(&secret)?;
                if !crate::security::validate_pin(&secret) {
                    return Err("No se pudo comprobar la clave tras guardarla; revisa el keyring.".to_string());
                }
                Settings::update(|s| s.credential_kind = kind).map_err(|e| format!("La clave se guardó, pero no su tipo: {e}"))?;
                Ok(())
            })();
            match result {
                Ok(()) => {
                    println!("Clave guardada. Vuelve a abrir la aplicación.");
                    window.close();
                }
                Err(e) => {
                    entry.set_text("");
                    confirm.set_text("");
                    message.set_text(&e);
                }
            }
        });
    }

    vbox.append(&intro);
    vbox.append(&pin_radio);
    vbox.append(&pass_radio);
    vbox.append(&entry);
    vbox.append(&confirm);
    vbox.append(&message);
    vbox.append(&save_btn);
    window.set_child(Some(&vbox));
    window.present();
}
