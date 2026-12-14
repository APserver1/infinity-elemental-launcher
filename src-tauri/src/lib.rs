mod api;
mod auth;
mod config;
mod crash;
mod games;
mod releases;
mod self_update;
mod skins;

use api::ApiError;
use auth::{Session, UserInfo};
use releases::Latest;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

struct AppState {
    http: reqwest::Client,
    session: Mutex<Option<Session>>,
    /// Perfil de la cuenta (apodo para el juego).
    user: Mutex<Option<UserInfo>>,
    busy: AtomicBool,
    cancel: AtomicBool,
    /// Hay una partida abierta desde este launcher.
    game_running: AtomicBool,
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
async fn auth_restore(app: AppHandle, state: State<'_, AppState>) -> CmdResult<RestoreResult> {
    if auth::load_refresh().is_none() && current_session(&state).is_none() {
        return Ok(RestoreResult::Anonymous);
    }
    match renew(&state).await {
        Ok(s) => {
            let user = user_info(&state, &s).await;
            remember_user(&app, &state, &user);
            Ok(RestoreResult::Ok { user })
        }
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
async fn auth_login(app: AppHandle, state: State<'_, AppState>, email: String, password: String) -> CmdResult<UserInfo> {
    let email = email.trim().to_string();
    if email.is_empty() || password.is_empty() {
        return Err("Escribe tu correo y tu contraseña.".into());
    }
    let session = auth::login(&state.http, &email, &password).await.map_err(|e| e.message())?;
    set_session(&state, Some(session.clone()));
    let user = user_info(&state, &session).await;
    remember_user(&app, &state, &user);
    Ok(user)
}

/// Guarda el apodo en memoria y en disco (para jugar sin conexión).
fn remember_user(app: &AppHandle, state: &AppState, user: &UserInfo) {
    *state.user.lock().unwrap() = Some(user.clone());
    if let Ok(root) = data_root(app) {
        let _ = std::fs::write(
            root.join("profile.json"),
            serde_json::json!({ "nickname": user.nickname, "display_name": user.display_name }).to_string(),
        );
    }
}

fn nickname_for_game(app: &AppHandle, state: &AppState) -> String {
    let pick = |nick: Option<String>, display: Option<String>| nick.filter(|n| !n.trim().is_empty()).or(display).unwrap_or_default();
    if let Some(u) = state.user.lock().unwrap().clone() {
        return pick(u.nickname, u.display_name);
    }
    data_root(app)
        .ok()
        .and_then(|root| std::fs::read_to_string(root.join("profile.json")).ok())
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .map(|v| {
            pick(
                v.get("nickname").and_then(|x| x.as_str()).map(str::to_owned),
                v.get("display_name").and_then(|x| x.as_str()).map(str::to_owned),
            )
        })
        .unwrap_or_default()
}

#[tauri::command]
async fn auth_logout(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    if let Some(s) = current_session(&state) {
        auth::logout(&state.http, &s).await;
    }
    // La skin en caché es de esta cuenta: la siguiente no debe heredarla.
    if let Ok(root) = data_root(&app) {
        skins::clear_cache(&root);
    }
    auth::clear_refresh();
    set_session(&state, None);
    *state.user.lock().unwrap() = None;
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
    let token = current_session(&state).map(|s| s.access_token).unwrap_or_default();
    let url = match releases::download_url(&state.http, &token, &latest.asset.id).await {
        Err(ApiError::Unauthorized(_)) => {
            let s = renew(&state).await.map_err(err_msg)?;
            releases::download_url(&state.http, &s.access_token, &latest.asset.id).await
        }
        other => other,
    }
    .map_err(err_msg)?;
    let sha = games::download(&app, &state.http, &latest.asset, &url, &archive, &state.cancel).await?;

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
fn launch_game(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    if state.game_running.load(Ordering::SeqCst) {
        return Err("El juego ya está abierto.".into());
    }
    let root = data_root(&app)?;
    let installed = games::read_installed(&root).ok_or("El juego no está instalado.")?;
    let exe = games::games_dir(&root).join(&installed.executable);
    let nickname = nickname_for_game(&app, &state);
    let skin = skins::cache_path(&root);
    let skin = skin.is_file().then_some(skin);
    let launched = crash::launch(&root, &exe, &nickname, skin.as_deref())?;
    state.game_running.store(true, Ordering::SeqCst);
    let app2 = app.clone();
    let version = installed.version.clone();
    std::thread::spawn(move || {
        let mut child = launched.child;
        let status = child.wait().ok();
        tauri::async_runtime::block_on(on_game_exit(app2, launched.dir, status, version));
    });
    Ok(())
}

#[tauri::command]
fn game_running(state: State<'_, AppState>) -> bool {
    state.game_running.load(Ordering::SeqCst)
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Sube un informe renovando la sesión si hace falta.
async fn upload_report(state: &AppState, report: &crash::CrashReport) -> Result<String, ApiError> {
    let session = match current_session(state) {
        Some(s) => s,
        None => renew(state).await?,
    };
    match crash::upload(&state.http, &session.access_token, report).await {
        Err(ApiError::Unauthorized(_)) => {
            let s = renew(state).await?;
            crash::upload(&state.http, &s.access_token, report).await
        }
        other => other,
    }
}

/// Envía un informe y decide qué hacer con la carpeta de la sesión.
async fn deliver(state: &AppState, dir: &std::path::Path, report: &crash::CrashReport) -> (String, Option<String>, Option<String>) {
    match upload_report(state, report).await {
        Ok(id) => {
            let _ = std::fs::remove_dir_all(dir);
            ("sent".into(), Some(id), None)
        }
        // Sin conexión o sin sesión: se guarda y se reintenta en otra ocasión.
        Err(e @ (ApiError::Network(_) | ApiError::Unauthorized(_))) => {
            crash::save_pending(dir, report);
            ("queued".into(), None, Some(e.message()))
        }
        // El servidor lo rechaza (límite, tamaño…): reintentar no serviría.
        Err(e) => {
            let _ = std::fs::remove_dir_all(dir);
            ("dropped".into(), None, Some(e.message()))
        }
    }
}

async fn on_game_exit(app: AppHandle, dir: PathBuf, status: Option<std::process::ExitStatus>, version: String) {
    let state = app.state::<AppState>();
    state.game_running.store(false, Ordering::SeqCst);
    if !crash::crashed(status.as_ref(), &dir) {
        let _ = std::fs::remove_dir_all(&dir);
        let _ = app.emit("game-exited", serde_json::json!({ "crashed": false }));
        return;
    }
    let exit_info = crash::describe_exit(status.as_ref());
    let report = crash::build_report(&dir, "crash", exit_info, &version);
    crash::save_pending(&dir, &report);
    show_window(&app);
    let event = |status: &str, id: Option<String>, message: Option<String>| crash::CrashEvent {
        status: status.into(),
        report_id: id,
        summary: report.summary.clone(),
        exit_info: report.exit_info.clone(),
        message,
    };
    let _ = app.emit("game-crashed", event("sending", None, None));
    let (status, id, message) = deliver(&state, &dir, &report).await;
    let _ = app.emit("game-crashed", event(&status, id, message));
}

#[derive(Serialize)]
struct PendingResult {
    sent: usize,
    queued: usize,
}

/// Envía informes pendientes y detecta sesiones que terminaron mal mientras el
/// launcher estaba cerrado.
#[tauri::command]
async fn process_pending_reports(app: AppHandle, state: State<'_, AppState>) -> CmdResult<PendingResult> {
    let root = data_root(&app)?;
    let mut result = PendingResult { sent: 0, queued: 0 };
    if state.game_running.load(Ordering::SeqCst) {
        return Ok(result);
    }
    let Ok(entries) = std::fs::read_dir(crash::sessions_dir(&root)) else { return Ok(result) };
    let fallback = games::read_installed(&root).map(|i| i.version).unwrap_or_default();
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let report = match crash::load_pending(&dir) {
            Some(r) => r,
            None if crash::pid_alive(&dir) => continue, // partida todavía abierta
            None if dir.join("crash_session.txt").is_file() => {
                crash::build_report(&dir, "unclean_exit", crash::describe_exit(None), &fallback)
            }
            None => {
                let _ = std::fs::remove_dir_all(&dir);
                continue;
            }
        };
        match deliver(&state, &dir, &report).await.0.as_str() {
            "sent" => result.sent += 1,
            "queued" => {
                result.queued += 1;
                break; // sin conexión: no insistir con el resto
            }
            _ => {}
        }
    }
    Ok(result)
}

#[tauri::command]
async fn send_crash_comment(state: State<'_, AppState>, id: String, comment: String) -> CmdResult<()> {
    let session = match current_session(&state) {
        Some(s) => s,
        None => renew(&state).await.map_err(err_msg)?,
    };
    crash::add_comment(&state.http, &session.access_token, &id, &comment)
        .await
        .map_err(err_msg)
}

/* ---------------------------------------------------------------------------
   Skin del jugador (Ajustes -> Jugador)
--------------------------------------------------------------------------- */

async fn session_or_renew(state: &AppState) -> Result<Session, ApiError> {
    match current_session(state) {
        Some(s) => Ok(s),
        None => renew(state).await,
    }
}

/// Lee la skin de la cuenta y actualiza la copia local que recibe el juego.
#[tauri::command]
async fn get_skin(app: AppHandle, state: State<'_, AppState>) -> CmdResult<Option<skins::Skin>> {
    let session = session_or_renew(&state).await.map_err(err_msg)?;
    let skin = match skins::fetch(&state.http, &session).await {
        Err(ApiError::Unauthorized(_)) => {
            let s = renew(&state).await.map_err(err_msg)?;
            skins::fetch(&state.http, &s).await
        }
        other => other,
    }
    .map_err(err_msg)?;
    let root = data_root(&app)?;
    match &skin {
        Some(s) => {
            let _ = skins::write_cache(&root, &s.png_base64);
        }
        None => skins::clear_cache(&root),
    }
    Ok(skin)
}

#[tauri::command]
async fn save_skin(app: AppHandle, state: State<'_, AppState>, png_base64: String) -> CmdResult<Option<skins::Skin>> {
    let bytes = skins::decode_base64(&png_base64)?;
    skins::validate_png(&bytes)?;
    let session = session_or_renew(&state).await.map_err(err_msg)?;
    let saved = match skins::save(&state.http, &session, &png_base64).await {
        Err(ApiError::Unauthorized(_)) => {
            let s = renew(&state).await.map_err(err_msg)?;
            skins::save(&state.http, &s, &png_base64).await
        }
        other => other,
    }
    .map_err(err_msg)?;
    skins::write_cache(&data_root(&app)?, &png_base64)?;
    Ok(saved)
}

#[tauri::command]
async fn delete_skin(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    let session = session_or_renew(&state).await.map_err(err_msg)?;
    match skins::delete(&state.http, &session).await {
        Err(ApiError::Unauthorized(_)) => {
            let s = renew(&state).await.map_err(err_msg)?;
            skins::delete(&state.http, &s).await
        }
        other => other,
    }
    .map_err(err_msg)?;
    skins::clear_cache(&data_root(&app)?);
    Ok(())
}

/// Guarda una copia de la skin en la carpeta Descargas del usuario.
#[tauri::command]
fn export_skin(app: AppHandle, png_base64: String, file_name: String) -> CmdResult<String> {
    let bytes = skins::decode_base64(&png_base64)?;
    skins::validate_png(&bytes)?;
    let dir = app
        .path()
        .download_dir()
        .or_else(|_| app.path().document_dir())
        .map_err(|e| format!("No se encontró la carpeta Descargas: {e}"))?;
    let path = skins::export_path(&dir, &file_name);
    std::fs::write(&path, &bytes).map_err(|e| format!("No se pudo guardar la skin: {e}"))?;
    Ok(path.to_string_lossy().into_owned())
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
            user: Mutex::new(None),
            busy: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            game_running: AtomicBool::new(false),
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
            game_running,
            process_pending_reports,
            send_crash_comment,
            get_skin,
            save_skin,
            delete_skin,
            export_skin,
            open_game_folder,
            open_website,
            check_launcher_update,
            install_launcher_update,
            open_launcher_releases
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar el launcher");
}
