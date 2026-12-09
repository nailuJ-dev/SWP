//! Optional loopback-only environmental model worker. Never forward user tokens or URLs.
use crate::{tenant, AppState};
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde_json::Value;
use std::{env, sync::Arc, time::Duration};

#[derive(Clone)]
pub struct ModelGateway {
    client: reqwest::Client,
    token: String,
    slots: Arc<tokio::sync::Semaphore>,
}
impl ModelGateway {
    pub fn from_env() -> Result<Option<Self>, &'static str> {
        let enabled = env::var("SWP_MODELS_ENABLED").unwrap_or_else(|_| "false".into());
        if enabled == "false" {
            return Ok(None);
        }
        if enabled != "true" {
            return Err("invalid model enable flag");
        }
        let token = env::var("SWP_MODEL_TOKEN").map_err(|_| "missing model worker credential")?;
        if token.len() < 32
            || token.len() > 1024
            || !token.bytes().all(|b| b.is_ascii_graphic())
            || ["SWP_READ_TOKEN", "SWP_INGEST_TOKEN"]
                .iter()
                .any(|k| env::var(k).ok().as_deref() == Some(token.as_str()))
        {
            return Err("invalid or reused model worker credential");
        }
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| "model client configuration failed")?;
        Ok(Some(Self {
            client,
            token,
            slots: Arc::new(tokio::sync::Semaphore::new(4)),
        }))
    }
    pub(crate) async fn call(
        &self,
        headers: &HeaderMap,
        path: &str,
        body: Option<Bytes>,
    ) -> Result<Json<Value>, (StatusCode, &'static str)> {
        let _slot = self
            .slots
            .try_acquire()
            .map_err(|_| (StatusCode::TOO_MANY_REQUESTS, "model gateway busy"))?;
        let tenant_id = tenant(headers).map_err(|_| (StatusCode::FORBIDDEN, "access denied"))?;
        if body.as_ref().is_some_and(|b| b.len() > 1024 * 1024) {
            return Err((StatusCode::PAYLOAD_TOO_LARGE, "model request too large"));
        }
        let url = format!("http://127.0.0.1:8091{path}");
        let req = match body {
            Some(v) => self
                .client
                .post(url)
                .header("Content-Type", "application/json")
                .body(v),
            None => self.client.get(url),
        };
        let mut response = req
            .bearer_auth(&self.token)
            .header("X-SWP-Tenant", tenant_id.0.as_str())
            .send()
            .await
            .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "model worker unavailable"))?;
        let status = response.status().as_u16();
        if status != 200 {
            let code = match status {
                400 => StatusCode::BAD_REQUEST,
                404 => StatusCode::NOT_FOUND,
                409 => StatusCode::CONFLICT,
                413 => StatusCode::PAYLOAD_TOO_LARGE,
                429 => StatusCode::TOO_MANY_REQUESTS,
                507 => StatusCode::INSUFFICIENT_STORAGE,
                _ => StatusCode::SERVICE_UNAVAILABLE,
            };
            return Err((code, "model request rejected"));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| (StatusCode::BAD_GATEWAY, "invalid model response"))?
        {
            if bytes.len().saturating_add(chunk.len()) > 128 * 1024 {
                return Err((StatusCode::BAD_GATEWAY, "model response too large"));
            }
            bytes.extend_from_slice(&chunk);
        }
        let value = serde_json::from_slice(&bytes)
            .map_err(|_| (StatusCode::BAD_GATEWAY, "invalid model response"))?;
        Ok(Json(value))
    }
}
pub(crate) fn gateway(s: &AppState) -> Result<&ModelGateway, (StatusCode, &'static str)> {
    s.models
        .as_ref()
        .ok_or((StatusCode::SERVICE_UNAVAILABLE, "local models disabled"))
}
pub async fn registry(
    State(s): State<AppState>,
    h: HeaderMap,
) -> Result<Json<Value>, (StatusCode, &'static str)> {
    gateway(&s)?.call(&h, "/registry", None).await
}
pub async fn infer(
    State(s): State<AppState>,
    h: HeaderMap,
    v: Bytes,
) -> Result<Json<Value>, (StatusCode, &'static str)> {
    gateway(&s)?.call(&h, "/infer", Some(v)).await
}
pub async fn replay(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, (StatusCode, &'static str)> {
    if id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err((StatusCode::BAD_REQUEST, "invalid capture ID"));
    }
    gateway(&s)?
        .call(
            &h,
            &format!("/replay/{id}"),
            Some(Bytes::from_static(b"{}")),
        )
        .await
}

pub async fn evaluate(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<String>,
    v: Bytes,
) -> Result<Json<Value>, (StatusCode, &'static str)> {
    if id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err((StatusCode::BAD_REQUEST, "invalid capture ID"));
    }
    gateway(&s)?
        .call(&h, &format!("/evaluate/{id}"), Some(v))
        .await
}
