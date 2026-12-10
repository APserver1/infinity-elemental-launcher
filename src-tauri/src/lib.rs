mod api;
mod auth;
mod config;
mod games;
mod releases;
mod self_update;

use api::ApiError;
use auth::{Session, UserInfo};
use releases::Latest;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

struct AppState {
    http: reqwest::Client,
    session: Mutex<Option<Session>>,
    busy: AtomicBool,
    cancel: AtomicBool,
}

type CmdResult<T> = Result<T, String>;

/// Errores para el frontend. Los de sesión llevan el prefijo `AUTH:` para que
/// la interfaz vuelva a la pantalla de inicio de sesión.
fn err_msg(e: ApiError) -> String {
    match e {
        ApiError::Unauthorized(m) => format!("AUTH:{m}"),
        other => other.message(),
    }
}

fn data_root(app: &AppHandle) -> CmdResult<PathBuf> {
    let root = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    Ok(root)
}

fn current_session(state: &AppState) -> Option<Session> {
    state.session.lock().unwrap().clone()
}

fn set_session(state: &AppState, session: Option<Session>) {
    if let Some(s) = &session {
        if let Some(rt) = &s.refresh_token {
            auth::store_refresh(rt);
        }
    }
    *state.session.lock().unwrap() = session;
}

/// Renueva el access token con el refresh token (memoria o llavero).
async fn renew(state: &AppState) -> Result<Session, ApiError> {
    let rt = current_session(state)
        .and_then(|s| s.refresh_token)
        .or_else(auth::load_refresh)
        .ok_or_else(|| ApiError::Unauthorized("Sesión caducada.".into()))?;
    match auth::refresh(&state.http, &rt).await {
        Ok(s) => {
            set_session(state, Some(s.clone()));
            Ok(s)
        }
        Err(ApiError::Unauthorized(m)) => {
            auth::clear_refresh();
            set_session(state, None);
            Err(ApiError::Unauthorized(m))
        }
        Err(e) => Err(e),
    }
}

/// Obtiene la última versión; si el token caducó lo renueva y reintenta una vez.
async fn latest_with_retry(state: &AppState) -> Result<Option<Latest>, ApiError> {
    let session = match current_session(state) {
        Some(s) => s,
        None => renew(state).await?,
    };
    match releases::latest(&state.http, &session.access_token).await {
        Err(ApiError::Unauthorized(_)) => {
            let s = renew(state).await?;
            releases::latest(&state.http, &s.access_token).await
        }
        other => other,
    }
}

#[derive(Serialize)]
struct AppInfo {
    platform: &'static str,
    launcher_version: &'static str,
    website: &'static str,
}

#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        platform: config::platform(),
        launcher_version: env!("CARGO_PKG_VERSION"),
        website: config::WEBSITE,
    }
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
enum RestoreResult {
    /// Sesión recuperada.
    Ok { user: UserInfo },
    /// Hay sesión guardada pero no hay conexión: se permite jugar la versión instalada.
    Offline,
    /// Hay que iniciar sesión.
    Anonymous,
}

#[tauri::command]
async fn auth_restore(state: State<'_, AppState>) -> CmdResult<RestoreResult> {
    if auth::load_refresh().is_none() && current_session(&state).is_none() {
        return Ok(RestoreResult::Anonymous);
    }
    match renew(&state).await {
        Ok(s) => Ok(RestoreResult::Ok { user: user_info(&state, &s).await }),
        Err(ApiError::Network(_)) => Ok(RestoreResult::Offline),
        Err(_) => Ok(RestoreResult::Anonymous),
    }
}

async fn user_info(state: &AppState, s: &Session) -> UserInfo {
    auth::profile(&state.http, s).await.unwrap_or_else(|_| UserInfo {
        id: s.user_id.clone(),
        email: s.email.clone(),
        nickname: None,
        display_name: None,
        avatar_url: None,
    })
}

#[tauri::command]
async fn auth_login(state: State<'_, AppState>, email: String, password: String) -> CmdResult<UserInfo> {
    let email = email.trim().to_string();
    if email.is_empty() || password.is_empty() {
        return Err("Escribe tu correo y tu contraseña.".into());
    }
    let session = auth::login(&state.http, &email, &password).await.map_err(|e| e.message())?;
    set_session(&state, Some(session.clone()));
    Ok(user_info(&state, &session).await)
}

#[tauri::command]
async fn auth_logout(state: State<'_, AppState>) -> CmdResult<()> {
    if let Some(s) = current_session(&state) {
        auth::logout(&state.http, &s).await;
    }
    auth::clear_refresh();
    set_session(&state, None);
    Ok(())
}

#[tauri::command]
async fn fetch_latest(state: State<'_, AppState>) -> CmdResult<Option<Latest>> {
    latest_with_retry(&state).await.map_err(err_msg)
}

#[tauri::command]
fn get_installed(app: AppHandle) -> CmdResult<Option<games::Installed>> {
    Ok(games::read_installed(&data_root(&app)?))
}

