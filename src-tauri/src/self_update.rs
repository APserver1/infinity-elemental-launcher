//! Actualizaciones del propio launcher (no del juego).
//!
//! Usa tauri-plugin-updater: lee `latest.json` de la última Release publicada
//! en GitHub, descarga el instalador y comprueba su firma con la clave pública
//! de `tauri.conf.json` antes de instalarlo. Una actualización sin la firma de
//! nuestra clave privada se rechaza.
//!
//! En Linux solo se puede autoactualizar la versión AppImage. Si el launcher
//! se instaló con el .deb, se avisa y se ofrece abrir la página de descargas.

use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

pub const RELEASES_PAGE: &str = "https://github.com/APserver1/infinity-elemental-launcher/releases/latest";

#[derive(Default)]
pub struct PendingUpdate(pub Mutex<Option<Update>>);

#[derive(Serialize, Clone)]
pub struct LauncherUpdate {
    pub version: String,
    pub current: String,
    pub notes: Option<String>,
    /// true si hay que descargarla a mano (p. ej. instalación .deb en Linux).
    pub manual: bool,
}

#[derive(Serialize, Clone)]
struct UpdateProgress {
    done: u64,
    total: u64,
}

fn can_self_update() -> bool {
    if cfg!(target_os = "linux") {
        std::env::var_os("APPIMAGE").is_some()
    } else {
        true
    }
}

/// Busca una versión nueva del launcher. Los errores (sin internet, aún no
/// hay releases, modo desarrollo...) no se muestran al jugador: simplemente
/// no hay actualización.
pub async fn check(app: &AppHandle) -> Option<LauncherUpdate> {
    let updater = app.updater().ok()?;
    let update = match updater.check().await {
        Ok(Some(u)) => u,
        Ok(None) => return None,
        Err(e) => {
            eprintln!("[updater] no se pudo comprobar: {e}");
            return None;
        }
    };
    let info = LauncherUpdate {
        version: update.version.clone(),
        current: update.current_version.clone(),
        notes: update.body.clone(),
        manual: !can_self_update(),
    };
    *app.state::<PendingUpdate>().0.lock().unwrap() = Some(update);
    Some(info)
}

/// Descarga, verifica la firma, instala y reinicia el launcher.
pub async fn install(app: &AppHandle) -> Result<(), String> {
    let update = app
        .state::<PendingUpdate>()
        .0
        .lock()
        .unwrap()
        .take()
        .ok_or("No hay ninguna actualización pendiente.")?;
    let mut done: u64 = 0;
    let progress_app = app.clone();
    update
        .download_and_install(
            move |chunk, total| {
                done += chunk as u64;
                let _ = progress_app.emit("launcher-update-progress", UpdateProgress { done, total: total.unwrap_or(0) });
            },
            || {},
        )
        .await
        .map_err(|e| format!("No se pudo actualizar el launcher: {e}"))?;
    app.restart();
}
