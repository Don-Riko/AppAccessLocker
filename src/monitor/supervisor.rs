//! Supervisor de la app protegida.
//!
//! Cada wrapper tiene un supervisor que relee `settings.json` cada pocos segundos y
//! mantiene en marcha el monitor que corresponde: inactividad (Clásico), presencia
//! por cámara (Autenticador) o ninguno (interruptor global apagado). Así, cambiar
//! de modo o apagar el interruptor desde la ventana de configuración se aplica a
//! las apps que ya estaban abiertas, sin reabrirlas.

use crate::config::settings::{LockMode, Settings};
use super::activity::{self, IdleMonitor};
use super::presence::{self, Monitor as PresenceMonitor};
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita::Application;
use std::cell::RefCell;
use std::process::{Child, Command};
use std::rc::Rc;

/// Cada cuántos segundos se relee la configuración.
const POLL_SECS: u32 = 2;
/// Cada cuántos sondeos se reevalúa un respaldo al modo Clásico (p. ej. porque
/// se acaba de registrar el rostro o de copiar los modelos).
const FALLBACK_RECHECK_POLLS: u32 = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// Interruptor global apagado: no se pide clave ni se vigila.
    Off,
    Classic,
    Presence,
}

enum Engine {
    Off,
    Classic(Rc<RefCell<IdleMonitor>>),
    Presence(Rc<RefCell<PresenceMonitor>>),
}

impl Engine {
    fn kind(&self) -> Kind {
        match self {
            Engine::Off => Kind::Off,
            Engine::Classic(_) => Kind::Classic,
            Engine::Presence(_) => Kind::Presence,
        }
    }

    fn shutdown(&self) {
        match self {
            Engine::Off => {}
            Engine::Classic(m) => m.borrow_mut().shutdown(),
            Engine::Presence(m) => m.borrow_mut().shutdown(),
        }
    }
}

/// Monitor que corresponde a la configuración. El modo Autenticador exige rostro
/// registrado y modelos; si falta algo se cae al modo Clásico (nunca a "sin bloqueo").
fn desired_kind(s: &Settings) -> Kind {
    if !s.enabled {
        return Kind::Off;
    }
    match s.lock_mode {
        LockMode::Classic => Kind::Classic,
        LockMode::Authenticator => {
            if crate::security::has_face_template() && Settings::face_models_present() {
                Kind::Presence
            } else {
                Kind::Classic
            }
        }
    }
}

pub struct Supervisor {
    app: Application,
    target_app: String,
    child_rc: Rc<RefCell<Child>>,
    settings: Settings,
    engine: Engine,
    polls_in_fallback: u32,
    _hold: gtk4::gio::ApplicationHoldGuard,
}

impl Supervisor {
    fn start_engine(&mut self, kind: Kind) {
        self.engine = match kind {
            Kind::Off => Engine::Off,
            Kind::Classic => Engine::Classic(activity::start_idle_monitor(
                self.app.clone(),
                self.target_app.clone(),
                self.child_rc.clone(),
            )),
            Kind::Presence => match crate::security::get_face_template() {
                Some(template) => Engine::Presence(presence::start_presence_monitor(
                    self.app.clone(),
                    self.target_app.clone(),
                    self.child_rc.clone(),
                    self.settings.clone(),
                    template,
                )),
                None => {
                    eprintln!("[supervisor] no se pudo leer la plantilla facial: se usa el modo Clásico");
                    Engine::Classic(activity::start_idle_monitor(
                        self.app.clone(),
                        self.target_app.clone(),
                        self.child_rc.clone(),
                    ))
                }
            },
        };
        eprintln!("[supervisor] {} → monitor {:?}", self.target_app, self.engine.kind());
    }

    fn switch_to(&mut self, kind: Kind) {
        self.engine.shutdown();
        self.start_engine(kind);
    }

    /// Aplica una configuración nueva (ya leída sin errores).
    fn apply(&mut self, new: Settings) {
        let kind = desired_kind(&new);
        let camera_changed = kind == Kind::Presence && new.camera_device != self.settings.camera_device;
        self.settings = new;
        if kind != self.engine.kind() || camera_changed {
            self.switch_to(kind);
        } else if let Engine::Presence(m) = &self.engine {
            m.borrow_mut().apply_settings(self.settings.clone());
        }
        self.polls_in_fallback = 0;
    }

    /// Tarea periódica. Devuelve `false` cuando el supervisor debe terminar.
    fn tick(&mut self) -> bool {
        // La app objetivo terminó: apagar el monitor y salir.
        if let Ok(Some(_)) = self.child_rc.borrow_mut().try_wait() {
            self.engine.shutdown();
            return false;
        }

        if let Some(new) = Settings::try_load() {
            if new != self.settings {
                self.apply(new);
                return true;
            }
        }

        // Respaldo: en modo Autenticador sin rostro/modelos se usa el Clásico; si
        // eso se arregla después, se pasa a Presencia sin esperar a otro cambio.
        let in_fallback = self.settings.enabled
            && self.settings.lock_mode == LockMode::Authenticator
            && self.engine.kind() == Kind::Classic;
        if in_fallback {
            self.polls_in_fallback += 1;
            if self.polls_in_fallback >= FALLBACK_RECHECK_POLLS {
                self.polls_in_fallback = 0;
                if desired_kind(&self.settings) == Kind::Presence {
                    self.switch_to(Kind::Presence);
                }
            }
        }
        true
    }
}

/// Lanza la app protegida y la pone bajo supervisión. Con el interruptor global
/// apagado la app arranca igual, sin monitor; si se enciende después, el monitor
/// entra en marcha sobre ella.
pub fn launch(app: &Application, target_app: &str, app_args: &[String]) -> std::io::Result<()> {
    let child = Command::new(target_app).args(app_args).spawn()?;
    let child_rc = Rc::new(RefCell::new(child));

    let settings = Settings::load();
    let mut supervisor = Supervisor {
        app: app.clone(),
        target_app: target_app.to_string(),
        child_rc,
        settings,
        engine: Engine::Off,
        polls_in_fallback: 0,
        _hold: app.hold(),
    };
    let kind = desired_kind(&supervisor.settings);
    supervisor.start_engine(kind);

    let supervisor = Rc::new(RefCell::new(supervisor));
    glib::timeout_add_seconds_local(POLL_SECS, move || {
        if supervisor.borrow_mut().tick() {
            glib::ControlFlow::Continue
        } else {
            glib::ControlFlow::Break
        }
    });
    Ok(())
}
