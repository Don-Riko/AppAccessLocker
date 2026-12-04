//! Modo Clásico: bloqueo por inactividad (temporizador vía Mutter IdleMonitor).
//!
//! `IdleMonitor` se puede detener (`shutdown`) para que el supervisor cambie de
//! modo en caliente sin reabrir la app protegida.

use gtk4::prelude::*;
use gtk4::{glib, ApplicationWindow};
use libadwaita::Application;
use std::cell::RefCell;
use std::process::{Child, Command};
use std::rc::{Rc, Weak};

/// Inactividad (ms) antes de congelar la app y pedir la clave.
pub const IDLE_LIMIT_MS: u64 = 30_000;

/// Consulta a GNOME cuánto tiempo (en milisegundos) lleva el usuario sin tocar nada
fn get_idle_time_ms() -> u64 {
    let output = Command::new("busctl")
        .args([
            "--user", "call",
            "org.gnome.Mutter.IdleMonitor",
            "/org/gnome/Mutter/IdleMonitor/Core",
            "org.gnome.Mutter.IdleMonitor",
            "GetIdletime",
        ])
        .output();

    if let Ok(out) = output {
        let stdout = String::from_utf8_lossy(&out.stdout);
        // La respuesta suele ser "t 12345", capturamos el número final.
        if let Some(time_str) = stdout.split_whitespace().last() {
            return time_str.parse::<u64>().unwrap_or(0);
        }
    }
    0
}

pub struct IdleMonitor {
    app: Application,
    target_app: String,
    child_rc: Rc<RefCell<Child>>,
    /// Ventana de bloqueo mientras la app está congelada.
    lock_window: Option<ApplicationWindow>,
    dead: bool,
}

impl IdleMonitor {
    /// Reanuda la app y cierra el bloqueo (la clave ya se validó en el lockscreen).
    fn unlock(&mut self) {
        if let Some(w) = self.lock_window.take() {
            w.close();
        }
        super::resume_if_alive(&self.child_rc);
    }

    fn lock(&mut self, this: &Weak<RefCell<IdleMonitor>>) {
        let pid = self.child_rc.borrow().id();
        super::freeze(pid);
        let weak = this.clone();
        let on_unlock = Rc::new(move || {
            if let Some(m) = weak.upgrade() {
                m.borrow_mut().unlock();
            }
        });
        self.lock_window = Some(crate::gui::lockscreen::show_lockscreen(&self.app, &self.target_app, on_unlock));
    }

    /// Detiene el monitor. Si la app estaba bloqueada, se reanuda.
    pub fn shutdown(&mut self) {
        self.dead = true;
        self.unlock();
    }

    /// Tarea periódica. Devuelve `false` cuando el monitor debe terminar.
    fn tick(&mut self, this: &Weak<RefCell<IdleMonitor>>) -> bool {
        if self.dead {
            return false;
        }
        // Si el usuario cerró la app objetivo, terminamos.
        if let Ok(Some(_)) = self.child_rc.borrow_mut().try_wait() {
            if let Some(w) = self.lock_window.take() {
                w.close();
            }
            return false;
        }
        // Ya bloqueada: espera la clave.
        if self.lock_window.is_some() {
            return true;
        }
        if get_idle_time_ms() >= IDLE_LIMIT_MS {
            self.lock(this);
        }
        true
    }
}

/// Inicia el monitor de inactividad (consulta cada segundo).
pub fn start_idle_monitor(app: Application, target_app: String, child_rc: Rc<RefCell<Child>>) -> Rc<RefCell<IdleMonitor>> {
    let monitor = Rc::new(RefCell::new(IdleMonitor { app, target_app, child_rc, lock_window: None, dead: false }));
    let weak = Rc::downgrade(&monitor);
    glib::timeout_add_seconds_local(1, move || {
        let Some(m) = weak.upgrade() else { return glib::ControlFlow::Break };
        let keep = m.borrow_mut().tick(&weak);
        if keep { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
    });
    monitor
}
