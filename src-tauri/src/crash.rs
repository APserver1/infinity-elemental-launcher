//! Arranque del juego, detección de cierres inesperados e informes de crash.
//!
//! Cada partida tiene su carpeta `sessions/<marca de tiempo>/`:
//!   output.log         salida completa del motor (stdout + stderr). En un crash
//!                      nativo, Godot escribe aquí la traza de C++ y GDScript.
//!   crash_session.txt  informe del juego (CrashReporter.gd). Se borra si el
//!                      juego se cierra con normalidad.
//!   context.json       datos de la sesión que escribe el juego (versión, pid…).
//!   report.json        informe pendiente de enviar (sin conexión, sesión caducada).
//!
//! Hay crash si el proceso termina con error o si queda `crash_session.txt`.
//! Si el launcher estaba cerrado cuando el juego murió, el informe se detecta y
//! se envía la próxima vez que se abra el launcher.

use crate::api::ApiError;
use crate::config::{platform, API_BASE};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const SESSION_LOG_MAX: usize = 240_000;
const ENGINE_OUTPUT_MAX: usize = 240_000;
const WATCHDOG_MAX: usize = 60_000;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CrashReport {
    pub occurred_at: String,
    pub kind: String,
    pub game_version: String,
    pub platform: String,
    pub launcher_version: String,
    pub exit_info: String,
    pub summary: String,
    pub session_log: String,
    pub engine_output: String,
    pub watchdog_log: String,
    pub context: Value,
}

#[derive(Serialize, Clone)]
pub struct CrashEvent {
    /// "sending" | "sent" | "queued" | "dropped"
    pub status: String,
    pub report_id: Option<String>,
    pub summary: String,
    pub exit_info: String,
    pub message: Option<String>,
}

pub fn sessions_dir(root: &Path) -> PathBuf {
    root.join("sessions")
}

pub struct Launched {
    pub child: std::process::Child,
    pub dir: PathBuf,
}

/// Arranca el juego con el apodo de la cuenta y la carpeta de sesión.
pub fn launch(root: &Path, exe: &Path, nickname: &str, skin: Option<&Path>) -> Result<Launched, String> {
    let started = now_ms();
    let dir = sessions_dir(root).join(started.to_string());
    fs::create_dir_all(&dir).map_err(|e| format!("No se pudo preparar la sesión: {e}"))?;
    let out = fs::File::create(dir.join("output.log")).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(exe);
    cmd.current_dir(exe.parent().ok_or("Ruta de juego inválida.")?)
        .arg("--")
        .arg(format!("--launcher-session-dir={}", dir.display()))
        .arg(format!("--launcher-version={}", env!("CARGO_PKG_VERSION")))
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err));
    if !nickname.trim().is_empty() {
        cmd.arg(format!("--nickname={}", nickname.trim()));
    }
    // Skin de la cuenta (copia local de skins::cache_path).
    if let Some(skin) = skin {
        cmd.arg(format!("--skin={}", skin.display()));
    }
    if std::env::var_os("IE_LAUNCHER_TEST_CRASH").is_some() {
        cmd.arg("--launcher-test-crash");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let child = cmd.spawn().map_err(|e| format!("No se pudo iniciar el juego: {e}"))?;
    Ok(Launched { child, dir })
}

/// ¿Terminó la sesión de forma inesperada?
pub fn crashed(status: Option<&ExitStatus>, dir: &Path) -> bool {
    dir.join("crash_session.txt").is_file() || status.map(|s| !s.success()).unwrap_or(false)
}

pub fn describe_exit(status: Option<&ExitStatus>) -> String {
    let Some(status) = status else {
        return "desconocido (el launcher estaba cerrado)".into();
    };
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            let name = match sig {
                4 => "SIGILL, instrucción ilegal",
                6 => "SIGABRT, abortado",
                7 => "SIGBUS, error de bus",
                8 => "SIGFPE, error aritmético",
                9 => "SIGKILL, cerrado a la fuerza o sin memoria",
                11 => "SIGSEGV, acceso a memoria inválido",
                15 => "SIGTERM, terminado",
                _ => "señal",
            };
            return format!("señal {sig} ({name})");
        }
    }
    match status.code() {
        Some(code) => {
            let hex = code as u32;
            let name = match hex {
                0xC000_0005 => " (acceso a memoria inválido)",
                0xC000_0409 => " (desbordamiento de búfer de pila)",
                0xC000_00FD => " (desbordamiento de pila)",
                0xC000_0374 => " (memoria del heap corrupta)",
                0xC000_001D => " (instrucción ilegal)",
                0x8000_0003 => " (punto de interrupción / abortado)",
                _ => "",
            };
            if cfg!(windows) && hex >= 0x8000_0000 {
                format!("código 0x{hex:08X}{name}")
            } else {
                format!("código {code}{name}")
            }
        }
        None => "desconocido".into(),
    }
}

