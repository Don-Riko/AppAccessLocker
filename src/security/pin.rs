use super::{argon2, keyring};

pub fn setup_new_pin(pin: &str) -> Result<(), String> {
    let hashed = argon2::hash_pin(pin);
    keyring::save_hashed_pin(&hashed).map_err(|e| e.to_string())
}

pub fn validate_pin(pin: &str) -> bool {
    if let Some(hashed_pin) = keyring::get_hashed_pin() {
        argon2::verify_pin(pin, &hashed_pin)
    } else {
        false
    }
}

/// Sustituye la clave de acceso. Exige la clave actual y comprueba, leyéndola de
/// vuelta del keyring, que la nueva quedó guardada. Las reglas de formato (PIN o
/// contraseña) las valida quien llama con `CredentialKind::validate_new`.
pub fn change_credential(current: &str, new: &str) -> Result<(), String> {
    if !validate_pin(current) {
        return Err("La clave actual no es correcta.".into());
    }
    setup_new_pin(new)?;
    if !validate_pin(new) {
        return Err("No se pudo comprobar la clave nueva tras guardarla; revisa el keyring.".into());
    }
    Ok(())
}
