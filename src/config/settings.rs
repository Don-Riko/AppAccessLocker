use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub use crate::vision::liveness::LivenessPolicy;

/// Modelos ONNX del reconocimiento facial (paquete `buffalo_sc` de insightface).
pub const FACE_MODELS: [&str; 2] = ["det_500m.onnx", "w600k_mbf.onnx"];
/// Modelos ONNX de manos (MediaPipe, vía opencv_zoo, licencia Apache 2.0).
pub const HAND_MODELS: [&str; 2] = [
    "palm_detection_mediapipe_2023feb.onnx",
    "handpose_estimation_mediapipe_2023feb.onnx",
];

/// Modo de bloqueo de la aplicación protegida.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum LockMode {
    /// Modo clásico: bloquea por inactividad (temporizador vía Mutter IdleMonitor).
    #[default]
    Classic,
    /// Modo autenticador: bloquea cuando la cámara deja de ver al usuario registrado.
    Authenticator,
}

/// Tipo de clave de acceso. Solo condiciona las reglas al *crearla* y los textos de
/// la interfaz; la verificación es siempre contra el hash Argon2 guardado.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CredentialKind {
    /// Numérico, de 4 a 12 dígitos.
    #[default]
    Pin,
    /// Texto libre, de 8 a 128 caracteres.
    Password,
}

impl CredentialKind {
    pub const PIN_LEN: std::ops::RangeInclusive<usize> = 4..=12;
    pub const PASSWORD_LEN: std::ops::RangeInclusive<usize> = 8..=128;

    /// Nombre para mostrar en la interfaz ("PIN" / "contraseña").
    pub fn label(self) -> &'static str {
        match self {
            CredentialKind::Pin => "PIN",
            CredentialKind::Password => "contraseña",
        }
    }

    /// Igual que `label`, con mayúscula inicial (títulos y marcadores de campo).
    pub fn title(self) -> &'static str {
        match self {
            CredentialKind::Pin => "PIN",
            CredentialKind::Password => "Contraseña",
        }
    }

    /// Comprueba que una clave nueva cumple las reglas de este tipo.
    pub fn validate_new(self, secret: &str) -> Result<(), String> {
        let len = secret.chars().count();
        match self {
            CredentialKind::Pin => {
                if !secret.chars().all(|c| c.is_ascii_digit()) {
                    return Err("El PIN solo puede contener dígitos (0-9).".into());
                }
                if !Self::PIN_LEN.contains(&len) {
                    return Err(format!(
                        "El PIN debe tener entre {} y {} dígitos.",
                        Self::PIN_LEN.start(),
                        Self::PIN_LEN.end()
                    ));
                }
            }
            CredentialKind::Password => {
                if !Self::PASSWORD_LEN.contains(&len) {
                    return Err(format!(
                        "La contraseña debe tener entre {} y {} caracteres.",
                        Self::PASSWORD_LEN.start(),
                        Self::PASSWORD_LEN.end()
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub locked_apps: Vec<String>, // Nombres de ejecutables, ej: ["firefox", "telegram-desktop"]
    pub timeout_seconds: u32,

    /// Interruptor global. Apagado: los wrappers no piden clave ni vigilan, y las
    /// apps ya abiertas se reanudan. Solo se cambia desde la ventana de configuración
    /// (protegida con la clave).
    pub enabled: bool,
    /// Tipo de clave de acceso (PIN numérico o contraseña).
    pub credential_kind: CredentialKind,

    /// Modo de bloqueo activo.
    pub lock_mode: LockMode,
    /// Dispositivo V4L2 de la cámara.
    pub camera_device: String,
    /// Cada cuántos segundos se comprueba la presencia del usuario (modo autenticador).
    pub presence_check_interval_secs: u32,
    /// Segundos sin reconocer al usuario antes de bloquear (modo autenticador).
    pub presence_lock_after_secs: u32,
    /// Umbral de similitud coseno para aceptar un rostro como el registrado (0..1).
    pub face_match_threshold: f32,
    /// Similitud a partir de la cual la identidad se considera "fuerte" (sin candado
    /// de confirmación con la política `uncertain`).
    pub face_strong_threshold: f32,
    /// Cuándo exigir el candado de confirmación (gesto aleatorio) al desbloquear.
    pub liveness_policy: LivenessPolicy,
    /// Añadir un gesto de mano/dedos al candado de confirmación (requiere los
    /// modelos de manos; si faltan, se usan solo gestos de cabeza).
    pub hand_gestures: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            locked_apps: Vec::new(),
            timeout_seconds: 30,
            enabled: true,
            credential_kind: CredentialKind::Pin,
            lock_mode: LockMode::Classic,
            camera_device: "/dev/video0".to_string(),
            presence_check_interval_secs: 1,
            presence_lock_after_secs: 3,
            face_match_threshold: 0.40,
            face_strong_threshold: 0.60,
            liveness_policy: LivenessPolicy::Uncertain,
            hand_gestures: false, // se activa desde la ventana de configuración tras calibrar
        }
    }
}

impl Settings {
    fn project_dirs() -> ProjectDirs {
        ProjectDirs::from("com", "tudominio", "AppAccessLocker")
            .expect("No se encontró el directorio de configuración")
    }

    fn config_path() -> PathBuf {
        let proj_dirs = Self::project_dirs();
        let dir = proj_dirs.config_dir();
        fs::create_dir_all(dir).ok();
        dir.join("settings.json")
    }

    /// Directorio donde se buscan los modelos ONNX.
    pub fn models_dir() -> PathBuf {
        Self::project_dirs().data_dir().join("models")
    }

    fn models_present(files: &[&str]) -> bool {
        let dir = Self::models_dir();
        files.iter().all(|f| dir.join(f).exists())
    }

    /// ¿Están los modelos de reconocimiento facial?
    pub fn face_models_present() -> bool {
        Self::models_present(&FACE_MODELS)
    }

    /// ¿Están los modelos de manos?
    pub fn hand_models_present() -> bool {
        Self::models_present(&HAND_MODELS)
    }

    /// Lee la configuración. `None` si el archivo no existe o no se puede interpretar
    /// (los monitores en vivo conservan entonces la última configuración válida en
    /// lugar de caer a los valores por defecto).
    pub fn try_load() -> Option<Self> {
        let data = fs::read_to_string(Self::config_path()).ok()?;
        serde_json::from_str(&data).ok()
    }

    /// Lee la configuración o devuelve los valores por defecto.
    pub fn load() -> Self {
        Self::try_load().unwrap_or_default()
    }

    /// Guarda de forma atómica (escribe a un temporal y renombra), de modo que un
    /// wrapper que lea en ese instante nunca ve un archivo a medias.
    pub fn save(&self) -> Result<(), std::io::Error> {
        let path = Self::config_path();
        let tmp = path.with_extension("json.tmp");
        let data = serde_json::to_string_pretty(self)?;
        fs::write(&tmp, data)?;
        fs::rename(&tmp, &path)
    }

    /// Lee la configuración vigente, aplica `change`, la guarda y la vuelve a leer
    /// de disco para comprobar que el cambio quedó realmente escrito. Partir de una
    /// lectura nueva evita pisar cambios hechos desde otra ventana o proceso.
    pub fn update(change: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
        let mut wanted = Self::load();
        change(&mut wanted);
        wanted.save().map_err(|e| format!("No se pudo guardar: {e}"))?;
        match Self::try_load() {
            Some(on_disk) if on_disk == wanted => Ok(on_disk),
            _ => Err("El cambio no quedó reflejado en el archivo de configuración.".into()),
        }
    }
}
