use gtk4::prelude::*;
use libadwaita::Application;
use gtk4::{ApplicationWindow, Box, Button, Orientation, PasswordEntry, Label};
use std::rc::Rc;
use std::cell::Cell;
use std::time::{Duration, Instant};

/// Tiempo máximo desde el último reconocimiento facial durante el cual el PIN sigue habilitado.
const FACE_GRACE: Duration = Duration::from_secs(3);

/// Lockscreen del modo Clásico. Con la clave correcta llama a `on_unlock`; es el
/// monitor quien reanuda la app y cierra la ventana, que se devuelve para que
/// pueda cerrarla también si se cambia de modo mientras está bloqueada.
pub fn show_lockscreen(app: &Application, target_app: &str, on_unlock: Rc<dyn Fn()>) -> ApplicationWindow {
    let window = ApplicationWindow::builder()
        .application(app)
        .title("Bloqueo por Inactividad")
        .build();

    let vbox = Box::new(Orientation::Vertical, 12);
    vbox.set_valign(gtk4::Align::Center);
    vbox.set_halign(gtk4::Align::Center);

    let kind = crate::config::settings::Settings::load().credential_kind;
    let idle_secs = crate::monitor::activity::IDLE_LIMIT_MS / 1000;
    let label = Label::new(Some(&format!("Inactividad de {}s alcanzada.\nDesbloquear {}:", idle_secs, target_app)));
    let pin_entry = PasswordEntry::new();
    pin_entry.set_placeholder_text(Some(kind.title()));
    pin_entry.set_activates_default(true);

    let unlock_btn = Button::with_label("Desbloquear");
    window.set_default_widget(Some(&unlock_btn));

    let value = pin_entry.clone();
    unlock_btn.connect_clicked(move |_| {
        let pin = value.text().to_string();
        if crate::security::validate_pin(&pin) {
            on_unlock();
        } else {
            value.set_text("");
            println!("Clave incorrecta");
        }
    });

    vbox.append(&label);
    vbox.append(&pin_entry);
    vbox.append(&unlock_btn);

    window.set_child(Some(&vbox));
    window.set_fullscreened(true);
    // Quitamos los controles de la ventana para que no puedan cerrarla con la X
    window.set_decorated(false);
    window.present();
    window
}

/// Lockscreen del modo Autenticador: muestra el estado de la cámara/verificación
/// y ofrece el PIN como respaldo. El desbloqueo automático lo decide el monitor.
pub struct PresenceLockscreen {
    window: ApplicationWindow,
    status: Label,
    pin_entry: PasswordEntry,
    unlock_btn: Button,
    last_face_ok: Rc<Cell<Option<Instant>>>,
}

impl PresenceLockscreen {
    pub fn show(app: &Application, target_app: &str, on_pin_unlock: Rc<dyn Fn()>) -> Self {
        let window = ApplicationWindow::builder()
            .application(app)
            .title("Usuario no detectado")
            .build();

        let vbox = Box::new(Orientation::Vertical, 12);
        vbox.set_valign(gtk4::Align::Center);
        vbox.set_halign(gtk4::Align::Center);

        let title = Label::new(Some(&format!(
            "No se detectó al usuario registrado.\n{} está en pausa.",
            target_app
        )));
        title.set_justify(gtk4::Justification::Center);

        let status = Label::new(Some("Buscando al usuario registrado…"));
        status.set_justify(gtk4::Justification::Center);
        status.add_css_class("dim-label");

        let camera_note = Label::new(Some("📷 Cámara activa para reconocimiento facial"));
        camera_note.add_css_class("dim-label");

        let kind = crate::config::settings::Settings::load().credential_kind;
        let pin_entry = PasswordEntry::new();
        pin_entry.set_placeholder_text(Some(&format!("{} (requiere rostro registrado)", kind.title())));
        pin_entry.set_activates_default(true);

        let unlock_btn = Button::with_label(&format!("Desbloquear con {}", kind.title()));
        window.set_default_widget(Some(&unlock_btn));

        // El PIN solo se acepta si el rostro registrado fue reconocido hace poco.
        pin_entry.set_sensitive(false);
        unlock_btn.set_sensitive(false);
        let last_face_ok: Rc<Cell<Option<Instant>>> = Rc::new(Cell::new(None));

        let value = pin_entry.clone();
        let face_ok = last_face_ok.clone();
        unlock_btn.connect_clicked(move |_| {
            let verified = face_ok.get().map_or(false, |t| t.elapsed() <= FACE_GRACE);
            if !verified {
                value.set_text("");
                println!("Clave rechazada: rostro registrado no verificado");
                return;
            }
            let pin = value.text().to_string();
            if crate::security::validate_pin(&pin) {
                on_pin_unlock();
            } else {
                value.set_text("");
                println!("Clave incorrecta");
            }
        });

        vbox.append(&title);
        vbox.append(&status);
        vbox.append(&pin_entry);
        vbox.append(&unlock_btn);
        vbox.append(&camera_note);

        window.set_child(Some(&vbox));
        window.set_fullscreened(true);
        window.set_decorated(false);
        window.present();

        Self { window, status, pin_entry, unlock_btn, last_face_ok }
    }

    /// Informa si el rostro registrado fue reconocido en la última observación.
    /// Habilita el PIN solo mientras el reconocimiento sea reciente.
    pub fn set_face_recognized(&self, recognized: bool) {
        if recognized {
            self.last_face_ok.set(Some(Instant::now()));
        }
        let enabled = self.last_face_ok.get().map_or(false, |t| t.elapsed() <= FACE_GRACE);
        if !enabled {
            self.pin_entry.set_text("");
        }
        self.pin_entry.set_sensitive(enabled);
        self.unlock_btn.set_sensitive(enabled);
    }

    pub fn set_status(&self, text: &str) {
        self.status.set_text(text);
    }

    pub fn close(&self) {
        self.window.close();
    }
}