/// Construye el informe a partir de los archivos de la sesión.
pub fn build_report(dir: &Path, kind: &str, exit_info: String, fallback_version: &str) -> CrashReport {
    let context_file: Value = fs::read_to_string(dir.join("context.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({}));
    let session_log = read_tail(&dir.join("crash_session.txt"), SESSION_LOG_MAX);
    let engine_output = read_tail(&dir.join("output.log"), ENGINE_OUTPUT_MAX);
    let watchdog_log = context_file
        .get("watchdog_log_path")
        .and_then(Value::as_str)
        .map(|p| read_tail(Path::new(p), WATCHDOG_MAX))
        .unwrap_or_default();
    let game_version = context_file
        .get("game_version")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .unwrap_or(fallback_version)
        .to_string();
    let started = dir.file_name().and_then(|n| n.to_str()).and_then(|n| n.parse::<u64>().ok());
    let mut context = context_file.clone();
    if let Value::Object(map) = &mut context {
        map.insert("os".into(), json!(std::env::consts::OS));
        map.insert("arch".into(), json!(std::env::consts::ARCH));
        if let Some(s) = started {
            map.insert("play_seconds".into(), json!(now_ms().saturating_sub(s) / 1000));
        }
        // Rutas locales del jugador: no aportan nada y pueden incluir su nombre de usuario del sistema.
        map.remove("engine_log_path");
        map.remove("watchdog_log_path");
    }
    let summary = summarize(&engine_output, &session_log, &exit_info);
    CrashReport {
        occurred_at: iso_utc(SystemTime::now()),
        kind: kind.into(),
        game_version,
        platform: platform().into(),
        launcher_version: env!("CARGO_PKG_VERSION").into(),
        exit_info,
        summary,
        session_log,
        engine_output,
        watchdog_log,
        context,
    }
}

/// Una línea que resuma el crash, para verlo de un vistazo en la base de datos.
fn summarize(engine_output: &str, session_log: &str, exit_info: &str) -> String {
    let mut parts = Vec::new();
    if let Some(line) = engine_output.lines().rev().find(|l| l.contains("Program crashed with signal") || l.contains("CrashHandlerException")) {
        parts.push(line.trim().to_string());
    }
    // Primer marco de la traza GDScript del crash (la última de la salida).
    if let Some(pos) = engine_output.rfind("GDScript backtrace (most recent call first):") {
        if let Some(frame) = engine_output[pos..].lines().nth(1) {
            if frame.trim_start().starts_with('[') {
                parts.push(format!("GDScript: {}", frame.trim()));
            }
        }
    }
    // Primer marco C++ propio (no de libc ni del manejador de señales).
    if let Some(pos) = engine_output.rfind("Dumping the backtrace") {
        if let Some(frame) = engine_output[pos..]
            .lines()
            .filter(|l| l.trim_start().starts_with('['))
            .find(|l| !l.contains("libc.so") && !l.contains("ntdll") && !l.contains("KERNELBASE"))
        {
            parts.push(format!("C++: {}", frame.trim()));
        }
    }
    if parts.is_empty() {
        if let Some(last_error) = session_log.lines().rev().find(|l| l.contains("] Error") || l.contains("] Error de script")) {
            parts.push(format!("Último error: {}", last_error.trim()));
        }
    }
    if parts.is_empty() {
        parts.push(format!("El juego terminó con {exit_info}"));
    }
    let mut s = parts.join(" | ");
    truncate_bytes(&mut s, 590);
    s
}

/// Envía el informe. Devuelve el id creado.
pub async fn upload(http: &reqwest::Client, token: &str, report: &CrashReport) -> Result<String, ApiError> {
    let resp = http
        .post(format!("{API_BASE}/api/database/records/ie_crash_reports?select=id"))
        .bearer_auth(token)
        .header("Prefer", "return=representation")
        .json(&[report])
        .timeout(std::time::Duration::from_secs(60))
        .send()
        .await
        .map_err(|e| ApiError::Network(e.to_string()))?;
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(ApiError::Unauthorized("Sesión caducada.".into()));
    }
    if !status.is_success() {
        let msg = body.get("message").and_then(Value::as_str).unwrap_or("Error al enviar el informe");
        return Err(ApiError::Server(msg.into()));
    }
    Ok(body
        .get(0)
        .and_then(|r| r.get("id"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string())
}

pub async fn add_comment(http: &reqwest::Client, token: &str, id: &str, comment: &str) -> Result<(), ApiError> {
    if id.len() != 36 || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(ApiError::Server("Informe inválido.".into()));
    }
    let mut comment = comment.trim().to_string();
    truncate_chars(&mut comment, 2000);
    let resp = http
        .patch(format!("{API_BASE}/api/database/records/ie_crash_reports?id=eq.{id}"))
        .bearer_auth(token)
        .json(&json!({ "user_comment": comment }))
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| ApiError::Network(e.to_string()))?;
    match resp.status() {
        s if s.is_success() => Ok(()),
        reqwest::StatusCode::UNAUTHORIZED => Err(ApiError::Unauthorized("Sesión caducada.".into())),
        s => Err(ApiError::Server(format!("No se pudo guardar el comentario ({})", s.as_u16()))),
    }
}

pub fn save_pending(dir: &Path, report: &CrashReport) {
    if let Ok(bytes) = serde_json::to_vec(report) {
        let _ = fs::write(dir.join("report.json"), bytes);
    }
}

pub fn load_pending(dir: &Path) -> Option<CrashReport> {
    serde_json::from_slice(&fs::read(dir.join("report.json")).ok()?).ok()
}

/// ¿Sigue vivo el proceso del juego de una sesión anterior?
pub fn pid_alive(dir: &Path) -> bool {
    let pid = fs::read_to_string(dir.join("context.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("pid").and_then(Value::as_u64));
    let Some(pid) = pid else { return false };
    process_alive(pid as u32)
}

#[cfg(target_os = "linux")]
fn process_alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut code: u32 = 0;
        let ok = GetExitCodeProcess(handle, &mut code) != 0;
        CloseHandle(handle);
        ok && code == STILL_ACTIVE as u32
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn process_alive(_pid: u32) -> bool {
    false
}

fn read_tail(path: &Path, max: usize) -> String {
    let Ok(mut file) = fs::File::open(path) else { return String::new() };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut prefix = String::new();
    if len > max as u64 {
        let _ = file.seek(SeekFrom::Start(len - max as u64));
        prefix = format!("[… recortado: se muestran los últimos {} KB de {} KB …]\n", max / 1024, len / 1024);
    }
    let mut bytes = Vec::new();
    let _ = file.take(max as u64).read_to_end(&mut bytes);
    let mut text = prefix + &String::from_utf8_lossy(&bytes).replace('\0', "");
    truncate_bytes(&mut text, max + 200);
    text
}

fn truncate_bytes(s: &mut String, max: usize) {
    if s.len() > max {
        let mut cut = max;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
    }
}

fn truncate_chars(s: &mut String, max: usize) {
    if let Some((idx, _)) = s.char_indices().nth(max) {
        s.truncate(idx);
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Fecha ISO 8601 en UTC sin dependencias extra.
fn iso_utc(t: SystemTime) -> String {
    let secs = t.duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Algoritmo civil_from_days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prueba de punta a punta con un juego real. Ejecutar con:
    /// IE_TEST_GAME_EXE=/ruta/al/juego IE_TEST_ROOT=/tmp/x IE_LAUNCHER_TEST_CRASH=1 cargo test -- --ignored --nocapture
    #[test]
    #[ignore]
    fn launch_crash_and_build_report() {
        let exe = PathBuf::from(std::env::var("IE_TEST_GAME_EXE").expect("IE_TEST_GAME_EXE"));
        let root = PathBuf::from(std::env::var("IE_TEST_ROOT").expect("IE_TEST_ROOT"));
        let mut launched = launch(&root, &exe, "Explorador Prueba", None).expect("launch");
        let status = launched.child.wait().ok();
        assert!(crashed(status.as_ref(), &launched.dir), "debería detectarse el crash");
        let report = build_report(&launched.dir, "crash", describe_exit(status.as_ref()), "dev");
        println!("exit_info: {}", report.exit_info);
        println!("summary:   {}", report.summary);
        println!("version:   {} | platform: {} | launcher: {}", report.game_version, report.platform, report.launcher_version);
        println!("context:   {}", report.context);
        println!("tamaños:   session_log={} engine_output={} watchdog_log={}", report.session_log.len(), report.engine_output.len(), report.watchdog_log.len());
        assert!(report.session_log.contains("Informe de sesión"));
        assert!(report.engine_output.contains("BACKTRACE"));
        assert_eq!(report.context["nickname"], "Explorador Prueba");
        save_pending(&launched.dir, &report);
        assert!(load_pending(&launched.dir).is_some());
    }

    #[test]
    fn iso_dates() {
        assert_eq!(iso_utc(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(UNIX_EPOCH + std::time::Duration::from_secs(1_796_914_312)), "2026-12-10T14:51:52Z");
    }
}
