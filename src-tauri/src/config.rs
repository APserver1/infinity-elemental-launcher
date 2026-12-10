//! Configuración pública del launcher.
//!
//! Aquí SOLO va la clave anónima (anon) de InsForge: es pública por diseño y
//! únicamente puede hacer lo que permiten las políticas RLS de la base de datos
//! (leer versiones publicadas, iniciar sesión...). La clave de administrador
//! (`ik_...`) nunca debe compilarse en el launcher.
//!
//! Ambos valores pueden sobrescribirse al compilar con las variables de entorno
//! `IE_API_BASE` e `IE_ANON_KEY`.

pub const API_BASE: &str = match option_env!("IE_API_BASE") {
    Some(v) => v,
    None => "https://insforge.cineasta.org",
};

pub const ANON_KEY: &str = match option_env!("IE_ANON_KEY") {
    Some(v) => v,
    None => "anon_5448c4040a7cf144b578e6bab534a7bdd2ccd175",
};

pub const WEBSITE: &str = "https://infinity-elemental.netlify.app";

/// Nombre del servicio en el llavero del sistema.
pub const KEYRING_SERVICE: &str = "infinity-elemental-launcher";
pub const KEYRING_USER: &str = "refresh-token";

/// Valor de la columna `platform` de `ie_release_assets` para este sistema.
/// Se decide al compilar: cada binario del launcher sabe qué juego descargar.
pub fn platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else {
        "Unsupported"
    }
}
