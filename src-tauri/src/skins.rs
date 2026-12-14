//! Skin del jugador guardada en su cuenta (`ie_player_skins`, ver
//! `backend/010_player_skins.sql` en el repositorio de la web).
//!
//! La skin es un PNG de 64x64 en base64. El launcher guarda una copia en
//! `skin.png` (carpeta de datos del launcher) y se la pasa al juego con
//! `--skin=<ruta>`, así también funciona sin conexión.

use crate::api::{self, ApiError};
use crate::auth::Session;
use reqwest::{Client, Method};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const SKIN_SIZE: u32 = 64;
const MAX_PNG_BYTES: usize = 64 * 1024;

#[derive(Serialize, Clone, Debug)]
pub struct Skin {
    pub png_base64: String,
    pub updated_at: Option<String>,
}

pub fn cache_path(root: &Path) -> PathBuf {
    root.join("skin.png")
}

/// Comprueba que los bytes son un PNG de 64x64 (firma y cabecera IHDR).
pub fn validate_png(bytes: &[u8]) -> Result<(), String> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.len() > MAX_PNG_BYTES {
        return Err("La skin ocupa demasiado (máximo 64 KB).".into());
    }
    if bytes.len() < 24 || bytes[..8] != SIGNATURE || &bytes[12..16] != b"IHDR" {
        return Err("La skin debe ser una imagen PNG.".into());
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if width != SKIN_SIZE || height != SKIN_SIZE {
        return Err(format!("La skin debe medir 64×64 píxeles (esta mide {width}×{height})."));
    }
    Ok(())
}

/// Decodificador base64 estándar (con o sin relleno `=`).
pub fn decode_base64(text: &str) -> Result<Vec<u8>, String> {
    fn value(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    let data: &[u8] = {
        let mut end = clean.len();
        while end > 0 && clean[end - 1] == b'=' {
            end -= 1;
        }
        &clean[..end]
    };
    if data.len() % 4 == 1 {
        return Err("Base64 inválido.".into());
    }
    let mut out = Vec::with_capacity(data.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for &c in data {
        let v = value(c).ok_or("Base64 inválido.")?;
        buffer = (buffer << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

/// Lee la skin de la cuenta. `None` si el jugador no tiene una guardada.
pub async fn fetch(http: &Client, session: &Session) -> Result<Option<Skin>, ApiError> {
    let path = format!(
        "/api/database/records/ie_player_skins?user_id=eq.{}&select=png_base64,updated_at&limit=1",
        session.user_id
    );
    let rows = api::request(http, Method::GET, &path, Some(&session.access_token), None).await?;
    let Some(row) = rows.get(0) else { return Ok(None) };
    let Some(png) = row.get("png_base64").and_then(Value::as_str) else { return Ok(None) };
    Ok(Some(Skin {
        png_base64: png.to_owned(),
        updated_at: row.get("updated_at").and_then(Value::as_str).map(str::to_owned),
    }))
}

/// Guarda (o reemplaza) la skin de la cuenta.
pub async fn save(http: &Client, session: &Session, png_base64: &str) -> Result<Option<Skin>, ApiError> {
    // Si ya hay una fila se actualiza; si no, se crea.
    if fetch(http, session).await?.is_some() {
        let body = json!({ "png_base64": png_base64, "model": "player_male" });
        let path = format!("/api/database/records/ie_player_skins?user_id=eq.{}", session.user_id);
        api::request(http, Method::PATCH, &path, Some(&session.access_token), Some(&body)).await?;
    } else {
        let insert = json!([{ "user_id": session.user_id, "png_base64": png_base64, "model": "player_male" }]);
        api::request(
            http,
            Method::POST,
            "/api/database/records/ie_player_skins",
            Some(&session.access_token),
            Some(&insert),
        )
        .await?;
    }
    fetch(http, session).await
}

/// Borra la skin de la cuenta (el juego vuelve a la predeterminada).
pub async fn delete(http: &Client, session: &Session) -> Result<(), ApiError> {
    let path = format!("/api/database/records/ie_player_skins?user_id=eq.{}", session.user_id);
    api::request(http, Method::DELETE, &path, Some(&session.access_token), None).await?;
    Ok(())
}

/// Escribe la copia local que recibe el juego. Si el contenido no es válido no
/// toca la copia anterior.
pub fn write_cache(root: &Path, png_base64: &str) -> Result<(), String> {
    let bytes = decode_base64(png_base64)?;
    validate_png(&bytes)?;
    let target = cache_path(root);
    let tmp = root.join("skin.png.tmp");
    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &target).map_err(|e| e.to_string())
}

/// Ruta libre en `dir` para exportar la skin: nombre saneado, sin sobrescribir
/// archivos existentes (`skin.png`, `skin (2).png`...).
pub fn export_path(dir: &Path, file_name: &str) -> PathBuf {
    let stem: String = file_name
        .trim_end_matches(".png")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "_-".contains(*c))
        .take(48)
        .collect();
    let stem = if stem.is_empty() { "skin".to_string() } else { stem };
    let mut path = dir.join(format!("{stem}.png"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem} ({n}).png"));
        n += 1;
    }
    path
}

pub fn clear_cache(root: &Path) {
    let _ = std::fs::remove_file(cache_path(root));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrip() {
        assert_eq!(decode_base64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(decode_base64("aGVsbG8").unwrap(), b"hello");
        assert_eq!(decode_base64("YQ==").unwrap(), b"a");
        assert!(decode_base64("a").is_err());
        assert!(decode_base64("@@@@").is_err());
    }

    #[test]
    fn png_header() {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&64u32.to_be_bytes());
        png.extend_from_slice(&64u32.to_be_bytes());
        assert!(validate_png(&png).is_ok());
        let mut wrong = png.clone();
        wrong[19] = 32;
        assert!(validate_png(&wrong).is_err());
        assert!(validate_png(b"hola").is_err());
    }
}
