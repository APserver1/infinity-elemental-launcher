//! Cliente HTTP mínimo para la API REST de InsForge.

use crate::config::{ANON_KEY, API_BASE};
use reqwest::{Client, Method, StatusCode};
use serde_json::Value;

#[derive(Debug)]
pub enum ApiError {
    /// El token ya no es válido (401).
    Unauthorized(String),
    /// No se pudo contactar con el servidor.
    Network(String),
    /// Cualquier otra respuesta de error.
    Server(String),
}

impl ApiError {
    pub fn message(&self) -> String {
        match self {
            ApiError::Unauthorized(m) | ApiError::Server(m) => m.clone(),
            ApiError::Network(e) => format!("No se pudo conectar con el servidor. Revisa tu conexión a internet. ({e})"),
        }
    }
}

pub fn client() -> Client {
    Client::builder()
        .user_agent(concat!("InfinityElementalLauncher/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .expect("cliente HTTP")
}

/// Hace una petición JSON. `token` es el access token del usuario; si es `None`
/// se usa la clave anónima.
pub async fn request(
    http: &Client,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Option<&Value>,
) -> Result<Value, ApiError> {
    let mut req = http
        .request(method, format!("{API_BASE}{path}"))
        .bearer_auth(token.unwrap_or(ANON_KEY))
        .timeout(std::time::Duration::from_secs(30));
    if let Some(body) = body {
        req = req.json(body);
    }
    let resp = req.send().await.map_err(|e| ApiError::Network(e.to_string()))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| ApiError::Network(e.to_string()))?;
    let json: Value = if text.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    };
    if status.is_success() {
        return Ok(json);
    }
    let msg = json
        .get("message")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Error del servidor ({})", status.as_u16()));
    if status == StatusCode::UNAUTHORIZED {
        Err(ApiError::Unauthorized(msg))
    } else {
        Err(ApiError::Server(msg))
    }
}
