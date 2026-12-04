pub mod activity;
pub mod camera_guard;
pub mod presence;
pub mod supervisor;

use std::cell::RefCell;
use std::process::{Child, Command};
use std::rc::Rc;

/// Congela el proceso objetivo (SIGSTOP).
pub fn freeze(pid: u32) {
    Command::new("kill").args(["-STOP", &pid.to_string()]).status().ok();
}

/// Reanuda el proceso objetivo (SIGCONT).
pub fn resume(pid: u32) {
    Command::new("kill").args(["-CONT", &pid.to_string()]).status().ok();
}

/// Reanuda el proceso solo si sigue vivo (evita señalar un PID ya reutilizado).
pub fn resume_if_alive(child: &Rc<RefCell<Child>>) {
    let mut c = child.borrow_mut();
    if matches!(c.try_wait(), Ok(None)) {
        resume(c.id());
    }
}
