//! Consulta de versiones publicadas (`ie_releases` + `ie_release_assets`).

use crate::api::{self, ApiError};
use crate::config::{platform, API_BASE};
use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Release {
    pub id: String,
    pub title: String,
    pub version: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub cover_url: String,
    pub published_at: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Asset {
    pub id: String,
    pub release_id: String,
    pub name: String,
    pub platform: String,
    /// La URL no se lee de la tabla: se pide con `download_url` (RPC
    /// `ie_register_download`), que además cuenta la descarga.
    #[serde(default)]
    pub url: Option<String>,
    pub size: i64,
    /// Opcional: si algún día se añade la columna `sha256` a
    /// `ie_release_assets`, el launcher la verificará automáticamente.
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Latest {
    pub release: Release,
    pub asset: Asset,
}

/// Devuelve la versión publicada más reciente que tenga descarga para esta
/// plataforma (hay versiones antiguas que solo salieron para Windows).
pub async fn latest(http: &Client, token: &str) -> Result<Option<Latest>, ApiError> {
    let releases: Vec<Release> = serde_json::from_value(
        api::request(
            http,
            Method::GET,
            "/api/database/records/ie_releases?status=eq.published&order=published_at.desc&limit=10\
             &select=id,title,version,summary,content,cover_url,published_at",
            Some(token),
            None,
        )
        .await?,
    )
    .map_err(|e| ApiError::Server(format!("Respuesta de versiones inválida: {e}")))?;
    if releases.is_empty() {
        return Ok(None);
    }
    let ids = releases.iter().map(|r| r.id.as_str()).collect::<Vec<_>>().join(",");
    let path = format!(
        "/api/database/records/ie_release_assets?release_id=in.({ids})&platform=eq.{}&select=id,release_id,name,platform,size",
        platform()
    );
    let assets: Vec<Asset> = serde_json::from_value(api::request(http, Method::GET, &path, Some(token), None).await?)
        .map_err(|e| ApiError::Server(format!("Respuesta de archivos inválida: {e}")))?;
    for release in releases {
        if let Some(asset) = assets
            .iter()
            .find(|a| a.release_id == release.id && is_supported_archive(&a.name))
        {
            return Ok(Some(Latest { release, asset: asset.clone() }));
        }
    }
    Ok(None)
}

/// Pide la URL de descarga al servidor y registra la descarga en el contador.
pub async fn download_url(http: &Client, token: &str, asset_id: &str) -> Result<String, ApiError> {
    let body = serde_json::json!({ "asset_id": asset_id });
    let v = api::request(http, Method::POST, "/api/database/rpc/ie_register_download", Some(token), Some(&body)).await?;
    let url = v
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| ApiError::Server("El servidor no devolvió la dirección de descarga.".into()))?;
    if !is_trusted_url(&url) {
        return Err(ApiError::Server("Dirección de descarga no permitida.".into()));
    }
    Ok(url)
}

pub fn is_supported_archive(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".zip") || n.ends_with(".tar.gz") || n.ends_with(".tgz")
}

/// Solo se descargan archivos del almacenamiento de nuestro propio backend.
pub fn is_trusted_url(url: &str) -> bool {
    url.starts_with(&format!("{API_BASE}/api/storage/"))
}