/// Guarda que libera la marca de "ocupado" aunque la instalación falle.
struct BusyGuard<'a>(&'a AtomicBool);
impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Descarga e instala la última versión. No acepta URLs del frontend: vuelve a
/// consultar el servidor y solo descarga del almacenamiento de InsForge.
#[tauri::command]
async fn install_latest(app: AppHandle, state: State<'_, AppState>) -> CmdResult<games::Installed> {
    if state.busy.swap(true, Ordering::SeqCst) {
        return Err("Ya hay una instalación en curso.".into());
    }
    let _guard = BusyGuard(&state.busy);
    games::cancel_flag_reset(&state.cancel);

    let latest = latest_with_retry(&state)
        .await
        .map_err(err_msg)?
        .ok_or("No hay ninguna versión publicada para tu sistema.")?;
    let root = data_root(&app)?;
    let downloads = root.join("downloads");
    let games_dir = games::games_dir(&root);
    std::fs::create_dir_all(&downloads).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&games_dir).map_err(|e| e.to_string())?;

    let dir_name = games::version_dir_name(&latest.release.version);
    let ext = if latest.asset.name.to_ascii_lowercase().ends_with(".zip") { "zip" } else { "tar.gz" };
    let archive = downloads.join(format!("{dir_name}.{ext}"));
    let sha = games::download(&app, &state.http, &latest.asset, &archive, &state.cancel).await?;

    let staging = games_dir.join(format!(".staging-{dir_name}"));
    let final_dir = games_dir.join(&dir_name);
    let _ = std::fs::remove_dir_all(&staging);
    let (app2, archive2, staging2, name) = (app.clone(), archive.clone(), staging.clone(), latest.asset.name.clone());
    tauri::async_runtime::spawn_blocking(move || games::extract(&app2, &archive2, &name, &staging2))
        .await
        .map_err(|e| e.to_string())??;
    let _ = std::fs::remove_file(&archive);

    let exe = games::find_executable(&staging).ok_or_else(|| {
        let _ = std::fs::remove_dir_all(&staging);
        "No se encontró el ejecutable del juego dentro del archivo descargado.".to_string()
    })?;
    let rel_in_version = exe.strip_prefix(&staging).map_err(|e| e.to_string())?.to_path_buf();
    let _ = std::fs::remove_dir_all(&final_dir);
    std::fs::rename(&staging, &final_dir).map_err(|e| format!("No se pudo activar la nueva versión: {e}"))?;

    let previous = games::read_installed(&root).map(|i| i.version).filter(|v| *v != latest.release.version);
    let installed = games::Installed {
        version: latest.release.version.clone(),
        release_id: latest.release.id.clone(),
        platform: config::platform().into(),
        executable: PathBuf::from(&dir_name).join(rel_in_version).to_string_lossy().into_owned(),
        sha256: sha,
        installed_at: games::now(),
        previous: previous.clone(),
    };
    games::write_installed(&root, &installed).map_err(|e| e.to_string())?;
    let prev_dir = previous.as_deref().map(games::version_dir_name);
    let mut keep = vec![dir_name.as_str()];
    if let Some(p) = prev_dir.as_deref() {
        keep.push(p);
    }
    games::cleanup(&root, &keep);
    games::emit(&app, "done", 1, 1);
    Ok(installed)
}

#[tauri::command]
fn cancel_install(state: State<'_, AppState>) {
    state.cancel.store(true, Ordering::Relaxed);
}

#[tauri::command]
fn launch_game(app: AppHandle) -> CmdResult<()> {
    let root = data_root(&app)?;
    let installed = games::read_installed(&root).ok_or("El juego no está instalado.")?;
    let exe = games::games_dir(&root).join(&installed.executable);
    let dir = exe.parent().ok_or("Ruta de juego inválida.")?;
    std::process::Command::new(&exe)
        .current_dir(dir)
        .spawn()
        .map_err(|e| format!("No se pudo iniciar el juego: {e}"))?;
    Ok(())
}

#[tauri::command]
fn open_game_folder(app: AppHandle) -> CmdResult<()> {
    let dir = games::games_dir(&data_root(&app)?);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    app.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_website(app: AppHandle, path: Option<String>) -> CmdResult<()> {
    // Solo se abren enlaces del sitio oficial.
    let path = path.unwrap_or_default();
    let safe: String = path.chars().filter(|c| c.is_ascii_alphanumeric() || "/-_#?=.".contains(*c)).collect();
    app.opener()
        .open_url(format!("{}/{}", config::WEBSITE, safe.trim_start_matches('/')), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn check_launcher_update(app: AppHandle) -> CmdResult<Option<self_update::LauncherUpdate>> {
    Ok(self_update::check(&app).await)
}

#[tauri::command]
async fn install_launcher_update(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    if state.busy.load(Ordering::SeqCst) {
        return Err("Espera a que termine la instalación del juego.".into());
    }
    self_update::install(&app).await
}

#[tauri::command]
fn open_launcher_releases(app: AppHandle) -> CmdResult<()> {
    app.opener()
        .open_url(self_update::RELEASES_PAGE, None::<&str>)
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(self_update::PendingUpdate::default())
        .manage(AppState {
            http: api::client(),
            session: Mutex::new(None),
            busy: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            auth_restore,
            auth_login,
            auth_logout,
            fetch_latest,
            get_installed,
            install_latest,
            cancel_install,
            launch_game,
            open_game_folder,
            open_website,
            check_launcher_update,
            install_launcher_update,
            open_launcher_releases
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar el launcher");
}
