//! Sesión del jugador con InsForge.
//!
//! - Se usa el flujo `client_type=mobile`, que devuelve el refresh token en el
//!   cuerpo de la respuesta (no en cookies), como corresponde a una app nativa.
//! - El access token vive solo en memoria.
//! - El refresh token se guarda en el llavero del sistema operativo, nunca en
//!   un archivo de texto plano. Si el llavero no está disponible, la sesión
//!   simplemente no se recuerda entre aperturas.

use crate::api::{self, ApiError};
use crate::config::{KEYRING_SERVICE, KEYRING_USER};
use reqwest::{Client, Method};
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct Session {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub user_id: String,
    pub email: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct UserInfo {
    pub id: String,
    pub email: String,
    pub nickname: Option<String>,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
}

fn entry() -> Option<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER).ok()
}

pub fn load_refresh() -> Option<String> {
    entry()?.get_password().ok().filter(|t| !t.is_empty())
}

pub fn store_refresh(token: &str) {
    if let Some(e) = entry() {
        let _ = e.set_password(token);
    }
}

pub fn clear_refresh() {
    if let Some(e) = entry() {
        let _ = e.delete_credential();
    }
}

fn str_field<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| v.get(*k).and_then(Value::as_str))
}

async fn session_from(http: &Client, v: &Value, previous_refresh: Option<&str>) -> Result<Session, ApiError> {
    let access = str_field(v, &["accessToken", "access_token"])
        .ok_or_else(|| ApiError::Server("Respuesta de inicio de sesión inválida".into()))?
        .to_owned();
    let refresh = str_field(v, &["refreshToken", "refresh_token"])
        .map(str::to_owned)
        .or_else(|| previous_refresh.map(str::to_owned));
    let mut user = v.get("user").cloned().unwrap_or(Value::Null);
    if user.get("id").is_none() {
        // Algunas respuestas de refresh no incluyen el usuario.
        let current = api::request(http, Method::GET, "/api/auth/sessions/current", Some(&access), None).await?;
        user = current.get("user").cloned().unwrap_or(Value::Null);
    }
    Ok(Session {
        access_token: access,
        refresh_token: refresh,
        user_id: str_field(&user, &["id"]).unwrap_or_default().to_owned(),
        email: str_field(&user, &["email"]).unwrap_or_default().to_owned(),
    })
}

pub async fn login(http: &Client, email: &str, password: &str) -> Result<Session, ApiError> {
    let body = json!({ "email": email, "password": password });
    let v = api::request(http, Method::POST, "/api/auth/sessions?client_type=mobile", None, Some(&body))
        .await
        .map_err(|e| match e {
            ApiError::Unauthorized(_) => ApiError::Unauthorized("Correo o contraseña incorrectos.".into()),
            other => other,
        })?;
    session_from(http, &v, None).await
}

pub async fn refresh(http: &Client, refresh_token: &str) -> Result<Session, ApiError> {
    let body = json!({ "refreshToken": refresh_token, "refresh_token": refresh_token });
    let v = api::request(http, Method::POST, "/api/auth/refresh?client_type=mobile", None, Some(&body)).await?;
    session_from(http, &v, Some(refresh_token)).await
}

pub async fn logout(http: &Client, session: &Session) {
    let body = session
        .refresh_token
        .as_ref()
        .map(|t| json!({ "refreshToken": t, "refresh_token": t }));
    let _ = api::request(
        http,
        Method::POST,
        "/api/auth/logout?client_type=mobile",
        Some(&session.access_token),
        body.as_ref(),
    )
    .await;
}

/// Lee el perfil público del juego (`ie_profiles`). La política RLS solo deja
/// leer la fila del propio usuario.
pub async fn profile(http: &Client, session: &Session) -> Result<UserInfo, ApiError> {
    let path = format!(
        "/api/database/records/ie_profiles?id=eq.{}&select=nickname,display_name,avatar_url&limit=1",
        session.user_id
    );
    let rows = api::request(http, Method::GET, &path, Some(&session.access_token), None).await?;
    let row = rows.get(0).cloned().unwrap_or(Value::Null);
    let opt = |k: &str| row.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    Ok(UserInfo {
        id: session.user_id.clone(),
        email: session.email.clone(),
        nickname: opt("nickname"),
        display_name: opt("display_name"),
        avatar_url: opt("avatar_url"),
    })
}
