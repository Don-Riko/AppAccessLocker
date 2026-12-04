//! Ventana de configuración.
//!
//! Se abre solo con la clave de acceso (PIN o contraseña). Cada control guarda al
//! instante y lo confirma leyendo el archivo de vuelta; las apps ya abiertas
//! recogen el cambio en unos segundos (ver `monitor::supervisor`).

use crate::config::settings::{CredentialKind, LivenessPolicy, LockMode, Settings};
use gtk4::prelude::*;
use gtk4::{glib, ApplicationWindow, Box, Button, CheckButton, Label, Orientation, PasswordEntry, ScrolledWindow, Switch};
use libadwaita::Application;
use std::cell::Cell;
use std::rc::Rc;

/// Intentos fallidos antes de bloquear el acceso a la ventana.
const MAX_ATTEMPTS: u32 = 5;
const LOCKOUT_SECS: u32 = 30;

pub fn show_manage_window(app: &Application) {
    let window = ApplicationWindow::builder()
        .application(app)
        .title("AppAccessLocker — Configuración")
        .default_width(560)
        .default_height(720)
        .build();
    let gate = build_gate(&window, app);
    window.set_child(Some(&gate));
    window.present();
}

// ---------------------------------------------------------------- utilidades

fn margins(b: &Box, px: i32) {
    b.set_margin_top(px);
    b.set_margin_bottom(px);
    b.set_margin_start(px);
    b.set_margin_end(px);
}

fn section_title(text: &str) -> Label {
    let l = Label::new(Some(text));
    l.add_css_class("title-4");
    l.set_halign(gtk4::Align::Start);
    l.set_margin_top(12);
    l
}

fn note(text: &str) -> Label {
    let l = Label::new(Some(text));
    l.add_css_class("dim-label");
    l.set_wrap(true);
    l.set_xalign(0.0);
    l.set_halign(gtk4::Align::Start);
    l
}

/// Muestra el resultado de una operación en la línea de estado.
fn report(label: &Label, result: Result<String, String>) {
    label.remove_css_class("error");
    label.remove_css_class("success");
    match result {
        Ok(text) => {
            label.add_css_class("success");
            label.set_text(&text);
        }
        Err(text) => {
            label.add_css_class("error");
            label.set_text(&text);
        }
    }
}

// ------------------------------------------------------------------- acceso

/// Pantalla de entrada: exige la clave de acceso. Tras `MAX_ATTEMPTS` fallos se
/// bloquea `LOCKOUT_SECS` segundos.
fn build_gate(window: &ApplicationWindow, app: &Application) -> Box {
    let kind = Settings::load().credential_kind;
    let vbox = Box::new(Orientation::Vertical, 12);
    margins(&vbox, 24);
    vbox.set_valign(gtk4::Align::Center);

    let title = Label::new(Some("Configuración protegida"));
    title.add_css_class("title-3");
    let prompt = Label::new(Some(&format!("Introduce tu {} para continuar.", kind.label())));
    let entry = PasswordEntry::new();
    entry.set_placeholder_text(Some(kind.title()));
    entry.set_activates_default(true);
    let msg = Label::new(None);
    msg.add_css_class("error");
    let btn = Button::with_label("Entrar");
    btn.add_css_class("suggested-action");
    window.set_default_widget(Some(&btn));

    let fails = Rc::new(Cell::new(0u32));
    {
        let (window, app, entry, msg, fails) = (window.clone(), app.clone(), entry.clone(), msg.clone(), fails.clone());
        btn.connect_clicked(move |btn| {
            let secret = entry.text().to_string();
            entry.set_text("");
            if crate::security::validate_pin(&secret) {
                let content = build_content(&app);
                window.set_child(Some(&content));
                return;
            }
            let n = fails.get() + 1;
            fails.set(n);
            if n >= MAX_ATTEMPTS {
                msg.set_text(&format!("Demasiados intentos. Espera {LOCKOUT_SECS} s."));
                entry.set_sensitive(false);
                btn.set_sensitive(false);
                let (entry, btn, msg, fails) = (entry.clone(), btn.clone(), msg.clone(), fails.clone());
                glib::timeout_add_seconds_local_once(LOCKOUT_SECS, move || {
                    fails.set(0);
                    entry.set_sensitive(true);
                    btn.set_sensitive(true);
                    msg.set_text("");
                });
            } else {
                msg.set_text(&format!("{} incorrecto ({}/{})", kind.title(), n, MAX_ATTEMPTS));
            }
        });
    }

    vbox.append(&title);
    vbox.append(&prompt);
    vbox.append(&entry);
    vbox.append(&msg);
    vbox.append(&btn);
    vbox
}

