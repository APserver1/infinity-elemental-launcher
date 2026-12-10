//! Descarga, verificación, extracción y arranque del juego.
//!
//! Estructura en la carpeta de datos local del launcher:
//!
//! ```text
//! <app_local_data_dir>/
//!   installed.json          versión instalada y ejecutable
//!   downloads/              archivos temporales (.part)
//!   games/<version>/        cada versión extraída (se guarda la anterior)
//! ```
//!
//! Las partidas guardadas del juego viven en el `user://` de Godot, fuera de
//! estas carpetas, así que borrar versiones viejas no toca los mundos.

use crate::releases::Asset;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Installed {
    pub version: String,
    pub release_id: String,
    pub platform: String,
    /// Ruta del ejecutable relativa a `games/`.
    pub executable: String,
    pub sha256: String,
    pub installed_at: u64,
    #[serde(default)]
    pub previous: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct Progress {
    /// "download" | "verify" | "extract" | "done"
    pub stage: &'static str,
    pub done: u64,
    pub total: u64,
}

pub fn emit(app: &AppHandle, stage: &'static str, done: u64, total: u64) {
    let _ = app.emit("install-progress", Progress { stage, done, total });
}

pub fn games_dir(root: &Path) -> PathBuf {
    root.join("games")
}

fn manifest_path(root: &Path) -> PathBuf {
    root.join("installed.json")
}

pub fn read_installed(root: &Path) -> Option<Installed> {
    let text = fs::read_to_string(manifest_path(root)).ok()?;
    let installed: Installed = serde_json::from_str(&text).ok()?;
    // Si el usuario borró la carpeta a mano, se considera no instalado.
    games_dir(root).join(&installed.executable).is_file().then_some(installed)
}

pub fn write_installed(root: &Path, installed: &Installed) -> io::Result<()> {
    let tmp = root.join("installed.json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(installed)?)?;
    fs::rename(tmp, manifest_path(root))
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Descarga el archivo en streaming calculando su SHA-256. Devuelve el hash.
pub async fn download(
    app: &AppHandle,
    http: &reqwest::Client,
    asset: &Asset,
    url: &str,
    dest: &Path,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let part = dest.with_extension("part");
    let resp = http
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("No se pudo iniciar la descarga: {e}"))?;
    let expected = if asset.size > 0 { asset.size as u64 } else { resp.content_length().unwrap_or(0) };
    let mut file = tokio::fs::File::create(&part)
        .await
        .map_err(|e| format!("No se pudo crear el archivo temporal: {e}"))?;
    let mut hasher = Sha256::new();
    let mut done: u64 = 0;
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        if cancel.load(Ordering::Relaxed) {
            drop(file);
            let _ = tokio::fs::remove_file(&part).await;
            return Err("Descarga cancelada.".into());
        }
        let chunk = chunk.map_err(|e| format!("La descarga se interrumpió: {e}"))?;
        hasher.update(&chunk);
        file.write_all(&chunk).await.map_err(|e| format!("Error al escribir en disco: {e}"))?;
        done += chunk.len() as u64;
        if last_emit.elapsed() >= Duration::from_millis(100) {
            emit(app, "download", done, expected);
            last_emit = Instant::now();
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);
    emit(app, "verify", done, expected);

    let hash = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let fail = |msg: String| {
        let _ = fs::remove_file(&part);
        Err(msg)
    };
    if expected > 0 && done != expected {
        return fail(format!("El archivo descargado está incompleto ({done} de {expected} bytes)."));
    }
    if let Some(sha) = asset.sha256.as_deref().filter(|s| !s.is_empty()) {
        if !sha.eq_ignore_ascii_case(&hash) {
            return fail("El archivo descargado no coincide con la firma esperada (SHA-256).".into());
        }
    }
    tokio::fs::rename(&part, dest).await.map_err(|e| e.to_string())?;
    Ok(hash)
}

/// Convierte una ruta de un archivo comprimido en una ruta relativa segura
/// (sin `..`, sin raíz, sin unidades). Acepta separadores `\` de zips hechos en Windows.
fn safe_relative(raw: &str) -> Option<PathBuf> {
    let normalized = raw.replace('\\', "/");
    let mut out = PathBuf::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains(':') {
            return None;
        }
        out.push(part);
    }
    match out.components().all(|c| matches!(c, Component::Normal(_))) && !out.as_os_str().is_empty() {
        true => Some(out),
        false => None,
    }
}

pub fn extract(app: &AppHandle, archive: &Path, name: &str, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        extract_zip(app, archive, dest)
    } else {
        extract_tar_gz(app, archive, dest)
    }
    .map_err(|e| format!("No se pudo descomprimir el juego: {e}"))
}

fn extract_zip(app: &AppHandle, archive: &Path, dest: &Path) -> io::Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?).map_err(io::Error::other)?;
    let total = zip.len() as u64;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(io::Error::other)?;
        let Some(rel) = safe_relative(entry.name()) else { continue };
        let out = dest.join(rel);
        if entry.is_dir() || entry.name().ends_with('/') || entry.name().ends_with('\\') {
            fs::create_dir_all(&out)?;
        } else {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut file = fs::File::create(&out)?;
            io::copy(&mut entry, &mut file)?;
            #[cfg(unix)]
            if let Some(mode) = entry.unix_mode() {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&out, fs::Permissions::from_mode(mode & 0o777))?;
            }
        }
        emit(app, "extract", i as u64 + 1, total);
    }
    Ok(())
}

fn extract_tar_gz(app: &AppHandle, archive: &Path, dest: &Path) -> io::Result<()> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(fs::File::open(archive)?));
    tar.set_preserve_permissions(true);
    tar.set_overwrite(true);
    let mut count = 0;
    for entry in tar.entries()? {
        // `unpack_in` rechaza rutas que intenten salir de `dest`.
        entry?.unpack_in(dest)?;
        count += 1;
        emit(app, "extract", count, 0);
    }
    Ok(())
}

/// Busca el ejecutable del juego dentro de la versión extraída.
pub fn find_executable(dir: &Path) -> Option<PathBuf> {
    fn walk(dir: &Path, depth: u32, found: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth < 3 {
                    walk(&path, depth + 1, found);
                }
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
            let is_game = if cfg!(target_os = "windows") {
                name.ends_with(".exe") && !name.contains("console")
            } else {
                name.ends_with(".x86_64") || name.ends_with(".arm64")
            };
            if is_game {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    walk(dir, 0, &mut found);
    found.sort_by_key(|p| {
        let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
        (!n.starts_with("infinityelemental"), p.components().count())
    });
    let exe = found.into_iter().next()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&exe, fs::Permissions::from_mode(0o755));
    }
    Some(exe)
}

/// Borra todas las versiones excepto la actual y la anterior.
pub fn cleanup(root: &Path, keep: &[&str]) {
    let Ok(entries) = fs::read_dir(games_dir(root)) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !keep.contains(&name.as_str()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

pub fn cancel_flag_reset(flag: &AtomicBool) {
    flag.store(false, Ordering::Relaxed);
}

/// Nombre de carpeta seguro para una versión (p. ej. "26w10a").
pub fn version_dir_name(version: &str) -> String {
    let clean: String = version
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '_' })
        .collect();
    let clean = clean.trim_matches('.').to_string();
    if clean.is_empty() { "version".into() } else { clean }
}