// ---------------------------------------------------------------- contenido

fn build_content(app: &Application) -> Box {
    let settings = Settings::load();

    let outer = Box::new(Orientation::Vertical, 0);
    let vbox = Box::new(Orientation::Vertical, 8);
    margins(&vbox, 24);
    let scroll = ScrolledWindow::builder().child(&vbox).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).build();

    // Línea de estado fija, siempre visible bajo el área desplazable.
    let message = Label::new(None);
    message.set_wrap(true);
    message.set_xalign(0.0);
    message.set_margin_start(24);
    message.set_margin_end(24);
    message.set_margin_top(8);
    message.set_margin_bottom(12);

    // ---- Protección global
    let enabled_switch = Switch::new();
    enabled_switch.set_active(settings.enabled);
    enabled_switch.set_valign(gtk4::Align::Center);
    let enabled_label = Label::new(Some("Protección activa"));
    enabled_label.add_css_class("title-4");
    enabled_label.set_hexpand(true);
    enabled_label.set_xalign(0.0);
    let enabled_row = Box::new(Orientation::Horizontal, 12);
    enabled_row.append(&enabled_label);
    enabled_row.append(&enabled_switch);
    let enabled_note = note(
        "Apagada: las apps se abren sin pedir clave y las que ya estaban bloqueadas se reanudan. \
         Solo se cambia desde esta ventana, que exige tu clave.",
    );
    {
        let message = message.clone();
        enabled_switch.connect_state_set(move |_, state| match Settings::update(|s| s.enabled = state) {
            Ok(_) => {
                report(
                    &message,
                    Ok(if state {
                        "Protección activada. Las apps abiertas vuelven a vigilarse en unos segundos.".into()
                    } else {
                        "Protección desactivada. Las apps se abren sin clave.".into()
                    }),
                );
                glib::Propagation::Proceed
            }
            Err(e) => {
                report(&message, Err(e));
                glib::Propagation::Stop
            }
        });
    }

    // ---- Modo de bloqueo
    let classic_btn = CheckButton::with_label("Clásico: bloquear tras 30 s sin tocar el equipo");
    let auth_btn = CheckButton::with_label("Autenticador: bloquear cuando la cámara no ve al usuario registrado");
    auth_btn.set_group(Some(&classic_btn));
    match settings.lock_mode {
        LockMode::Classic => classic_btn.set_active(true),
        LockMode::Authenticator => auth_btn.set_active(true),
    }
    let mode_note = note(&format!(
        "Autenticador: comprueba cada {} s y bloquea tras {} s sin reconocerte; al verte de frente la app se reanuda sola. \
         La cámara solo se usa en este modo y nunca se guardan imágenes. El cambio se aplica a las apps ya abiertas.",
        settings.presence_check_interval_secs, settings.presence_lock_after_secs
    ));
    {
        // Al rechazar el modo Autenticador se vuelve a Clásico por código; este
        // indicador evita que ese cambio automático se guarde como si lo hubiera
        // elegido el usuario (y pise el mensaje de error).
        let reverting = Rc::new(Cell::new(false));
        let (message, classic_btn) = (message.clone(), classic_btn.clone());
        auth_btn.connect_toggled(move |btn| {
            if reverting.get() {
                return;
            }
            let mode = if btn.is_active() { LockMode::Authenticator } else { LockMode::Classic };
            if mode == LockMode::Authenticator {
                let problem = if !Settings::face_models_present() {
                    Some(format!("Faltan los modelos de visión en {}.", Settings::models_dir().display()))
                } else if !crate::security::has_face_template() {
                    Some("Registra tu rostro antes de activar el modo Autenticador.".to_string())
                } else {
                    None
                };
                if let Some(p) = problem {
                    reverting.set(true);
                    classic_btn.set_active(true);
                    reverting.set(false);
                    report(&message, Err(p));
                    return;
                }
            }
            report(
                &message,
                Settings::update(|s| s.lock_mode = mode).map(|_| {
                    format!(
                        "Modo {} guardado. Las apps abiertas lo aplican en unos segundos.",
                        match mode {
                            LockMode::Classic => "Clásico",
                            LockMode::Authenticator => "Autenticador",
                        }
                    )
                }),
            );
        });
    }

    // ---- Candado de confirmación
    let live_note = note(
        "Tras reconocerte de frente, puede pedirte gestos aleatorios en pantalla (girar la cabeza a un lado, \
         inclinarla, acercarte y, si lo activas, mostrar la mano) que una foto o un vídeo grabado no pueden imitar.",
    );
    let live_always = CheckButton::with_label("Siempre");
    let live_uncertain = CheckButton::with_label("Solo si la coincidencia no es alta, o al azar (1 de cada 4)");
    let live_never = CheckButton::with_label("Nunca (basta reconocer el rostro de frente)");
    live_uncertain.set_group(Some(&live_always));
    live_never.set_group(Some(&live_always));
    match settings.liveness_policy {
        LivenessPolicy::Always => live_always.set_active(true),
        LivenessPolicy::Uncertain => live_uncertain.set_active(true),
        LivenessPolicy::Never => live_never.set_active(true),
    }
    for (btn, policy) in [
        (&live_always, LivenessPolicy::Always),
        (&live_uncertain, LivenessPolicy::Uncertain),
        (&live_never, LivenessPolicy::Never),
    ] {
        let message = message.clone();
        btn.connect_toggled(move |b| {
            if b.is_active() {
                report(&message, Settings::update(|s| s.liveness_policy = policy).map(|_| "Candado de confirmación guardado.".into()));
            }
        });
    }

    let hand_btn = CheckButton::with_label("Incluir un gesto de mano y dedos (palma abierta, puño, 1 a 3 dedos)");
    hand_btn.set_active(settings.hand_gestures);
    let hand_note = note("");
    if !Settings::hand_models_present() {
        hand_btn.set_sensitive(false);
        hand_note.set_text(&format!(
            "Faltan los modelos de manos en {}; sin ellos el candado usa solo gestos de cabeza.",
            Settings::models_dir().display()
        ));
    }
    {
        let message = message.clone();
        hand_btn.connect_toggled(move |b| {
            let on = b.is_active();
            report(&message, Settings::update(|s| s.hand_gestures = on).map(|_| "Gestos de mano guardados.".into()));
        });
    }

    // ---- Rostro registrado
    let face_status = Label::new(None);
    face_status.set_halign(gtk4::Align::Start);
    let enroll_btn = Button::with_label("Registrar rostro…");
    let delete_btn = Button::with_label("Eliminar rostro");
    delete_btn.add_css_class("destructive-action");
    let refresh_face = {
        let (face_status, delete_btn, enroll_btn) = (face_status.clone(), delete_btn.clone(), enroll_btn.clone());
        Rc::new(move || {
            let has = crate::security::has_face_template();
            face_status.set_text(if has { "Estado: rostro registrado ✔" } else { "Estado: ningún rostro registrado" });
            delete_btn.set_sensitive(has);
            enroll_btn.set_label(if has { "Volver a registrar rostro…" } else { "Registrar rostro…" });
        })
    };
    refresh_face();
    let face_row = Box::new(Orientation::Horizontal, 8);
    face_row.append(&enroll_btn);
    face_row.append(&delete_btn);
    {
        let (app, refresh_face, message) = (app.clone(), refresh_face.clone(), message.clone());
        enroll_btn.connect_clicked(move |_| {
            if !Settings::face_models_present() {
                report(
                    &message,
                    Err(format!(
                        "Faltan los modelos de visión en {}.\nDescarga buffalo_sc (det_500m.onnx y w600k_mbf.onnx) en esa carpeta.",
                        Settings::models_dir().display()
                    )),
                );
                return;
            }
            let (refresh_face, message) = (refresh_face.clone(), message.clone());
            crate::gui::enroll::show_enroll_window(
                &app,
                Rc::new(move |ok| {
                    refresh_face();
                    report(&message, if ok { Ok("Rostro registrado.".into()) } else { Err("Registro cancelado.".into()) });
                }),
            );
        });
    }
    {
        let (refresh_face, message) = (refresh_face.clone(), message.clone());
        delete_btn.connect_clicked(move |_| {
            report(&message, crate::security::delete_face_template().map(|_| "Rostro eliminado.".into()));
            refresh_face();
        });
    }

    // ---- Clave de acceso (cambio y tipo)
    let cred_status = Label::new(Some(&format!("Tipo actual: {}", settings.credential_kind.title())));
    cred_status.set_halign(gtk4::Align::Start);
    let pin_radio = CheckButton::with_label("PIN numérico (4 a 12 dígitos)");
    let pass_radio = CheckButton::with_label("Contraseña (8 caracteres o más)");
    pass_radio.set_group(Some(&pin_radio));
    match settings.credential_kind {
        CredentialKind::Pin => pin_radio.set_active(true),
        CredentialKind::Password => pass_radio.set_active(true),
    }
    let current_entry = PasswordEntry::new();
    current_entry.set_placeholder_text(Some("Clave actual"));
    let new_entry = PasswordEntry::new();
    let confirm_entry = PasswordEntry::new();
    confirm_entry.set_placeholder_text(Some("Repite la clave nueva"));
    let change_btn = Button::with_label("Cambiar clave");
    change_btn.add_css_class("suggested-action");
    change_btn.set_halign(gtk4::Align::Start);

    let selected_kind = {
        let pass_radio = pass_radio.clone();
        Rc::new(move || if pass_radio.is_active() { CredentialKind::Password } else { CredentialKind::Pin })
    };
    let refresh_placeholder = {
        let (new_entry, selected_kind) = (new_entry.clone(), selected_kind.clone());
        Rc::new(move || {
            new_entry.set_placeholder_text(Some(match selected_kind() {
                CredentialKind::Pin => "Nuevo PIN (4 a 12 dígitos)",
                CredentialKind::Password => "Nueva contraseña (mínimo 8 caracteres)",
            }));
        })
    };
    refresh_placeholder();
    {
        let refresh_placeholder = refresh_placeholder.clone();
        pass_radio.connect_toggled(move |_| refresh_placeholder());
    }
    {
        let (message, cred_status) = (message.clone(), cred_status.clone());
        let (current_entry, new_entry, confirm_entry) = (current_entry.clone(), new_entry.clone(), confirm_entry.clone());
        change_btn.connect_clicked(move |_| {
            let (current, new, repeat) = (
                current_entry.text().to_string(),
                new_entry.text().to_string(),
                confirm_entry.text().to_string(),
            );
            let kind = selected_kind();
            let outcome: Result<String, String> = (|| {
                if new != repeat {
                    return Err("Las claves nuevas no coinciden.".to_string());
                }
                kind.validate_new(&new)?;
                if new == current {
                    return Err("La clave nueva debe ser distinta de la actual.".to_string());
                }
                crate::security::change_credential(&current, &new)?;
                Settings::update(|s| s.credential_kind = kind)
                    .map_err(|e| format!("La clave cambió, pero no se pudo guardar el tipo: {e}"))?;
                Ok(format!("Clave cambiada. Ahora usas {}.", kind.label()))
            })();
            if outcome.is_ok() {
                cred_status.set_text(&format!("Tipo actual: {}", kind.title()));
            }
            current_entry.set_text("");
            new_entry.set_text("");
            confirm_entry.set_text("");
            report(&message, outcome);
        });
    }

    // ---- Maquetación
    vbox.append(&enabled_row);
    vbox.append(&enabled_note);
    vbox.append(&section_title("Modo de bloqueo"));
    vbox.append(&classic_btn);
    vbox.append(&auth_btn);
    vbox.append(&mode_note);
    vbox.append(&section_title("Candado de confirmación (anti-foto / anti-vídeo)"));
    vbox.append(&live_note);
    vbox.append(&live_always);
    vbox.append(&live_uncertain);
    vbox.append(&live_never);
    vbox.append(&hand_btn);
    vbox.append(&hand_note);
    vbox.append(&section_title("Rostro registrado"));
    vbox.append(&face_status);
    vbox.append(&face_row);
    vbox.append(&section_title("Clave de acceso"));
    vbox.append(&cred_status);
    vbox.append(&pin_radio);
    vbox.append(&pass_radio);
    vbox.append(&current_entry);
    vbox.append(&new_entry);
    vbox.append(&confirm_entry);
    vbox.append(&change_btn);

    outer.append(&scroll);
    outer.append(&message);
    outer
}
